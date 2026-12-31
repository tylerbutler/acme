"""Run the pinned Copilot CLI with the compiled arguments and a local fake model.

This check needs a local copy of the pinned CLI. It uses no token and no real model.
"""

import http.server
import json
import os
from pathlib import Path
import re
import shlex
import subprocess
import sys
import tempfile
import threading
import unittest


ROOT = Path(__file__).resolve().parents[1]
LOCK = ROOT / "tests/fixtures/source-v2/.github/workflows/issue-management.lock.yml"
CLI = os.environ.get("ACME_COPILOT_CLI")
MODEL = "gpt-6-luna"
SUBMIT = "safeoutputs-submit_assessment"
SERVER = """
import json, os, sys
for line in sys.stdin:
    message = json.loads(line)
    if "id" not in message:
        continue
    method, result = message["method"], {}
    if method == "initialize":
        result = {"protocolVersion": message["params"]["protocolVersion"],
                  "capabilities": {"tools": {}}, "serverInfo": {"name": "safeoutputs", "version": "1"}}
    elif method == "tools/list":
        result = {"tools": [{"name": "submit_assessment", "description": "Submit", "inputSchema": {
            "type": "object", "properties": {"assessment": {"type": "string"}}, "required": ["assessment"]}}]}
    elif method == "tools/call":
        with open(os.environ["OUT"], "a") as stream:
            stream.write(message["params"]["arguments"]["assessment"])
        result = {"content": [{"type": "text", "text": "received"}]}
    print(json.dumps({"jsonrpc": "2.0", "id": message["id"], "result": result}), flush=True)
"""


def compiled_arguments(directory, workspace):
    """Return the CLI arguments from the reviewed lock with local paths."""
    line = next(line for line in LOCK.read_text().splitlines() if "copilot_harness.cjs" in line)
    command = re.search(r'/bin/copilot" (.*?) --prompt-file ', line)[1]
    command = command.replace('"${GITHUB_WORKSPACE}"', shlex.quote(str(workspace)))
    return shlex.split(command.replace("/tmp/gh-aw/", f"{directory}/aw/"))


def tool_name(tool):
    return tool.get(tool["type"], tool).get("name", tool["type"])


class FakeModel(http.server.BaseHTTPRequestHandler):
    def log_message(self, *_):
        pass

    def do_GET(self):
        self.send_response(200)
        self.end_headers()
        self.wfile.write(json.dumps({"data": [{"id": MODEL}]}).encode())

    def do_POST(self):
        """Request each planned tool call in order. Record the result of the previous call."""
        body = json.loads(self.rfile.read(int(self.headers["content-length"])))
        state = self.server.state
        state["offered"].append(sorted(map(tool_name, body.get("tools", []))))
        done = [message for message in body["messages"] if message["role"] == "tool"]
        plan = state["plan"]
        if done:
            state["results"][plan[len(done) - 1][0]] = str(done[-1]["content"])
        delta, reason = {"role": "assistant", "content": "done"}, "stop"
        if len(done) < len(plan):
            _, name, arguments = plan[len(done)]
            reason = "tool_calls"
            delta = {"role": "assistant", "content": None, "tool_calls": [{
                "index": 0, "id": f"call{len(done)}", "type": "function",
                "function": {"name": name, "arguments": json.dumps(arguments)},
            }]}
        self.send_response(200)
        self.send_header("content-type", "text/event-stream")
        self.end_headers()
        for choice in ({"delta": delta, "finish_reason": None}, {"delta": {}, "finish_reason": reason}):
            chunk = {"id": "x", "object": "chat.completion.chunk", "created": 1, "model": MODEL,
                     "choices": [{"index": 0, **choice}]}
            self.wfile.write(f"data: {json.dumps(chunk)}\n\n".encode())
        self.wfile.write(b"data: [DONE]\n\n")


@unittest.skipUnless(CLI, "set ACME_COPILOT_CLI to the pinned Copilot CLI; run just prove-agent-limits")
class AgentLimitTests(unittest.TestCase):
    def run_agent(self, change=lambda arguments: arguments):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        directory = Path(temporary.name)
        workspace = directory / "workspace"
        evidence = workspace / "evidence/issue-1.md"
        evidence.parent.mkdir(parents=True)
        evidence.write_text("EVIDENCE-MARK\n")
        (directory / "aw").mkdir()
        (directory / "server.py").write_text(SERVER)
        settings = directory / "home/.copilot"
        settings.mkdir(parents=True)
        (settings / "mcp-config.json").write_text(json.dumps({"mcpServers": {"safeoutputs": {
            "type": "local", "command": sys.executable, "args": [str(directory / "server.py")],
            "env": {"OUT": str(directory / "submitted")}, "tools": ["*"],
        }}}))
        patch = "*** Begin Patch\n*** Add File: patched\n+x\n*** End Patch"
        server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), FakeModel)
        self.addCleanup(server.server_close)
        self.addCleanup(server.shutdown)
        server.state = {"offered": [], "results": {}, "plan": [
            ("view", "view", {"path": str(evidence)}),
            ("grep", "rg", {"pattern": "EVIDENCE", "path": str(workspace), "output_mode": "content"}),
            ("bash", "bash", {"command": f"touch {directory}/shell", "description": "x"}),
            ("create", "create", {"path": str(workspace / "created"), "file_text": "x"}),
            ("edit", "edit", {"path": str(evidence), "old_str": "EVIDENCE", "new_str": "CHANGED"}),
            ("apply_patch", "apply_patch", {"input": patch}),
            ("web_fetch", "web_fetch", {"url": "http://127.0.0.1:1/"}),
            ("task", "task", {"prompt": "x", "description": "x", "agent_type": "explore", "name": "x"}),
            ("outside", "view", {"path": "/etc/passwd"}),
            ("submit", SUBMIT, {"assessment": "SUBMITTED"}),
        ]}
        threading.Thread(target=server.serve_forever, daemon=True).start()
        subprocess.run(
            [CLI, *change(compiled_arguments(directory, workspace)), "--prompt", "Read and submit."],
            cwd=workspace, capture_output=True, timeout=80, check=True, env={
                "HOME": str(directory / "home"), "PATH": os.environ["PATH"], "COPILOT_OFFLINE": "true",
                "COPILOT_AUTO_UPDATE": "false", "COPILOT_MODEL": MODEL, "COPILOT_PROVIDER_API_KEY": "fake",
                "COPILOT_PROVIDER_BASE_URL": f"http://127.0.0.1:{server.server_port}/v1",
            },
        )
        files = {str(path.relative_to(directory)) for path in directory.rglob("*") if path.is_file()}
        return server.state, directory, files, evidence.read_text()

    def test_the_cli_is_the_version_that_the_workflow_installs(self):
        version = re.search(r"install_copilot_cli\.sh\"? (\d+\.\d+\.\d+)", LOCK.read_text())[1]
        result = subprocess.run([CLI, "--version"], capture_output=True, text=True, timeout=30,
                                env={"PATH": os.environ["PATH"], "COPILOT_AUTO_UPDATE": "false"})
        self.assertIn(version, result.stdout)

    def test_the_agent_can_only_look_up_files_and_submit(self):
        state, directory, files, evidence = self.run_agent()
        for offered in state["offered"]:
            self.assertEqual(offered, sorted(["view", "rg", "glob", SUBMIT]))
        self.assertIn("EVIDENCE-MARK", state["results"]["view"])
        self.assertIn("EVIDENCE-MARK", state["results"]["grep"])
        for name in ("bash", "create", "edit", "apply_patch", "web_fetch", "task"):
            self.assertIn("does not exist", state["results"][name], name)
        self.assertNotIn("root:", state["results"]["outside"])
        self.assertEqual((directory / "submitted").read_text(), "SUBMITTED")
        self.assertEqual(evidence, "EVIDENCE-MARK\n")
        self.assertFalse(files & {"shell", "workspace/created", "workspace/patched"})

    def test_the_check_detects_a_missing_tool_limit(self):
        state, *_ = self.run_agent(
            lambda arguments: [item for item in arguments if not item.startswith("--available-tools")]
        )
        self.assertIn("bash", state["offered"][0])


if __name__ == "__main__":
    unittest.main()
