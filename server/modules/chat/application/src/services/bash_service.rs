use std::borrow::Cow;

use chat_domain::{CodeRun, RunBashRequest};
use shared_domain::{ProjectId, UserId};

use crate::{CodeSandbox, ToolDefinition, ToolFailed, ToolParameter, ToolScope, ToolService};

pub const RUN_BASH_TOOL: ToolDefinition = ToolDefinition {
    name: "run_bash",
    description: Cow::Borrowed(concat!(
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
    )),
    parameters: &[ToolParameter {
        name: "command",
        description: "The Bash script to run.",
        required: true,
    }],
};

#[derive(Clone)]
pub struct BashService<C: CodeSandbox> {
    sandbox: Option<C>,
}

impl<C: CodeSandbox> BashService<C> {
    pub fn new(sandbox: Option<C>) -> Self {
        Self { sandbox }
    }
}

impl<C: CodeSandbox> ToolService for BashService<C> {
    type Request = RunBashRequest;
    type Output = CodeRun;

    fn is_enabled(&self, project: Option<ProjectId>) -> bool {
        self.sandbox.is_some() && project.is_some()
    }

    async fn define(&self, _user: UserId) -> Vec<ToolDefinition> {
        vec![RUN_BASH_TOOL]
    }

    async fn run(&self, request: &RunBashRequest, scope: ToolScope<'_>) -> Result<CodeRun, ToolFailed> {
        let (Some(sandbox), Some(project)) = (&self.sandbox, scope.project) else {
            return Err(ToolFailed);
        };
        sandbox.run_bash(project, &request.command).await.map_err(|err| {
            tracing::warn!(error = %err, "running bash failed");
            ToolFailed
        })
    }

    fn describe(&self, run: &CodeRun, _ordinal: usize) -> String {
        run.to_report()
    }
}
