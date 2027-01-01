"""Test the spec issue check and the "blocked by" links."""

import contextlib
import copy
import importlib.util
import io
import os
import re
import subprocess
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

ROOT = Path(__file__).resolve().parent.parent
MODULE = importlib.util.spec_from_file_location(
    "spec_issues", ROOT / "modules/spec-issues/assets/spec-issues.py"
)
tool = importlib.util.module_from_spec(MODULE)
MODULE.loader.exec_module(tool)

REPO = "example/project"
URL = f"https://github.com/{REPO}"
SPEC = "docs/specs/0001-demo.md"


def spec_text(issue=f"{URL}/issues/5", prerequisites=None):
    line = f"Implementation issue: {issue}\n\n" if issue is not None else ""
    section = f"## Prerequisites\n\n{prerequisites}\n\n" if prerequisites is not None else ""
    return f"# Demo\n\n{line}{section}## Goal\n\nDeliver it.\n"


class FakeGitHub:
    def __init__(self):
        self.issues, self.links, self.requests, self.failures = {}, {}, [], []
        self.issue(5)

    def issue(self, number, state="open", repository=REPO, **fields):
        self.issues[(repository, number)] = {
            "id": 1000 + number, "number": number, "state": state,
            "labels": [],
            "html_url": f"https://github.com/{repository}/issues/{number}", **fields}

    def fail(self, method, pattern, status, after=False):
        self.failures.append([method, pattern, status, after])

    def send(self, method, endpoint, data):
        self.requests.append((method, endpoint, data))
        failure = next((item for item in self.failures
                        if item[0] == method and re.search(item[1], endpoint)), None)
        if failure:
            self.failures.remove(failure)
            if not failure[3]:
                raise tool.APIError("injected failure", failure[2])
        result = self.answer(method, endpoint, data)
        if failure:
            raise tool.APIError("injected failure", failure[2])
        return result

    def answer(self, method, endpoint, data):
        match = re.fullmatch(
            r"repos/([^/]+/[^/]+)/issues/(\d+)(/dependencies/blocked_by|/labels/needs-spec)?(\?.*)?",
            endpoint)
        key = (match[1], int(match[2]))
        if key not in self.issues:
            raise tool.APIError("missing", 404)
        linked = self.links.setdefault(key, [])
        if method == "DELETE":
            labels = self.issues[key]["labels"]
            if not any(label["name"] == "needs-spec" for label in labels):
                raise tool.APIError("missing label", 404)
            self.issues[key]["labels"] = [label for label in labels if label["name"] != "needs-spec"]
            return self.issues[key]["labels"]
        if method == "POST":
            if data["issue_id"] in linked:
                raise tool.APIError("already linked", 422)
            linked.append(data["issue_id"])
            return {}
        if not match[3]:
            return copy.deepcopy(self.issues[key])
        page = int(re.search(r"[?&]page=(\d+)", match[4])[1])
        return [{"id": item} for item in linked][(page - 1) * 100:page * 100]

    @property
    def writes(self):
        return [item for item in self.requests if item[0] != "GET"]


class RepositoryTest(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.root = Path(temporary.name)
        self.git("init", "-q")
        self.commit({"README.md": "base\n"})

    def git(self, *args):
        return subprocess.run(
            ["git", "-c", "user.name=t", "-c", "user.email=t@example.com",
             "-c", "commit.gpgsign=false", *args],
            cwd=self.root, check=True, capture_output=True, text=True).stdout.strip()

    def commit(self, files):
        for path, text in files.items():
            target = self.root / path
            if text is None:
                target.unlink()
            else:
                target.parent.mkdir(parents=True, exist_ok=True)
                target.write_text(text)
        self.git("add", "-A")
        self.git("commit", "-qm", "change")
        return self.git("rev-parse", "HEAD")

    def command(self, name, github, base="HEAD^1", outside_tools=None):
        output, summary = io.StringIO(), self.root / "summary.md"
        summary.unlink(missing_ok=True)
        previous = Path.cwd()
        os.chdir(self.root)
        try:
            with (patch.object(tool, "send", github.send), contextlib.redirect_stdout(output),
                  patch.dict(os.environ, {"GITHUB_STEP_SUMMARY": str(summary), "GITHUB_ACTIONS": "true"})):
                arguments = [name, "--repository", REPO, "--base", base]
                if outside_tools is not None:
                    arguments += ["--outside-tools", tool.json.dumps(outside_tools)]
                code = tool.main(arguments)
        finally:
            os.chdir(previous)
        return code, output.getvalue() + (summary.read_text() if summary.exists() else "")

    def add(self, text, github=None):
        self.commit({SPEC: text})
        return self.command("check", github or FakeGitHub())


class SpecIssuesTest(RepositoryTest):
    # The PR check.

    def test_new_spec_with_an_open_issue_passes(self):
        for value in (f"{URL}/issues/5", f"[#5]({URL}/issues/5)", f"<{URL}/issues/5>.",
                      f"\n{URL}/issues/5", f"{URL}/issues/5#issuecomment-1"):
            with self.subTest(value=value):
                github = FakeGitHub()
                code, output = self.add(spec_text(value), github)
                self.assertEqual(code, 0, output)
                self.assertIn(f"{URL}/issues/5", output)
                self.assertEqual(github.writes, [])
                self.commit({SPEC: None})

    def test_accepted_forms_of_the_line(self):
        for line in (f"**Implementation issue:** {URL}/issues/5", f"- implementation issue: {URL}/issues/5",
                     f"**Implementation issue: {URL}/issues/5**",
                     f"Implementation issues: {URL}/issues/5, {URL}/issues/6",
                     f"Implementation issues:\n\n- {URL}/issues/5\n- {URL}/issues/6"):
            with self.subTest(line=line):
                github = FakeGitHub()
                github.issue(6)
                code, output = self.add(f"# Demo\n\n{line}\n", github)
                self.assertEqual(code, 0, output)
                self.assertEqual("issues/6" in output, "issues/6" in line)
                self.commit({SPEC: None})

    def test_bad_declarations_fail(self):
        cases = {
            "no line": (spec_text(None), "Add a line"),
            "no link": (spec_text("to do"), "full link"),
            "number only": (spec_text("#5"), "full link"),
            "none without a reason": (spec_text("none"), "reason"),
            "punctuation is no reason": (spec_text("None."), "reason"),
            "missing issue": (spec_text(f"{URL}/issues/404"), "does not exist"),
            "closed issue": (spec_text(f"{URL}/issues/8"), "is closed"),
            "pull request": (spec_text(f"{URL}/issues/9"), "is a pull request"),
            "pull request link": (spec_text(f"{URL}/pull/9"), "full link"),
            "other repository": (spec_text("https://github.com/other/project/issues/5"), "another repository"),
            "one bad issue of two": (spec_text(f"{URL}/issues/5, {URL}/issues/404"), "does not exist"),
            "comment only": (f"# Demo\n\n<!-- Implementation issue: {URL}/issues/5 -->\n", "Add a line"),
            "code only": (f"# Demo\n\n```\nImplementation issue: {URL}/issues/5\n```\n", "Add a line"),
        }
        for name, (text, message) in cases.items():
            with self.subTest(name):
                github = FakeGitHub()
                github.issue(8, "closed")
                github.issue(9, pull_request={})
                code, output = self.add(text, github)
                self.assertEqual(code, 1, output)
                self.assertIn(message, output)
                self.assertIn(SPEC, output)
                self.commit({SPEC: None})

    def test_decision_only_spec_gives_a_reason(self):
        for value in ("none, this records a decision", "None (the code exists)", "none: \nno code changes"):
            with self.subTest(value=value):
                github = FakeGitHub()
                code, output = self.add(spec_text(value), github)
                self.assertEqual((code, github.requests), (0, []), output)
                self.commit({SPEC: None})

    def test_edited_spec_can_keep_a_closed_issue_with_a_warning(self):
        github = FakeGitHub()
        github.issue(5, "closed")
        self.commit({SPEC: spec_text()})
        self.commit({SPEC: spec_text() + "Fix a typo.\n"})
        code, output = self.command("check", github)
        self.assertEqual(code, 0, output)
        self.assertIn("::warning::", output)
        self.assertIn("If this edit adds work", output)

        self.commit({SPEC: None, "docs/specs/0002-new-name.md": spec_text() + "Fix a typo.\n"})
        code, output = self.command("check", github)
        self.assertEqual(code, 0, output)

    def test_edited_spec_without_the_line_fails(self):
        self.commit({SPEC: spec_text(None)})
        self.commit({SPEC: spec_text(None) + "More.\n"})
        self.assertEqual(self.command("check", FakeGitHub())[0], 1)

    def test_other_changes_need_no_issue(self):
        self.commit({SPEC: spec_text(None), "docs/specs/README.md": "Index\n"})
        for files in ({"src/main.rs": "code"}, {"docs/specs/README.md": "Edited\n"},
                      {"docs/specs/image.svg": "<svg/>"}, {SPEC: None}):
            with self.subTest(files=files):
                self.commit(files)
                github = FakeGitHub()
                code, output = self.command("check", github)
                self.assertEqual((code, github.requests), (0, []), output)
                self.assertIn("No spec changed", output)

    def test_every_changed_spec_is_reported(self):
        self.commit({SPEC: spec_text(None), "docs/specs/area/a b\u00e9.md": spec_text(None),
                     "docs/specs/0003-ok.md": spec_text()})
        code, output = self.command("check", FakeGitHub())
        self.assertEqual((code, output.count("::error::")), (1, 2), output)

    def test_check_compares_with_the_merge_base(self):
        start = self.git("rev-parse", "HEAD")
        main = self.commit({"docs/specs/0009-main.md": spec_text(None)})
        self.git("checkout", "-q", "--detach", start)
        self.commit({SPEC: spec_text()})
        code, output = self.command("check", FakeGitHub(), main)
        self.assertEqual(code, 0, output)

    def test_unreadable_evidence_fails_and_says_so(self):
        for status in (403, 500, None):
            with self.subTest(status=status):
                github = FakeGitHub()
                github.fail("GET", "/issues/5$", status)
                code, output = self.add(spec_text(), github)
                self.assertEqual(code, 1)
                self.assertIn("Cannot read", output)
                self.commit({SPEC: None})
        code, output = self.command("check", FakeGitHub(), "0" * 40)
        self.assertEqual(code, 1)
        self.assertIn("Cannot compare", output)

    def test_check_lists_the_links_that_the_merge_adds(self):
        github = FakeGitHub()
        github.issue(7)
        github.issue(8, "closed")
        code, output = self.add(spec_text(
            prerequisites=f"- {URL}/issues/7\n- {URL}/issues/8\n- Owner approves the sample."), github)
        self.assertEqual((code, github.writes), (0, []), output)
        self.assertIn(f"{URL}/issues/5 will be blocked by {URL}/issues/7", output)
        self.assertNotIn("blocked by " + URL + "/issues/8", output)
        self.assertIn("1 prerequisite has no issue link", output)

    def test_prerequisite_links_must_exist(self):
        github = FakeGitHub()
        github.issue(9, pull_request={})
        for link, code, message in (
            (f"{URL}/issues/404", 1, "does not exist"),
            (f"{URL}/issues/9", 0, "Link the issue"),
            (f"{URL}/pull/9", 0, "Link the issue"),
            ("https://github.com/other/private/issues/3", 0, "another repository"),
        ):
            with self.subTest(link=link):
                actual, output = self.add(spec_text(prerequisites=f"- {link}"), github)
                self.assertEqual(actual, code, output)
                self.assertIn(message, output)
                self.commit({SPEC: None})

    def test_spec_text_cannot_write_workflow_commands(self):
        text = spec_text(prerequisites="- x\n::error::forged\n##[error]forged <b>")
        code, output = self.add(text)
        self.assertEqual(code, 0, output)
        self.assertNotIn("forged", output)

    # Links after the merge.

    def link(self, github, prerequisites, issue=f"{URL}/issues/5"):
        self.commit({SPEC: None} if (self.root / SPEC).exists() else {"other.md": prerequisites})
        self.commit({SPEC: spec_text(issue, prerequisites)})
        return self.command("link", github)

    def test_link_adds_only_open_missing_blockers(self):
        github = FakeGitHub()
        github.issue(7)
        github.issue(8, "closed")
        github.issue(9, pull_request={})
        text = (f"- [#7]({URL}/issues/7) and {URL}/issues/7\n1. {URL}/issues/8\n- {URL}/pull/9\n"
                f"- {URL}/issues/5\n- https://github.com/other/project/issues/3\n- The owner approves it.\n")
        code, output = self.link(github, text)
        self.assertEqual(code, 0, output)
        write = ("POST", f"repos/{REPO}/issues/5/dependencies/blocked_by", {"issue_id": 1007})
        self.assertEqual(github.writes, [write])
        code, output = self.command("link", github)
        self.assertEqual((code, github.writes), (0, [write]), output)

    def test_link_reads_only_the_prerequisites_sections(self):
        github = FakeGitHub()
        for number in (7, 8, 10, 11, 12):
            github.issue(number)
        self.commit({SPEC: spec_text() + (
            f"\nSee {URL}/issues/8.\n\n## PREREQUISITES ##\n\nFinish {URL}/issues/7 first.\n\n"
            f"### Later\n\n- {URL}/issues/12\n\n```\n{URL}/issues/10\n```\n\n## Risks\n\n{URL}/issues/11\n")})
        code, output = self.command("link", github)
        self.assertEqual(code, 0, output)
        self.assertEqual(github.links[(REPO, 5)], [1007, 1012])

    def test_link_updates_every_open_implementation_issue(self):
        github = FakeGitHub()
        github.issue(6)
        github.issue(7)
        github.issue(8, "closed")
        issues = ", ".join(f"{URL}/issues/{number}" for number in (5, 6, 8))
        code, output = self.link(github, f"- {URL}/issues/7\n- {URL}/issues/6", issues)
        self.assertEqual(code, 0, output)
        # One implementation issue of the spec does not block another.
        self.assertEqual([github.links.get((REPO, number), []) for number in (5, 6, 8)], [[1007], [1007], []])

    def test_link_reads_all_existing_links(self):
        github = FakeGitHub()
        github.issue(7)
        github.links[(REPO, 5)] = [*range(1, 101), 1007]
        self.assertEqual(self.link(github, f"- {URL}/issues/7")[0], 0)
        self.assertEqual(github.writes, [])

    def test_link_failure_is_visible_and_a_rerun_repairs_it(self):
        github = FakeGitHub()
        github.issue(7)
        github.issue(8)
        github.fail("POST", "blocked_by", 403)
        code, output = self.link(github, f"- {URL}/issues/7\n- {URL}/issues/8")
        self.assertEqual(code, 1)
        self.assertIn("::error::", output)
        self.assertIn("run this job again", output)
        self.assertEqual(github.links[(REPO, 5)], [1008])
        self.assertEqual(self.command("link", github)[0], 0)
        self.assertEqual(github.links[(REPO, 5)], [1008, 1007])

    def test_lost_response_is_not_a_failure_if_the_link_exists(self):
        github = FakeGitHub()
        github.issue(7)
        github.fail("POST", "blocked_by", None, after=True)
        self.assertEqual(self.link(github, f"- {URL}/issues/7")[0], 0)
        self.assertEqual(len(github.writes), 1)

    def test_link_ignores_specs_without_an_issue(self):
        for issue in (None, "none, a decision"):
            with self.subTest(issue=issue):
                github = FakeGitHub()
                github.issue(7)
                code, output = self.link(github, f"- {URL}/issues/7", issue)
                self.assertEqual(github.writes, [])
                self.assertEqual(code, 0 if issue else 1, output)

    def test_client_rejects_unrelated_writes(self):
        api = tool.GitHub(REPO)
        with patch.object(tool, "send") as send:
            for method, endpoint in (("POST", f"repos/{REPO}/issues"), ("PATCH", f"repos/{REPO}/issues/5"),
                                     ("DELETE", f"repos/{REPO}/issues/5/dependencies/blocked_by/7"),
                                     ("POST", "repos/other/project/issues/5/dependencies/blocked_by"),
                                     ("POST", f"repos/{REPO}/issues/5/comments")):
                with self.subTest(method=method, endpoint=endpoint), self.assertRaises(tool.SpecError):
                    api.request(method, endpoint, {})
            send.assert_not_called()

    # Labels after the merge.

    def labeled_github(self):
        github = FakeGitHub()
        github.issue(5, labels=[{"name": "needs-spec"}, {"name": "blocked"}])
        return github

    def assert_label(self, github, number=5, present=True):
        self.assertEqual(
            any(label["name"] == "needs-spec" for label in github.issues[(REPO, number)]["labels"]),
            present)

    def test_first_spec_links_before_removing_only_needs_spec_and_reruns_cleanly(self):
        github = self.labeled_github()
        github.issue(7)
        code, output = self.link(github, f"- {URL}/issues/7")
        self.assertEqual(code, 0, output)
        self.assertEqual(github.writes, [
            ("POST", f"repos/{REPO}/issues/5/dependencies/blocked_by", {"issue_id": 1007}),
            ("DELETE", f"repos/{REPO}/issues/5/labels/needs-spec", None),
        ])
        self.assertEqual(github.issues[(REPO, 5)]["labels"], [{"name": "blocked"}])
        github.requests.clear()
        code, output = self.command("link", github)
        self.assertEqual((code, github.writes), (0, []), output)

    def test_check_plans_removal_without_writes(self):
        github = self.labeled_github()
        code, output = self.add(spec_text(), github)
        self.assertEqual((code, github.writes), (0, []), output)
        self.assertIn(f"{URL}/issues/5 will lose needs-spec", output)
        self.assert_label(github)

    def test_later_edit_or_rename_preserves_a_readded_label(self):
        github = self.labeled_github()
        self.commit({SPEC: spec_text()})
        self.commit({SPEC: spec_text() + "Correction.\n"})
        for command in ("check", "link"):
            code, output = self.command(command, github)
            self.assertEqual((code, github.writes), (0, []), output)
            self.assertNotIn("will lose needs-spec", output)
            self.assert_label(github)
        self.commit({SPEC: None, "docs/specs/renamed.md": spec_text() + "Correction.\n"})
        self.assertEqual(self.command("link", github)[0], 0)
        self.assertEqual(github.writes, [])
        self.assert_label(github)

    def test_issue_named_by_any_previous_spec_is_not_new(self):
        github = self.labeled_github()
        self.commit({"docs/specs/old.md": spec_text()})
        self.commit({"docs/specs/old.md": None, SPEC: spec_text() + "Different.\n"})
        code, output = self.command("link", github)
        self.assertEqual((code, github.writes), (0, []), output)
        self.assert_label(github)

    def test_amendment_removes_only_the_newly_named_issue_label(self):
        github = self.labeled_github()
        github.issue(6, labels=[{"name": "needs-spec"}])
        self.commit({SPEC: spec_text()})
        self.commit({SPEC: spec_text(f"{URL}/issues/5, {URL}/issues/6")})
        code, output = self.command("link", github)
        self.assertEqual(code, 0, output)
        self.assertEqual(github.writes, [("DELETE", f"repos/{REPO}/issues/6/labels/needs-spec", None)])
        self.assert_label(github)
        self.assert_label(github, 6, False)

    def test_missing_label_needs_no_write_or_repository_label_lookup(self):
        github = FakeGitHub()
        code, output = self.link(github, "")
        self.assertEqual((code, github.writes), (0, []), output)
        self.assertTrue(all("/issues/" in endpoint for _, endpoint, _ in github.requests))

    def test_closed_and_unnamed_issues_keep_the_label(self):
        github = self.labeled_github()
        github.issue(6, "closed", labels=[{"name": "needs-spec"}])
        code, output = self.link(github, f"- {URL}/issues/5", f"{URL}/issues/6")
        self.assertEqual((code, github.writes), (0, []), output)
        self.assert_label(github)
        self.assert_label(github, 6)

    def test_failed_link_preserves_label_until_rerun(self):
        github = self.labeled_github()
        github.issue(7)
        github.fail("POST", "blocked_by", 403)
        code, output = self.link(github, f"- {URL}/issues/7")
        self.assertEqual(code, 1, output)
        self.assert_label(github)
        self.assertFalse(any(method == "DELETE" for method, _, _ in github.writes))
        code, output = self.command("link", github)
        self.assertEqual(code, 0, output)
        self.assert_label(github, present=False)

    def test_every_changed_spec_links_before_any_label_removal(self):
        github = self.labeled_github()
        github.issue(7)
        github.fail("POST", "blocked_by", 403)
        self.commit({SPEC: spec_text(), "docs/specs/second.md": spec_text(prerequisites=f"- {URL}/issues/7")})
        code, output = self.command("link", github)
        self.assertEqual(code, 1, output)
        self.assert_label(github)
        self.assertFalse(any(method == "DELETE" for method, _, _ in github.writes))

    def test_successful_issue_can_clear_its_label_when_another_link_fails(self):
        github = self.labeled_github()
        github.issue(6, labels=[{"name": "needs-spec"}])
        github.issue(7)
        github.fail("POST", "/issues/5/dependencies", 403)
        code, output = self.link(github, f"- {URL}/issues/7", f"{URL}/issues/5, {URL}/issues/6")
        self.assertEqual(code, 1, output)
        self.assert_label(github)
        self.assert_label(github, 6, False)

    def test_duplicate_targets_remove_the_label_once(self):
        github = self.labeled_github()
        github.issue(7)
        self.commit({SPEC: spec_text(), "docs/specs/second.md": spec_text(prerequisites=f"- {URL}/issues/7")})
        code, output = self.command("link", github)
        self.assertEqual(code, 0, output)
        self.assertEqual([method for method, _, _ in github.writes], ["POST", "DELETE"])

    def test_unreadable_prerequisite_preserves_label(self):
        github = self.labeled_github()
        code, output = self.link(github, f"- {URL}/issues/404")
        self.assertEqual((code, github.writes), (1, []), output)
        self.assert_label(github)

    def test_lost_label_response_and_concurrent_removal_are_successful(self):
        for status, after in ((None, True), (404, True)):
            with self.subTest(status=status):
                github = self.labeled_github()
                github.fail("DELETE", "/labels/needs-spec$", status, after=after)
                code, output = self.link(github, "")
                self.assertEqual(code, 0, output)
                self.assert_label(github, present=False)
                self.assertEqual(len(github.writes), 1)

    def test_failed_label_removal_is_visible_and_retryable(self):
        github = self.labeled_github()
        github.fail("DELETE", "/labels/needs-spec$", 403)
        code, output = self.link(github, "")
        self.assertEqual(code, 1, output)
        self.assertIn("run this job again", output)
        self.assert_label(github)
        self.assertEqual(self.command("link", github)[0], 0)
        self.assert_label(github, present=False)

    def test_fresh_label_read_failure_or_incomplete_data_fails_without_writes(self):
        for failure in ("unreadable", "incomplete"):
            with self.subTest(failure=failure):
                github = self.labeled_github()
                if failure == "incomplete":
                    del github.issues[(REPO, 5)]["labels"]
                else:
                    original = github.send

                    def send(method, endpoint, data):
                        if method == "GET" and endpoint.endswith("/issues/5") and github.requests:
                            raise tool.APIError("injected label read failure", 403)
                        return original(method, endpoint, data)

                    github.send = send
                code, output = self.link(github, "")
                self.assertEqual((code, github.writes), (1, []), output)
                self.assertIn("::error::", output)

    def test_unreadable_previous_spec_fails_before_writes(self):
        github = self.labeled_github()
        self.commit({"docs/specs/old.md": spec_text()})
        self.commit({SPEC: spec_text(prerequisites=f"- {URL}/issues/7")})
        original = tool.git

        def git(*args):
            if args == ("show", "HEAD^1:docs/specs/old.md"):
                raise tool.SpecError("Cannot read previous spec")
            return original(*args)

        with patch.object(tool, "git", git):
            code, output = self.command("link", github)
        self.assertEqual((code, github.requests), (1, []), output)
        self.assert_label(github)

    def test_previous_scan_uses_only_visible_local_declarations(self):
        github = self.labeled_github()
        self.commit({
            "docs/specs/README.md": spec_text(),
            "docs/specs/old.md": (
                "No declaration.\n\n```\n" + spec_text() + "```\n\n<!--\n" + spec_text() + "-->\n"
                + spec_text("https://github.com/other/project/issues/5")
                + spec_text(f"none, this was delivered by {URL}/issues/5")
                + f"\nMention {URL}/issues/5.\n"),
        })
        self.commit({SPEC: spec_text()})
        code, output = self.command("link", github)
        self.assertEqual(code, 0, output)
        self.assert_label(github, present=False)

    def test_client_can_delete_only_needs_spec_from_eligible_issues(self):
        api = tool.GitHub(REPO)
        api.label_targets = {5}
        with patch.object(tool, "send") as send:
            for method, endpoint in (
                ("DELETE", f"repos/{REPO}/issues/5/labels/blocked"),
                ("DELETE", f"repos/{REPO}/issues/6/labels/needs-spec"),
                ("DELETE", "repos/other/project/issues/5/labels/needs-spec"),
                ("DELETE", f"repos/{REPO}/issues/5/labels"),
                ("POST", f"repos/{REPO}/issues/5/labels"),
                ("PUT", f"repos/{REPO}/issues/5/labels"),
            ):
                with self.subTest(endpoint=endpoint), self.assertRaises(tool.SpecError):
                    api.request(method, endpoint)
            send.assert_not_called()
            api.request("DELETE", f"repos/{REPO}/issues/5/labels/needs-spec")
            send.assert_called_once()

    # Workflow and documentation.

    def test_workflow_separates_reads_from_writes(self):
        text = (ROOT / "modules/spec-issues/assets/workflow.yml.tmpl").read_text()
        check, link = text.split("\n  link:\n")
        self.assertIn("  pull_request:\n", check)
        self.assertNotIn("pull_request_target", text)
        self.assertNotIn("write", check)
        self.assertEqual(re.findall(r"\w[\w-]*: write", link), ["issues: write"])
        self.assertIn("github.event_name == 'push'", link)
        self.assertEqual(text.count("persist-credentials: false"), 2)
        self.assertNotIn("secrets.", text)
        # Keep the logic in the script, not in the workflow.
        commands = re.findall(r"run: (.*)", text)
        self.assertEqual(len(commands), 2)
        for command in commands:
            self.assertRegex(command, r"^python3 -B \.github/acme/spec-issues\.py (?:check|link) ")
        # A path filter on the PR event leaves a required check pending.
        self.assertNotIn("paths:", text.split("  push:")[0])

    def test_readme_example_passes_the_check(self):
        section = (ROOT / "README.md").read_text().split("### Spec issues\n")[1].split("\n## Shared ")[0]
        example = re.search(r"```markdown\n(.*?)```", section, re.DOTALL)[1].replace("OWNER/REPO", REPO)
        github = FakeGitHub()
        github.issue(12)
        code, output = self.add("# Demo\n\n" + example, github)
        self.assertEqual(code, 0, output)
        self.assertIn("will be blocked by", output)


class OutsideToolsTest(RepositoryTest):
    ENTRY = '- Python: claim "Acceptance 1"; pin `.python-version`; test `tests/behavior.py`; check "Spec tool evidence"'

    def setUp(self):
        super().setUp()
        self.commit({".python-version": "3.12\n", "tests/behavior.py": "raise AssertionError('must not run')\n"})

    def check(self, section="", issue=f"{URL}/issues/5", github=None, names=None):
        self.commit({SPEC: spec_text(issue) + section})
        return self.command("check", github or FakeGitHub(), outside_tools=[] if names is None else names)

    def test_new_spec_requires_section_but_none_is_exempt(self):
        code, output = self.check()
        self.assertEqual(code, 1, output)
        self.assertIn("Add an Outside tools section", output)
        code, output = self.check(issue="none, decision only")
        self.assertEqual(code, 0, output)
        self.assertNotIn("Outside tools", output)

    def test_decision_record_checks_present_sections(self):
        for section in ("## Outside tools\ninvalid\n",
                        "## Outside tools\n" + self.ENTRY.replace("`.python-version`", "`missing`") + "\n"):
            code, output = self.check(section, issue="none, decision only")
            self.assertEqual(code, 1, output)
        code, output = self.check(
            '## Outside tools\n- GitHub: claim "Events"; untested, live-only, requires live delivery\n',
            issue="none, decision only")
        self.assertEqual(code, 0, output)
        self.assertIn("entry 1 is unverified, live-only", output)

    def test_edits_require_section_only_for_new_open_issue_in_same_spec(self):
        github = FakeGitHub()
        github.issue(6)
        github.issue(7, "closed")
        self.commit({SPEC: spec_text(), "docs/specs/other.md": spec_text(f"{URL}/issues/6")})
        for issue, expected in ((f"{URL}/issues/5", 0), (f"{URL}/issues/5, {URL}/issues/7", 0),
                                (f"{URL}/issues/5, {URL}/issues/6", 1)):
            with self.subTest(issue=issue):
                self.commit({SPEC: spec_text(issue) + "Edit.\n"})
                code, output = self.command("check", github, outside_tools=[])
                self.assertEqual(code, expected, output)
                self.assertIn("Add an Outside tools section", output)
                self.assertEqual("::error::" in output, expected == 1)
                self.commit({SPEC: spec_text()})

    def test_renamed_spec_uses_old_declaration(self):
        self.commit({SPEC: spec_text()})
        renamed = "docs/specs/renamed.md"
        self.commit({SPEC: None, renamed: spec_text() + "Correction.\n"})
        code, output = self.command("check", FakeGitHub(), outside_tools=[])
        self.assertEqual(code, 0, output)
        self.assertIn("::warning::", output)
        self.commit({renamed: spec_text(f"{URL}/issues/6")})
        github = FakeGitHub()
        github.issue(6)
        self.assertEqual(self.command("check", github, outside_tools=[])[0], 1)

    def test_valid_entries_and_native_pin_pass_without_execution(self):
        self.commit({"tests/second.py": "raise RuntimeError('must not run')\n"})
        section = ("## Outside tools\n\n" + self.ENTRY.replace(
            "`tests/behavior.py`", "`tests/behavior.py`, `tests/second.py`") + "\n"
            + self.ENTRY.replace("Acceptance 1", "Another claim").replace("Spec tool evidence", "Other evidence") + "\n")
        with patch.object(tool.subprocess, "run", wraps=tool.subprocess.run) as run:
            code, output = self.check(section, names=["Python"])
        self.assertEqual(code, 0, output)
        self.assertNotIn("::warning::", output)
        self.assertTrue(all(call.args[0][0] == "git" for call in run.call_args_list))
        self.assertNotIn("must not run", output)

    def test_invalid_sections_and_entries_fail_without_printing_text(self):
        cases = [
            "## Outside tools\n",
            "## Outside tools\nNone\n",
            "## Outside tools\nNone, ...\n",
            "## Outside tools\nNone, reason\n## Outside tools\nNone, reason\n",
            "## Outside tools\n```markdown\n" + self.ENTRY + "\n```\n",
            "## Outside tools\n<!--\n" + self.ENTRY + "\n-->\n",
            "## Outside tools\n" + self.ENTRY.replace('claim "Acceptance 1"; ', ""),
            "## Outside tools\n" + self.ENTRY.replace('claim "Acceptance 1"', 'claim "   "'),
            "## Outside tools\n" + self.ENTRY.replace('; check "Spec tool evidence"', ""),
            "## Outside tools\n" + self.ENTRY.replace('check "Spec tool evidence"', 'check " "'),
            "## Outside tools\n" + self.ENTRY.replace("; test ", "; check "),
            "## Outside tools\n" + self.ENTRY.replace("`tests/behavior.py`", "tests/behavior.py"),
            '## Outside tools\n- Python: claim "secret-claim"; untested, reason\n',
            '## Outside tools\n- Python: claim "secret-claim"; untested, live-only,\n',
            '## Outside tools\n- Python: claim "secret-claim"; untested, live-only, ...\n',
            "## Outside tools\n::error::hostile-text\n",
            "## Outside tools\n" + self.ENTRY + "\nwrapped hostile-text\n",
        ]
        for section in cases:
            with self.subTest(section=section):
                code, output = self.check(section)
                self.assertEqual(code, 1, output)
                self.assertIn(SPEC, output)
                self.assertNotIn("hostile-text", output)
                self.assertNotIn("secret-claim", output)
                self.assertNotIn("Acceptance 1", output)

    def test_none_and_live_only_reasons(self):
        for section in ("## Outside tools\n\nNone, decision has no external dependency\n",
                        "## OUTSIDE TOOLS ##\n\nNone, decision has no external dependency\n"):
            code, output = self.check(section)
            self.assertEqual(code, 0, output)
            self.assertNotIn("::warning::", output)
        code, output = self.check(
            '## Outside tools\n- GitHub: claim "Events"; untested, live-only, requires live delivery\n')
        self.assertEqual(code, 0, output)
        self.assertIn("entry 1 is unverified, live-only", output)
        self.assertIn("runnable local-tool claims need tests", output)
        self.assertNotIn("requires live delivery", output)

    def test_comment_markers_inside_code_do_not_hide_the_section(self):
        for example in ("```html\n<!--\n```\n", "~~~html\n<!--\n~~~\n",
                        "    <!--\n", "\t<!--\n", "An inline `<!--` example.\n",
                        "An inline `` <!-- ` --> `` example.\n"):
            code, output = self.check(example + "\n## Outside tools\n" + self.ENTRY + "\n")
            self.assertEqual(code, 0, output)
        code, output = self.check("## Outside tools <!-- example -->\n" + self.ENTRY + "\n")
        self.assertEqual(code, 0, output)

    def test_indented_entries_are_checked(self):
        for indent in ("    ", "\t"):
            section = ("## Outside tools\n" + self.ENTRY + "\n" + indent
                       + self.ENTRY.replace("`.python-version`", "`missing`") + "\n")
            code, output = self.check(section)
            self.assertEqual(code, 1, output)
            self.assertIn("entry 2 needs safe regular pin and test", output)

    def test_missing_and_unsafe_pin_or_test_paths_fail(self):
        self.commit({"folder/file": "regular\n"})
        for path in ("missing", "", "/tmp/outside", "../outside", "folder/../file", "./.python-version",
                     "folder//file", "folder/", "folder\\file", ":(glob)*", "folder", ".python-version\nbad"):
            for field in ("`.python-version`", "`tests/behavior.py`"):
                with self.subTest(path=path, field=field):
                    section = "## Outside tools\n" + self.ENTRY.replace(field, f"`{path}`") + "\n"
                    self.assertEqual(self.check(section)[0], 1)

    def test_symlinks_and_untracked_files_fail_but_checkout_drift_is_not_read(self):
        self.commit({"pin": "3.12\n"})
        (self.root / "link").symlink_to("pin")
        (self.root / "directory-link").symlink_to("tests", target_is_directory=True)
        self.git("add", "-A")
        self.git("commit", "-qm", "links")
        for path in ("link", "directory-link/behavior.py"):
            section = "## Outside tools\n" + self.ENTRY.replace("`.python-version`", f"`{path}`") + "\n"
            self.assertEqual(self.check(section)[0], 1)
        self.commit({SPEC: spec_text() + "## Outside tools\n" + self.ENTRY + "\n"})
        (self.root / ".python-version").unlink()
        (self.root / ".python-version").symlink_to("/missing")
        code, output = self.command("check", FakeGitHub(), outside_tools=[])
        self.assertEqual(code, 0, output)
        (self.root / SPEC).write_text(spec_text() + "## Outside tools\n"
                                      + self.ENTRY.replace("`.python-version`", "`untracked`") + "\n")
        self.git("add", SPEC)
        self.git("commit", "-qm", "untracked declaration")
        (self.root / "untracked").write_text("3.12\n")
        code, output = self.command("check", FakeGitHub(), outside_tools=[])
        self.assertEqual(code, 1, output)

    def test_mention_search_warns_once_and_ignores_nonclaims(self):
        for text, warning in (
            ("Python and PYTHON.", True),
            ("PYTHON.", True),
            ("The tool is `Python`.", True),
            ("Pythonic uses myPython-tool and Python.tool", False),
            ("```\nPython\n```\n~~~\nPython\n~~~", False),
            ("<!-- Python -->", False),
            ("Text <!-- Python -->", False),
            ("<!-- hidden --> Python", True),
            ("<!-- hidden\n--> Python", True),
            ("https://example.com/Python and <https://example.com/PYTHON>", False),
            ("    Python\n", False),
        ):
            with self.subTest(text=text):
                code, output = self.check("## Outside tools\nNone, no claims\n## Context\n" + text, names=["Python"])
                self.assertEqual(code, 0, output)
                self.assertEqual(output.count("does not list configured tool Python"), 2 if warning else 0)
        code, output = self.check("## Context\nPython\n## Outside tools\n" + self.ENTRY, names=["pYtHoN"])
        self.assertEqual(code, 0, output)
        self.assertNotIn("::warning::", output)
        code, output = self.check("## Context\nPython\n## Outside tools\nNone, no claims\n")
        self.assertEqual(code, 0, output)
        self.assertNotIn("::warning::", output)

    def test_setting_omission_and_link_ignore_declarations(self):
        github = FakeGitHub()
        self.commit({SPEC: spec_text() + "## Outside tools\nbad declaration\n"})
        code, output = self.command("check", github)
        self.assertEqual(code, 0, output)
        self.assertNotIn("Outside tools", output)
        code, output = self.command("link", github, outside_tools=["Python"])
        self.assertEqual(code, 0, output)
        self.assertNotIn("Outside tools", output)

    def test_tool_name_argument_validation(self):
        for names in ([], ["Python", "gh-aw", "GitHub Actions", "a"], ["a" * 64]):
            self.assertEqual(tool.outside_tool_names(tool.json.dumps(names)), names)
        for names in (None, {}, ["", "ok"], ["_Python"], ["Python-"], ["a" * 65],
                      ["Pythön"], ["a/b"], ["a\nb"], ["Python", "PYTHON"], [1]):
            with self.subTest(names=names), self.assertRaises(tool.argparse.ArgumentTypeError):
                tool.outside_tool_names(tool.json.dumps(names))


if __name__ == "__main__":
    unittest.main()
