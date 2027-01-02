import copy
import importlib.util
import io
import json
import os
import subprocess
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

SCRIPT = Path(__file__).resolve().parent.parent / "modules/build-cloud/assets/check-build-approval.py"
SPEC = importlib.util.spec_from_file_location("build_approval", SCRIPT)
approval = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(approval)

REPOSITORY = "owner/acme"
SPEC_PATH = "docs/specs/0010-coordinator.md"
BODY = (
    "## Spec and approval\n"
    "- [Spec PR: owner/acme#44](https://github.com/owner/acme/pull/44).\n"
    "- [Contract](https://github.com/owner/acme/blob/main/"
    "docs/specs/0010-coordinator.md).\n"
)
def closing_pulls(*nodes, next_cursor=None):
    return {
        "data": {
            "repository": {
                "issue": {
                    "closedByPullRequestsReferences": {
                        "nodes": list(nodes),
                        "pageInfo": {
                            "hasNextPage": next_cursor is not None,
                            "endCursor": next_cursor,
                        },
                    }
                }
            }
        }
    }


def linked_pull(number, state):
    return {
        "number": number,
        "state": state,
        "repository": {"nameWithOwner": REPOSITORY},
    }


def blocked_issue(number, state):
    return {
        "number": number,
        "state": state,
        "repository": {"full_name": REPOSITORY},
    }


class ApprovalTests(unittest.TestCase):
    def setUp(self):
        self.responses = {
            "repos/owner/acme/issues/42": {
                "number": 42,
                "state": "open",
                "body": BODY,
                "labels": [{"name": "task"}],
                "assignees": [],
                "issue_dependencies_summary": {"total_blocked_by": 0},
            },
            "repos/owner/acme/contents/docs/specs/0010-coordinator.md?ref=main": {
                "type": "file",
                "path": SPEC_PATH,
                "sha": "a" * 40,
            },
            "repos/owner/acme/pulls/44": {
                "number": 44,
                "state": "closed",
                "merged": True,
                "base": {"ref": "main", "repo": {"full_name": REPOSITORY}},
            },
            "repos/owner/acme/pulls/44/files?per_page=100&page=1": [
                {"filename": SPEC_PATH, "status": "added"}
            ],
        }
        self.graphql_responses = [closing_pulls()]
        self.api_calls = []

    def api(self, endpoint):
        self.api_calls.append(endpoint)
        if endpoint.startswith("graphql:"):
            result = (
                self.graphql_responses.pop(0)
                if self.graphql_responses
                else closing_pulls()
            )
        elif endpoint in self.responses:
            result = self.responses[endpoint]
        elif "dependencies/blocked_by?" in endpoint:
            result = self.responses.get("blocked_by", [])
        else:
            raise KeyError(endpoint)
        if isinstance(result, Exception):
            raise result
        return copy.deepcopy(result)

    def set_blockers(self, blockers, total):
        self.responses["blocked_by"] = blockers
        self.responses["repos/owner/acme/issues/42"]["issue_dependencies_summary"] = {
            "total_blocked_by": total
        }

    def check(self):
        return approval.check_approval(REPOSITORY, 42, "main", self.api)

    def test_accepts_merged_pr_even_when_its_state_is_closed(self):
        result = self.check()
        self.assertEqual(result["task_type"], "implementation")
        self.assertEqual(result["specs"], [SPEC_PATH])
        self.assertEqual(result["spec_pull_requests"], [44])

    def test_rejects_blocked_label_and_assigned_issue(self):
        issue = self.responses["repos/owner/acme/issues/42"]
        issue["labels"] = [{"name": "Blocked"}]
        with self.assertRaisesRegex(ValueError, "label blocked"):
            self.check()

        issue["labels"] = [{"name": "task"}]
        issue["assignees"] = [{"login": "builder"}]
        with self.assertRaisesRegex(ValueError, "assigned to @builder"):
            self.check()

    def test_rejects_open_blocked_by_issue_and_accepts_closed_blocker(self):
        self.set_blockers([blocked_issue(17, "open")], 1)
        with self.assertRaisesRegex(ValueError, "blocked by open issue owner/acme#17"):
            self.check()

        self.set_blockers([blocked_issue(17, "closed")], 1)
        self.assertEqual(self.check()["task_type"], "implementation")

    def test_rejects_open_linked_pull_request_but_accepts_closed_ones(self):
        self.graphql_responses = [closing_pulls(linked_pull(48, "OPEN"))]
        with self.assertRaisesRegex(ValueError, "owner/acme#48 closes this issue"):
            self.check()

        self.graphql_responses = [
            closing_pulls(linked_pull(48, "CLOSED"), linked_pull(49, "MERGED"))
        ]
        self.assertEqual(self.check()["task_type"], "implementation")

    def test_reads_manual_and_keyword_pull_request_links(self):
        self.check()
        query = next(call for call in self.api_calls if call.startswith("graphql:"))
        self.assertIn("closedByPullRequestsReferences(", query)
        # These arguments, when true, omit one type of link.
        self.assertNotIn("userLinkedOnly", query)
        self.assertNotIn("excludeUserLinked", query)

    def test_rejects_blockers_that_github_does_not_list(self):
        for listed, total in (
            ([], 1),
            ([blocked_issue(17, "closed")], 2),
            ([blocked_issue(17, "closed")], 0),
        ):
            with self.subTest(listed=len(listed), total=total):
                self.set_blockers(listed, total)
                with self.assertRaisesRegex(ValueError, "blocked-by"):
                    self.check()

    def test_names_a_visible_open_blocker_when_another_is_hidden(self):
        self.set_blockers([blocked_issue(17, "open")], 2)
        with self.assertRaisesRegex(ValueError, "blocked by open issue owner/acme#17"):
            self.check()

    def test_rejects_missing_or_malformed_dependency_summary(self):
        issue = self.responses["repos/owner/acme/issues/42"]
        for summary in (
            None,
            [],
            {},
            {"total_blocked_by": None},
            {"total_blocked_by": "0"},
            {"total_blocked_by": False},
            {"total_blocked_by": -1},
        ):
            with self.subTest(summary=summary):
                issue["issue_dependencies_summary"] = summary
                with self.assertRaisesRegex(ValueError, "blocked-by"):
                    self.check()
        issue.pop("issue_dependencies_summary")
        with self.assertRaisesRegex(ValueError, "blocked-by"):
            self.check()

    def test_closed_blockers_and_unlinked_pull_requests_do_not_fail(self):
        self.set_blockers([blocked_issue(17, "closed")], 1)
        self.assertEqual(self.check()["task_type"], "implementation")
        self.assertIn("unlinked pull requests", approval.CHECK_LIMITATIONS)

    def test_rejects_missing_or_malformed_work_evidence(self):
        issue = self.responses["repos/owner/acme/issues/42"]
        issue.pop("assignees")
        with self.assertRaisesRegex(ValueError, "assignee metadata"):
            self.check()
        issue["assignees"] = None
        with self.assertRaisesRegex(ValueError, "assignee metadata"):
            self.check()
        issue["assignees"] = [{"login": ""}]
        with self.assertRaisesRegex(ValueError, "assignee metadata"):
            self.check()
        issue["assignees"] = []

        for blockers in (
            None,
            {"number": 17, "state": "open"},
            [blocked_issue(17, "open") | {"state": None}],
            [blocked_issue(17, "unknown")],
            [{"number": 17, "state": "open"}],
        ):
            with self.subTest(blockers=blockers):
                self.responses["blocked_by"] = blockers
                with self.assertRaisesRegex(ValueError, "blocked-by"):
                    self.check()
        self.responses["blocked_by"] = []

        self.graphql_responses = [
            {"errors": [{"message": "denied"}], "data": closing_pulls()["data"]}
        ]
        with self.assertRaisesRegex(ValueError, "linked pull request"):
            self.check()
        self.graphql_responses = [{"data": {}}]
        with self.assertRaisesRegex(ValueError, "linked pull request"):
            self.check()
        for node in (
            None,
            {},
            linked_pull(0, "OPEN"),
            linked_pull(48, "UNKNOWN"),
            linked_pull(48, "OPEN") | {"repository": None},
        ):
            with self.subTest(node=node):
                self.graphql_responses = [closing_pulls(node)]
                with self.assertRaisesRegex(ValueError, "linked pull request"):
                    self.check()
        self.graphql_responses = [closing_pulls(next_cursor="same")] * 2
        with self.assertRaisesRegex(ValueError, "linked pull request"):
            self.check()

    def test_paginates_blocked_by_issues_and_closing_references(self):
        self.responses["repos/owner/acme/issues/42/dependencies/blocked_by?per_page=100&page=1"] = [
            blocked_issue(number, "closed") for number in range(1, 101)
        ]
        self.responses["repos/owner/acme/issues/42/dependencies/blocked_by?per_page=100&page=2"] = [
            blocked_issue(101, "closed")
        ]
        self.responses["repos/owner/acme/issues/42"]["issue_dependencies_summary"] = {
            "total_blocked_by": 101
        }
        self.graphql_responses = [
            closing_pulls(linked_pull(48, "CLOSED"), next_cursor="next-page"),
            closing_pulls(linked_pull(49, "OPEN")),
        ]
        with self.assertRaisesRegex(ValueError, "owner/acme#49 closes this issue"):
            self.check()
        self.assertIn(
            "repos/owner/acme/issues/42/dependencies/blocked_by?per_page=100&page=2",
            self.api_calls,
        )
        self.assertEqual(
            sum(endpoint.startswith("graphql:") for endpoint in self.api_calls), 2
        )

    def test_accepts_spec_free_task_without_needs_spec(self):
        self.responses = {
            "repos/owner/acme/issues/42": {
                "number": 42,
                "state": "open",
                "body": "## Goal\nFix parser crash.\n## Acceptance scenarios\nAdd regression test.\n## Non-goals\nNo schema changes.\n",
                "labels": [{"name": "bug"}, {"name": "task"}],
                "assignees": [],
                "issue_dependencies_summary": {"total_blocked_by": 0},
            }
        }
        result = self.check()
        self.assertEqual(result["task_type"], "implementation")
        self.assertEqual(result["specs"], [])
        self.assertEqual(result["spec_pull_requests"], [])
        self.responses["repos/owner/acme/issues/42"]["labels"] = []
        self.assertEqual(self.check()["specs"], [])

    def test_rejects_every_task_type_with_needs_spec_label(self):
        issue = self.responses["repos/owner/acme/issues/42"]
        for labels in (
            [{"name": "task"}, {"name": "needs-spec"}],
            [{"name": "task"}, {"name": "Needs-Spec"}],
        ):
            for body in (
                "## Goal\nFix bug.\n", BODY, "Task type: spec-authoring",
                "Task type: spec-authoring\nSpec: https://github.com/owner/acme/"
                "blob/main/docs/specs/not-written.md",
            ):
                with self.subTest(labels=labels, body=body):
                    issue["labels"] = labels
                    issue["body"] = body
                    with self.assertRaises(ValueError) as error:
                        self.check()
                    self.assertEqual(
                        str(error.exception),
                        "Issue has label needs-spec. Settle the design gate and "
                        "remove needs-spec before build approval. For a correctly "
                        "classified spec-authoring issue, remove needs-spec from "
                        "the authoring issue; keep it on the source issue until "
                        "its design is settled.",
                    )

    def test_rejects_invalid_or_missing_labels_for_implementation_issue(self):
        issue = self.responses["repos/owner/acme/issues/42"]
        for labels in (
            None,
            "task",
            ["task"],
            [{}],
            [{"name": None}],
            [{"name": ""}],
            [{"name": " "}],
        ):
            with self.subTest(labels=labels):
                issue["labels"] = labels
                with self.assertRaisesRegex(ValueError, "labels"):
                    self.check()
        issue.pop("labels")
        with self.assertRaisesRegex(ValueError, "labels"):
            self.check()

    def test_rejects_explicit_spec_pr_without_linked_spec(self):
        self.responses["repos/owner/acme/issues/42"]["body"] = (
            "## Spec and approval\n"
            "Spec PR: https://github.com/owner/acme/pull/44\n"
        )
        with self.assertRaisesRegex(ValueError, "Explicit Spec PR requires a linked spec"):
            self.check()

    def test_authoring_accepts_an_absent_prospective_spec_without_reading_it(self):
        self.responses = {
            "repos/owner/acme/issues/42": {
                "body": (
                    "Task type: spec-authoring\n"
                    "Spec: https://github.com/owner/acme/blob/main/"
                    "docs/specs/not-written.md"
                ),
                "labels": [{"name": "task"}],
                "assignees": [],
                "issue_dependencies_summary": {"total_blocked_by": 0},
            }
        }
        for labels in (
            [{"name": "task"}],
            [{"name": "task"}, {"name": "documentation"}],
        ):
            with self.subTest(labels=labels):
                self.responses["repos/owner/acme/issues/42"]["labels"] = labels
                result = self.check()
                self.assertEqual(result["task_type"], "spec-authoring")
                self.assertEqual(result["scope"], "spec-authoring")
                self.assertNotIn("specs", result)
                self.assertNotIn("spec_pull_requests", result)
        self.assertFalse(any("/contents/" in call for call in self.api_calls))
        self.responses["repos/owner/acme/issues/42"]["body"] = (
            "Task type: spec-authoring"
        )
        self.assertEqual(self.check()["scope"], "spec-authoring")

    def test_authoring_still_rejects_blocked_or_assigned_issue(self):
        self.responses["repos/owner/acme/issues/42"].update(
            body="Task type: spec-authoring", labels=[{"name": "task"}]
        )
        self.responses["repos/owner/acme/issues/42"]["assignees"] = [
            {"login": "builder"}
        ]
        with self.assertRaisesRegex(ValueError, "assigned to @builder"):
            self.check()

        self.responses["repos/owner/acme/issues/42"]["assignees"] = []
        self.responses["repos/owner/acme/issues/42"]["labels"] = [
            {"name": "task"},
            {"name": "blocked"},
        ]
        with self.assertRaisesRegex(ValueError, "label blocked"):
            self.check()

    def test_authoring_requires_valid_task_role_metadata(self):
        issue = self.responses["repos/owner/acme/issues/42"]
        issue["body"] = "Task type: spec-authoring"
        for labels in (
            None, "task", [], ["task"], [{"name": "tracking"}],
            [{"name": "task"}, {"name": "tracking"}],
            [{"name": "task"}, {}], [{"name": "task"}, {"name": None}],
            [{"name": "task"}, {"name": ""}],
            [{"name": "task"}, {"name": " "}],
        ):
            with self.subTest(labels=labels):
                issue["labels"] = labels
                with self.assertRaisesRegex(ValueError, "role|labels"):
                    self.check()
        issue.pop("labels")
        with self.assertRaisesRegex(ValueError, "labels"):
            self.check()

    def test_authoring_preserves_native_blocker_and_linked_pr_checks(self):
        self.responses["repos/owner/acme/issues/42"].update(
            body="Task type: spec-authoring", labels=[{"name": "task"}]
        )
        self.set_blockers([blocked_issue(17, "open")], 1)
        with self.assertRaisesRegex(ValueError, "blocked by open issue owner/acme#17"):
            self.check()

        self.set_blockers([blocked_issue(17, "closed")], 1)
        self.graphql_responses = [closing_pulls(linked_pull(48, "OPEN"))]
        with self.assertRaisesRegex(ValueError, "owner/acme#48 closes this issue"):
            self.check()

        self.graphql_responses = [closing_pulls(linked_pull(48, "MERGED"))]
        self.assertEqual(self.check()["task_type"], "spec-authoring")

    def test_authoring_rejects_explicit_spec_pr_even_if_merged(self):
        issue = self.responses["repos/owner/acme/issues/42"]
        issue.update(body="Task type: spec-authoring\n" + BODY, labels=[{"name": "task"}])
        with self.assertRaisesRegex(ValueError, "Spec PR|spec PR"):
            self.check()

    def test_rejects_invalid_or_conflicting_task_type_fields(self):
        issue = self.responses["repos/owner/acme/issues/42"]
        issue["labels"] = [{"name": "task"}]
        for marker in (
            "Task type: implementation",
            "Task type: spec-authoring\nTask type: implementation",
            "Task type: spec-authoring\nTask type: spec-authoring",
            "task type: spec-authoring",
            " Task type: spec-authoring",
            "Task type: spec-authoring ",
            "Task type: spec-authoring and implementation",
        ):
            with self.subTest(marker=marker):
                issue["body"] = marker + "\n" + BODY
                with self.assertRaisesRegex(ValueError, "Task type"):
                    self.check()

    def test_title_labels_and_marker_examples_do_not_exempt_needs_spec(self):
        issue = self.responses["repos/owner/acme/issues/42"]
        issue.update(title="[spec] Write a spec", labels=[{"name": "needs-spec"}])
        for body in (
            "", "> Task type: spec-authoring", "    Task type: spec-authoring",
            "```\nTask type: spec-authoring\n```",
            "~~~text\nTask type: spec-authoring\n~~~",
            "````markdown\n```\nTask type: spec-authoring\n````",
            "Use `Task type: spec-authoring` to request documentation.",
        ):
            with self.subTest(body=body):
                issue["body"] = body
                with self.assertRaisesRegex(ValueError, "needs-spec"):
                    self.check()

    def test_lazy_quoted_markers_do_not_exempt_needs_spec(self):
        issue = self.responses["repos/owner/acme/issues/42"]
        issue["labels"] = [{"name": "task"}, {"name": "needs-spec"}]
        for body in (
            "> Example marker:\nTask type: spec-authoring",
            "> Example marker:\ncontinued example\nTask type: spec-authoring",
            "   > Example marker:\nTask type: spec-authoring",
            "> > Example marker:\nTask type: spec-authoring",
            "> ```markdown\n> Example marker:\n> ```\nTask type: spec-authoring",
            "> ~~~markdown\n> Task type: spec-authoring\n> ~~~",
            "> Example:\n```text\n\nTask type: spec-authoring\n```",
        ):
            with self.subTest(body=body):
                issue["body"] = body
                with self.assertRaisesRegex(ValueError, "needs-spec"):
                    self.check()

    def test_authoring_accepts_top_level_marker_after_quote_blank_line(self):
        issue = self.responses["repos/owner/acme/issues/42"]
        issue["labels"] = [{"name": "task"}]
        for quote in (
            "> Example marker:\nTask type: spec-authoring",
            "> > Example marker:\nTask type: spec-authoring",
            "> ```markdown\n> Task type: spec-authoring\n> ```",
        ):
            for blank in ("", "   "):
                with self.subTest(quote=quote, blank=blank):
                    issue["body"] = quote + "\n" + blank + "\nTask type: spec-authoring"
                    self.assertEqual(self.check()["scope"], "spec-authoring")

    def test_authoring_accepts_marker_after_top_level_fence_ends_quote(self):
        issue = self.responses["repos/owner/acme/issues/42"]
        issue["labels"] = [{"name": "task"}]
        for fence in ("```", "~~~"):
            with self.subTest(fence=fence):
                issue["body"] = (
                    f"> Example:\n{fence}text\nTask type: spec-authoring\n"
                    f"{fence}\nTask type: spec-authoring"
                )
                self.assertEqual(self.check()["scope"], "spec-authoring")

    def test_authoring_cli_reports_scope_not_merged_spec_approval(self):
        self.responses["repos/owner/acme/issues/42"].update(
            body="Task type: spec-authoring", labels=[{"name": "task"}]
        )
        with tempfile.TemporaryDirectory() as directory:
            output = Path(directory) / "output"
            summary = Path(directory) / "summary"
            env = {
                "GITHUB_REPOSITORY": REPOSITORY, "ISSUE_NUMBER": "42",
                "DEFAULT_BRANCH": "main", "GITHUB_OUTPUT": str(output),
                "GITHUB_STEP_SUMMARY": str(summary),
            }
            stdout = io.StringIO()
            with patch.dict(os.environ, env), patch.object(
                approval, "github_api", side_effect=self.api
            ), patch("sys.stdout", stdout):
                self.assertEqual(approval.main(), 0)
                self.assertEqual(approval.main([
                    "--repository", REPOSITORY, "--issue", "42",
                    "--default-branch", "main",
                ]), 0)
            values = dict(line.split("=", 1) for line in output.read_text().splitlines())
            self.assertEqual(values["approved"], "true")
            self.assertEqual(json.loads(values["evidence"])["scope"], "spec-authoring")
            for text in (summary.read_text(), stdout.getvalue()):
                self.assertIn("spec-authoring", text)
                self.assertIn("listed behavioral tests", text)
                self.assertIn("unprivileged PR CI", text)
                self.assertNotIn("Build approval verified", text)
                self.assertNotIn("Verified merged spec PRs", text)
                self.assertIn("does not authorize implementation", text)

    def test_rejects_unmerged_and_unknown_merge_evidence(self):
        for metadata in (
            {"state": "open", "merged": False},
            {"state": "closed", "merged": False},
            {"state": "closed", "merged": None},
            {"state": "closed"},
            {"state": "closed", "merged": "true"},
        ):
            with self.subTest(metadata=metadata):
                pull = self.responses["repos/owner/acme/pulls/44"]
                pull.pop("merged", None)
                pull.update(metadata)
                with self.assertRaisesRegex(ValueError, "merge"):
                    self.check()

    def test_preserves_main_only_spec_links(self):
        self.responses["repos/owner/acme/issues/42"]["body"] = (
            "[Bootstrap spec](https://github.com/owner/acme/blob/main/"
            "docs/specs/0010-coordinator.md)"
        )
        del self.responses["repos/owner/acme/pulls/44"]
        result = self.check()
        self.assertEqual(result["specs"], [SPEC_PATH])
        self.assertEqual(result["spec_pull_requests"], [])

    def test_checks_draft_revision_links_against_main(self):
        self.responses["repos/owner/acme/issues/42"]["body"] = BODY.replace(
            "/blob/main/", "/blob/237a51670c7a5fbe369f380aa132a6f9921984fa/"
        )
        self.assertEqual(self.check()["specs"], [SPEC_PATH])

    def test_rejects_wrong_repository_or_base_branch(self):
        for base in (
            {"ref": "feature", "repo": {"full_name": REPOSITORY}},
            {"ref": "main", "repo": {"full_name": "other/acme"}},
            {},
        ):
            with self.subTest(base=base):
                self.responses["repos/owner/acme/pulls/44"]["base"] = base
                with self.assertRaisesRegex(ValueError, "base"):
                    self.check()

    def test_requires_the_spec_pr_to_change_the_linked_spec(self):
        for files in (
            [{"filename": "README.md", "status": "modified"}],
            [{"filename": SPEC_PATH, "status": "removed"}],
            [],
        ):
            with self.subTest(files=files):
                self.responses[
                    "repos/owner/acme/pulls/44/files?per_page=100&page=1"
                ] = files
                with self.assertRaisesRegex(ValueError, "linked spec"):
                    self.check()

    def test_reads_all_pages_of_spec_pr_files(self):
        self.responses["repos/owner/acme/pulls/44/files?per_page=100&page=1"] = [
            {"filename": f"src/file-{number}.rs", "status": "modified"}
            for number in range(100)
        ]
        self.responses["repos/owner/acme/pulls/44/files?per_page=100&page=2"] = [
            {"filename": SPEC_PATH, "status": "modified"}
        ]
        self.assertEqual(self.check()["spec_pull_requests"], [44])

    def test_rejects_missing_or_unreadable_evidence(self):
        for endpoint in (
            "repos/owner/acme/issues/42",
            "repos/owner/acme/contents/docs/specs/0010-coordinator.md?ref=main",
            "repos/owner/acme/pulls/44",
        ):
            with self.subTest(endpoint=endpoint):
                original = self.responses[endpoint]
                self.responses[endpoint] = ValueError("GitHub API unavailable")
                with self.assertRaisesRegex(ValueError, "unavailable"):
                    self.check()
                self.responses[endpoint] = original

    def test_rejects_foreign_missing_or_unsafe_spec_links(self):
        for body in (
            BODY.replace("/owner/acme/", "/other/acme/"),
            BODY.replace("docs/specs/0010-coordinator.md", "README.md"),
            BODY.replace(
                "docs/specs/0010-coordinator.md", "docs/specs/../coordinator.md"
            ),
            "https://github.com/owner/acme/blob/main/docs/specs/../coordinator.md",
        ):
            with self.subTest(body=body):
                self.responses["repos/owner/acme/issues/42"]["body"] = body
                with self.assertRaises(ValueError):
                    self.check()

    def test_rejects_foreign_explicit_spec_pr(self):
        self.responses["repos/owner/acme/issues/42"]["body"] = BODY.replace(
            "github.com/owner/acme/pull/44", "github.com/other/acme/pull/44"
        )
        with self.assertRaisesRegex(ValueError, "repository"):
            self.check()

    def test_does_not_treat_an_unrelated_pr_as_spec_approval(self):
        self.responses["repos/owner/acme/issues/42"]["body"] = (
            BODY + "\nPrevious implementation: https://github.com/owner/acme/pull/48\n"
        )
        self.assertEqual(self.check()["spec_pull_requests"], [44])

    def test_does_not_treat_prose_about_spec_prs_as_an_approval_link(self):
        self.responses["repos/owner/acme/issues/42"]["body"] = BODY + (
            "\nThe old run thought the spec PR was closed without merging.\n"
            "Check spec PR merge metadata, not the closed state.\n"
        )
        self.assertEqual(self.check()["spec_pull_requests"], [44])

    def test_rejects_an_explicit_spec_pr_label_without_a_valid_link(self):
        self.responses["repos/owner/acme/issues/42"]["body"] = BODY.replace(
            "https://github.com/owner/acme/pull/44", "not-a-pull-request"
        )
        with self.assertRaisesRegex(ValueError, "explicit spec PR"):
            self.check()

    def test_rejects_malformed_base_metadata_with_a_useful_reason(self):
        for base in ("main", {"ref": "main", "repo": "owner/acme"}):
            with self.subTest(base=base):
                self.responses["repos/owner/acme/pulls/44"]["base"] = base
                with self.assertRaisesRegex(ValueError, "base"):
                    self.check()

    def test_rejects_directory_or_wrong_path_instead_of_spec_file(self):
        endpoint = "repos/owner/acme/contents/docs/specs/0010-coordinator.md?ref=main"
        for value in (
            {"type": "dir", "path": SPEC_PATH},
            {"type": "file", "path": "README.md"},
            None,
        ):
            with self.subTest(value=value):
                self.responses[endpoint] = value
                with self.assertRaisesRegex(ValueError, "spec"):
                    self.check()

    def test_cli_emits_approval_only_after_success(self):
        with tempfile.TemporaryDirectory() as directory:
            output = Path(directory) / "output"
            summary = Path(directory) / "summary"
            env = {
                "GITHUB_REPOSITORY": REPOSITORY,
                "ISSUE_NUMBER": "42",
                "DEFAULT_BRANCH": "main",
                "GITHUB_OUTPUT": str(output),
                "GITHUB_STEP_SUMMARY": str(summary),
            }
            with patch.dict(os.environ, env), patch.object(
                approval, "github_api", side_effect=self.api
            ):
                self.assertEqual(approval.main(), 0)
            values = dict(line.split("=", 1) for line in output.read_text().splitlines())
            self.assertEqual(values["approved"], "true")
            self.assertEqual(json.loads(values["evidence"])["spec_pull_requests"], [44])
            text = summary.read_text()
            self.assertIn("#44", text)
            self.assertIn("no blocked label, assignee", text)
            for limitation in (
                "spec coverage",
                "manual evidence",
                "unlinked pull requests",
                "blockers named only in text",
            ):
                self.assertIn(limitation, text)

    def test_cli_fails_without_emitting_approval_on_api_error(self):
        with tempfile.TemporaryDirectory() as directory:
            output = Path(directory) / "output"
            summary = Path(directory) / "summary"
            env = {
                "GITHUB_REPOSITORY": REPOSITORY,
                "ISSUE_NUMBER": "42",
                "DEFAULT_BRANCH": "main",
                "GITHUB_OUTPUT": str(output),
                "GITHUB_STEP_SUMMARY": str(summary),
            }
            with patch.dict(os.environ, env), patch.object(
                approval, "github_api", side_effect=ValueError("GitHub API unavailable")
            ):
                self.assertEqual(approval.main(), 1)
            self.assertFalse(output.exists())
            self.assertIn("GitHub API unavailable", summary.read_text())

    def test_preflight_checks_explicit_target_without_actions_writes(self):
        with tempfile.TemporaryDirectory() as directory:
            output = Path(directory) / "output"
            summary = Path(directory) / "summary"
            env = {
                "GITHUB_REPOSITORY": "other/repository",
                "ISSUE_NUMBER": "99",
                "DEFAULT_BRANCH": "other-branch",
                "GITHUB_OUTPUT": str(output),
                "GITHUB_STEP_SUMMARY": str(summary),
            }
            stdout = io.StringIO()
            with patch.dict(os.environ, env), patch.object(
                approval, "github_api", side_effect=self.api
            ), patch("sys.stdout", stdout):
                result = approval.main([
                    "--repository", REPOSITORY,
                    "--issue", "42",
                    "--default-branch", "main",
                ])
            self.assertEqual(result, 0)
            self.assertIn(SPEC_PATH, stdout.getvalue())
            self.assertIn("#44", stdout.getvalue())
            self.assertIn("unlinked pull requests", stdout.getvalue())
            self.assertIn("blockers named only in text", stdout.getvalue())
            self.assertFalse(output.exists())
            self.assertFalse(summary.exists())

    def test_cli_reports_spec_free_task_clearly(self):
        self.responses = {
            "repos/owner/acme/issues/42": {
                "number": 42,
                "state": "open",
                "body": "## Goal\nFix bug.\n",
                "labels": [{"name": "bug"}, {"name": "task"}],
                "assignees": [],
                "issue_dependencies_summary": {"total_blocked_by": 0},
            }
        }
        with tempfile.TemporaryDirectory() as directory:
            output = Path(directory) / "output"
            summary = Path(directory) / "summary"
            env = {
                "GITHUB_REPOSITORY": REPOSITORY,
                "ISSUE_NUMBER": "42",
                "DEFAULT_BRANCH": "main",
                "GITHUB_OUTPUT": str(output),
                "GITHUB_STEP_SUMMARY": str(summary),
            }
            stdout = io.StringIO()
            with patch.dict(os.environ, env), patch.object(
                approval, "github_api", side_effect=self.api
            ), patch("sys.stdout", stdout):
                self.assertEqual(approval.main(), 0)
                self.assertEqual(
                    approval.main([
                        "--repository", REPOSITORY,
                        "--issue", "42",
                        "--default-branch", "main",
                    ]),
                    0,
                )
            values = dict(line.split("=", 1) for line in output.read_text().splitlines())
            self.assertEqual(values["approved"], "true")
            evidence = json.loads(values["evidence"])
            self.assertEqual(evidence["task_type"], "implementation")
            self.assertEqual(evidence["specs"], [])
            self.assertEqual(evidence["spec_pull_requests"], [])
            for text in (summary.read_text(), stdout.getvalue()):
                self.assertIn("none linked (no `needs-spec` label)", text)
                self.assertNotIn("main-only spec", text)

    def test_preflight_fails_closed_without_actions_environment(self):
        for body, labels, pull, reason in (
            (
                f"Spec: `{SPEC_PATH}`\nSpec PR: https://github.com/owner/acme/pull/44",
                [{"name": "task"}],
                {"merged": True},
                "bare path",
            ),
            (BODY, [{"name": "task"}, {"name": "needs-spec"}], {"merged": True}, "needs-spec"),
            (BODY, [{"name": "task"}], {"merged": False}, "no verified merge"),
            (BODY, [{"name": "task"}], ValueError("GitHub API unavailable"), "GitHub API unavailable"),
        ):
            with self.subTest(body=body, labels=labels, pull=pull):
                self.responses["repos/owner/acme/issues/42"]["body"] = body
                self.responses["repos/owner/acme/issues/42"]["labels"] = labels
                if isinstance(pull, Exception):
                    self.responses["repos/owner/acme/pulls/44"] = pull
                else:
                    self.responses["repos/owner/acme/pulls/44"].update(pull)
                stderr = io.StringIO()
                with patch.dict(os.environ, {}, clear=True), patch.object(
                    approval, "github_api", side_effect=self.api
                ), patch("sys.stderr", stderr):
                    result = approval.main([
                        "--repository", REPOSITORY,
                        "--issue", "42",
                        "--default-branch", "main",
                    ])
                self.assertEqual(result, 1)
                self.assertIn("blocked", stderr.getvalue().lower())
                self.assertIn(reason, stderr.getvalue())

    def test_bare_spec_path_error_explains_the_required_link_format(self):
        self.responses["repos/owner/acme/issues/42"]["body"] = (
            f"Spec: `{SPEC_PATH}`\n"
            "Spec PR: https://github.com/owner/acme/pull/44\n"
        )
        with self.assertRaises(ValueError) as error:
            self.check()
        self.assertIn("https://github.com/owner/acme/blob/", str(error.exception))
        self.assertIn("bare path", str(error.exception).lower())

    @patch.object(subprocess, "run")
    def test_graphql_api_posts_the_query(self, run):
        run.return_value = subprocess.CompletedProcess(
            args=["gh"], returncode=0, stdout='{"data": {}}', stderr=""
        )
        self.assertEqual(
            approval.github_api("graphql:query { repository { name } }"),
            {"data": {}},
        )
        run.assert_called_once_with(
            [
                "gh",
                "api",
                "graphql",
                "-f",
                "query=query { repository { name } }",
            ],
            capture_output=True,
            text=True,
            check=True,
            timeout=30,
        )

    @patch.object(subprocess, "run")
    def test_api_errors_are_reported_without_subprocess_stderr(self, run):
        run.side_effect = subprocess.CalledProcessError(
            1, ["gh"], stderr="private diagnostic"
        )
        with self.assertRaises(ValueError) as error:
            approval.github_api("repos/owner/acme/pulls/44")
        self.assertNotIn("private diagnostic", str(error.exception))


if __name__ == "__main__":
    unittest.main()
