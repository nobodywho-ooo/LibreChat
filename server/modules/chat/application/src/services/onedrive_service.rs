use std::borrow::Cow;

use chat_domain::{CodeRun, DriveListing, DriveUnavailable, OneDriveOutput, OneDriveRequest};
use shared_domain::{ProjectId, UserId};

use crate::{
    CodeSandbox, OneDrive, OneDriveError, ToolDefinition, ToolFailed, ToolParameter, ToolScope, ToolService,
};

pub const ONEDRIVE_SEARCH_TOOL: ToolDefinition = ToolDefinition {
    name: "onedrive_search",
    description: Cow::Borrowed(concat!(
        "Search the user's OneDrive and the files shared with them, by file name and content. ",
        "Each item has an id for onedrive_list (folders) and onedrive_import (files). ",
        "Only what the user can open is visible."
    )),
    parameters: &[ToolParameter {
        name: "query",
        description: "Words to search for.",
        required: true,
    }],
};

pub const ONEDRIVE_LIST_TOOL: ToolDefinition = ToolDefinition {
    name: "onedrive_list",
    description: Cow::Borrowed(concat!(
        "List a folder of the user's OneDrive: its files and subfolders. ",
        "Each item has an id for onedrive_list (folders) and onedrive_import (files). ",
        "Only what the user can open is visible."
    )),
    parameters: &[ToolParameter {
        name: "folder",
        description: "The folder's id from an earlier listing or search. Omit it for the top of the user's OneDrive.",
        required: false,
    }],
};

pub const ONEDRIVE_IMPORT_TOOL: ToolDefinition = ToolDefinition {
    name: "onedrive_import",
    description: Cow::Borrowed(concat!(
        "Copy a file from the user's OneDrive into the project's /workspace, where run_bash can ",
        "read it and members see it in the project's files. It never overwrites a file."
    )),
    parameters: &[
        ToolParameter {
            name: "file",
            description: "The file's id from onedrive_search or onedrive_list.",
            required: true,
        },
        ToolParameter {
            name: "path",
            description: "Where to save it, relative to /workspace. Defaults to the file's name.",
            required: false,
        },
    ],
};

#[derive(Clone)]
pub struct OneDriveService<D: OneDrive, C: CodeSandbox> {
    onedrive: Option<D>,
    sandbox: Option<C>,
}

impl<D: OneDrive, C: CodeSandbox> OneDriveService<D, C> {
    pub fn new(onedrive: Option<D>, sandbox: Option<C>) -> Self {
        Self { onedrive, sandbox }
    }

    async fn check_connected(&self, user: UserId) -> bool {
        let Some(onedrive) = &self.onedrive else {
            return false;
        };
        match onedrive.check_connected(user).await {
            Ok(connected) => connected,
            Err(err) => {
                tracing::warn!(error = %err, "checking the onedrive connection failed");
                false
            }
        }
    }

    async fn import(
        &self,
        user: UserId,
        project: Option<ProjectId>,
        file: &str,
        path: Option<&str>,
    ) -> Result<OneDriveOutput, ToolFailed> {
        let (Some(onedrive), Some(sandbox), Some(project)) = (&self.onedrive, &self.sandbox, project) else {
            return Err(ToolFailed);
        };
        let download = match onedrive.find_download(user, file).await {
            Ok(download) => download,
            Err(err) => return Self::to_output(Err(err)),
        };
        let path = path
            .filter(|path| !path.trim().is_empty())
            .unwrap_or(&download.name);
        let command = Self::build_import_command(path, &download.url);
        match sandbox.run_bash(project, &command).await {
            Ok(run) => Ok(OneDriveOutput::Imported {
                name: download.name,
                run,
            }),
            Err(err) => {
                tracing::warn!(error = %err, "importing from onedrive failed");
                Err(ToolFailed)
            }
        }
    }

    fn to_output(result: Result<DriveListing, OneDriveError>) -> Result<OneDriveOutput, ToolFailed> {
        match result {
            Ok(listing) => Ok(OneDriveOutput::Items(listing)),
            Err(OneDriveError::Unavailable(reason)) => Ok(OneDriveOutput::Unavailable(reason)),
            Err(OneDriveError::Failed(message)) => {
                tracing::warn!(error = %message, "onedrive call failed");
                Err(ToolFailed)
            }
        }
    }

    // The download URL is pre-authenticated for this one file and expires within the hour,
    // so the user's token itself never reaches the sandbox.
    fn build_import_command(path: &str, url: &str) -> String {
        format!(
            r#"set -eu
target={path}
case "$target" in /*) ;; *) target="/workspace/$target" ;; esac
target=$(realpath -m -- "$target")
case "$target" in /workspace/?*) ;; *) echo "The path must be inside /workspace." >&2; exit 2 ;; esac
if [ -e "$target" ]; then echo "$target already exists: choose another path." >&2; exit 3; fi
mkdir -p -- "$(dirname -- "$target")"
curl -fsS --retry 2 -o "$target" {url}
echo "$target""#,
            path = Self::quote_shell(path),
            url = Self::quote_shell(url),
        )
    }

    fn quote_shell(value: &str) -> String {
        format!("'{}'", value.replace('\'', r"'\''"))
    }

    fn describe_unavailable(reason: DriveUnavailable) -> &'static str {
        match reason {
            DriveUnavailable::NotConnected => concat!(
                "OneDrive is not connected: the user needs to sign out and sign in with Microsoft ",
                "to use it."
            ),
            DriveUnavailable::ConsentMissing => concat!(
                "OneDrive access has not been granted. The user can sign out and sign in with ",
                "Microsoft again to allow it."
            ),
        }
    }

    fn format_drive_listing(listing: &DriveListing) -> String {
        if listing.items.is_empty() {
            return "Nothing found.".to_owned();
        }
        let mut lines: Vec<String> = listing
            .items
            .iter()
            .map(|item| {
                let kind = if item.is_folder { "Folder" } else { "File" };
                let mut line = format!("- {kind} \"{}\" (id: {})", item.name, item.id);
                if let Some(location) = &item.location {
                    line.push_str(&format!(", in {location}"));
                }
                if let Some(size) = item.size.filter(|_| !item.is_folder) {
                    line.push_str(&format!(", {size} bytes"));
                }
                if let Some(modified_at) = &item.modified_at {
                    line.push_str(&format!(", modified {modified_at}"));
                }
                line
            })
            .collect();
        if listing.truncated {
            lines.push("More items exist than are shown: search for what you need.".to_owned());
        }
        lines.join("\n")
    }

    fn describe_import(name: &str, run: &CodeRun) -> String {
        match run.exit_code {
            Some(0) => format!("Saved {name} as {}.", run.stdout.trim()),
            _ => run.to_report(),
        }
    }
}

impl<D: OneDrive, C: CodeSandbox> ToolService for OneDriveService<D, C> {
    type Request = OneDriveRequest;
    type Output = OneDriveOutput;

    fn is_enabled(&self, project: Option<ProjectId>) -> bool {
        self.onedrive.is_some() && self.sandbox.is_some() && project.is_some()
    }

    async fn define(&self, user: UserId) -> Vec<ToolDefinition> {
        if !self.check_connected(user).await {
            return Vec::new();
        }
        vec![ONEDRIVE_SEARCH_TOOL, ONEDRIVE_LIST_TOOL, ONEDRIVE_IMPORT_TOOL]
    }

    async fn run(
        &self,
        request: &OneDriveRequest,
        scope: ToolScope<'_>,
    ) -> Result<OneDriveOutput, ToolFailed> {
        let Some(onedrive) = &self.onedrive else {
            return Err(ToolFailed);
        };
        match request {
            OneDriveRequest::Search { query } => Self::to_output(onedrive.search(scope.user, query).await),
            OneDriveRequest::List { folder } => {
                Self::to_output(onedrive.list(scope.user, folder.as_deref()).await)
            }
            OneDriveRequest::Import { file, path } => {
                self.import(scope.user, scope.project, file, path.as_deref())
                    .await
            }
        }
    }

    fn describe(&self, output: &OneDriveOutput, _ordinal: usize) -> String {
        match output {
            OneDriveOutput::Items(listing) => Self::format_drive_listing(listing),
            OneDriveOutput::Imported { name, run } => Self::describe_import(name, run),
            OneDriveOutput::Unavailable(reason) => Self::describe_unavailable(*reason).to_owned(),
        }
    }
}
