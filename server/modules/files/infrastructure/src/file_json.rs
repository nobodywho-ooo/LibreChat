use chrono::{DateTime, Utc};
use std::collections::HashMap;

use files_domain::{FolderSize, WorkspaceEntry, WorkspaceEntryKind, WorkspaceListing, WorkspaceOwner};
use serde::Serialize;
use shared_domain::UserId;

use crate::file_delivery::BrowserMedia;

#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
enum EntryKindJson {
    File,
    Directory,
    Symlink,
    Other,
}

impl From<WorkspaceEntryKind> for EntryKindJson {
    fn from(kind: WorkspaceEntryKind) -> Self {
        match kind {
            WorkspaceEntryKind::File => Self::File,
            WorkspaceEntryKind::Directory => Self::Directory,
            WorkspaceEntryKind::Symlink => Self::Symlink,
            WorkspaceEntryKind::Other => Self::Other,
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
enum OwnerJson {
    Members,
    Agent,
}

impl From<WorkspaceOwner> for OwnerJson {
    fn from(owner: WorkspaceOwner) -> Self {
        match owner {
            WorkspaceOwner::Members => Self::Members,
            WorkspaceOwner::Agent => Self::Agent,
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct EntryJson {
    path: String,
    name: String,
    kind: EntryKindJson,
    size: u64,
    modified_at: Option<DateTime<Utc>>,
    owner: OwnerJson,
    created_by: Option<String>,
    opens_in_browser: bool,
}

impl EntryJson {
    pub(crate) fn from_entry(entry: WorkspaceEntry, names: &HashMap<UserId, String>) -> Self {
        Self {
            created_by: entry.created_by.and_then(|author| names.get(&author).cloned()),
            opens_in_browser: matches!(entry.kind, WorkspaceEntryKind::File)
                && BrowserMedia::find_media_type(entry.path.file_name()).is_some(),
            name: entry.path.file_name().to_owned(),
            path: entry.path.to_string(),
            kind: entry.kind.into(),
            size: entry.size,
            modified_at: entry.modified_at.map(DateTime::<Utc>::from),
            owner: entry.owner.into(),
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ListingJson {
    entries: Vec<EntryJson>,
    truncated: bool,
    protects_uploads: bool,
}

impl ListingJson {
    pub(crate) fn from_listing(listing: WorkspaceListing, names: &HashMap<UserId, String>) -> Self {
        Self {
            entries: listing
                .entries
                .into_iter()
                .map(|entry| EntryJson::from_entry(entry, names))
                .collect(),
            truncated: listing.truncated,
            protects_uploads: listing.protects_uploads,
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct FolderSizeJson {
    path: String,
    size: u64,
    complete: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct FolderSizesJson {
    folders: Vec<FolderSizeJson>,
}

impl From<Vec<FolderSize>> for FolderSizesJson {
    fn from(sizes: Vec<FolderSize>) -> Self {
        Self {
            folders: sizes
                .into_iter()
                .map(|size| FolderSizeJson {
                    path: size.path.to_string(),
                    size: size.bytes,
                    complete: size.complete,
                })
                .collect(),
        }
    }
}
