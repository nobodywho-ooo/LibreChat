use std::sync::Arc;
use std::time::Duration;

use chat_application::{DriveDownload, OneDrive, OneDriveError};
use chat_domain::DriveUnavailable;
use chat_domain::{DriveItem, DriveListing};
use reqwest::{StatusCode, Url};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use shared_domain::UserId;

use super::{OAuthProvider, OAuthTokens, TokenError, TokenRejection};

const SEARCH_LIMIT: &str = "50";
const LIST_LIMIT: &str = "200";
const ID_SEPARATOR: char = ':';

#[derive(Clone)]
pub struct GraphOneDrive {
    http: reqwest::Client,
    graph_url: Arc<str>,
    tokens: OAuthTokens,
}

#[derive(Deserialize)]
struct GraphPage {
    #[serde(default)]
    value: Vec<GraphItem>,
    #[serde(rename = "@odata.nextLink")]
    next_link: Option<String>,
}

#[derive(Deserialize)]
struct GraphItem {
    id: String,
    #[serde(default)]
    name: String,
    size: Option<i64>,
    folder: Option<serde_json::Value>,
    #[serde(rename = "lastModifiedDateTime")]
    last_modified: Option<String>,
    #[serde(rename = "parentReference")]
    parent: Option<GraphParent>,
    #[serde(rename = "remoteItem")]
    remote: Option<Box<GraphItem>>,
    #[serde(rename = "@microsoft.graph.downloadUrl")]
    download_url: Option<String>,
}

#[derive(Deserialize)]
struct GraphParent {
    #[serde(rename = "driveId")]
    drive_id: Option<String>,
    path: Option<String>,
}

impl GraphOneDrive {
    pub const REFRESH_SCOPE: &str = "https://graph.microsoft.com/Files.Read.All offline_access";

    pub fn new(graph_url: &str, tokens: OAuthTokens) -> Result<Self, reqwest::Error> {
        Ok(Self {
            http: reqwest::Client::builder()
                .timeout(Duration::from_secs(30))
                .build()?,
            graph_url: graph_url.trim_end_matches('/').into(),
            tokens,
        })
    }

    fn build_url(&self, segments: &[&str], query: &[(&str, &str)]) -> Result<Url, OneDriveError> {
        let mut url = Url::parse(&self.graph_url).map_err(Self::to_failure)?;
        url.path_segments_mut()
            .map_err(|()| OneDriveError::Failed("graph url cannot have a path".into()))?
            .extend(segments);
        url.query_pairs_mut().extend_pairs(query);
        Ok(url)
    }

    async fn fetch<T: DeserializeOwned>(&self, user: UserId, url: Url) -> Result<T, OneDriveError> {
        let token = self
            .tokens
            .fetch_access_token(user, OAuthProvider::Microsoft)
            .await
            .map_err(Self::to_onedrive_error)?;
        let response = self
            .http
            .get(url)
            .bearer_auth(token)
            .send()
            .await
            .map_err(Self::to_failure)?;
        match response.status() {
            status if status.is_success() => response.json().await.map_err(Self::to_failure),
            StatusCode::UNAUTHORIZED => {
                self.tokens.forget_access_token(user, OAuthProvider::Microsoft);
                Err(OneDriveError::Failed("graph rejected the access token".into()))
            }
            status => Err(OneDriveError::Failed(format!("graph answered {status}"))),
        }
    }

    async fn fetch_listing(&self, user: UserId, url: Url) -> Result<DriveListing, OneDriveError> {
        let page: GraphPage = self.fetch(user, url).await?;
        Ok(DriveListing {
            truncated: page.next_link.is_some(),
            items: page
                .value
                .into_iter()
                .filter_map(GraphItem::into_drive_item)
                .collect(),
        })
    }

    fn parse_id(id: &str) -> Result<(&str, &str), OneDriveError> {
        id.split_once(ID_SEPARATOR)
            .filter(|(drive, item)| !drive.is_empty() && !item.is_empty())
            .ok_or_else(|| OneDriveError::Failed(format!("not a onedrive id: {id}")))
    }

    fn to_onedrive_error(err: TokenError) -> OneDriveError {
        match err {
            TokenError::Rejected(TokenRejection::NotConnected) => {
                OneDriveError::Unavailable(DriveUnavailable::NotConnected)
            }
            TokenError::Rejected(TokenRejection::ConsentMissing) => {
                OneDriveError::Unavailable(DriveUnavailable::ConsentMissing)
            }
            TokenError::Failed(message) => OneDriveError::Failed(message),
        }
    }

    fn to_failure(err: impl std::fmt::Display) -> OneDriveError {
        OneDriveError::Failed(err.to_string())
    }
}

impl GraphItem {
    // Items shared with the user are stubs pointing at the original in its owner's drive.
    fn into_drive_item(self) -> Option<DriveItem> {
        let location = self
            .parent
            .as_ref()
            .and_then(|parent| parent.path.as_deref())
            .map(Self::to_location);
        let target = match self.remote {
            Some(remote) => *remote,
            None => self,
        };
        let drive = target.parent.as_ref()?.drive_id.as_deref()?;
        Some(DriveItem {
            id: format!("{drive}{ID_SEPARATOR}{}", target.id),
            is_folder: target.folder.is_some(),
            name: target.name,
            location,
            size: target.size,
            modified_at: target.last_modified,
        })
    }

    fn to_location(path: &str) -> String {
        match path.split_once("root:") {
            Some((_, "")) => "/".to_owned(),
            Some((_, rest)) => rest.to_owned(),
            None => path.to_owned(),
        }
    }
}

impl OneDrive for GraphOneDrive {
    async fn check_connected(&self, user: UserId) -> Result<bool, OneDriveError> {
        self.tokens
            .check_connected(user, OAuthProvider::Microsoft)
            .await
            .map_err(Self::to_onedrive_error)
    }

    async fn search(&self, user: UserId, query: &str) -> Result<DriveListing, OneDriveError> {
        let search = format!("search(q='{}')", query.replace('\'', "''"));
        let url = self.build_url(&["me", "drive", &search], &[("$top", SEARCH_LIMIT)])?;
        self.fetch_listing(user, url).await
    }

    async fn list(&self, user: UserId, folder: Option<&str>) -> Result<DriveListing, OneDriveError> {
        let query = [("$top", LIST_LIMIT)];
        let url = match folder.filter(|folder| !folder.trim().is_empty()) {
            None => self.build_url(&["me", "drive", "root", "children"], &query)?,
            Some(folder) => {
                let (drive, item) = Self::parse_id(folder.trim())?;
                self.build_url(&["drives", drive, "items", item, "children"], &query)?
            }
        };
        self.fetch_listing(user, url).await
    }

    async fn find_download(&self, user: UserId, file: &str) -> Result<DriveDownload, OneDriveError> {
        let (drive, item) = Self::parse_id(file.trim())?;
        let url = self.build_url(&["drives", drive, "items", item], &[])?;
        let item: GraphItem = self.fetch(user, url).await?;
        match item.download_url {
            Some(url) if item.folder.is_none() => Ok(DriveDownload { name: item.name, url }),
            _ => Err(OneDriveError::Failed(format!("{file} is not a file"))),
        }
    }
}
