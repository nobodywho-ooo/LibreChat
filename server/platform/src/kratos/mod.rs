//! Kratos glue. The browser and API clients reach Kratos only through
//! [`proxy::router`]; this server calls Kratos directly on the internal network.

pub mod proxy;

use std::sync::Arc;
use std::time::Duration;

use axum::body::Bytes;
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, header};
use serde::Deserialize;
use uuid::Uuid;

const SESSION_TOKEN: &str = "x-session-token";

#[derive(Debug, thiserror::Error)]
pub enum KratosError {
    #[error("kratos request failed: {0}")]
    Transport(#[from] reqwest::Error),
    #[error("kratos answered {0}")]
    Status(StatusCode),
}

/// How a request proves its session: the browser cookie or an API client's token.
#[derive(Debug, Clone)]
pub enum SessionCredential {
    Cookie(HeaderValue),
    Token(HeaderValue),
}

impl SessionCredential {
    /// `X-Session-Token` or `Authorization: Bearer` for API clients, else the cookie header.
    pub fn from_headers(headers: &HeaderMap) -> Option<Self> {
        if let Some(token) = headers.get(SESSION_TOKEN) {
            return Some(Self::Token(token.clone()));
        }
        let bearer = headers
            .get(header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.strip_prefix("Bearer "))
            .and_then(|t| HeaderValue::from_str(t.trim()).ok());
        if let Some(token) = bearer {
            return Some(Self::Token(token));
        }
        headers.get(header::COOKIE).cloned().map(Self::Cookie)
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct Session {
    pub identity: Identity,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Identity {
    pub id: Uuid,
    pub traits: Traits,
}

/// Mirrors `server/docker/kratos/identity.schema.json`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Traits {
    pub email: String,
    #[serde(default)]
    pub name: String,
}

#[derive(Clone)]
pub struct KratosClient {
    http: reqwest::Client,
    public_url: Arc<str>,
}

impl KratosClient {
    pub fn new(public_url: &str) -> Result<Self, reqwest::Error> {
        let http = reqwest::Client::builder()
            // Redirects are answers for the browser, not for us to follow.
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(10))
            .build()?;
        Ok(Self {
            http,
            public_url: public_url.trim_end_matches('/').into(),
        })
    }

    /// The session behind a credential, or `None` if there is no valid session.
    /// A session that needs a second factor (403) also counts as none for now.
    pub async fn whoami(&self, credential: &SessionCredential) -> Result<Option<Session>, KratosError> {
        let request = self.http.get(format!("{}/sessions/whoami", self.public_url));
        let request = match credential {
            SessionCredential::Cookie(cookie) => request.header(header::COOKIE, cookie),
            SessionCredential::Token(token) => request.header(SESSION_TOKEN, token),
        };
        let response = request.send().await?;
        match response.status() {
            status if status.is_success() => Ok(Some(response.json().await?)),
            StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => Ok(None),
            status => Err(KratosError::Status(status)),
        }
    }

    /// Sends a request to the public API unchanged. Used by the proxy only.
    async fn forward(
        &self,
        method: Method,
        path_and_query: &str,
        headers: HeaderMap,
        body: Bytes,
    ) -> Result<reqwest::Response, KratosError> {
        Ok(self
            .http
            .request(method, format!("{}{path_and_query}", self.public_url))
            .headers(headers)
            .body(body)
            .send()
            .await?)
    }
}
