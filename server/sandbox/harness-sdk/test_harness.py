import json
import threading
import unittest
import urllib.request
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

import harness

RUN = "run-1"
TOKEN = "secret"


class FakeApi(BaseHTTPRequestHandler):
    requests: list = []
    answers: list = []
    inputs = {"name": "Ada"}
    reject = False

    def log_message(self, *args) -> None:
        pass

    def do_GET(self) -> None:
        self._handle("GET")

    def do_POST(self) -> None:
        self._handle("POST")

    def _handle(self, method: str) -> None:
        length = int(self.headers.get("Content-Length") or 0)
        body = json.loads(self.rfile.read(length)) if length else None
        FakeApi.requests.append(
            (method, self.path, self.headers.get("X-Harness-Token"), body)
        )
        prefix = f"/api/harness-runs/{RUN}"
        if FakeApi.reject:
            self._reply(409, {"code": "harness_run_state"})
        elif method == "GET" and self.path == prefix:
            self._reply(200, {"id": RUN, "harness": "hello", "inputs": FakeApi.inputs})
        elif method == "POST" and self.path == f"{prefix}/llm":
            text = '{"text": "Hello!"}' if body["schema"] is not None else "Hello!"
            self._reply(200, {"text": text})
        elif method == "POST" and self.path == f"{prefix}/tools/spawn_subagent":
            failed = body["task"] == "fail"
            self._reply(200, {"text": "There are 3 files.", "failed": failed, "output": None})
        elif method == "POST" and self.path.startswith(f"{prefix}/tools/"):
            self._reply(
                200,
                {
                    "text": "Found 1 source.",
                    "failed": False,
                    "output": {"tool": "web_search"},
                },
            )
        elif method == "GET" and self.path.startswith(f"{prefix}/answer"):
            self._reply(
                200, {"answer": FakeApi.answers.pop(0) if FakeApi.answers else None}
            )
        else:
            self._reply(204, None)

    def _reply(self, status: int, body) -> None:
        self.send_response(status)
        self.end_headers()
        if body is not None:
            self.wfile.write(json.dumps(body).encode())


class RunTest(unittest.TestCase):
    def setUp(self) -> None:
        FakeApi.requests, FakeApi.answers, FakeApi.reject = [], [], False
        self.server = ThreadingHTTPServer(("127.0.0.1", 0), FakeApi)
        threading.Thread(target=self.server.serve_forever, daemon=True).start()
        opener = urllib.request.build_opener(urllib.request.ProxyHandler({}))
        api = f"http://127.0.0.1:{self.server.server_port}/"
        self.run_ = harness.Run(api, RUN, TOKEN, opener)

    def tearDown(self) -> None:
        self.server.shutdown()
        self.server.server_close()

    def test_inputs_are_read_once_with_the_token(self) -> None:
        self.assertEqual(self.run_.inputs, {"name": "Ada"})
        self.assertEqual(self.run_.harness, "hello")
        self.assertEqual(
            FakeApi.requests, [("GET", f"/api/harness-runs/{RUN}", TOKEN, None)]
        )

    def test_progress_and_finish_send_their_reports(self) -> None:
        self.run_.progress("greeting", 20)
        self.run_.finish("Said hello.", outputs=["/workspace/outputs/hello.txt"])
        self.assertEqual(
            [(method, path, body) for method, path, _, body in FakeApi.requests],
            [
                (
                    "POST",
                    f"/api/harness-runs/{RUN}/progress",
                    {"phase": "greeting", "progress": 20, "detail": None},
                ),
                (
                    "POST",
                    f"/api/harness-runs/{RUN}/finish",
                    {
                        "summary": "Said hello.",
                        "outputs": ["/workspace/outputs/hello.txt"],
                        "open_questions": [],
                    },
                ),
            ],
        )

    def test_ask_waits_until_the_user_answers(self) -> None:
        FakeApi.answers = [None, None, "Ship it."]
        self.assertEqual(self.run_.ask("What should I say?"), "Ship it.")
        paths = [path for _, path, _, _ in FakeApi.requests]
        self.assertEqual(paths[0], f"/api/harness-runs/{RUN}/ask")
        self.assertEqual(paths[1:], [f"/api/harness-runs/{RUN}/answer?wait=25"] * 3)

    def test_llm_returns_text_or_the_parsed_answer_to_a_schema(self) -> None:
        schema = {"type": "object"}
        self.assertEqual(self.run_.llm("Greet Ada.", system="Be brief."), "Hello!")
        self.assertEqual(self.run_.llm("Greet Ada.", schema=schema), {"text": "Hello!"})
        bodies = [body for _, _, _, body in FakeApi.requests]
        self.assertEqual(
            bodies[0], {"prompt": "Greet Ada.", "system": "Be brief.", "schema": None}
        )
        self.assertEqual(
            bodies[1], {"prompt": "Greet Ada.", "system": None, "schema": schema}
        )

    def test_tool_posts_its_arguments_to_the_named_tool(self) -> None:
        found = self.run_.tool("web_search", query="Ørsted")
        self.assertEqual(found["text"], "Found 1 source.")
        self.assertEqual(
            FakeApi.requests,
            [
                (
                    "POST",
                    f"/api/harness-runs/{RUN}/tools/web_search",
                    TOKEN,
                    {"query": "Ørsted"},
                )
            ],
        )

    def test_subagent_returns_its_answer_and_raises_when_it_fails(self) -> None:
        self.assertEqual(self.run_.subagent("Count the files."), "There are 3 files.")
        self.assertEqual(FakeApi.requests[0][1:], (f"/api/harness-runs/{RUN}/tools/spawn_subagent", TOKEN, {"task": "Count the files."}))
        with self.assertRaises(harness.HarnessError):
            self.run_.subagent("fail")

    def test_an_exception_in_the_block_fails_the_run_and_still_raises(self) -> None:
        with self.assertRaises(KeyError):
            with self.run_ as run:
                run.inputs["missing"]
        method, path, _, body = FakeApi.requests[-1]
        self.assertEqual((method, path), ("POST", f"/api/harness-runs/{RUN}/fail"))
        self.assertEqual(body, {"error": "KeyError: 'missing'"})

    def test_a_rejected_report_raises_with_the_status(self) -> None:
        FakeApi.reject = True
        with self.assertRaisesRegex(harness.HarnessError, "409"):
            self.run_.progress("late")


if __name__ == "__main__":
    unittest.main()
