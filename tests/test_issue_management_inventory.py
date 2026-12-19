import base64
import copy
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "scripts"))
from issue_management.inventory import INSTRUCTIONS, Inventory, Limits, REPOSITORY


REVISION = "a" * 40
SPEC_PATH = "docs/specs/0023-scheduled-issue-management.md"
ROOT = f"repos/{REPOSITORY}"


def page(items, next_page=None, complete=True):
    return {"items": items, "next": next_page, "complete": complete}


def file(path, text):
    return {
        "type": "file",
        "path": path,
        "sha": "b" * 40,
        "encoding": "base64",
        "content": base64.b64encode(text.encode()).decode(),
    }


class InventoryTests(unittest.TestCase):
    def setUp(self):
        self.responses = {
            ROOT: {"full_name": REPOSITORY, "id": 123, "default_branch": "main"},
            f"{ROOT}/commits/main": {"sha": REVISION},
            f"{ROOT}/issues?state=all&per_page=100&page=1": page([
                {"number": 1, "state": "closed", "body": "Closed authoring task"},
                {"number": 2, "state": "open", "body": "Unlinked remaining work"},
                {"number": 3, "pull_request": {}},
            ]),
            f"{ROOT}/issues/1/comments?per_page=100&page=1": page([]),
            f"{ROOT}/issues/2/comments?per_page=100&page=1": page([]),
            f"{ROOT}/contents/docs/specs?ref={REVISION}": [
                {"type": "file", "path": SPEC_PATH}
            ],
            f"{ROOT}/contents/{SPEC_PATH}?ref={REVISION}": file(SPEC_PATH, "Accepted scope"),
            f"{ROOT}/pulls?state=open&per_page=100&page=1": page([]),
        }
        for path in INSTRUCTIONS:
            self.responses[f"{ROOT}/contents/{path}?ref={REVISION}"] = file(path, "Policy")
        self.reads = []
        self.limits = Limits(100, 100, 20, 10, 5, 100000, 30)

    def read(self, endpoint):
        self.reads.append(endpoint)
        value = self.responses[endpoint]
        if isinstance(value, Exception):
            raise value
        return copy.deepcopy(value)

    def capture(self, **kwargs):
        return Inventory(self.read, kwargs.pop("limits", self.limits), **kwargs).capture(
            "2026-12-18T00:00:00Z"
        )

    def test_complete_all_state_inventory_includes_unlinked_and_closed_issues(self):
        result = self.capture()
        self.assertTrue(result["complete"], result["gaps"])
        self.assertEqual([i["number"] for i in result["issues"]], [1, 2])
        self.assertEqual(result["specs"][0]["revision"], REVISION)
        self.assertEqual(len(result["digest"]), 64)
        self.assertTrue(all(path.startswith(ROOT) for path in self.reads))

    def test_denial_and_truncation_are_not_absence(self):
        endpoint = f"{ROOT}/issues?state=all&per_page=100&page=1"
        for value in (PermissionError("denied"), page([], complete=False)):
            with self.subTest(value=value):
                self.responses[endpoint] = value
                result = self.capture()
                self.assertFalse(result["complete"])
                self.assertTrue(result["gaps"])
                self.assertEqual(self.reads.count(endpoint), 1)
                self.reads.clear()

    def test_pagination_must_be_contiguous_and_terminal(self):
        endpoint = f"{ROOT}/issues?state=all&per_page=100&page=1"
        for value in (page([], 3, False), page([], 2, True), page([], True, False)):
            with self.subTest(value=value):
                self.responses[endpoint] = value
                self.assertFalse(self.capture()["complete"])

    def test_exhausted_bounds_retain_partial_counts(self):
        for limits in (
            Limits(3, 100, 20, 10, 5, 100000, 30),
            Limits(100, 1, 20, 10, 5, 100000, 30),
            Limits(100, 100, 20, 10, 5, 1, 30),
        ):
            with self.subTest(limits=limits):
                result = self.capture(limits=limits)
                self.assertFalse(result["complete"])
                self.assertTrue(result["counts"]["requests"] > 0)
                self.assertTrue(result["gaps"])

    def test_deadline_and_repository_mismatch_fail_closed(self):
        times = iter((0, 31))
        result = self.capture(clock=lambda: next(times))
        self.assertFalse(result["complete"])
        self.assertEqual(result["counts"]["requests"], 0)
        self.responses[ROOT]["full_name"] = "elsewhere/acme"
        self.assertFalse(self.capture()["complete"])

    def test_changed_policy_stops_inventory(self):
        calls = 0
        original = self.read

        def changed(endpoint):
            nonlocal calls
            value = original(endpoint)
            if endpoint == f"{ROOT}/commits/main":
                calls += 1
                if calls > 1:
                    value["sha"] = "c" * 40
            return value

        result = Inventory(changed, self.limits).capture("now")
        self.assertFalse(result["complete"])
        self.assertIn("changed", result["gaps"][0])

    def test_open_proposal_bytes_have_separate_captured_revision(self):
        head = "c" * 40
        self.responses[f"{ROOT}/pulls?state=open&per_page=100&page=1"] = page([{
            "number": 10,
            "base": {"repo": {"full_name": REPOSITORY}, "ref": "main", "sha": REVISION},
            "head": {"sha": head},
        }])
        self.responses[f"{ROOT}/pulls/10"] = copy.deepcopy(
            self.responses[f"{ROOT}/pulls?state=open&per_page=100&page=1"]["items"][0]
        ) | {"changed_files": 1}
        self.responses[f"{ROOT}/pulls/10/files?per_page=100&page=1"] = page([
            {"filename": SPEC_PATH, "status": "modified"}
        ])
        self.responses[f"{ROOT}/contents/{SPEC_PATH}?ref={head}"] = file(
            SPEC_PATH, "Unaccepted proposal"
        )
        result = self.capture()
        self.assertTrue(result["complete"], result["gaps"])
        self.assertEqual(result["proposals"][0]["specs"][0]["revision"], head)
        self.assertEqual(result["specs"][0]["text"], "Accepted scope")

    def test_external_prerequisites_are_not_fetched(self):
        self.responses[f"{ROOT}/contents/{SPEC_PATH}?ref={REVISION}"] = file(
            SPEC_PATH, "Depends on https://github.com/other/project/issues/42"
        )
        result = self.capture()
        self.assertTrue(result["complete"], result["gaps"])
        self.assertIn({"external_prerequisite": "other/project"}, result["exclusions"])

    def test_linked_pr_merge_evidence_and_file_pages_are_captured(self):
        self.responses[f"{ROOT}/contents/{SPEC_PATH}?ref={REVISION}"] = file(
            SPEC_PATH, "Implementation PR #42; source issue #1."
        )
        self.responses[f"{ROOT}/pulls/42"] = {
            "number": 42, "merged": True, "merge_commit_sha": "d" * 40,
            "changed_files": 1,
            "base": {"repo": {"full_name": REPOSITORY}, "ref": "main", "sha": REVISION},
            "head": {"sha": "c" * 40},
        }
        self.responses[f"{ROOT}/pulls/42/files?per_page=100&page=1"] = page(
            [{"filename": "src/example.rs", "status": "modified"}]
        )
        result = self.capture()
        self.assertTrue(result["complete"], result["gaps"])
        self.assertTrue(result["linked_pulls"][0]["pull"]["merged"])
        self.assertNotIn(f"{ROOT}/pulls/1", self.reads)
        self.responses[f"{ROOT}/pulls/42"]["changed_files"] = 3001
        incomplete = self.capture()
        self.assertFalse(incomplete["complete"])
        self.assertIn("enumeration", incomplete["gaps"][0])

    def test_same_count_file_replacement_invalidates_proposed_and_linked_pulls(self):
        for linked in (False, True):
            for side in ("head", "base"):
                with self.subTest(linked=linked, side=side):
                    self.setUp()
                    pull = {
                        "number": 42, "changed_files": 1,
                        "base": {"repo": {"full_name": REPOSITORY}, "ref": "main", "sha": REVISION},
                        "head": {"sha": "c" * 40},
                    }
                    if linked:
                        self.responses[f"{ROOT}/contents/{SPEC_PATH}?ref={REVISION}"] = file(
                            SPEC_PATH, "Implementation PR #42"
                        )
                    else:
                        self.responses[f"{ROOT}/pulls?state=open&per_page=100&page=1"] = page([pull])
                    self.responses[f"{ROOT}/pulls/42"] = pull
                    files = f"{ROOT}/pulls/42/files?per_page=100&page=1"
                    self.responses[files] = page([{"filename": "src/replacement.rs"}])

                    def read(endpoint):
                        if endpoint == files:
                            pull[side]["sha"] = "d" * 40
                        return self.read(endpoint)

                    result = Inventory(read, self.limits).capture("now")
                    self.assertFalse(result["complete"])
                    self.assertIn("changed", result["gaps"][0])

    def test_unsafe_spec_path_never_selects_an_endpoint(self):
        self.responses[f"{ROOT}/contents/docs/specs?ref={REVISION}"] = [
            {"type": "file", "path": "docs/specs/evil.md?ref=other.md"}
        ]
        result = self.capture()
        self.assertFalse(result["complete"])
        self.assertFalse(any("evil" in endpoint for endpoint in self.reads))

    def test_repeated_issue_identity_and_bad_base64_are_incomplete(self):
        self.responses[f"{ROOT}/issues?state=all&per_page=100&page=1"] = page([
            {"number": 1, "state": "open"}, {"number": 1, "state": "closed"}
        ])
        self.assertFalse(self.capture()["complete"])
        self.setUp()
        self.responses[f"{ROOT}/contents/{SPEC_PATH}?ref={REVISION}"]["content"] = "!"
        self.assertFalse(self.capture()["complete"])


if __name__ == "__main__":
    unittest.main()
