import base64
import copy
import json
import sys
import unittest
from dataclasses import replace
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "scripts"))
from issue_management.inventory import INSTRUCTIONS, Inventory, Limits, REPOSITORY


REVISION = "a" * 40
SPEC_PATH = "docs/specs/0023-scheduled-issue-management.md"
ROOT = f"repos/{REPOSITORY}"
COMMENTS = f"{ROOT}/issues/comments?sort=created&direction=asc&per_page=100&page=1"
ISSUES = f"{ROOT}/issues?state=all&per_page=100&page=1"


def page(items, next_page=None, complete=True):
    return {"items": items, "next": next_page, "complete": complete}


def issue(number, state="open", body="", **fields):
    return {
        "number": number, "state": state, "title": f"Issue {number}", "body": body,
        "updated_at": f"i{number}", "labels": [{"name": "task", "color": "fff"}],
        "assignees": [{"login": "owner", "avatar_url": "unused"}],
        "user": {"login": "owner", "type": "User", "avatar_url": "unused"},
        "author_association": "OWNER", "reactions": {"unused": 1}, **fields,
    }


def pull_item(number, **fields):
    return issue(number, **fields) | {"pull_request": {"merged_at": None, "url": "unused"}}


def comment(id, number, body, **fields):
    return {
        "id": id, "body": body, "updated_at": f"c{id}",
        "issue_url": f"https://api.github.com/{ROOT}/issues/{number}",
        "html_url": f"https://github.com/{REPOSITORY}/issues/{number}#issuecomment-{id}",
        "user": {"login": "owner", "type": "User", "avatar_url": "unused"},
        "author_association": "OWNER", "reactions": {"unused": 1}, **fields,
    }


def pull(number, files=1, **fields):
    return {
        "number": number, "title": f"PR {number}", "body": "Deliver it", "state": "closed",
        "merged": True, "merge_commit_sha": "d" * 40, "updated_at": f"p{number}",
        "changed_files": files, "additions": 1, "_links": {"unused": 1},
        "base": {"repo": {"full_name": REPOSITORY, "size": 1}, "ref": "main", "sha": REVISION},
        "head": {"sha": "c" * 40}, **fields,
    }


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
            ISSUES: page([
                issue(1, "closed", "Closed authoring task"),
                issue(2, "open", "Unlinked remaining work"),
                pull_item(3),
            ]),
            COMMENTS: page([]),
            f"{ROOT}/contents/docs/specs?ref={REVISION}": [
                {"type": "file", "path": SPEC_PATH}
            ],
            f"{ROOT}/contents/{SPEC_PATH}?ref={REVISION}": file(SPEC_PATH, "Accepted scope"),
        }
        for path in INSTRUCTIONS:
            self.responses[f"{ROOT}/contents/{path}?ref={REVISION}"] = file(path, "Policy")
        self.reads = []
        self.limits = Limits(100, 100, 20, 10, 5, 100000, 30, 100000)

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
        endpoint = ISSUES
        for value in (PermissionError("denied"), page([], complete=False)):
            with self.subTest(value=value):
                self.responses[endpoint] = value
                result = self.capture()
                self.assertFalse(result["complete"])
                self.assertTrue(result["gaps"])
                self.assertEqual(self.reads.count(endpoint), 1)
                self.reads.clear()

    def test_pagination_must_be_contiguous_and_terminal(self):
        endpoint = ISSUES
        for value in (page([], 3, False), page([], 2, True), page([], True, False)):
            with self.subTest(value=value):
                self.responses[endpoint] = value
                self.assertFalse(self.capture()["complete"])

    def test_each_bound_allows_the_limit_and_stops_one_above_it(self):
        self.responses[ISSUES]["items"].append(issue(4, "open", "Second open issue"))
        self.responses[COMMENTS]["items"].append(comment(9, 2, "Discussion"))
        self.responses[f"{ROOT}/contents/docs/specs?ref={REVISION}"].append(
            {"type": "file", "path": "docs/specs/other.md"}
        )
        self.responses[f"{ROOT}/contents/docs/specs/other.md?ref={REVISION}"] = file("docs/specs/other.md", "Other")
        full = self.capture()
        self.assertTrue(full["complete"], full["gaps"])
        largest = max(len(json.dumps(value)) for value in self.responses.values())
        used = {**full["counts"], "open_issues": 2, "specs": 2, "response_bytes": largest}
        for name, value in used.items():
            for limit in (value, value - 1):
                with self.subTest(name=name, limit=limit):
                    result = self.capture(limits=replace(self.limits, **{name: limit}))
                    self.assertEqual(result["complete"], limit == value, result["gaps"])
                    self.assertEqual(bool(result["gaps"]), limit != value)

    def test_only_used_fields_count_as_stored_evidence(self):
        small = self.capture()
        for item in self.responses[ISSUES]["items"]:
            item["reactions"] = {"unused": "x" * 5000}
        large = self.capture()
        self.assertTrue(large["complete"], large["gaps"])
        self.assertEqual(large["counts"]["bytes"], small["counts"]["bytes"])
        self.assertNotIn("unused", json.dumps(large))

    def test_repository_comments_use_one_listing_and_keep_issue_order(self):
        self.responses[COMMENTS] = page([
            comment(8, 2, "Second"), comment(5, 1, "On the closed issue"),
            comment(7, 2, "First"), comment(6, 3, "On a PR"),
        ])
        result = self.capture()
        self.assertTrue(result["complete"], result["gaps"])
        bodies = {i["number"]: [c["body"] for c in i["comments_evidence"]] for i in result["issues"]}
        self.assertEqual(bodies, {1: ["On the closed issue"], 2: ["First", "Second"]})
        self.assertFalse(any("/issues/2/comments" in endpoint for endpoint in self.reads))

    def test_comment_from_another_repository_is_incomplete(self):
        self.responses[COMMENTS] = page([
            comment(8, 2, "x", issue_url="https://api.github.com/repos/other/project/issues/2")
        ])
        self.assertFalse(self.capture()["complete"])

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

    def test_external_prerequisites_are_not_fetched(self):
        self.responses[ISSUES]["items"][1]["body"] = (
            "Depends on https://github.com/other/project/issues/42 and https://github.com/other/project/issues/43"
        )
        result = self.capture()
        self.assertTrue(result["complete"], result["gaps"])
        self.assertEqual(result["exclusions"], [{"external_prerequisite": "other/project"}])

    def link(self, number, text=None, files=1):
        self.responses[ISSUES]["items"].append(pull_item(number))
        if text:
            self.responses[ISSUES]["items"][1]["body"] = text
        self.responses[f"{ROOT}/pulls/{number}"] = pull(number, files)
        self.responses[f"{ROOT}/pulls/{number}/files?per_page=100&page=1"] = page(
            [{"filename": "src/example.rs", "status": "modified", "patch": "+done", "blob_url": "unused"}]
        )

    def test_only_pulls_that_an_open_issue_references_have_files(self):
        self.link(42, "Implementation PR #42; source issue #1.")
        self.link(43)
        self.link(44)
        self.responses[ISSUES]["items"][0]["body"] = "Closed by #43"
        self.responses[COMMENTS]["items"].append(
            comment(9, 2, f"See https://github.com/{REPOSITORY}/pull/44")
        )
        self.responses[f"{ROOT}/contents/{SPEC_PATH}?ref={REVISION}"] = file(SPEC_PATH, "Uses #43")
        result = self.capture()
        self.assertTrue(result["complete"], result["gaps"])
        self.assertEqual([p["number"] for p in result["pulls"]], [3, 42, 43, 44])
        self.assertEqual([p["pull"]["number"] for p in result["linked_pulls"]], [42, 44])
        self.assertTrue(result["linked_pulls"][0]["pull"]["merged"])
        self.assertEqual(result["linked_pulls"][0]["files"][0]["patch"], "+done")
        self.assertNotIn(f"{ROOT}/pulls/43", self.reads)
        self.assertNotIn(f"{ROOT}/pulls/1", self.reads)

    def test_incomplete_pull_file_listing_is_a_capture_failure(self):
        self.link(42, "PR #42", files=3001)
        result = self.capture()
        self.assertFalse(result["complete"])
        self.assertIn("enumeration", result["gaps"][0])

    def test_unknown_reference_is_recorded_without_a_request(self):
        self.responses[ISSUES]["items"][1]["body"] = "Upstream #49467177878 and #1"
        result = self.capture()
        self.assertTrue(result["complete"], result["gaps"])
        self.assertEqual(result["unknown_references"], [{"issue": 2, "reference": 49467177878}])
        self.assertFalse(any("49467177878" in endpoint for endpoint in self.reads))

    def test_same_count_file_replacement_invalidates_linked_pulls(self):
        for side in ("head", "base"):
            with self.subTest(side=side):
                self.setUp()
                self.link(42, "PR #42")
                files = f"{ROOT}/pulls/42/files?per_page=100&page=1"

                def read(endpoint):
                    if endpoint == files:
                        self.responses[f"{ROOT}/pulls/42"][side]["sha"] = "e" * 40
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
            issue(1), issue(1, "closed")
        ])
        self.assertFalse(self.capture()["complete"])
        self.setUp()
        self.responses[f"{ROOT}/contents/{SPEC_PATH}?ref={REVISION}"]["content"] = "!"
        self.assertFalse(self.capture()["complete"])


if __name__ == "__main__":
    unittest.main()
