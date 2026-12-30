"""Run the installed workflow stages with fake GitHub and Copilot transports."""

import base64
import copy
import dataclasses
import hashlib
import hmac
import importlib
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile
import tomllib
import unittest
from unittest.mock import patch


ROOT = Path(__file__).resolve().parents[1]
SHA = "a" * 40
WORKFLOW = ".github/workflows/issue-management.yml"
SPEC = "docs/specs/demo.md"


def install(test, repository, report):
    directory = tempfile.TemporaryDirectory()
    test.addCleanup(directory.cleanup)
    root = Path(directory.name)
    source = (ROOT / "tests/fixtures/factory-no-release.toml").read_text()
    version = tomllib.loads((ROOT / "Cargo.toml").read_text())["package"]["version"]
    source = re.sub(r'version = ".*"', f'version = "{version}"', source)
    for module in ("intake", "build_cloud", "ci", "merge"):
        source = source.replace(f"[acme.modules.{module}]\nenabled = true",
                                f"[acme.modules.{module}]\nenabled = false")
    source = source.replace("tylerbutler/acme", repository).replace('needs = ["triaged-issue"]', "needs = []")
    source += f"""
[acme.modules.issue_management]
enabled = true
report_issue = {report}
schedule = {{day=1,hour=7,minute=30}}
"""
    (root / "factory.toml").write_text(source)
    subprocess.run([str(ROOT / "target/debug/acme"), "render", "--config", "factory.toml",
                    "--output", "out"], cwd=root, check=True)
    if shutil.which("actionlint"):
        subprocess.run(["actionlint", str(root / "out" / WORKFLOW)], check=True)
    sys.path.insert(0, str(root / "out/.github/acme"))
    previous = {k: sys.modules.pop(k) for k in list(sys.modules) if k.split(".")[0] == "issue_management"}

    def restore():
        sys.path.pop(0)
        for name in list(sys.modules):
            if name.split(".")[0] == "issue_management":
                del sys.modules[name]
        sys.modules.update(previous)

    test.addCleanup(restore)
    return root, importlib.import_module("issue_management.runtime")


class WorkflowTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        subprocess.run(["cargo", "build", "--quiet", "--locked", "--bin", "acme"], cwd=ROOT, check=True)

    def setup_repo(self, repo="other/project", report=42):
        root, self.runtime = install(self, repo, report)
        self.marker = importlib.import_module("issue_management.evidence").OPEN_ISSUES
        self.repo, self.report = repo, report
        self.output = root / "issue-management"
        self.env = {
            "GITHUB_REPOSITORY": repo, "GITHUB_REPOSITORY_ID": "123", "GITHUB_SHA": SHA,
            "GITHUB_REF": "refs/heads/main", "GITHUB_WORKFLOW_REF": f"{repo}/{WORKFLOW}@refs/heads/main",
            "GITHUB_RUN_ID": "57", "GITHUB_RUN_ATTEMPT": "1", "GITHUB_EVENT_NAME": "workflow_dispatch",
            "GITHUB_ACTOR": "owner", "GITHUB_TRIGGERING_ACTOR": "owner", "RUNNER_TEMP": str(root),
            "GITHUB_STEP_SUMMARY": str(root / "summary"),
            "ACME_ISSUE_JOURNAL_KEY": "fake" * 10,
            "GH_TOKEN": "fake-read-or-write", "COPILOT_GITHUB_TOKEN": "fake-inference",
        }
        self.issues = {
            n: {"number": n, "updated_at": "v1", "labels": [{"name": role}], "state": "open",
                "body": body, "title": body, "assignees": [], "user": {"login": "owner"}}
            for n, role, body in [(1, "task", "Coordinate parser work"), (2, "task", "Fix crash"),
                                  (3, "tracking", "Coordinate reproduction"), (report, "tracking", "Report here")]
        }
        self.comments = {n: [] for n in self.issues}
        self.writes = []
        self.events = []
        self.model = "gpt-6-luna"
        self.permission = "admin"
        self.finding_subject = 3
        self.quote = None
        self.tamper = False
        self.command = None
        self.extra_reads = 0

    def request(self, method, endpoint, payload, timeout):
        self.assertGreater(timeout, 0)
        prefix = f"repos/{self.repo}"
        self.assertTrue(endpoint == prefix or endpoint.startswith(prefix + "/"), endpoint)
        path = endpoint[len(prefix):].split("?")[0]
        if method != "GET":
            self.writes.append((method, path, payload))
        if not path:
            return {"id": 123, "full_name": self.repo, "default_branch": "main"}, None
        if path == "/actions/runs/57":
            return {"id": 57, "workflow_id": 5, "path": WORKFLOW, "head_sha": SHA,
                    "head_branch": "main", "event": self.env["GITHUB_EVENT_NAME"],
                    "repository": {"id": 123}, "actor": {"login": "owner"},
                    "triggering_actor": {"login": "owner"}, "run_attempt": 1}, None
        if path == "/collaborators/owner/permission":
            return {"permission": self.permission, "role_name": self.permission}, None
        if path == "/commits/main":
            return {"sha": SHA}, None
        if path == "/contents/docs/specs":
            return [{"type": "file", "path": SPEC}], None
        if path.startswith("/contents/"):
            return {"path": path[10:], "type": "file", "encoding": "base64", "sha": SHA,
                    "content": base64.b64encode(b"Deliver the importer").decode()}, None
        if path == "/issues" and method == "GET":
            return copy.deepcopy(list(self.issues.values())), None
        if path == "/issues/comments":
            return [
                {"html_url": f"https://github.com/{self.repo}/issues/{number}#issuecomment-{item['id']}",
                 "issue_url": f"https://api.github.com/{prefix}/issues/{number}", **copy.deepcopy(item)}
                for number, items in self.comments.items() for item in items
            ], None
        if path.startswith("/issues/comments/"):
            return next(c for c in self.comments[self.report] if c["id"] == int(path.split("/")[-1])), None
        number = int(path.split("/")[2])
        issue = self.issues[number]
        if path.endswith("/events"):
            if self.extra_reads:
                return [], f'<https://api.github.com/{endpoint.split("?")[0]}?page={self.extra_reads}>; rel="next"'
            return self.events, None
        if path.endswith("/comments"):
            if method == "GET":
                return copy.deepcopy(self.comments[number]), None
            self.assertEqual(number, self.report)
            comment = {"id": len(self.comments[number]) + 1, "body": payload["body"],
                       "user": {"login": "github-actions[bot]", "type": "Bot"}, "updated_at": "now"}
            self.comments[number].append(comment)
            issue["updated_at"] += "+"
            return comment, None
        if method == "DELETE":
            issue["labels"].remove({"name": path.split("/")[-1]})
        if method == "POST":
            self.assertTrue(path.endswith("/labels"))
            issue["labels"].extend({"name": label} for label in payload["labels"])
        if method != "GET":
            issue["updated_at"] += "+"
        return copy.deepcopy(issue), None

    def copilot(self, command, **kwargs):
        self.assertNotIn("GH_TOKEN", kwargs["env"])
        self.assertNotIn("ACME_ISSUE_JOURNAL_KEY", kwargs["env"])
        self.assertEqual(command[command.index("--model") + 1], "gpt-6-luna")
        self.assertEqual(command[command.index("--max-ai-credits") + 1], "5000")
        usage = Path(command[command.index("--usage-output-file") + 1])
        usage.write_text(json.dumps({"modelMetrics": {self.model: {"requests": {"count": 1}}},
                                     "totalNanoAiu": 123}))
        self.command = command, kwargs
        directory = Path(kwargs["cwd"])
        self.evidence = {item.name: item.read_text() for item in directory.iterdir()}
        self.home = Path(kwargs["env"]["HOME"])
        self.assertFalse(self.home.is_relative_to(directory) or usage.is_relative_to(directory))
        if self.tamper:
            directory.chmod(0o700)
            (directory / "issue-1.md").chmod(0o600)
            (directory / "issue-1.md").write_text("changed")
        task, data = kwargs["input"].decode().split(self.marker, 1)
        self.assertIn(self.repo, task)
        inventory = json.loads((self.output / "inventory.json").read_text())
        self.assertIn(inventory["digest"], task)
        rows = []
        for item in map(json.loads, data.splitlines()):
            n = item["number"]
            rows.append({
                "number": n, "role": "task" if n == 2 else "tracking",
                "category": "bug" if n == 2 else "none", "specification": "not-required",
                "human_decision": "none", "rationale": "Issue scope", "counterevidence": [],
                "evidence": [{"url": item["url"], "revision": item["revision"], "kind": "fact",
                              "quote": self.quote or item["body"], "explanation": "Captured goal"}],
            })
        assessed = {row["number"] for row in rows}
        operations = [op for op in (
            {"kind": "labels", "issue": 1, "decision_id": "role", "add": ["tracking"], "remove": ["task"]},
            {"kind": "labels", "issue": 2, "decision_id": "bug", "add": ["bug"], "remove": []},
        ) if op["issue"] in assessed]
        findings = [{"key": f"issue:{self.finding_subject}", "resolved": False,
                     "content": "Verify crash reproduction."}] if self.finding_subject in assessed else []
        proposal = {"repository": self.repo, "policy_revision": SHA,
                    "operations": operations, "findings": findings}
        result = {"repository": self.repo, "inventory_digest": inventory["digest"], "policy_revision": SHA,
                  "proposal": proposal, "issues": rows}
        return subprocess.CompletedProcess(command, 0, stdout=json.dumps(result).encode())

    def stages(self, apply=True):
        self.env["APPLY"] = "true" if apply else "false"
        report = self.output / "report.json"
        with patch.object(self.runtime, "request", self.request), \
                patch.object(subprocess, "run", self.copilot), tempfile.TemporaryDirectory() as writer:
            for stage in ("capture", "assess", "apply" if apply else "preview"):
                env = self.env.copy()
                if stage == "apply":
                    env["RUNNER_TEMP"] = writer
                    bundle = shutil.copytree(self.output, Path(writer) / "issue-management")
                    report = bundle / "report.json"
                else:
                    del env["ACME_ISSUE_JOURNAL_KEY"]
                del env["GH_TOKEN" if stage == "assess" else "COPILOT_GITHUB_TOKEN"]
                with patch.dict(os.environ, env, clear=True):
                    if self.runtime.run(stage):
                        break
            return json.loads(report.read_text())

    def test_two_installations_preview_apply_and_replay(self):
        for repo, number in [("example/first", 42), ("other/second", 12)]:
            with self.subTest(repo=repo):
                self.setup_repo(repo, number)
                preview = self.stages(False)
                self.assertEqual(preview["status"], "complete/no changes", preview)
                self.assertEqual(self.writes, [])
                result = self.stages()
                self.assertEqual(result["status"], "complete/changes", result)
                self.assertEqual(self.issues[1]["labels"], [{"name": "tracking"}])
                self.assertIn({"name": "bug"}, self.issues[2]["labels"])
                self.assertEqual(sum("Verify crash" in c["body"] for c in self.comments[number]), 1)
                self.writes.clear()
                replay = self.stages()
                self.assertEqual(replay["status"], "complete/no changes", replay)
                self.assertEqual(self.writes, [])

    def test_fail_closed_before_writes(self):
        self.setup_repo()
        for name, value in [("GITHUB_REPOSITORY", "wrong/repo"), ("GITHUB_REF", "refs/heads/pr"),
                            ("GITHUB_EVENT_NAME", "push"), ("ACME_ISSUE_JOURNAL_KEY", "")]:
            with self.subTest(name=name), patch.dict(self.env, {name: value}):
                self.assertFalse(self.stages()["status"].startswith("complete/"))
        self.permission = "read"
        self.assertFalse(self.stages()["status"].startswith("complete/"))
        self.permission = "admin"
        self.model = "other-model"
        self.assertEqual(self.stages()["status"], "failed")
        self.assertEqual(self.writes, [])

    def test_finding_on_report_issue_ignores_only_this_runs_confirmed_comments(self):
        self.setup_repo()
        self.finding_subject = self.report
        result = self.stages()
        self.assertEqual(result["status"], "complete/changes", result["recovery"])
        self.assertEqual(sum("Verify crash" in c["body"] for c in self.comments[self.report]), 1)
        self.writes.clear()
        self.assertEqual(self.stages()["status"], "complete/no changes")
        self.assertEqual(self.writes, [])

    def test_human_reply_on_report_issue_still_invalidates_its_finding(self):
        self.setup_repo()
        self.finding_subject = self.report
        request = self.request

        def reply(method, endpoint, payload, timeout):
            response = request(method, endpoint, payload, timeout)
            if method == "POST" and endpoint.endswith("/comments") and len(self.comments[self.report]) == 1:
                self.comments[self.report].append({"id": 2, "body": "Keep the current classification."})
                self.issues[self.report]["updated_at"] += "+"
            return response

        self.request = reply
        self.assertEqual(self.stages()["status"], "incomplete")
        self.assertFalse(any("Verify crash" in c["body"] for c in self.comments[self.report]))

    def test_human_label_choice_and_missing_pages_block_corrections(self):
        self.setup_repo()
        self.events = [{"event": "labeled", "actor": {"type": "User"}, "label": {"name": "task"}}]
        result = self.stages()
        self.assertEqual(result["status"], "incomplete")
        self.assertEqual(self.issues[1]["labels"], [{"name": "task"}])
        self.assertIn({"name": "bug"}, self.issues[2]["labels"])
        self.extra_reads = 3
        self.writes.clear()
        self.assertEqual(self.stages()["status"], "incomplete")
        self.assertEqual(self.writes, [])

    def test_new_human_direction_blocks_a_model_that_denies_it(self):
        self.setup_repo()
        self.comments[1].append({"id": 123, "body": "Keep the task label on this issue.",
                                 "user": {"login": "owner", "type": "User"},
                                 "author_association": "OWNER", "updated_at": "now"})
        result = self.stages()
        self.assertEqual(self.issues[1]["labels"], [{"name": "task"}], result["recovery"])
        self.assertEqual(result["status"], "incomplete")

    def test_scheduled_run_and_journal_tampering(self):
        self.setup_repo()
        self.env.update(GITHUB_EVENT_NAME="schedule")
        result = self.stages()
        self.assertEqual(result["status"], "complete/changes", result)
        self.writes.clear()
        self.comments[self.report][0]["body"] += "edited"
        self.assertEqual(self.stages()["status"], "incomplete")
        self.assertEqual(self.writes, [])

    def test_scheduled_run_needs_a_configured_schedule(self):
        self.setup_repo()
        self.env.update(GITHUB_EVENT_NAME="schedule")
        with patch.dict(self.runtime.SETTINGS, schedule=None):
            result = self.stages()
        self.assertEqual(result["status"], "failed", result)
        self.assertIsNone(self.command)
        self.assertEqual(self.writes, [])

    def record_creation(self, state):
        """Write the journal entry that version 0.14 wrote for a tracker."""
        record = {
            "key": f"<!-- acme-issue-coverage:{self.repo}:{SPEC} -->", "spec_revision": SHA,
            "evidence_digest": "e" * 64, "body_digest": "b" * 64, "receipt_id": 7, "receipt_digest": "c" * 64,
            "run": {"run_id": "50", "workflow_id": "5", "workflow_path": WORKFLOW,
                    "trusted_revision": SHA, "event": "schedule"},
            "state": state, "issue_number": None, "issue_url": None,
        }
        data = {"previous": 0, "record": record}
        def digest(value):
            return hashlib.sha256(json.dumps(value, sort_keys=True, separators=(",", ":")).encode()).hexdigest()
        signature = hmac.digest(
            self.env["ACME_ISSUE_JOURNAL_KEY"].encode(), digest([123, self.repo, self.report, data]).encode(), "sha256"
        ).hex()
        self.comments[self.report] = [{
            "id": 1, "updated_at": "now", "user": {"login": "github-actions[bot]", "type": "Bot"},
            "body": f"<!-- acme-issue-record:v1:{json.dumps(data).encode().hex()}:{signature} -->",
        }]

    def test_earlier_creation_records_stay_readable_and_unresolved_ones_are_reported(self):
        for state, status in (("created", "complete/changes"), ("pending", "incomplete")):
            with self.subTest(state=state):
                self.setup_repo()
                self.record_creation(state)
                result = self.stages()
                self.assertEqual(result["status"], status, result["recovery"])
                self.assertEqual("reconcile receipt #7" in " ".join(result["recovery"]), state == "pending")
                self.assertFalse(any(path == "/issues" for _, path, _ in self.writes))
                self.assertNotIn("acme-issue-record", self.command[1]["input"].decode())

    def test_model_gets_only_lookup_tools_in_the_evidence_directory(self):
        self.setup_repo()
        self.issues[1]["title"] = "--allow-all-tools ../../x"
        self.stages(False)
        command, options = self.command
        self.assertEqual(command, [
            str(Path(self.env["RUNNER_TEMP"]) / "copilot"), "--model", "gpt-6-luna", "--context", "default",
            "--max-ai-credits", "5000", "--no-custom-instructions", "--no-ask-user", "--disable-builtin-mcps",
            "--disallow-temp-dir", "--available-tools=view,grep,glob", "--silent",
            "--usage-output-file", command[-1],
        ])
        self.assertEqual(set(self.evidence), {
            "issue-1.md", "issue-2.md", "issue-3.md", f"issue-{self.report}.md", "spec-001.md",
        })
        self.assertEqual(self.evidence["spec-001.md"], "Deliver the importer")
        self.assertFalse(Path(options["cwd"]).exists())

    def test_changed_evidence_files_and_wrong_quotes_fail_the_run(self):
        for name, value, message in (
            ("tamper", True, "Evidence files changed"), ("quote", "Not in the issue", "captured bytes"),
        ):
            with self.subTest(name=name):
                self.setup_repo()
                setattr(self, name, value)
                result = self.stages()
                self.assertEqual(result["status"], "failed", result)
                self.assertIn(message, result["recovery"][0])
                self.assertEqual(self.writes, [])

    def test_manual_label_run_assesses_only_matching_issues(self):
        self.setup_repo()
        self.issues[2]["labels"].append({"name": "pick me"})
        self.env["ISSUE_LABEL"] = "Pick me"
        result = self.stages()
        self.assertEqual(result["status"], "complete/changes", result["recovery"])
        self.assertEqual([row["number"] for row in result["issue_assessments"]], [2])
        self.assertEqual(result["scope"], {
            "label": "Pick me", "assessed": [2], "unassessed": [], "not_selected": [1, 3, self.report],
        })
        self.assertEqual(self.issues[1]["labels"], [{"name": "task"}])
        self.command = None
        for label, status in (("absent", "incomplete"), ("x" * 51, "failed"), ("a\nb", "failed")):
            with self.subTest(label=label):
                self.env["ISSUE_LABEL"] = label
                self.assertEqual(self.stages()["status"], status)
                self.assertIsNone(self.command)

    def test_prompt_limit_reports_unassessed_issues_and_keeps_independent_repairs(self):
        self.setup_repo()
        self.issues[2]["updated_at"] = "v2"
        self.issues[3]["body"] = "Coordinate reproduction. " + "x" * 360_000
        self.finding_subject = 2
        result = self.stages()
        self.assertEqual(result["status"], "incomplete")
        self.assertEqual(result["scope"]["unassessed"], [3])
        self.assertIn("#3", " ".join(result["recovery"]))
        self.assertIn({"name": "bug"}, self.issues[2]["labels"])

    def test_capture_limit_stops_before_inference(self):
        self.setup_repo()
        limits = dataclasses.replace(self.runtime.LIMITS, open_issues=3)
        with patch.object(self.runtime, "LIMITS", limits):
            self.assertEqual(self.stages()["status"], "incomplete")
        self.assertIsNone(self.command)
