import base64
import contextlib
import copy
import importlib.util
import io
import json
import os
import re
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch
from urllib.parse import parse_qs, unquote, urlsplit

ROOT = Path(__file__).resolve().parent.parent
MODULE = importlib.util.spec_from_file_location(
    "spec_handoff", ROOT / "modules/spec-handoff/assets/spec-handoff.py"
)
handoff = importlib.util.module_from_spec(MODULE)
MODULE.loader.exec_module(handoff)
APPROVAL = importlib.util.spec_from_file_location(
    "handoff_approval", ROOT / "scripts/check-build-approval.py"
)
approval = importlib.util.module_from_spec(APPROVAL)
APPROVAL.loader.exec_module(approval)

REPO = "example/project"
URL = f"https://github.com/{REPO}"
SPEC = "docs/specs/0001-demo.md"
MERGE, BASE, TIP = "a" * 40, "b" * 40, "c" * 40
RUN = f"{URL}/actions/runs/900"
BOT = {"login": "github-actions[bot]", "type": "Bot"}
HUMAN = {"login": "owner", "type": "User"}


def spec_text(prerequisites=None):
    section = f"## Prerequisites\n\n{prerequisites}\n\n" if prerequisites is not None else ""
    return f"# Demo command\n\nContext.\n\n{section}## Acceptance scenarios\n\n1. One result.\n"


AUTHORING = "### Task type\n\nTask type: spec-authoring\n\n### Goal\n\nWrite it.\n"


class FakeGitHub:
    """Hold GitHub state across runs. Fail selected requests before or after they take effect."""

    def __init__(self, text=None):
        self.repository = REPO
        self.files = {
            (SPEC, MERGE): text or spec_text(), (SPEC, TIP): text or spec_text(),
            (handoff.WORKFLOW, MERGE): "name: handoff",
        }
        self.issues = {}
        self.comments = {}
        self.links = {}
        self.roles = {"owner": "admin"}
        self.pulls = {20: {
            "number": 20, "html_url": f"{URL}/pull/20", "merged": True, "state": "closed",
            "merged_by": dict(HUMAN), "merge_commit_sha": MERGE, "changed_files": 1,
            "base": {"ref": "main", "sha": BASE, "repo": {"id": 5, "full_name": REPO}},
        }}
        self.pull_files = {20: [{"filename": SPEC, "status": "added"}]}
        self.closing = {20: [{"number": 7, "repository": {"nameWithOwner": REPO}}]}
        self.reachable = "ahead"
        self.writes = []
        self.failures = []
        self.next = 100
        self.issue(7, "Write the demo spec", labels=["task", "needs-spec"], state="closed",
                   state_reason="completed", user=HUMAN, body=AUTHORING)

    def issue(self, number, title="Work", labels=(), state="open", state_reason=None,
              body="", user=HUMAN, **fields):
        self.issues[number] = {
            "id": 1000 + number, "number": number, "title": title, "body": body, "state": state,
            "state_reason": state_reason, "labels": [{"name": name} for name in labels],
            "assignees": [], "user": dict(user), "html_url": f"{URL}/issues/{number}", **fields,
        }
        return self.issues[number]

    def fail(self, method, pattern, status=None, after=False):
        self.failures.append((method, pattern, status, after))

    def request(self, method, endpoint, data=None):
        path = urlsplit(endpoint).path
        failure = next((f for f in self.failures if f[0] == method and re.search(f[1], endpoint)), None)
        if failure:
            self.failures.remove(failure)
            if not failure[3]:
                raise handoff.APIError(f"injected {method} failure", failure[2])
        if method != "GET" and path != "graphql":
            self.writes.append((method, path, copy.deepcopy(data)))
        result = self.respond(method, path, parse_qs(urlsplit(endpoint).query), data)
        if failure:
            raise handoff.APIError(f"injected {method} failure", failure[2])
        return copy.deepcopy(result)

    def missing(self):
        raise handoff.APIError("not found", 404)

    def respond(self, method, path, query, data):
        page = int(query.get("page", ["1"])[0])
        rows = lambda items: items[(page - 1) * 100:page * 100]
        if path == "graphql":
            nodes = self.closing[data["variables"]["number"]]
            return {"data": {"repository": {"pullRequest": {"closingIssuesReferences": {
                "totalCount": len(nodes), "nodes": nodes[:50]}}}}}
        root = f"repos/{REPO}"
        if path == root:
            return {"id": 5, "full_name": REPO, "default_branch": "main"}
        if not path.startswith(root + "/"):
            self.missing()
        path = path[len(root):]
        if path == "/commits/main":
            return {"sha": TIP}
        if path.startswith("/compare/"):
            return {"status": self.reachable, "merge_base_commit": {"sha": MERGE}}
        if match := re.fullmatch(r"/collaborators/([^/]+)/permission", path):
            role = self.roles.get(unquote(match[1]), "read")
            return {"role_name": role}
        if match := re.fullmatch(r"/contents/(.+)", path):
            ref = {"main": TIP}.get(query["ref"][0], query["ref"][0])
            text = self.files.get((unquote(match[1]), ref))
            if text is None:
                self.missing()
            return {"type": "file", "path": unquote(match[1]), "encoding": "base64",
                    "content": base64.encodebytes(text.encode()).decode()}
        if match := re.fullmatch(r"/pulls/(\d+)(/files)?", path):
            number = int(match[1])
            if number not in self.pulls:
                self.missing()
            return rows(self.pull_files[number]) if match[2] else self.pulls[number]
        if path == "/issues":
            if method == "POST":
                self.next += 1
                return self.issue(self.next, data["title"], data["labels"], body=data["body"], user=BOT)
            return rows([self.issues[number] for number in sorted(self.issues)])
        if match := re.fullmatch(r"/issues/comments/(\d+)", path):
            comment = next(c for group in self.comments.values() for c in group if c["id"] == int(match[1]))
            if method == "PATCH":
                comment["body"] = data["body"]
            return comment
        match = re.fullmatch(r"/issues/(\d+)(/comments|/dependencies/blocked_by)?", path)
        if not match or int(match[1]) not in self.issues:
            self.missing()
        number = int(match[1])
        if match[2] == "/comments":
            group = self.comments.setdefault(number, [])
            if method == "POST":
                self.next += 1
                group.append({"id": self.next, "body": data["body"], "user": dict(BOT)})
                return group[-1]
            return rows(group)
        if match[2]:
            group = self.links.setdefault(number, [])
            if method == "POST":
                group.append(next(i for i in self.issues.values() if i["id"] == data["issue_id"]))
                return self.issues[number]
            return rows(group)
        return self.issues[number]

    def created(self):
        return [data for method, path, data in self.writes
                if method == "POST" and path == f"repos/{REPO}/issues"]


class HandoffTest(unittest.TestCase):
    def go(self, github, pull=20, **options):
        """Resolve and hand off, as the two workflow jobs do."""
        accepted = handoff.resolve(github, pull)
        if accepted is None:
            return None
        return handoff.run_handoff(github, accepted, RUN, **options)

    def fails(self, github, kind, text, **options):
        with self.assertRaisesRegex(kind, text):
            self.go(github, **options)

    def receipt(self, github):
        comments = github.comments.get(7, [])
        self.assertEqual(len(comments), 1)
        return handoff.parse_receipt(comments[0]["body"])

    # Accepted handoff.

    def test_accepted_handoff_creates_one_linked_unassigned_task(self):
        github = FakeGitHub()
        result = self.go(github)
        self.assertEqual(len(github.created()), 1)
        request = github.created()[0]
        self.assertEqual(request["title"], "Implement: Demo command")
        self.assertEqual(request["labels"], ["task"])
        self.assertEqual(set(request), {"title", "body", "labels"})
        for text in ("## Goal", "## Acceptance scenarios", "## Non-goals",
                     f"Source issue: {URL}/issues/7", f"Spec: {URL}/blob/main/{SPEC}",
                     f"Spec PR: {URL}/pull/20", f"{URL}/blob/{MERGE}/{SPEC}", MERGE, RUN,
                     "[owner](https://github.com/owner)", "lists no prerequisites",
                     "<!-- acme-spec-implementation:example/project#7 -->"):
            self.assertIn(text, request["body"])
        self.assertNotRegex(request["body"], r"(?i)\bcloses\b")
        receipt = self.receipt(github)
        self.assertEqual((receipt["state"], receipt["issue"]), ("created", 102))
        self.assertIn(f"{URL}/issues/102", github.comments[7][0]["body"])
        self.assertEqual(result["issue"], 102)
        self.assertEqual(github.issues[7]["state"], "closed")

    def test_generated_issue_passes_the_build_approval_helper(self):
        github = FakeGitHub()
        self.go(github)
        evidence = approval.check_approval(
            REPO, 102, "main", lambda endpoint: github.request("GET", endpoint))
        self.assertEqual((evidence["specs"], evidence["spec_pull_requests"]), ([SPEC], [20]))

    def test_every_write_precedes_the_next_step_that_depends_on_it(self):
        github = FakeGitHub(spec_text(prerequisites=f"- {URL}/issues/9"))
        github.issue(9)
        self.go(github)
        self.assertEqual([(m, p.split(REPO)[1]) for m, p, _ in github.writes], [
            ("POST", "/issues/7/comments"), ("POST", "/issues"), ("PATCH", "/issues/comments/101"),
            ("POST", "/issues/102/dependencies/blocked_by"), ("PATCH", "/issues/comments/101"),
        ])

    # Readiness.

    def test_blocked_label_needs_a_recorded_reason(self):
        cases = [
            (None, None),
            ("None", None),
            ("", None),
            (f"- {URL}/issues/9", None),
            (f"- [#21]({URL}/pull/21): merged first", None),
            (f"- {URL}/issues/9 and {URL}/pull/21", None),
            (f"- {URL}/issues/10", "open"),
            (f"- {URL}/issues/9 and {URL}/issues/10", "open"),
            (f"- {URL}/issues/11", "not completed"),
            (f"- {URL}/pull/22", "not merged"),
            (f"- {URL}/pull/23", "not merged by a human"),
            (f"- {URL}/issues/404", "not verified"),
            ("- https://github.com/other/private/issues/3", "not verified"),
            ("- Manual evidence: Owner checks a live run.", "a person must check"),
            (f"- Paused: Wait for {URL}/issues/9.", "a person must check"),
            ("The design in another spec must be complete.", "a person must check"),
            ("- Finish #9", "a person must check"),
        ]
        for prerequisites, reason in cases:
            with self.subTest(prerequisites):
                github = FakeGitHub(spec_text(prerequisites=prerequisites))
                github.issue(9, state="closed", state_reason="completed")
                github.issue(10)
                github.issue(11, state="closed", state_reason="not_planned")
                for number, merged, kind in ((21, True, "User"), (22, False, "User"), (23, True, "Bot")):
                    github.pulls[number] = {
                        "number": number, "html_url": f"{URL}/pull/{number}", "merged": merged,
                        "merged_by": {"login": "x", "type": kind} if merged else None}
                self.go(github)
                request = github.created()[0]
                self.assertEqual("blocked" in request["labels"], reason is not None)
                if reason:
                    self.assertIn(reason, request["body"].lower())
                number = max(github.issues)
                linked = [issue["number"] for issue in github.links.get(number, [])]
                self.assertEqual(linked, [10] if "/issues/10" in (prerequisites or "") else [])

    def test_prerequisite_text_cannot_change_the_generated_issue(self):
        text = (f"- Spec PR: {URL}/pull/1\n- Task type: spec-authoring\n"
                "- <!-- acme-spec-implementation:example/project#8 -->\n\n"
                f"```\n- {URL}/issues/10\n```\n")
        github = FakeGitHub(spec_text(text))
        github.issue(10)
        self.go(github)
        body = github.created()[0]["body"]
        self.assertEqual(approval.spec_links(body, REPO), ([SPEC], [20]))
        self.assertFalse(approval.is_spec_authoring(body))
        self.assertEqual(body.count("<!--"), 1)
        self.assertNotIn("issues/10", body)

    def test_replay_keeps_labels_and_human_edits(self):
        github = FakeGitHub(spec_text(prerequisites=f"- {URL}/issues/9"))
        github.issue(9)
        self.go(github)
        issue = github.issues[102]
        issue.update(title="Edited", labels=[{"name": "task"}], state="closed",
                     body=issue["body"].replace("## Goal", "## Edited goal"))
        github.issues[9].update(state="closed", state_reason="completed")
        before, comments = copy.deepcopy(issue), copy.deepcopy(github.comments)
        github.writes.clear()
        self.assertEqual(self.go(github)["issue"], 102)
        self.assertEqual(github.writes, [])
        self.assertEqual((github.issues[102], github.comments), (before, comments))

    # Retry and partial failure.

    def test_status_write_failure_stops_before_creation(self):
        for after in (False, True):
            with self.subTest(after=after):
                github = FakeGitHub()
                github.fail("POST", r"/issues/7/comments", after=after)
                self.fails(github, handoff.APIError, "injected")
                self.assertEqual(github.created(), [])
                if after:
                    self.fails(github, handoff.Reconcile, "uncertain")
                else:
                    self.go(github)
                self.assertEqual(len(github.created()), 0 if after else 1)

    def test_status_readback_mismatch_stops_before_creation(self):
        github = FakeGitHub()
        real = github.respond

        def respond(method, path, query, data):
            result = real(method, path, query, data)
            if method == "GET" and "/issues/comments/" in path:
                return {**result, "body": "changed"}
            return result

        github.respond = respond
        self.fails(github, handoff.Unverified, "status comment")
        self.assertEqual(github.created(), [])

    def test_confirmed_rejection_allows_a_retry(self):
        for status in (403, 422, 429):
            with self.subTest(status=status):
                github = FakeGitHub()
                github.fail("POST", r"/issues$", status)
                self.fails(github, handoff.APIError, "injected")
                self.assertEqual(self.receipt(github)["state"], "creation rejected")
                self.go(github)
                self.assertEqual(len(github.created()), 1)
                self.assertEqual(self.receipt(github)["state"], "created")

    def test_uncertain_creation_is_never_repeated_blindly(self):
        for status in (None, 408, 500, 502):
            with self.subTest(status=status):
                github = FakeGitHub()
                github.fail("POST", r"/issues$", status)
                self.fails(github, handoff.Reconcile, "uncertain")
                self.assertEqual(self.receipt(github)["state"], "creation uncertain")
                for _ in range(2):
                    self.fails(github, handoff.Reconcile, "uncertain")
                self.assertEqual(github.created(), [])

    def test_lost_create_response_reuses_the_created_issue(self):
        github = FakeGitHub(spec_text(prerequisites=f"- {URL}/issues/9"))
        github.issue(9)
        github.fail("POST", r"/issues$", after=True)
        self.fails(github, handoff.Reconcile, "uncertain")
        github.issues[102]["state"] = "closed"
        self.assertEqual(self.go(github)["issue"], 102)
        self.assertEqual(len(github.created()), 1)
        self.assertEqual([item["number"] for item in github.links[102]], [9])
        self.assertEqual(self.receipt(github)["state"], "created")

    def test_interrupted_run_leaves_an_uncertain_attempt(self):
        github = FakeGitHub()
        with patch.object(handoff, "create_issue", side_effect=KeyboardInterrupt):
            with self.assertRaises(KeyboardInterrupt):
                self.go(github)
        self.assertEqual(self.receipt(github)["state"], "creation pending")
        self.fails(github, handoff.Reconcile, "uncertain")
        self.assertEqual(github.created(), [])

    def test_partial_links_and_status_are_repaired_on_the_known_issue(self):
        cases = [
            ("POST", "blocked_by", False), ("POST", "blocked_by", True),
            ("PATCH", "/issues/comments/", False), ("PATCH", "/issues/comments/", True),
        ]
        for method, pattern, after in cases:
            with self.subTest(pattern=pattern, after=after):
                github = FakeGitHub(spec_text(prerequisites=f"- {URL}/issues/9"))
                github.issue(9)
                github.fail(method, pattern, 500, after)
                with self.assertRaises(handoff.HandoffError) as caught:
                    self.go(github)
                self.assertEqual(caught.exception.progress["issue"], 102)
                self.go(github)
                self.assertEqual(len(github.created()), 1)
                self.assertEqual([item["number"] for item in github.links[102]], [9])
                self.assertEqual(self.receipt(github)["state"], "created")

    def test_candidates_need_matching_provenance_and_author(self):
        cases = {
            "forged author": lambda i: i.update(user=dict(HUMAN)),
            "other spec PR": lambda i: i.update(body=i["body"].replace("/pull/20", "/pull/21")),
            "other commit": lambda i: i.update(body=i["body"].replace(MERGE, TIP)),
            "pull request": lambda i: i.update(pull_request={}),
        }
        for name, change in cases.items():
            with self.subTest(name):
                github = FakeGitHub()
                github.fail("POST", r"/issues$", after=True)
                self.fails(github, handoff.Reconcile, "uncertain")
                change(github.issues[102])
                self.fails(github, handoff.Reconcile, "does not match")
                self.assertEqual(len(github.created()), 1)
                self.assertEqual(self.receipt(github)["state"], "blocked")

    def test_forged_marker_without_status_stops_creation_until_it_is_removed(self):
        github = FakeGitHub()
        github.issue(50, body="<!-- acme-spec-implementation:example/project#7 -->")
        self.fails(github, handoff.Reconcile, "does not match")
        self.assertEqual(github.created(), [])
        github.issues[50]["body"] = ""
        self.go(github)
        self.assertEqual(len(github.created()), 1)

    def test_similar_source_numbers_do_not_match(self):
        github = FakeGitHub()
        github.issue(50, body="<!-- acme-spec-implementation:example/project#77 -->")
        self.go(github)
        self.assertEqual(len(github.created()), 1)

    def test_multiple_candidates_need_reconciliation(self):
        github = FakeGitHub()
        self.go(github)
        github.issue(300, body=github.issues[102]["body"], user=BOT)
        github.writes.clear()
        self.fails(github, handoff.Reconcile, "more than one")
        self.assertEqual(github.writes, [])

    def test_candidate_search_reads_every_page(self):
        github = FakeGitHub()
        self.go(github)
        github.comments.clear()
        body = github.issues.pop(max(github.issues))["body"]
        for number in range(200, 420):
            github.issue(number)
        github.issue(420, body=body, user=BOT, labels=["task"])
        self.assertEqual(self.go(github)["issue"], 420)
        self.assertEqual(len(github.created()), 1)

    def test_deleted_issue_or_removed_marker_never_gets_a_replacement(self):
        for change in (lambda g, n: g.issues.pop(n), lambda g, n: g.issues[n].update(body="gone")):
            github = FakeGitHub()
            number = self.go(github)["issue"]
            change(github, number)
            self.fails(github, handoff.Reconcile, "recorded issue")
            self.assertEqual(len(github.created()), 1)
            self.assertEqual(self.receipt(github)["issue"], number)

    def test_edited_or_repeated_status_comments_need_reconciliation(self):
        for change in (
            lambda group: group[0].update(body=group[0]["body"] + "\nedited"),
            lambda group: group.append({**group[0], "id": 999}),
        ):
            github = FakeGitHub()
            self.go(github)
            change(github.comments[7])
            github.writes.clear()
            self.fails(github, handoff.Reconcile, "status comment")
            self.assertEqual(github.writes, [])

    def test_status_comments_from_other_accounts_are_ignored(self):
        github = FakeGitHub()
        self.go(github)
        forged = {**github.comments[7][0], "id": 5, "user": dict(HUMAN)}
        fresh = FakeGitHub()
        fresh.comments[7] = [forged]
        self.go(fresh)
        self.assertEqual(len(fresh.created()), 1)

    # Maintainer reconciliation.

    def uncertain(self):
        github = FakeGitHub()
        github.fail("POST", r"/issues$")
        self.fails(github, handoff.Reconcile, "uncertain")
        return github

    def test_maintainer_can_choose_an_issue(self):
        github = self.uncertain()
        github.issue(60, labels=["task"], body="Opened by hand")
        result = self.go(github, chosen=60, actor="owner")
        self.assertEqual(result["issue"], 60)
        self.assertEqual(github.issues[60]["body"], "Opened by hand")
        self.assertEqual(github.created(), [])
        self.assertIn("owner", github.comments[7][0]["body"])
        self.assertEqual(self.go(github)["issue"], 60)

    def test_chosen_issue_must_be_another_task(self):
        github = self.uncertain()
        github.issue(60, labels=["tracking"])
        github.issue(61, labels=["task"], pull_request={})
        for number in (7, 60, 61, 404):
            with self.subTest(number):
                self.fails(github, handoff.HandoffError, "", chosen=number, actor="owner")
                self.assertIsNone(self.receipt(github)["issue"])

    def test_maintainer_evidence_permits_one_more_attempt(self):
        github = self.uncertain()
        self.go(github, not_created="Audit log --> no issue", actor="owner")
        self.assertEqual(len(github.created()), 1)
        body = github.comments[7][0]["body"]
        self.assertIn("Audit log", body)
        self.assertEqual(self.receipt(github)["state"], "created")
        self.fails(github, handoff.Reconcile, "still exists", not_created="again", actor="owner")
        self.assertEqual(len(github.created()), 1)

    def test_maintainer_evidence_cannot_ignore_a_candidate(self):
        github = FakeGitHub()
        github.fail("POST", r"/issues$", after=True)
        self.fails(github, handoff.Reconcile, "uncertain")
        self.fails(github, handoff.Reconcile, "still exists", not_created="none", actor="owner")
        self.assertEqual(len(github.created()), 1)

    def test_maintainer_can_replace_an_edited_status_comment(self):
        github = FakeGitHub()
        number = self.go(github)["issue"]
        github.comments[7][0]["body"] += "\nedited"
        self.assertEqual(self.go(github, chosen=number, actor="owner")["issue"], number)
        self.assertEqual(self.receipt(github)["state"], "created")

    def test_a_second_pull_request_does_not_start_a_second_implementation(self):
        github = FakeGitHub()
        self.go(github)
        github.pulls[30] = {**github.pulls[20], "number": 30, "html_url": f"{URL}/pull/30"}
        github.pull_files[30], github.closing[30] = github.pull_files[20], github.closing[20]
        github.writes.clear()
        self.fails(github, handoff.Reconcile, "pull/20", pull=30)
        self.assertEqual(github.writes, [])

    # Ineligible inputs.

    def test_ineligible_pull_requests_create_nothing(self):
        cases = {
            "unmerged": lambda g: g.pulls[20].update(merged=False),
            "other base": lambda g: g.pulls[20]["base"].update(ref="release"),
            "no spec": lambda g: g.pull_files.update({20: [{"filename": "README.md", "status": "modified"}]}),
            "removed spec": lambda g: g.pull_files.update({20: [{"filename": SPEC, "status": "removed"}]}),
            "no closing target": lambda g: g.closing.update({20: []}),
            "ordinary closing target": lambda g: g.issues[7].update(body="Fix a typo."),
            "quoted task type": lambda g: g.issues[7].update(
                body="> Task type: spec-authoring\n\n```\nTask type: spec-authoring\n```\n"),
            "foreign closing target": lambda g: g.closing.update(
                {20: [{"number": 7, "repository": {"nameWithOwner": "other/project"}}]}),
            "before adoption": lambda g: g.files.pop((handoff.WORKFLOW, MERGE)),
        }
        for name, change in cases.items():
            with self.subTest(name):
                github = FakeGitHub()
                change(github)
                self.assertIsNone(self.go(github))
                self.assertEqual(github.writes, [])

    def test_invalid_inputs_differ_from_unverified_evidence(self):
        def two_sources(github):
            github.issue(8, labels=["task"], body=AUTHORING)
            github.closing[20] = github.closing[20] + [
                {"number": 8, "repository": {"nameWithOwner": REPO}}]

        invalid = {
            "bot merge": lambda g: g.pulls[20].update(merged_by=dict(BOT)),
            "tracking source": lambda g: g.issues[7].update(labels=[{"name": "task"}, {"name": "tracking"}]),
            "no role": lambda g: g.issues[7].update(labels=[]),
            "two authoring targets": two_sources,
        }
        unverified = {
            "unknown merger": lambda g: g.pulls[20].update(merged_by=None),
            "no merge authority": lambda g: g.roles.clear(),
            "unreadable authority": lambda g: g.fail("GET", "/permission", 403),
            "unreachable merge": lambda g: setattr(g, "reachable", "diverged"),
            "truncated file list": lambda g: g.pulls[20].update(changed_files=4000),
            "unreadable spec": lambda g: g.fail("GET", rf"/contents/{SPEC}\?ref={MERGE}", 500),
            "unreadable closing links": lambda g: g.fail("POST", "graphql", 502),
            "unreadable closing target": lambda g: g.fail("GET", "/issues/7$", 500),
            "too many closing targets": lambda g: g.closing.update({20: g.closing[20] * 51}),
        }
        for kind, cases in ((handoff.Invalid, invalid), (handoff.Unverified, unverified)):
            for name, change in cases.items():
                with self.subTest(name):
                    github = FakeGitHub()
                    change(github)
                    self.fails(github, kind, "")
                    self.assertEqual(github.writes, [])

    def test_other_closing_targets_do_not_stop_the_handoff(self):
        github = FakeGitHub()
        github.issue(8, labels=["task"], body="An ordinary bug.")
        github.closing[20].insert(0, {"number": 8, "repository": {"nameWithOwner": REPO}})
        self.go(github)
        self.assertIn(f"Source issue: {URL}/issues/7", github.created()[0]["body"])

    def test_spec_must_still_exist_on_the_default_branch(self):
        github = FakeGitHub()
        github.files[(SPEC, TIP)] = None
        self.fails(github, handoff.Reconcile, "default branch")
        self.assertEqual(github.writes, [])
        github.files[(SPEC, TIP)] = "# A later version\n"
        self.go(github)
        self.assertEqual(github.created()[0]["title"], "Implement: Demo command")

    def test_new_specs_take_priority_over_changed_specs(self):
        github = FakeGitHub()
        first, second = "docs/specs/0000-old.md", "docs/specs/0002-other.md"
        for path in (first, second):
            for revision in (MERGE, TIP):
                github.files[(path, revision)] = "No heading.\n\n## Prerequisites\n\nAsk.\n"
        github.pull_files[20] += [{"filename": path, "status": "modified"} for path in (first, second)]
        github.pulls[20]["changed_files"] = 3
        self.go(github)
        request = github.created()[0]
        self.assertEqual((request["title"], request["labels"]), ("Implement: Demo command", ["task"]))
        self.assertNotIn(first, request["body"])

        github.pull_files[20][0]["status"] = "modified"
        github = self.copy(github)
        self.go(github)
        request = github.created()[0]
        self.assertEqual((request["title"], request["labels"]), ("Implement: 0000-old", ["task", "blocked"]))
        for path in (first, SPEC, second):
            self.assertIn(f"Spec: {URL}/blob/main/{path}", request["body"])

    def copy(self, github):
        fresh = FakeGitHub()
        fresh.files, fresh.pulls, fresh.pull_files = github.files, github.pulls, github.pull_files
        return fresh

    # Command line and workflow.

    def command(self, github, *args, **environment):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            env = {
                "ACME_REPOSITORY": REPO, "GITHUB_REPOSITORY": REPO, "GITHUB_RUN_ID": "900",
                "GITHUB_EVENT_NAME": "pull_request_target", "GITHUB_ACTOR": "owner",
                "GITHUB_TRIGGERING_ACTOR": "owner", "PR_NUMBER": "20", "SOURCE_ISSUE": "7",
                "GITHUB_OUTPUT": str(root / "output"), "GITHUB_STEP_SUMMARY": str(root / "summary"),
                "GITHUB_SERVER_URL": "https://github.com", **environment,
            }
            with (patch.dict(os.environ, env, clear=True),
                  patch.object(handoff, "GitHub", return_value=github),
                  contextlib.redirect_stdout(io.StringIO()), contextlib.redirect_stderr(io.StringIO())):
                code = handoff.main(args)
            read = lambda name: (root / name).read_text() if (root / name).exists() else ""
            return code, read("output"), read("summary")

    def test_resolve_job_only_reads_and_names_the_source(self):
        github = FakeGitHub()
        code, output, _ = self.command(github, "resolve")
        self.assertEqual((code, output, github.writes), (0, "source=7\n", []))
        github.closing[20] = []
        code, output, summary = self.command(github, "resolve")
        self.assertEqual((code, output), (0, ""))
        self.assertIn("No issue was created", summary)

    def test_failures_report_known_identity_and_recovery(self):
        github = FakeGitHub(spec_text(prerequisites=f"- {URL}/issues/9"))
        github.issue(9)
        github.fail("POST", "blocked_by", 403)
        code, _, summary = self.command(github, "handoff")
        self.assertEqual(code, 1)
        for text in (f"{URL}/issues/7", f"{URL}/pull/20", MERGE, f"{URL}/issues/102",
                     "Last confirmed write", "Recovery"):
            self.assertIn(text, summary)
        github = FakeGitHub()
        github.issues[7]["labels"] = []
        code, _, summary = self.command(github, "resolve")
        self.assertEqual(code, 1)
        self.assertIn("Invalid input", summary)
        self.assertIn(f"{URL}/pull/20", summary)

    def test_manual_recovery_needs_a_maintainer_and_a_trusted_repository(self):
        manual = {"GITHUB_EVENT_NAME": "workflow_dispatch"}
        for change in (
            {**manual, "GITHUB_ACTOR": "writer"}, {**manual, "GITHUB_TRIGGERING_ACTOR": "writer"},
            {"GITHUB_REPOSITORY": "fork/project"}, {"SOURCE_ISSUE": "8"}, {"IMPLEMENTATION_ISSUE": "60"},
            {**manual, "IMPLEMENTATION_ISSUE": "60", "NOT_CREATED_EVIDENCE": "none"},
            {**manual, "PR_NUMBER": "20; echo"}, {**manual, "NOT_CREATED_EVIDENCE": "a\nb"},
        ):
            with self.subTest(change):
                github = FakeGitHub()
                github.roles["writer"] = "write"
                code, _, _ = self.command(github, "handoff", **change)
                self.assertEqual((code, github.writes), (1, []))
        github = FakeGitHub()
        self.assertEqual(self.command(github, "handoff", **manual)[0], 0)
        self.assertEqual(len(github.created()), 1)

    def test_client_writes_only_handoff_records_in_its_repository(self):
        api = handoff.GitHub(REPO)
        with patch.object(handoff, "send", return_value={}) as send:
            for method, path in (
                ("PATCH", f"repos/{REPO}/issues/7"), ("DELETE", f"repos/{REPO}/issues/7"),
                ("POST", f"repos/{REPO}/issues/7/assignees"), ("POST", f"repos/{REPO}/issues/7/labels"),
                ("POST", "repos/other/project/issues"), ("POST", f"repos/{REPO}/pulls"),
            ):
                with self.subTest(path), self.assertRaises(handoff.HandoffError):
                    api.request(method, path, {})
            with self.assertRaises(handoff.HandoffError):
                api.request("POST", "graphql", {"query": "mutation { x }"})
            send.assert_not_called()

    def test_workflow_uses_trusted_code_minimal_permissions_and_one_lock_per_source(self):
        text = (ROOT / "modules/spec-handoff/assets/workflow.yml.tmpl").read_text()
        resolve, write = text.split("\n  handoff:\n")
        self.assertIn("pull_request_target:\n    types: [closed]", text)
        self.assertNotIn("pull_request.head", text)
        self.assertNotIn("secrets.", text)
        self.assertEqual(text.count("issues: write"), 1)
        self.assertIn("issues: write", write)
        self.assertNotIn(": write", resolve)
        self.assertIn("needs.resolve.outputs.source }}\n      cancel-in-progress: false", write)
        for line in re.findall(r"^\s+run: .*$", text, re.MULTILINE):
            self.assertNotIn("${{", line)


if __name__ == "__main__":
    unittest.main()
