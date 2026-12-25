use chat_domain::{
    CodeRun, DriveListing, DriveUnavailable, Reply, Tool, ToolCall, ToolOutcome, ToolOutput, ToolRequest,
    WebSource,
};
use futures::future;
use shared_domain::{ProjectId, UserId};

use crate::{
    CodeSandbox, OneDrive, OneDriveError, PromptMessage, ToolDefinition, ToolParameter, TurnEvent, WebSearch,
};

// The citation rules here and the anchors in `format_sources` are one contract, and the
// client resolves the same anchors: `turn` counts the searches in a reply, the last number
// is the source's position within that search.
pub const WEB_SEARCH_TOOL: ToolDefinition = ToolDefinition {
    name: "web_search",
    description: concat!(
        "Search the web for current information or anything beyond your own knowledge. ",
        "For questions you can answer reliably on your own, answer without searching.\n\n",
        "Every result has a citation anchor. Cite every non-obvious fact or quote with the anchor ",
        "right after the statement and its punctuation, written exactly as these escape sequences:\n",
        "- One source: \"Statement.\\ue202turn0search0\"\n",
        "- Several sources: \"Statement.\\ue202turn0search0\\ue202turn0search1\"\n",
        "- A group: \"Statement. \\ue200\\ue202turn0search0\\ue202turn0search1\\ue201\"\n",
        "- A quoted passage: \"\\ue203Cited text.\\ue204\\ue202turn0search0\"\n\n",
        "Never cite with markdown links, [1] or footnotes.",
    ),
    parameters: &[ToolParameter {
        name: "query",
        description: "What to search for.",
        required: true,
    }],
};

pub const RUN_BASH_TOOL: ToolDefinition = ToolDefinition {
    name: "run_bash",
    description: concat!(
        "Run a Bash script on this project's sandbox, a Linux machine that keeps its files in the ",
        "working directory /workspace between runs. /workspace holds the project's files, which its ",
        "members also see in the project's file browser: save there what you make for them. Files ",
        "members uploaded can be read but not changed, renamed or deleted, except in folders you ",
        "created; write changed copies under a new name. Use it to find and inspect files (`ls -R`, ",
        "`find . -name '*.pdf'`, `grep -rn 'term' .`, `head`, `wc`), for calculations, data ",
        "processing and anything you would otherwise have to guess. To read a document (PDF, Word, ",
        "Excel, PowerPoint or text), run `doc read <file>`: it prints the document as Markdown, ",
        "long ones in parts, and the last line says how to continue; `--pages 3-5` reads only those ",
        "PDF pages. Python 3 with openpyxl, python-docx and python-pptx is installed: run scripts ",
        "with `python3 - <<'EOF'` and print what you need to see. You run as an unprivileged user. ",
        "The machine reaches public websites over HTTP and HTTPS only, not local or private ",
        "addresses: download a file with `curl -fL -o <name> <url>`, and `pip install` puts ",
        "packages in your home directory. Standard output and standard error ",
        "are returned, each cut off after 16 KB, and a run is stopped after a time limit."
    ),
    parameters: &[ToolParameter {
        name: "command",
        description: "The Bash script to run.",
        required: true,
    }],
};

pub const ONEDRIVE_SEARCH_TOOL: ToolDefinition = ToolDefinition {
    name: "onedrive_search",
    description: concat!(
        "Search the user's OneDrive and the files shared with them, by file name and content. ",
        "Each item has an id for onedrive_list (folders) and onedrive_import (files). ",
        "Only what the user can open is visible."
    ),
    parameters: &[ToolParameter {
        name: "query",
        description: "Words to search for.",
        required: true,
    }],
};

pub const ONEDRIVE_LIST_TOOL: ToolDefinition = ToolDefinition {
    name: "onedrive_list",
    description: concat!(
        "List a folder of the user's OneDrive: its files and subfolders. ",
        "Each item has an id for onedrive_list (folders) and onedrive_import (files). ",
        "Only what the user can open is visible."
    ),
    parameters: &[ToolParameter {
        name: "folder",
        description: "The folder's id from an earlier listing or search. Omit it for the top of the user's OneDrive.",
        required: false,
    }],
};

pub const ONEDRIVE_IMPORT_TOOL: ToolDefinition = ToolDefinition {
    name: "onedrive_import",
    description: concat!(
        "Copy a file from the user's OneDrive into the project's /workspace, where run_bash can ",
        "read it and members see it in the project's files. It never overwrites a file."
    ),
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
pub struct ToolService<S: WebSearch, C: CodeSandbox, D: OneDrive> {
    web_search: Option<S>,
    sandbox: Option<C>,
    onedrive: Option<D>,
}

impl<S: WebSearch, C: CodeSandbox, D: OneDrive> ToolService<S, C, D> {
    pub fn new(web_search: Option<S>, sandbox: Option<C>, onedrive: Option<D>) -> Self {
        Self {
            web_search,
            sandbox,
            onedrive,
        }
    }

    pub fn select_available(&self, requested: &[Tool], project: Option<ProjectId>) -> Vec<Tool> {
        let mut tools: Vec<Tool> = requested
            .iter()
            .copied()
            .filter(|tool| match tool {
                Tool::WebSearch => self.web_search.is_some(),
                Tool::RunCode => self.sandbox.is_some() && project.is_some(),
                Tool::OneDrive => false,
            })
            .collect();
        // OneDrive imports land in the sandbox, so it comes with code, not on its own.
        if tools.contains(&Tool::RunCode) && self.onedrive.is_some() {
            tools.push(Tool::OneDrive);
        }
        tools
    }

    pub async fn define(&self, tools: &[Tool], user: UserId) -> Vec<ToolDefinition> {
        let mut tools = tools.to_vec();
        if tools.contains(&Tool::OneDrive) && !self.check_onedrive_connected(user).await {
            tools.retain(|tool| *tool != Tool::OneDrive);
        }
        tools
            .iter()
            .flat_map(|tool| match tool {
                Tool::WebSearch => vec![WEB_SEARCH_TOOL],
                Tool::RunCode => vec![RUN_BASH_TOOL],
                Tool::OneDrive => vec![ONEDRIVE_SEARCH_TOOL, ONEDRIVE_LIST_TOOL, ONEDRIVE_IMPORT_TOOL],
            })
            .collect()
    }

    async fn check_onedrive_connected(&self, user: UserId) -> bool {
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

    pub async fn run_calls(
        &self,
        calls: &[ToolCall],
        project: Option<ProjectId>,
        user: UserId,
        reply: &mut Reply,
        on_event: &mut (impl FnMut(TurnEvent<'_>) + Send),
    ) -> Vec<PromptMessage> {
        let mut pending = Vec::new();
        for call in calls {
            let started = reply.start_tool_call(call.clone());
            on_event(TurnEvent::ToolCallStarted {
                part: started.index(),
                ordinal: started.ordinal(),
                call,
            });
            pending.push(started);
        }
        let outcomes =
            future::join_all(calls.iter().map(|call| self.run(&call.request, project, user))).await;
        let mut results = Vec::new();
        for ((started, call), outcome) in pending.into_iter().zip(calls).zip(outcomes) {
            on_event(TurnEvent::ToolCallFinished {
                part: started.index(),
                ordinal: started.ordinal(),
                call,
                outcome: &outcome,
            });
            results.push(Self::describe_outcome(&call.id, started.ordinal(), &outcome));
            reply.finish_tool_call(started, outcome);
        }
        results
    }

    async fn run(&self, request: &ToolRequest, project: Option<ProjectId>, user: UserId) -> ToolOutcome {
        match request {
            ToolRequest::WebSearch { query } => self.search_web(query).await,
            ToolRequest::RunPython { .. } => ToolOutcome::Failed,
            ToolRequest::RunBash { command } => self.run_bash(command, project).await,
            ToolRequest::OneDriveSearch { query } => {
                let Some(onedrive) = &self.onedrive else {
                    return ToolOutcome::Failed;
                };
                Self::to_listing_outcome(onedrive.search(user, query).await)
            }
            ToolRequest::OneDriveList { folder } => {
                let Some(onedrive) = &self.onedrive else {
                    return ToolOutcome::Failed;
                };
                Self::to_listing_outcome(onedrive.list(user, folder.as_deref()).await)
            }
            ToolRequest::OneDriveImport { file, path } => {
                self.import_from_onedrive(user, project, file, path.as_deref())
                    .await
            }
        }
    }

    fn to_listing_outcome(result: Result<DriveListing, OneDriveError>) -> ToolOutcome {
        match result {
            Ok(listing) => ToolOutcome::Succeeded(ToolOutput::OneDriveItems(listing)),
            Err(err) => Self::to_onedrive_failure(err),
        }
    }

    fn to_onedrive_failure(err: OneDriveError) -> ToolOutcome {
        match err {
            OneDriveError::Unavailable(reason) => {
                ToolOutcome::Succeeded(ToolOutput::OneDriveUnavailable(reason))
            }
            OneDriveError::Failed(message) => {
                tracing::warn!(error = %message, "onedrive call failed");
                ToolOutcome::Failed
            }
        }
    }

    async fn import_from_onedrive(
        &self,
        user: UserId,
        project: Option<ProjectId>,
        file: &str,
        path: Option<&str>,
    ) -> ToolOutcome {
        let (Some(onedrive), Some(sandbox), Some(project)) = (&self.onedrive, &self.sandbox, project) else {
            return ToolOutcome::Failed;
        };
        let download = match onedrive.find_download(user, file).await {
            Ok(download) => download,
            Err(err) => return Self::to_onedrive_failure(err),
        };
        let path = path
            .filter(|path| !path.trim().is_empty())
            .unwrap_or(&download.name);
        let command = Self::build_import_command(path, &download.url);
        match sandbox.run_bash(project, &command).await {
            Ok(run) => ToolOutcome::Succeeded(ToolOutput::OneDriveImport {
                name: download.name,
                run,
            }),
            Err(err) => {
                tracing::warn!(error = %err, "importing from onedrive failed");
                ToolOutcome::Failed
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

    async fn run_bash(&self, command: &str, project: Option<ProjectId>) -> ToolOutcome {
        let (Some(sandbox), Some(project)) = (&self.sandbox, project) else {
            return ToolOutcome::Failed;
        };
        match sandbox.run_bash(project, command).await {
            Ok(run) => ToolOutcome::Succeeded(ToolOutput::RunBash(run)),
            Err(err) => {
                tracing::warn!(error = %err, "running bash failed");
                ToolOutcome::Failed
            }
        }
    }

    async fn search_web(&self, query: &str) -> ToolOutcome {
        let Some(web_search) = &self.web_search else {
            return ToolOutcome::Failed;
        };
        match web_search.search(query).await {
            Ok(sources) => ToolOutcome::Succeeded(ToolOutput::WebSearch { sources }),
            Err(err) => {
                tracing::warn!(error = %err, "web search failed");
                ToolOutcome::Failed
            }
        }
    }

    fn describe_outcome(call_id: &str, ordinal: usize, outcome: &ToolOutcome) -> PromptMessage {
        let content = match outcome {
            ToolOutcome::Succeeded(ToolOutput::WebSearch { sources }) => {
                Self::format_sources(ordinal, sources)
            }
            ToolOutcome::Succeeded(ToolOutput::RunPython(run) | ToolOutput::RunBash(run)) => {
                Self::format_code_run(run)
            }
            ToolOutcome::Succeeded(ToolOutput::OneDriveItems(listing)) => Self::format_drive_listing(listing),
            ToolOutcome::Succeeded(ToolOutput::OneDriveImport { name, run }) => match run.exit_code {
                Some(0) => format!("Saved {name} as {}.", run.stdout.trim()),
                _ => Self::format_code_run(run),
            },
            ToolOutcome::Succeeded(ToolOutput::OneDriveUnavailable(reason)) => {
                Self::describe_drive_unavailable(*reason).to_owned()
            }
            ToolOutcome::Failed => "The tool call failed.".to_owned(),
        };
        PromptMessage::ToolResult {
            call_id: call_id.to_owned(),
            content,
        }
    }

    fn describe_drive_unavailable(reason: DriveUnavailable) -> &'static str {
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

    fn format_code_run(run: &CodeRun) -> String {
        let status = match (run.timed_out, run.exit_code) {
            (true, _) => "The run was stopped at the time limit.".to_owned(),
            (false, Some(code)) => format!("Exit code: {code}"),
            (false, None) => "The exit code is unknown.".to_owned(),
        };
        format!(
            "{status}\n\n## Standard output\n\n{}\n\n## Standard error\n\n{}",
            run.stdout, run.stderr
        )
    }

    fn format_sources(ordinal: usize, sources: &[WebSource]) -> String {
        if sources.is_empty() {
            return "The search found nothing.".to_owned();
        }
        sources
            .iter()
            .enumerate()
            .map(|(index, source)| {
                let mut lines = vec![
                    format!("# Search {index}: \"{}\"", source.title),
                    format!("Anchor: \\ue202turn{ordinal}search{index}"),
                    format!("URL: {}", source.url),
                    format!("Summary: {}", source.snippet),
                ];
                if !source.highlights.is_empty() {
                    lines.push(format!(
                        "\n## Highlights\n\n{}",
                        source.highlights.join("\n\n---\n\n")
                    ));
                }
                lines.join("\n")
            })
            .collect::<Vec<_>>()
            .join("\n\n")
    }
}
