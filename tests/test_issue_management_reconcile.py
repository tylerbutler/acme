from dataclasses import replace
import unittest

from scripts.issue_management.executor import ExecutorConfig, digest
from scripts.issue_management.inventory import INSTRUCTIONS, Limits, REPOSITORY
from test_issue_management_executor import FakeGitHub
from test_issue_management_inventory import REVISION, ROOT, file, page


class ReconciliationTests(unittest.TestCase):
    def setUp(self):
        self.github = FakeGitHub()
        self.github.run = replace(self.github.run, trusted_revision=REVISION)
        self.github.context = replace(self.github.context, run=self.github.run, policy_revision=REVISION)
        self.github.issues[2] = replace(
            self.github.issues[1], number=2, revision="i2", body="Fix the parser crash"
        )
        self.github.comments[2] = []
        self.operations = [
            {"kind": "labels", "issue": 1, "decision_id": "role", "add": ["tracking"], "remove": ["task"]},
            {"kind": "labels", "issue": 2, "decision_id": "category", "add": ["bug"], "remove": []},
        ]
        for op in self.operations:
            self.github.assess(op)
        self.limits = Limits(100, 100, 20, 10, 5, 100000, 30)
        self.config = ExecutorConfig(
            REPOSITORY, 99, "12", self.github.run.workflow_path, 500, 20, 3, 600,
            20, 100, 5000, 2000, 5000, 200, 500, 200000,
        )

    def read(self, endpoint):
        if endpoint == ROOT:
            return {"full_name": REPOSITORY, "id": 123, "default_branch": "main"}
        if endpoint == f"{ROOT}/commits/main":
            return {"sha": REVISION}
        for path in INSTRUCTIONS:
            if endpoint == f"{ROOT}/contents/{path}?ref={REVISION}":
                return file(path, "Repository policy")
        if endpoint == f"{ROOT}/contents/docs/specs?ref={REVISION}":
            return []
        if endpoint == f"{ROOT}/pulls?state=open&per_page=100&page=1":
            return page([])
        if endpoint == f"{ROOT}/issues?state=all&per_page=100&page=1":
            return page([
                {"number": item.number, "title": item.title, "body": item.body, "state": item.state,
                 "updated_at": item.revision, "labels": [{"name": name} for name in sorted(item.labels)],
                 "assignees": []}
                for item in self.github.issues.values()
            ])
        for number, comments in self.github.comments.items():
            if endpoint == f"{ROOT}/issues/{number}/comments?per_page=100&page=1":
                return page([{"id": comment.id, "body": comment.body} for comment in comments])
        raise AssertionError(endpoint)

    def assess(self, inventory):
        rows = []
        for item in inventory["issues"]:
            number = item["number"]
            rows.append({
                "number": number, "role": "task" if number == 2 else "tracking",
                "category": {1: "none", 2: "bug", 99: "unverified"}[number],
                "specification": "not-required", "human_decision": "none",
                "rationale": "Compare the issue goal with the captured policy.", "counterevidence": [],
                "evidence": [{
                    "url": f"https://github.com/{REPOSITORY}/issues/{number}",
                    "revision": item["updated_at"], "quote": item["body"], "kind": "fact",
                    "explanation": "Captured issue scope.",
                }],
            })
        return {
            "repository": REPOSITORY, "policy_revision": REVISION, "inventory_digest": inventory["digest"],
            "issues": rows, "coverage": [],
            "proposal": {
                "repository": REPOSITORY, "policy_revision": REVISION, "operations": self.operations,
                "findings": [{"key": "issue:99", "content": "Confirm report category.", "resolved": False}],
            },
        }

    def reconcile(self, preview=False):
        from scripts.issue_management.reconcile import reconcile
        return reconcile(
            self.read, self.assess, self.github, self.limits, self.config,
            observed_at=self.github.context.observed_at, no_write=preview,
        )

    def test_preview_apply_and_replay_two_repairs(self):
        preview = self.reconcile(preview=True)
        self.assertEqual(preview["status"], "complete/no changes", preview)
        self.assertEqual([item["would_label"] for item in preview["observations"]], [1, 2])
        self.assertEqual(preview["writes"], 0)
        self.assertEqual(self.github.mutations, [])
        applied = self.reconcile()
        self.assertEqual(applied["status"], "complete/changes", applied)
        self.assertEqual(self.github.issues[1].labels, {"tracking", "foreign", "ready-for-agent"})
        self.assertEqual(self.github.issues[2].labels, {"task", "bug", "foreign", "ready-for-agent"})
        self.assertEqual(len(self.github.comments[99]), 1)
        self.assertEqual(applied["writes"], 12)
        writes = list(self.github.mutations)
        replay = self.reconcile()
        self.assertEqual(replay["status"], "complete/no changes", replay)
        self.assertEqual(replay["writes"], 0)
        self.assertEqual(self.github.mutations, writes)

    def test_stale_cited_source_blocks_repairs_and_publication(self):
        self.github.read_source = lambda url: ("new", digest("New human decision"))
        result = self.reconcile()
        self.assertEqual(result["status"], "incomplete", result)
        self.assertEqual(self.github.mutations, [])

    def test_untrusted_assessment_cannot_replace_trusted_review(self):
        self.github.decisions.clear()
        result = self.reconcile()
        self.assertEqual(result["status"], "incomplete", result)
        self.assertNotIn("add_labels", self.github.mutations)

    def test_changed_default_branch_rejects_capture_at_same_revision(self):
        self.github.context = replace(self.github.context, default_branch="other")
        result = self.reconcile()
        self.assertEqual(result["status"], "incomplete", result)
        self.assertEqual(self.github.mutations, [])

    def test_role_swap_reserves_reporting_pages_and_comment_records(self):
        from scripts.issue_management.executor import Comment
        for limits in ({"max_pages": 14}, {"max_comments": 6}):
            with self.subTest(limits=limits):
                self.setUp()
                self.operations = self.operations[:1]
                self.github.comments[99].append(Comment(7, "Existing discussion"))
                self.config = replace(self.config, **limits)
                result = self.reconcile()
                self.assertEqual(result["status"], "incomplete", result)
                self.assertIn("task", self.github.issues[1].labels)
                self.assertNotIn("add_labels", self.github.mutations)

    def test_amended_spec_finding_binds_both_revisions_without_blocking_repairs(self):
        path, spec = next(iter(self.github.specs.items()))
        self.github.specs[path] = replace(spec, revision=REVISION)
        head = "b" * 40
        pull = {
            "number": 42, "changed_files": 1, "head": {"sha": head},
            "base": {"repo": {"full_name": REPOSITORY}, "ref": "main", "sha": REVISION},
        }
        texts = {REVISION: spec.body, head: "Proposed amendment"}
        responses = {
            f"{ROOT}/contents/docs/specs?ref={REVISION}": [{"type": "file", "path": path}],
            f"{ROOT}/pulls?state=open&per_page=100&page=1": page([pull]),
            f"{ROOT}/pulls/42": pull,
            f"{ROOT}/pulls/42/files?per_page=100&page=1": page([{"filename": path}]),
        }
        urls = {}
        for revision, text in texts.items():
            responses[f"{ROOT}/contents/{path}?ref={revision}"] = file(path, text)
            urls[f"https://github.com/{REPOSITORY}/blob/{revision}/{path}"] = (revision, digest(text))
        read, assess, source = self.read, self.assess, self.github.read_source
        self.read = lambda endpoint: responses[endpoint] if endpoint in responses else read(endpoint)
        self.github.read_source = lambda url: urls[url] if url in urls else source(url)

        def with_amendment(inventory):
            result = assess(inventory)
            for item in inventory["specs"] + inventory["proposals"][0]["specs"]:
                result["coverage"].append({
                    "path": path, "revision": item["revision"], "coverage": "unverified",
                    "acceptance": "accepted" if item["revision"] == REVISION else "proposed",
                    "completion": "unknown", "candidates": [], "remaining": ["Settle scope"],
                    "rationale": "Amendment changes scope", "counterevidence": [], "next_action": "report",
                    "evidence": [{"url": item["url"], "revision": item["revision"], "quote": item["text"],
                                  "kind": "fact", "explanation": "Captured scope"}],
                })
            result["proposal"]["findings"].append({
                "key": f"spec:{path}", "content": "Settle amendment scope", "resolved": False,
            })
            return result

        self.assess = with_amendment
        result = self.reconcile()
        self.assertEqual(result["status"], "complete/changes", result)
        self.assertIn("bug", self.github.issues[2].labels)
        self.assertIn("Settle amendment scope", self.github.comments[99][-1].body)
        urls[f"https://github.com/{REPOSITORY}/blob/{head}/{path}"] = ("new", digest("Changed"))
        replay = self.reconcile()
        self.assertEqual(replay["status"], "incomplete", replay)
        self.assertEqual(replay["writes"], 0)
