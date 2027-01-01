"""Run the workflow stages with a fake GitHub transport and a fake agent."""

import base64
import copy
import dataclasses
import hashlib
import hmac
import importlib
import json
import os
from pathlib import Path
import shutil
import sys
import tempfile
import unittest
from unittest.mock import patch


ROOT = Path(__file__).resolve().parents[1]
SHA = "a" * 40
WORKFLOW = ".github/workflows/issue-management.lock.yml"
PREVIOUS_WORKFLOW = ".github/workflows/issue-management.yml"
SPEC = "docs/specs/demo.md"


def install(test, repository, report):
    """Copy the bundled tools and bind them to a repository, as the renderer does."""
    directory = tempfile.TemporaryDirectory()
    test.addCleanup(directory.cleanup)
    root = Path(directory.name)
    tools = root / "out/.github/acme"
    shutil.copytree(ROOT / "scripts/issue_management", tools / "issue_management",
                    ignore=shutil.ignore_patterns("__pycache__"))
    (tools / "issue_management/settings.json").write_text(json.dumps({
        "repository": repository, "instructions": ["AGENTS.md"], "report_issue": report,
        "schedule": {"day": 1, "hour": 7, "minute": 30},
    }))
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
    def setup_repo(self, repo="other/project", report=42):
        root, self.runtime = install(self, repo, report)
        self.repo, self.report = repo, report
        self.output = root / "issue-management"
        self.env = {
            "GITHUB_REPOSITORY": repo, "GITHUB_REPOSITORY_ID": "123", "GITHUB_SHA": SHA,
            "GITHUB_REF": "refs/heads/main", "GITHUB_WORKFLOW_REF": f"{repo}/{WORKFLOW}@refs/heads/main",
            "GITHUB_RUN_ID": "57", "GITHUB_RUN_ATTEMPT": "1", "GITHUB_EVENT_NAME": "workflow_dispatch",
            "GITHUB_ACTOR": "owner", "GITHUB_TRIGGERING_ACTOR": "owner", "RUNNER_TEMP": str(root),
            "GITHUB_STEP_SUMMARY": str(root / "summary"),
            "ACME_ISSUE_JOURNAL_KEY": "fake" * 10,
            "GH_TOKEN": "fake-read-or-write",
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
        self.quotes = {}
        self.edit = lambda result: None
        self.submit = lambda text: [text]
        self.between = lambda bundle: None
        self.evidence = None
        self.submitted = None
        self.exits = {}
        self.previous_runs = {}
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
        if path.startswith("/actions/runs/"):
            return self.previous_runs[int(path.split("/")[-1])], None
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

    def agent(self, root):
        """Read the evidence files and write the artifact that gh-aw uploads."""
        self.evidence = {item.name: item.read_text() for item in (root / "evidence").iterdir()}
        task = self.evidence["assess.md"]
        values = dict(line.split(": ", 1) for line in task.splitlines() if ": " in line and line[0] != "{")
        self.assertEqual(values["Repository"], self.repo)
        rows = []
        for line in task.split("Open issues to assess:\n", 1)[1].splitlines():
            header, body = self.evidence[line.removeprefix("- ")].split("\n\n", 1)
            item = json.loads(header.removeprefix(values["Item marker"] + " "))
            n = item["number"]
            rows.append({
                "number": n, "role": "task" if n == 2 else "tracking",
                "category": "bug" if n == 2 else "none", "specification": "not-required",
                "human_decision": "none", "rationale": "Issue scope", "counterevidence": [],
                "evidence": [{"url": item["url"], "revision": item["revision"], "kind": "fact",
                              "quote": self.quotes.get(n, body.split("\n")[0][:80]),
                              "explanation": "Captured goal"}],
            })
        assessed = {row["number"] for row in rows}
        operations = [op for op in (
            {"kind": "labels", "issue": 1, "decision_id": "role", "add": ["tracking"], "remove": ["task"]},
            {"kind": "labels", "issue": 2, "decision_id": "bug", "add": ["bug"], "remove": []},
        ) if op["issue"] in assessed]
        findings = [{"key": f"issue:{self.finding_subject}", "resolved": False,
                     "content": "Verify crash reproduction."}] if self.finding_subject in assessed else []
        result = {
            "repository": self.repo, "inventory_digest": values["Inventory digest"],
            "policy_revision": values["Policy revision"], "issues": rows,
            "proposal": {"repository": self.repo, "policy_revision": SHA,
                         "operations": operations, "findings": findings},
        }
        self.edit(result)
        artifact = root / "agent"
        artifact.mkdir(exist_ok=True)
        texts = self.submit(json.dumps(result))
        self.submitted = "".join(
            json.dumps({"type": "submit_assessment", "assessment": text}) + "\n" for text in texts
        ).encode()
        (artifact / "safeoutputs.jsonl").write_bytes(self.submitted)
        # gh-aw changes text in this file, for example mentions and links.
        (artifact / "agent_output.json").write_text(json.dumps({
            "items": [{"type": "submit_assessment", "assessment": "changed"} for _ in texts], "errors": [],
        }))
        (artifact / "agent_usage.json").write_text(json.dumps({"primary_model": self.model, "ai_credits": 12.5}))

    def stages(self, apply=True):
        self.env["APPLY"] = "true" if apply else "false"
        self.exits = {}
        report = self.output / "report.json"
        outputs = {}
        with patch.object(self.runtime, "request", self.request), tempfile.TemporaryDirectory() as writer:
            for stage in ("capture", "check", "apply") if apply else ("capture", "check"):
                env = self.env.copy()
                output = Path(env["RUNNER_TEMP"]) / f"{stage}-output"
                output.write_text("")
                env["GITHUB_OUTPUT"] = str(output)
                if stage == "apply":
                    env["RUNNER_TEMP"] = writer
                    bundle = shutil.copytree(self.output, Path(writer) / "issue-management")
                    self.between(bundle)
                    report = bundle / "report.json"
                    env["CHECK_DIGEST"] = outputs["check"]
                else:
                    del env["ACME_ISSUE_JOURNAL_KEY"]
                if stage != "capture":
                    env["CAPTURE_DIGEST"] = outputs["capture"]
                if stage == "check":
                    self.agent(Path(env["RUNNER_TEMP"]))
                with patch.dict(os.environ, env, clear=True):
                    self.exits[stage] = self.runtime.run(stage)
                outputs[stage] = output.read_text().removeprefix("digest=").strip()
                if self.exits[stage]:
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
                self.assertEqual(replay["model"]["observed_serving_model"], "gpt-6-luna")
                self.assertEqual(self.writes, [])

    def test_apply_allows_unrelated_counterevidence_and_rejects_relevant_evidence(self):
        self.setup_repo()

        def edit(result):
            for row in result["issues"]:
                if row["number"] in (1, 2):
                    row["counterevidence"] = [{"statement": "Other evidence", "contradicts": "category"}]

        self.edit = edit
        result = self.stages()
        self.assertEqual(self.issues[1]["labels"], [{"name": "tracking"}], result)
        self.assertNotIn({"name": "bug"}, self.issues[2]["labels"])
        self.assertEqual([entry["number"] for entry in result["rejected_issues"]], [2])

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
        self.model = "gpt-6-luna-2026-10-01"
        self.assertEqual(self.stages(False)["status"], "complete/no changes")
        self.assertEqual(self.writes, [])

    def test_a_run_without_model_evidence_reports_it_as_unknown(self):
        self.setup_repo()
        self.model = None
        result = self.stages(False)
        self.assertEqual(result["status"], "complete/no changes", result)
        self.assertIsNone(result["model"]["observed_serving_model"])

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
        self.assertIsNone(self.evidence)
        self.assertEqual(self.writes, [])

    def record_creation(self, state):
        """Write the journal entry that version 0.14 wrote for a tracker."""
        record = {
            "key": f"<!-- acme-issue-coverage:{self.repo}:{SPEC} -->", "spec_revision": SHA,
            "evidence_digest": "e" * 64, "body_digest": "b" * 64, "receipt_id": 7, "receipt_digest": "c" * 64,
            "run": {"run_id": "50", "workflow_id": "5", "workflow_path": PREVIOUS_WORKFLOW,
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
                self.assertNotIn("acme-issue-record", "".join(self.evidence.values()))

    def use_previous_workflow(self, **changes):
        """Move the retained journal to a run of the workflow file of version 0.17."""
        records = []
        for comment in self.comments[self.report]:
            if comment["body"].startswith("<!-- acme-issue-record:"):
                encoded = comment["body"].split(":v1:")[1].split(":")[0]
                data = json.loads(bytes.fromhex(encoded))
                data["record"]["run"].update(
                    {"run_id": "50", "workflow_id": "4", "workflow_path": PREVIOUS_WORKFLOW} | changes)
                binding = json.dumps([123, self.repo, self.report, data], sort_keys=True, separators=(",", ":"))
                signature = hmac.digest(
                    self.env["ACME_ISSUE_JOURNAL_KEY"].encode(),
                    hashlib.sha256(binding.encode()).hexdigest().encode(), "sha256").hex()
                comment["body"] = (
                    f"<!-- acme-issue-record:v1:{json.dumps(data).encode().hex()}:{signature} -->")
                records.append(comment)
        self.previous_runs[50] = {
            "id": 50, "workflow_id": 4, "path": PREVIOUS_WORKFLOW, "head_sha": SHA, "head_branch": "main",
            "event": "workflow_dispatch", "repository": {"id": 123},
        }
        return records

    def retained_removal(self):
        """Retain a repair by the previous workflow that a person then reverted."""
        self.setup_repo()
        self.assertEqual(self.stages()["status"], "complete/changes")
        self.issues[1]["labels"] = [{"name": "task"}]
        self.issues[1]["updated_at"] += "+"
        self.writes.clear()

    def test_signed_records_of_the_previous_workflow_stay_valid_history(self):
        self.retained_removal()
        self.assertTrue(self.use_previous_workflow())
        result = self.stages()
        self.assertIn("retained confirmed outcome", " ".join(result["recovery"]))
        self.assertEqual(self.writes, [])

    def test_a_previous_record_needs_the_same_run_checks(self):
        for change in ({"head_sha": "b" * 40}, {"path": ".github/workflows/other.yml"}, {"workflow_id": 9},
                       {"event": "push"}, {"repository": {"id": 9}}, {"head_branch": "other"}):
            with self.subTest(change=change):
                self.retained_removal()
                self.use_previous_workflow()
                self.previous_runs[50].update(change)
                self.assertIn("provenance is inconsistent", " ".join(self.stages()["recovery"]))
                self.assertEqual(self.writes, [])

    def test_a_forged_previous_record_is_rejected(self):
        self.retained_removal()
        record = self.use_previous_workflow()[0]
        record["body"] = record["body"][:-68] + "0" * 64 + " -->"
        self.assertIn("Invalid or discontinuous", " ".join(self.stages()["recovery"]))
        self.assertEqual(self.writes, [])

    def test_a_new_run_from_the_previous_workflow_is_rejected(self):
        self.setup_repo()
        self.env["GITHUB_WORKFLOW_REF"] = f"{self.repo}/{PREVIOUS_WORKFLOW}@refs/heads/main"
        self.assertEqual(self.stages()["status"], "failed")
        self.setup_repo()
        request = self.request

        def previous(method, endpoint, payload, timeout):
            data, link = request(method, endpoint, payload, timeout)
            return (data | {"path": PREVIOUS_WORKFLOW} if endpoint.endswith("/actions/runs/57") else data), link

        self.request = previous
        self.assertIn("Untrusted workflow run", self.stages()["recovery"][0])
        self.assertIsNone(self.evidence)
        self.assertEqual(self.writes, [])

    def test_agent_gets_only_captured_evidence_files(self):
        self.setup_repo()
        self.issues[1]["title"] = "--allow-all-tools ../../x"
        self.stages(False)
        self.assertEqual(set(self.evidence), {
            "assess.md", "index.jsonl", "instructions-001.md", "issue-1.md", "issue-2.md", "issue-3.md",
            f"issue-{self.report}.md", "spec-001.md",
        })
        self.assertEqual(self.evidence["spec-001.md"], "Deliver the importer")

    def test_a_submission_problem_fails_the_run_and_keeps_the_raw_text(self):
        def change(**values):
            return lambda result: result.update(values)

        for name, edit, submit in (
            ("no submission", None, lambda text: []),
            ("two submissions", None, lambda text: [text, text]),
            ("invalid JSON", None, lambda text: [text + "}"]),
            ("too long", None, lambda text: [text + " " * 1_000_000]),
            ("wrong repository", change(repository="wrong/project"), None),
            ("wrong inventory digest", change(inventory_digest="0" * 64), None),
            ("wrong policy revision", change(policy_revision="b" * 40), None),
            ("operation kind", lambda r: r["proposal"]["operations"][0].update(kind="assign"), None),
            ("operation target", lambda r: r["proposal"]["operations"][0].update(issue=42), None),
            ("operation label", lambda r: r["proposal"]["operations"][0].update(add=["ready-for-agent"]), None),
        ):
            with self.subTest(name=name):
                self.setup_repo()
                self.edit = edit or self.edit
                self.submit = submit or self.submit
                result = self.stages()
                self.assertEqual((result["status"], result["stage"]), ("failed", "check"), result)
                self.assertEqual((self.output / "submission.jsonl").read_bytes(), self.submitted)
                self.assertEqual(self.writes, [])

    def test_changed_evidence_or_submission_fails_the_run(self):
        for name in ("state.json", "inventory.json", "submission.jsonl", "checked.json"):
            with self.subTest(name=name):
                self.setup_repo()
                self.between = lambda bundle: (bundle / name).write_bytes(
                    (bundle / name).read_bytes().replace(b"1", b"2"))
                result = self.stages()
                self.assertEqual((result["status"], result["stage"]), ("failed", "apply"), result)
                self.assertEqual(self.writes, [])

    def test_a_wrong_quote_blocks_only_its_own_issue(self):
        self.setup_repo()
        self.quotes[1] = "Not in the <img src=x> issue"
        self.finding_subject = 1
        result = self.stages()
        self.assertEqual(result["status"], "incomplete", result)
        self.assertEqual(self.exits, {"capture": 0, "check": 0, "apply": 1})
        self.assertEqual(self.issues[1]["labels"], [{"name": "task"}])
        self.assertIn({"name": "bug"}, self.issues[2]["labels"])
        self.assertFalse(any("Verify crash" in c["body"] for c in self.comments[self.report]))
        self.assertEqual(result["rejected_issues"], [{
            "number": 1, "reason": "Evidence quote does not match captured bytes",
            "quote": self.quotes[1], "url": f"https://github.com/{self.repo}/issues/1",
        }])
        self.assertEqual((self.output / "submission.jsonl").read_bytes(), self.submitted)
        summary = Path(self.env["GITHUB_STEP_SUMMARY"]).read_text()
        self.assertIn("#1: Evidence quote does not match captured bytes", summary)
        self.assertIn(f"https://github.com/{self.repo}/issues/1", summary)
        self.assertIn("Not in the &lt;img src=x&gt; issue", summary)

    def test_a_rejected_issue_keeps_its_published_finding(self):
        self.setup_repo()
        self.assertEqual(self.stages()["status"], "complete/changes")
        self.quotes[self.finding_subject] = "Not in the issue"
        self.edit = lambda result: result["proposal"]["findings"][0].update(resolved=True)
        self.writes.clear()
        self.assertEqual(self.stages()["status"], "incomplete")
        self.assertEqual(self.writes, [])

    def test_a_preview_with_a_rejected_issue_is_incomplete(self):
        self.setup_repo()
        self.quotes[1] = "Not in the issue"
        result = self.stages(False)
        self.assertEqual(result["status"], "incomplete")
        self.assertEqual(self.exits["check"], 1)
        self.assertEqual([op["issue"] for op in result["proposed_actions"]], [2])

    def test_a_missing_result_is_unassessed(self):
        self.setup_repo()
        self.edit = lambda result: result["issues"].pop(0)
        result = self.stages()
        self.assertEqual(result["status"], "incomplete")
        self.assertEqual(len(result["scope"]["unassessed"]), 1)
        self.assertEqual(result["rejected_issues"], [])

    def test_all_rejected_issues_fail_the_run(self):
        self.setup_repo()
        self.quotes = dict.fromkeys(self.issues, "Not in the issue")
        result = self.stages()
        self.assertEqual((result["status"], result["stage"]), ("failed", "check"))
        self.assertEqual(len(result["rejected_issues"]), 4)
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
        self.evidence = None
        for label, status in (("absent", "incomplete"), ("x" * 51, "failed"), ("a\nb", "failed")):
            with self.subTest(label=label):
                self.env["ISSUE_LABEL"] = label
                self.assertEqual(self.stages()["status"], status)
                self.assertIsNone(self.evidence)

    def test_selection_limit_reports_unassessed_issues_and_keeps_independent_repairs(self):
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
        self.assertIsNone(self.evidence)
