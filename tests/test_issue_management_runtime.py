"""Run the installed workflow stages with fake GitHub and Copilot transports."""

import base64
import copy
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


def install(test, repository, report, known=None):
    directory = tempfile.TemporaryDirectory()
    test.addCleanup(directory.cleanup)
    root = Path(directory.name)
    source = (ROOT / "tests/fixtures/factory-no-release.toml").read_text()
    version = tomllib.loads((ROOT / "Cargo.toml").read_text())["package"]["version"]
    source = re.sub(r'target_version = ".*"', f'target_version = "{version}"', source)
    for module in ("intake", "build_cloud", "ci", "merge"):
        source = source.replace(f"[acme.modules.{module}]\nenabled = true",
                                f"[acme.modules.{module}]\nenabled = false")
    source = source.replace("tylerbutler/acme", repository).replace('needs = ["triaged-issue"]', "needs = []")
    source += f"""
[acme.modules.labels]
enabled = true
[acme.modules.issue_management]
enabled = true
report_issue = {report}
schedule = {{day=1,hour=7,minute=30}}
"""
    if known:
        source += f'[acme.modules.issue_management.coverage]\n"{SPEC}" = {known}\n'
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

    def setup_repo(self, repo="other/project", report=42, known=None):
        root, self.runtime = install(self, repo, report, known)
        self.repo, self.report = repo, report
        self.output = root / "issue-management"
        self.env = {
            "GITHUB_REPOSITORY": repo, "GITHUB_REPOSITORY_ID": "123", "GITHUB_SHA": SHA,
            "GITHUB_REF": "refs/heads/main", "GITHUB_WORKFLOW_REF": f"{repo}/{WORKFLOW}@refs/heads/main",
            "GITHUB_RUN_ID": "57", "GITHUB_RUN_ATTEMPT": "1", "GITHUB_EVENT_NAME": "workflow_dispatch",
            "GITHUB_ACTOR": "owner", "GITHUB_TRIGGERING_ACTOR": "owner", "RUNNER_TEMP": str(root),
            "GITHUB_STEP_SUMMARY": str(root / "summary"), "INFERENCE_ENABLED": "true",
            "WRITES_ENABLED": "true", "ACME_ISSUE_JOURNAL_KEY": "fake" * 10,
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
        self.create = False
        self.reuse = False
        self.finding_subject = 3
        self.origin = {"filename": SPEC, "status": "added"}
        self.lose = False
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
        if path == "/commits":
            return [{"sha": SHA}], None
        if path == f"/commits/{SHA}":
            return {"sha": SHA, "files": [self.origin]}, None
        if path == "/contents/docs/specs":
            return ([{"type": "file", "path": SPEC}] if self.create else []), None
        if path.startswith("/contents/"):
            return {"path": path[10:], "type": "file", "encoding": "base64", "sha": SHA,
                    "content": base64.b64encode(b"Deliver the importer").decode()}, None
        if path == "/pulls":
            return [], None
        if path == "/issues" and method == "GET":
            return copy.deepcopy(list(self.issues.values())), None
        if path == "/issues" and method == "POST":
            self.assertEqual(set(payload), {"title", "body", "labels"})
            self.assertCountEqual(payload["labels"], ["tracking", "blocked"])
            item = dict(payload, number=88, state="open", updated_at="v1", assignees=[],
                        labels=[{"name": name} for name in payload["labels"]])
            self.issues[88], self.comments[88] = item, []
            if self.lose:
                raise TimeoutError("lost response")
            return item, None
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
        self.assertIn("--prompt", command)
        task, data = kwargs["input"].split("\nCaptured inventory:\n", 1)
        self.assertIn(self.repo, task)
        inventory = json.loads(data)
        self.assertEqual(inventory, json.loads((self.output / "inventory.json").read_text()))
        rows = []
        for item in inventory["issues"]:
            n = item["number"]
            rows.append({
                "number": n, "role": "task" if n == 2 else "tracking",
                "category": "bug" if n == 2 else "none", "specification": "not-required",
                "human_decision": "none", "rationale": "Issue scope", "counterevidence": [],
                "evidence": [{"url": f"https://github.com/{self.repo}/issues/{n}",
                              "revision": item["updated_at"], "kind": "fact", "quote": item["body"],
                              "explanation": "Captured goal"}],
            })
        operations = [
            {"kind": "labels", "issue": 1, "decision_id": "role", "add": ["tracking"], "remove": ["task"]},
            {"kind": "labels", "issue": 2, "decision_id": "bug", "add": ["bug"], "remove": []},
        ]
        coverage = []
        if self.create:
            operations = [{"kind": "coverage", "spec_path": SPEC, "decision_id": "coverage",
                           "title": "Track importer", "goal": "Deliver importer", "checks": ["a", "b", "c"],
                           "non_goals": ["Other formats"], "prerequisites": []}]
            coverage.append({
                "path": SPEC, "revision": SHA, "acceptance": "accepted", "coverage": "missing",
                "completion": "unimplemented", "next_action": "create", "remaining": ["Importer"],
                "candidates": [{"issue": r["number"], "relation": "rejected", "reason": "Other scope"}
                               for r in rows], "rationale": "No match", "counterevidence": [],
                "evidence": [{"url": inventory["specs"][0]["url"], "revision": SHA, "kind": "fact",
                              "quote": "Deliver the importer", "explanation": "Uncovered scope"}],
            })
        if self.reuse:
            operations = []
            coverage[0].update(coverage="covered", next_action="reuse")
            next(c for c in coverage[0]["candidates"] if c["issue"] == 88)["relation"] = "suitable"
        proposal = {"repository": self.repo, "policy_revision": SHA, "operations": operations,
                    "findings": [] if self.create else [{"key": f"issue:{self.finding_subject}", "resolved": False,
                                                         "content": "Verify crash reproduction."}]}
        result = {"repository": self.repo, "inventory_digest": inventory["digest"], "policy_revision": SHA,
                  "proposal": proposal, "issues": rows, "coverage": coverage}
        return subprocess.CompletedProcess(command, 0, stdout=json.dumps(result))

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
                            ("GITHUB_EVENT_NAME", "schedule"), ("INFERENCE_ENABLED", "false"),
                            ("WRITES_ENABLED", "false"), ("ACME_ISSUE_JOURNAL_KEY", "")]:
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

    def test_new_discussion_after_capture_blocks_coverage_creation(self):
        self.setup_repo()
        self.create = True
        assess = self.copilot

        def new_comment(*args, **kwargs):
            self.comments[1].append({"id": 123, "body": f"Already tracking {SPEC} here."})
            return assess(*args, **kwargs)

        self.copilot = new_comment
        self.assertEqual(self.stages()["status"], "incomplete")
        self.assertEqual(self.writes, [])

    def test_empty_candidate_discussions_fit_the_shared_read_budget(self):
        self.setup_repo()
        self.create = True
        for number in range(100, 150):
            self.issues[number] = dict(self.issues[1], number=number, comments=0)
            self.comments[number] = []
        result = self.stages()
        self.assertEqual(result["status"], "complete/changes", result["recovery"])
        self.assertIn(88, self.issues)

    def test_coverage_reserves_all_discussion_rechecks_before_writing(self):
        self.setup_repo()
        self.create = True
        for number in range(100, 150):
            self.issues[number] = dict(self.issues[1], number=number, comments=1)
            self.comments[number] = [{"id": number, "body": "Separate work."}]
        result = self.stages()
        self.assertEqual(result["status"], "incomplete")
        self.assertEqual(len(self.writes), 0)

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

    def test_renamed_default_branch_spec_needs_identity_review(self):
        self.setup_repo()
        self.create = True
        self.origin.update(status="renamed", previous_filename="docs/specs/old.md")
        self.assertEqual(self.stages()["status"], "incomplete")
        self.assertEqual(self.writes, [])

    def test_reuse_cannot_hide_an_interrupted_return_link(self):
        self.setup_repo()
        self.create = True
        request = self.request

        def interrupt(method, endpoint, payload, timeout):
            if payload and "Known issue:" in payload.get("body", ""):
                raise TimeoutError("lost return link")
            return request(method, endpoint, payload, timeout)

        self.request = interrupt
        self.assertEqual(self.stages()["status"], "failed")
        self.request = request
        self.reuse = True
        self.writes.clear()
        result = self.stages()
        self.assertEqual(result["status"], "incomplete")
        self.assertIn("https://github.com/other/project/issues/88", " ".join(result["recovery"]))
        self.assertEqual(self.writes, [])

    def test_existing_mapping_and_lost_create_never_issue_a_second_create(self):
        self.setup_repo(known=2)
        self.create = True
        self.assertEqual(self.stages()["status"], "incomplete")
        self.assertEqual(self.writes, [])
        self.setup_repo("third/repository")
        self.create = self.lose = True
        self.assertEqual(self.stages()["status"], "failed")
        self.assertIn(88, self.issues)
        del self.issues[88]
        self.assertEqual(self.stages()["status"], "incomplete")
        self.assertEqual(sum(path == "/issues" for _, path, _ in self.writes), 1)

    def test_scheduled_creation_and_journal_tampering(self):
        self.setup_repo()
        self.env.update(GITHUB_EVENT_NAME="schedule", SCHEDULE_ENABLED="true")
        self.create = True
        result = self.stages()
        self.assertEqual(result["status"], "complete/changes", result)
        self.assertIn("Known issue: https://github.com/other/project/issues/88",
                      "\n".join(c["body"] for c in self.comments[self.report]))
        self.writes.clear()
        self.comments[self.report][0]["body"] += "edited"
        self.assertEqual(self.stages()["status"], "incomplete")
        self.assertEqual(self.writes, [])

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
