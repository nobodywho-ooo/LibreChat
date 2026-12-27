"""Lets a harness running in a project sandbox report to the run that started it.

    import harness

    with harness.connect() as run:
        name = run.inputs["name"]
        run.progress("greeting", 20)
        greeting = run.llm(f"Greet {name}.", schema={"type": "object", "properties": {"text": {"type": "string"}}})
        found = run.tool("web_search", query=f"{name} news")  # only tools the skill's allowed-tools lists
        answer = run.ask(f"{greeting['text']} What should I say next?")
        run.finish(f"You asked me to say: {answer}", outputs=["/workspace/outputs/hello.txt"])

An exception inside the `with` block fails the run with its message.
"""

import json
import os
import urllib.error
import urllib.request

ANSWER_WAIT_SECONDS = 25
# A model call with long reasoning, or a tool such as a subagent, can take minutes.
WORK_SECONDS = 900


class HarnessError(Exception):
    pass


class Run:
    def __init__(self, api_url: str, run_id: str, token: str, opener: urllib.request.OpenerDirector | None = None):
        self.id = run_id
        self._base = f"{api_url.rstrip('/')}/api/harness-runs/{run_id}"
        self._token = token
        self._opener = opener or urllib.request.build_opener()
        self._run: dict | None = None

    @classmethod
    def from_env(cls) -> "Run":
        return cls(os.environ["HARNESS_API_URL"], os.environ["HARNESS_RUN_ID"], os.environ["HARNESS_RUN_TOKEN"])

    @property
    def harness(self) -> str:
        return self._load()["harness"]

    @property
    def inputs(self) -> dict:
        return self._load()["inputs"]

    def progress(self, phase: str, percent: int | None = None, detail: str | None = None) -> None:
        """A new phase is a new step in the run's thread. A detail with the phase the run is on says
        what that step found; the user sees it when they open the step."""
        self._call("POST", "progress", {"phase": phase, "progress": percent, "detail": detail})

    def ask(self, question: str) -> str:
        """Shows the question in the chat and waits, however long it takes, for the user's answer."""
        self._call("POST", "ask", {"question": question})
        while True:
            answer = self._call("GET", f"answer?wait={ANSWER_WAIT_SECONDS}")["answer"]
            if answer is not None:
                return answer

    def llm(self, prompt: str, system: str | None = None, schema: dict | None = None):
        """Asks the model. With a JSON schema the answer is held to it and returned parsed."""
        body = {"prompt": prompt, "system": system, "schema": schema}
        text = self._call("POST", "llm", body, timeout=WORK_SECONDS)["text"]
        return json.loads(text) if schema is not None else text

    def tool(self, name: str, **arguments) -> dict:
        """Calls one of the chat agent's tools: {"text": what the model would see, "failed": bool, "output": ...}."""
        return self._call("POST", f"tools/{name}", arguments, timeout=WORK_SECONDS)

    def subagent(self, task: str) -> str:
        """Hands a task to a subagent, with the skill's allowed tools, and returns its answer.
        The same as tool("spawn_subagent", task=task); the skill must allow spawn_subagent."""
        reply = self.tool("spawn_subagent", task=task)
        if reply["failed"]:
            raise HarnessError(f"the subagent could not finish: {task}")
        return reply["text"]

    def finish(self, summary: str, outputs: list[str] = (), open_questions: list[str] = ()) -> None:
        body = {"summary": summary, "outputs": list(outputs), "open_questions": list(open_questions)}
        self._call("POST", "finish", body)

    def fail(self, error: str) -> None:
        self._call("POST", "fail", {"error": error})

    def __enter__(self) -> "Run":
        return self

    def __exit__(self, kind, error, trace) -> bool:
        if error is not None:
            try:
                self.fail(f"{kind.__name__}: {error}")
            except HarnessError:
                pass  # the run may have ended already; the original error matters more
        return False

    def _load(self) -> dict:
        if self._run is None:
            self._run = self._call("GET", "")
        return self._run

    def _call(self, method: str, action: str, body: dict | None = None, timeout: float = ANSWER_WAIT_SECONDS + 30):
        url = self._base + (f"/{action}" if action else "")
        data = json.dumps(body).encode() if body is not None else None
        headers = {"X-Harness-Token": self._token, "Content-Type": "application/json"}
        request = urllib.request.Request(url, data=data, method=method, headers=headers)
        try:
            with self._opener.open(request, timeout=timeout) as response:
                raw = response.read()
        except urllib.error.HTTPError as err:
            with err:
                detail = err.read().decode(errors="replace")
            raise HarnessError(f"{method} {action or 'run'} answered {err.code}: {detail}") from None
        return json.loads(raw) if raw else None


def connect() -> Run:
    return Run.from_env()
