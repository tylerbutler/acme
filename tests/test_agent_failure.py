import copy
import json
import shutil
import subprocess
import textwrap
import unittest
from pathlib import Path


ROOT = Path(__file__).resolve().parent.parent
TEMPLATE = ROOT / "modules/agent-failure/assets/workflow.yml.tmpl"
REPOSITORY = {"id": 7, "full_name": "owner/project"}
CREATED = "2027-01-01T00:00:00Z"
REPORTER_CREATED = "2027-01-01T00:01:00Z"
INVENTORY = [
    {"display_name": "Intake", "source_path": ".github/workflows/intake.md",
     "lock_path": ".github/workflows/intake.lock.yml", "source_events": ["issues"]},
    {"display_name": "PR review", "source_path": ".github/workflows/pr-review.md",
     "lock_path": ".github/workflows/pr-review.lock.yml",
     "source_events": ["pull_request", "pull_request_target", "issue_comment"]},
    {"display_name": "Issue management",
     "source_path": ".github/workflows/issue-management.md",
     "lock_path": ".github/workflows/issue-management.lock.yml", "source_events": []},
]


def inline_script(inventory=None, repository="owner/project"):
    template = TEMPLATE.read_text()
    script = textwrap.dedent(template.split("          script: |\n", 1)[1])
    return script.replace("@@ACME_AGENT_FAILURE_REPOSITORY@@", json.dumps(repository)).replace(
        "@@ACME_AGENT_FAILURE_INVENTORY@@", json.dumps(inventory or INVENTORY))


HARNESS = r"""
const fs = require('fs');
const input = JSON.parse(fs.readFileSync(0, 'utf8'));
const requests = [], posts = [], failures = [], summary = [];
const responses = input.responses;
const github = {rest: {actions: {}, issues: {}}};
for (const [area, names] of Object.entries({
  actions: ['getWorkflowRunAttempt', 'getWorkflow', 'getWorkflowRun', 'listWorkflowRuns'],
  issues: ['get', 'listComments', 'createComment']
})) {
  for (const name of names) github.rest[area][name] = async args => {
    requests.push({area, name, args});
    if (name === 'createComment') posts.push(args);
    const key = `${area}.${name}:${args.workflow_id || args.run_id || args.issue_number}:${args.page || 0}`;
    const response = responses[key];
    if (!response || response.error) throw new Error('PRIVATE API RESPONSE ' + (response?.error || key));
    return response;
  };
}
const core = {
  setFailed: value => failures.push(value),
  summary: {addRaw: value => summary.push(value), write: async () => {}}
};
process.env.GITHUB_RUN_ATTEMPT = String(input.reporter_attempt);
const AsyncFunction = Object.getPrototypeOf(async function(){}).constructor;
(async () => {
  try {
    await new AsyncFunction('github', 'context', 'core', input.script)(github, input.context, core);
    console.log(JSON.stringify({requests, posts, failures, summary: summary.join('')}));
  } catch (error) {
    console.log(JSON.stringify({escaped_error: String(error), requests, posts, failures, summary}));
  }
})();
"""


def response(data, headers=None, status=200):
    return {"data": data, "headers": headers or {}, "status": status}


def association(number=390):
    return {"id": 90, "number": number,
            "url": f"https://api.github.com/repos/owner/project/pulls/{number}",
            "base": {"ref": "main", "sha": "a" * 40, "repo": {
                "id": 7, "name": "project", "url": "https://api.github.com/repos/owner/project"}},
            "head": {"ref": "feature", "sha": "b" * 40, "repo": {
                "id": 800, "name": "project", "url": "https://api.github.com/repos/fork/project"}}}


class ReporterFixture(unittest.TestCase):
    def setUp(self):
        self.source = {
            "id": 100, "run_attempt": 1, "workflow_id": 20, "repository": REPOSITORY,
            "status": "completed", "conclusion": "failure", "event": "issues",
            "name": "Intake", "path": ".github/workflows/intake.lock.yml",
            "display_title": "[acme-source:issue:390] Intake", "created_at": CREATED,
            "pull_requests": [],
        }
        self.context = {
            "eventName": "workflow_run", "runId": 200,
            "repo": {"owner": "owner", "repo": "project"},
            "payload": {"action": "completed", "repository": REPOSITORY,
                        "workflow_run": copy.deepcopy(self.source)},
        }
        self.own = {
            "id": 200, "run_attempt": 1, "workflow_id": 30, "repository": REPOSITORY,
            "status": "in_progress", "conclusion": None, "event": "workflow_run",
            "name": "Acme agent failure", "path": ".github/workflows/acme-agent-failure.yml",
            "display_title": "[acme-agent-failure:7:100:1]", "created_at": REPORTER_CREATED,
        }
        self.item = {"number": 390, "state": "open",
                     "url": "https://api.github.com/repos/owner/project/issues/390"}
        self.responses = {
            "actions.getWorkflowRunAttempt:100:0": response(self.source),
            "actions.getWorkflow:20:0": response(
                {"id": 20, "name": "Intake", "path": self.source["path"]}),
            "actions.getWorkflowRun:200:0": response(self.own),
            "actions.getWorkflow:30:0": response(
                {"id": 30, "name": self.own["name"], "path": self.own["path"]}),
            "issues.get:390:0": response(self.item),
            "issues.createComment:390:0": response({"id": 500}, status=201),
        }
        self.runs([self.own])
        self.comments([])

    def execute(self, reporter_attempt=1, inventory=None, repository="owner/project"):
        node = shutil.which("node")
        self.assertIsNotNone(node, "The offline reporter harness needs existing node")
        data = {"script": inline_script(inventory, repository), "context": self.context,
                "responses": self.responses, "reporter_attempt": reporter_attempt}
        result = subprocess.run([node, "-e", HARNESS], input=json.dumps(data), text=True,
                                capture_output=True, check=True, cwd=ROOT)
        self.assertEqual(result.stderr, "")
        parsed = json.loads(result.stdout)
        self.assertNotIn("escaped_error", parsed)
        self.assertNotIn("PRIVATE", parsed["summary"])
        self.assertNotIn("PRIVATE", "\n".join(parsed["failures"]))
        return parsed

    def update_source(self, **fields):
        self.source.update(fields)
        self.context["payload"]["workflow_run"] = copy.deepcopy(self.source)
        self.responses["actions.getWorkflow:20:0"] = response(
            {"id": 20, "name": self.source["name"], "path": self.source["path"].split("@", 1)[0]})

    def runs(self, runs):
        total = len(runs)
        for start in range(0, max(total, 1), 100):
            page = start // 100 + 1
            headers = {}
            if start + 100 < total:
                created = "2027-01-01T00%3A00%3A00Z..2027-01-01T00%3A01%3A00Z"
                headers["link"] = (
                    "<https://api.github.com/repos/owner/project/actions/workflows/30/runs"
                    f"?event=workflow_run&created={created}&per_page=100&page={page + 1}>; rel=\"next\"")
            self.responses[f"actions.listWorkflowRuns:30:{page}"] = response(
                {"total_count": total, "workflow_runs": runs[start:start + 100]}, headers)

    def comments(self, comments):
        for start in range(0, len(comments) + 1, 100):
            page = start // 100 + 1
            headers = {}
            if start + 100 <= len(comments):
                headers["link"] = (
                    "<https://api.github.com/repos/owner/project/issues/390/comments"
                    f"?per_page=100&page={page + 1}>; rel=\"next\"")
            self.responses[f"issues.listComments:390:{page}"] = response(
                comments[start:start + 100], headers)

    def assert_no_post(self, result, reason, failed=False):
        self.assertEqual(result["posts"], [])
        self.assertIn(f"Reason: {reason}\n", result["summary"])
        self.assertEqual(bool(result["failures"]), failed)

    def as_pr(self, event="pull_request", prefix=True):
        self.update_source(name="PR review", event=event,
                           path=".github/workflows/pr-review.lock.yml",
                           display_title="[acme-source:pr:390] PR review" if prefix else "PR review")
        self.item["pull_request"] = {"url": "https://api.github.com/repos/owner/project/pulls/390"}

    def test_failure_timeout_and_startup_with_no_jobs_publish_fixed_comment(self):
        for conclusion, wording in [
            ("failure", "failed"), ("timed_out", "timed out"),
            ("startup_failure", "failed to start"),
        ]:
            with self.subTest(conclusion=conclusion):
                self.update_source(conclusion=conclusion)
                result = self.execute()
                self.assertEqual(len(result["posts"]), 1)
                self.assertEqual(result["posts"][0]["body"], (
                    f"Acme agent workflow **Intake** {wording} (attempt 1).\n\n"
                    "Run attempt: https://github.com/owner/project/actions/runs/100/attempts/1\n\n"
                    "<!-- acme-agent-failure:7:100:1 -->"))
                self.assertEqual(result["posts"][0]["request"], {"retries": 0})
                self.assertEqual(result["failures"], [])
                self.assertIn("Outcome: published", result["summary"])
                self.assertFalse(any("jobs" in request["name"].lower() for request in result["requests"]))

    def test_excluded_conclusions_do_not_read_or_write(self):
        for conclusion in ["success", "cancelled", "skipped", "neutral", "stale",
                           "action_required", None, "PRIVATE conclusion"]:
            with self.subTest(conclusion=conclusion):
                self.update_source(conclusion=conclusion)
                result = self.execute()
                self.assert_no_post(result, "excluded_conclusion")
                self.assertEqual(result["requests"], [])

    def test_closed_issue_and_fork_head_pr_remain_valid(self):
        self.item["state"] = "closed"
        self.assertEqual(len(self.execute()["posts"]), 1)
        self.as_pr()
        self.source["head_repository"] = {"id": 800, "full_name": "fork/project"}
        self.source["pull_requests"] = [association()]
        self.assertEqual(len(self.execute()["posts"]), 1)

    def test_pr_trigger_association_fallback_and_comment_kind(self):
        for event in ["pull_request", "pull_request_target"]:
            with self.subTest(event=event):
                self.as_pr(event, prefix=False)
                self.source["pull_requests"] = [association()]
                self.assertEqual(len(self.execute()["posts"]), 1)
        self.as_pr("issue_comment")
        self.assertEqual(len(self.execute()["posts"]), 1)
        self.source["pull_requests"] = []
        self.item.pop("pull_request")
        self.update_source(display_title="[acme-source:issue:390] PR review")
        self.assertEqual(len(self.execute()["posts"]), 1)

    def test_preserved_run_name_expression_does_not_change_attribution(self):
        inventory = copy.deepcopy(INVENTORY)
        inventory[0]["display_name"] = "Check {stable}"
        for suffix in ["Check stable", "Check preview", ""]:
            with self.subTest(suffix=suffix):
                self.update_source(name="Check {stable}",
                                   display_title=f"[acme-source:issue:390] {suffix}")
                result = self.execute(inventory=inventory)
                self.assertEqual(len(result["posts"]), 1)
                self.assertEqual(result["posts"][0]["issue_number"], 390)
                self.assertIn(r"**Check \{stable\}** failed", result["posts"][0]["body"])
                if suffix:
                    self.assertNotIn(suffix, result["posts"][0]["body"])

    def test_missing_and_malformed_prefix_never_search_titles(self):
        for title, reason in [
            ("Intake #390 PRIVATE title", "missing_source_prefix"),
            ("[acme-source:issue:390]Intake", "malformed_source_prefix"),
            ("[acme-source:issue:0390] Intake", "malformed_source_prefix"),
            ("[acme-source:issue:0] Intake", "malformed_source_prefix"),
            ("[acme-source:issue:9007199254740992] Intake", "malformed_source_prefix"),
            ("[acme-source:issue:390] Intake\nPRIVATE", "malformed_source_prefix"),
            ("[acme-source:issue:390] Intake\n", "malformed_source_prefix"),
            ("PRIVATE [acme-source:issue:390] Intake", "malformed_source_prefix"),
            ("[acme-source", "malformed_source_prefix"),
            (None, "malformed_source_prefix"),
            ("[acme-source:pr:390] Intake", "source_kind_mismatch"),
        ]:
            with self.subTest(title=title):
                self.update_source(display_title=title)
                result = self.execute()
                self.assert_no_post(result, reason)
                self.assertFalse(any(r["area"] == "issues" for r in result["requests"]))

    def test_unmapped_schedule_dispatch_and_push_never_use_aggregate_or_association(self):
        for event in ["schedule", "workflow_dispatch", "push"]:
            with self.subTest(event=event):
                self.update_source(
                    event=event, name="Issue management",
                    path=".github/workflows/issue-management.lock.yml",
                    display_title="[acme-source:issue:390] Issue management",
                    pull_requests=[{"number": 390, "base": {"repo": REPOSITORY}}])
                result = self.execute()
                self.assert_no_post(result, "unsupported_source_event")
                self.assertFalse(any(r["area"] == "issues" for r in result["requests"]))

    def test_pr_association_ambiguity_cross_repo_and_conflicts_fail_closed(self):
        self.as_pr(prefix=False)
        for associated, reason in [
            ([], "ambiguous_pr_association"),
            ({"number": 390}, "invalid_pr_association"),
            (None, "ambiguous_pr_association"),
            ([{"number": 390}, {"number": 391}], "ambiguous_pr_association"),
            ([{"number": 390, "base": {"repo": {"id": 8, "full_name": "other/project"}}}],
             "invalid_pr_association"),
            ([{"number": 0, "base": {"repo": REPOSITORY}}], "invalid_pr_association"),
        ]:
            with self.subTest(association=associated):
                self.source["pull_requests"] = associated
                self.assert_no_post(self.execute(), reason)
        self.as_pr()
        self.source["pull_requests"] = [association(391)]
        self.assert_no_post(self.execute(), "conflicting_pr_association")
        self.source["pull_requests"] = {"number": 390}
        self.assert_no_post(self.execute(), "invalid_pr_association")
        self.source["pull_requests"] = []
        self.item.pop("pull_request")
        self.assert_no_post(self.execute(), "source_kind_mismatch")

    def test_captured_attempt_is_not_replaced_by_latest_run(self):
        self.update_source(run_attempt=2)
        self.own["display_title"] = "[acme-agent-failure:7:100:2]"
        result = self.execute()
        self.assertEqual(result["requests"][0]["args"]["attempt_number"], 2)
        self.assertIn("/attempts/2", result["posts"][0]["body"])
        self.assertIn("7:100:2", result["posts"][0]["body"])
        self.source["run_attempt"] = 3
        self.assert_no_post(self.execute(), "attempt_verification_failed", failed=True)

    def test_invalid_event_repository_run_and_attempt_ids_fail_without_reads(self):
        variants = [
            ("eventName", "push"), ("action", "requested"), ("id", 0),
            ("run_attempt", 0), ("run_attempt", "1"), ("workflow_id", -1),
            ("repository", {"id": 9, "full_name": "owner/project"}),
            ("repository", {"id": 7, "full_name": "other/project"}),
        ]
        original = copy.deepcopy(self.context)
        for key, value in variants:
            with self.subTest(key=key, value=value):
                self.context = copy.deepcopy(original)
                if key == "eventName":
                    self.context[key] = value
                elif key == "action":
                    self.context["payload"][key] = value
                else:
                    self.context["payload"]["workflow_run"][key] = value
                result = self.execute()
                self.assert_no_post(result, "invalid_event", failed=True)
                self.assertEqual(result["requests"], [])

    def test_attempt_and_workflow_identity_are_verified_not_just_event_name(self):
        original = copy.deepcopy(self.source)
        for key, value in [
            ("id", 101), ("workflow_id", 21), ("conclusion", "success"),
            ("status", "in_progress"), ("event", "push"),
            ("name", "OTHER PRIVATE"), ("display_title", "[acme-source:issue:391] Intake"),
            ("created_at", "2027-01-01T00:00:01Z"),
            ("repository", {"id": 8, "full_name": "owner/project"}),
        ]:
            with self.subTest(key=key):
                self.source.clear()
                self.source.update(copy.deepcopy(original))
                self.source[key] = value
                self.assert_no_post(self.execute(), "attempt_verification_failed", failed=True)
        self.source.clear()
        self.source.update(original)
        workflow = self.responses["actions.getWorkflow:20:0"]["data"]
        for key, value in [("id", 21), ("name", "other"),
                           ("path", ".github/workflows/external.yml")]:
            with self.subTest(key=key):
                saved = workflow[key]
                workflow[key] = value
                self.assert_no_post(self.execute(), "workflow_verification_failed", failed=True)
                workflow[key] = saved

    def test_cross_repository_target_is_rejected(self):
        self.item["url"] = "https://api.github.com/repos/other/project/issues/390"
        self.assert_no_post(self.execute(), "target_verification_failed", failed=True)

    def test_forged_marker_does_not_suppress_but_paginated_bot_marker_does(self):
        marker = "<!-- acme-agent-failure:7:100:1 -->"
        user = {"login": "someone", "type": "User"}
        self.comments([{"body": marker, "user": user}])
        self.assertEqual(len(self.execute()["posts"]), 1)
        self.comments([{"body": "PRIVATE body", "user": user}] * 100 +
                      [{"body": marker, "user": {"login": "github-actions[bot]", "type": "Bot"}}])
        result = self.execute()
        self.assert_no_post(result, "bot_marker_exists")
        self.assertEqual(len([r for r in result["requests"] if r["name"] == "listComments"]), 2)

    def test_earliest_reservation_wins_even_if_cancelled_failed_or_skipped(self):
        for conclusion in ["cancelled", "failure", "skipped", None]:
            with self.subTest(conclusion=conclusion):
                earlier = {**self.own, "id": 199, "status": "completed", "conclusion": conclusion}
                self.runs([self.own, earlier])
                result = self.execute()
                self.assert_no_post(result, "earlier_reporter_reserved")
                self.assertFalse(any(r["name"] == "listComments" for r in result["requests"]))

    def test_full_paginated_reservation_interval_and_other_keys(self):
        self.source["run_started_at"] = "2027-01-01T00:00:30Z"
        unrelated = [{**self.own, "id": 300 + index,
                      "display_title": "[acme-agent-failure:7:99:1]"} for index in range(100)]
        self.runs(unrelated + [self.own])
        result = self.execute()
        self.assertEqual(len(result["posts"]), 1)
        calls = [r for r in result["requests"] if r["name"] == "listWorkflowRuns"]
        self.assertEqual([r["args"]["page"] for r in calls], [1, 2])
        self.assertEqual(calls[0]["args"]["created"],
                         "2027-01-01T00:00:00Z..2027-01-01T00:01:00Z")
        self.assertNotIn("status", calls[0]["args"])

    def test_ref_qualified_run_paths_use_bare_workflow_api_authority(self):
        self.as_pr()
        self.update_source(path=".github/workflows/pr-review.lock.yml@refs/pull/390/merge")
        self.context["payload"]["workflow_run"]["path"] = ".github/workflows/pr-review.lock.yml@main"
        self.own["path"] += "@main"
        reservation = {**self.own, "path": ".github/workflows/acme-agent-failure.yml@refs/pull/390/merge"}
        self.runs([reservation])
        result = self.execute()
        self.assertEqual(len(result["posts"]), 1)
        self.assertNotIn("refs/pull", result["posts"][0]["body"])
        self.assertNotIn("refs/pull", result["summary"])
        self.responses["actions.getWorkflow:20:0"]["data"]["path"] += "@main"
        self.assert_no_post(self.execute(), "workflow_verification_failed", failed=True)

    def test_wrong_empty_and_empty_ref_source_paths_fail_closed(self):
        original = copy.deepcopy(self.source)
        for path in ["", None, ".github/workflows/other.lock.yml",
                     ".github/workflows/intake.lock.yml@",
                     ".github/workflows/intake.lock.yml@\n"]:
            for location in ["captured", "attempt"]:
                with self.subTest(path=path, location=location):
                    self.source.clear()
                    self.source.update(copy.deepcopy(original))
                    self.context["payload"]["workflow_run"] = copy.deepcopy(original)
                    if location == "captured":
                        self.context["payload"]["workflow_run"]["path"] = path
                    else:
                        self.source["path"] = path
                    self.assert_no_post(self.execute(), "workflow_verification_failed", failed=True)

    def test_wrong_empty_and_empty_ref_reporter_and_reservation_paths_fail_closed(self):
        original = copy.deepcopy(self.own)
        for path in ["", None, ".github/workflows/other.yml",
                     ".github/workflows/acme-agent-failure.yml@"]:
            for location in ["own", "reservation"]:
                with self.subTest(path=path, location=location):
                    self.own.clear()
                    self.own.update(copy.deepcopy(original))
                    reservation = copy.deepcopy(original)
                    if location == "own":
                        self.own["path"] = path
                    else:
                        reservation["path"] = path
                    self.runs([reservation])
                    self.assert_no_post(self.execute(), "reservation_verification_failed", failed=True)

    def test_complete_interval_below_cap_can_publish_only_after_all_ten_pages(self):
        unrelated = [{**self.own, "id": 300 + index, "display_title": "other"}
                     for index in range(998)]
        self.runs([self.own] + unrelated)
        result = self.execute()
        self.assertEqual(len(result["posts"]), 1)
        calls = [r for r in result["requests"] if r["name"] == "listWorkflowRuns"]
        self.assertEqual([r["args"]["page"] for r in calls], list(range(1, 11)))
        self.responses["actions.listWorkflowRuns:30:10"] = {"error": "PRIVATE late read denial"}
        self.assert_no_post(self.execute(), "reservation_verification_failed", failed=True)

    def test_cap_gaps_duplicates_and_absent_current_run_never_elect(self):
        original = copy.deepcopy(self.responses)
        mutations = [
            lambda data: data.update(total_count=1000),
            lambda data: data.update(total_count=2),
            lambda data: data.update(workflow_runs=[]),
            lambda data: data["workflow_runs"][0].update(id=199),
            lambda data: data["workflow_runs"][0].update(created_at="2026-12-31T23:59:00Z"),
            lambda data: data["workflow_runs"][0].update(repository={"id": 8, "full_name": "owner/project"}),
        ]
        for mutate in mutations:
            with self.subTest(mutation=mutate):
                self.responses = copy.deepcopy(original)
                mutate(self.responses["actions.listWorkflowRuns:30:1"]["data"])
                self.assert_no_post(self.execute(), "reservation_verification_failed", failed=True)
        self.responses = original
        self.runs([self.own, self.own])
        self.assert_no_post(self.execute(), "reservation_verification_failed", failed=True)
        unrelated = [{**self.own, "id": 300 + i, "display_title": "other"} for i in range(100)]
        self.runs(unrelated + [self.own])
        self.responses["actions.listWorkflowRuns:30:1"]["headers"] = {}
        self.assert_no_post(self.execute(), "reservation_verification_failed", failed=True)

    def test_changed_total_and_skipped_page_fail_closed(self):
        unrelated = [{**self.own, "id": 300 + i, "display_title": "other"} for i in range(100)]
        self.runs(unrelated + [self.own])
        self.responses["actions.listWorkflowRuns:30:2"]["data"]["total_count"] = 102
        self.assert_no_post(self.execute(), "reservation_verification_failed", failed=True)
        self.runs(unrelated + [self.own])
        headers = self.responses["actions.listWorkflowRuns:30:1"]["headers"]
        headers["link"] = headers["link"].replace("page=2", "page=3")
        self.assert_no_post(self.execute(), "reservation_verification_failed", failed=True)

    def test_reporter_rerun_never_takes_over(self):
        result = self.execute(reporter_attempt=2)
        self.assert_no_post(result, "reporter_rerun_no_takeover")
        self.assertFalse(any(r["name"] == "getWorkflowRun" for r in result["requests"]))

    def test_reporter_identity_and_window_are_verified_before_election(self):
        original = copy.deepcopy(self.own)
        for key, value in [
            ("id", 201), ("run_attempt", 2), ("workflow_id", 0), ("name", "other"),
            ("event", "push"), ("path", ".github/workflows/other.yml"),
            ("display_title", "[acme-agent-failure:7:100:2]"),
            ("repository", {"id": 8, "full_name": "owner/project"}),
            ("created_at", "2026-12-31T23:59:00Z"),
        ]:
            with self.subTest(key=key):
                self.own.clear()
                self.own.update(copy.deepcopy(original))
                self.own[key] = value
                self.assert_no_post(self.execute(), "reservation_verification_failed", failed=True)
        self.own.clear()
        self.own.update(original)
        self.responses["actions.getWorkflow:30:0"]["data"]["path"] = ".github/workflows/other.yml"
        self.assert_no_post(self.execute(), "reservation_verification_failed", failed=True)

    def test_uncertain_post_has_one_call_and_delayed_visibility_does_not_recover(self):
        self.responses["issues.createComment:390:0"] = {"error": "accepted then response lost"}
        first = self.execute()
        self.assertEqual(len(first["posts"]), 1)
        self.assertIn("Reason: publication_uncertain", first["summary"])
        self.assertTrue(first["failures"])
        self.assertEqual(len([r for r in first["requests"] if r["name"] == "createComment"]), 1)
        earlier = copy.deepcopy(self.own)
        self.own["id"] = 201
        self.context["runId"] = 201
        self.responses["actions.getWorkflowRun:201:0"] = response(self.own)
        self.runs([self.own, earlier])
        self.comments([])
        self.assert_no_post(self.execute(), "earlier_reporter_reserved")

    def test_every_read_denial_fails_without_raw_error_or_post(self):
        for key, reason in [
            ("actions.getWorkflowRunAttempt:100:0", "attempt_verification_failed"),
            ("actions.getWorkflow:20:0", "workflow_verification_failed"),
            ("issues.get:390:0", "target_verification_failed"),
            ("actions.getWorkflowRun:200:0", "reservation_verification_failed"),
            ("actions.getWorkflow:30:0", "reservation_verification_failed"),
            ("actions.listWorkflowRuns:30:1", "reservation_verification_failed"),
            ("issues.listComments:390:1", "marker_lookup_failed"),
        ]:
            with self.subTest(key=key):
                saved = self.responses[key]
                self.responses[key] = {"error": "PRIVATE permission response"}
                self.assert_no_post(self.execute(), reason, failed=True)
                self.responses[key] = saved

    def test_malformed_post_response_is_uncertain_and_never_retried(self):
        for value in [response({}, status=201), response({"id": 500}, status=200),
                      response({"id": "500"}, status=201)]:
            with self.subTest(response=value):
                self.responses["issues.createComment:390:0"] = value
                result = self.execute()
                self.assertEqual(len(result["posts"]), 1)
                self.assertIn("Reason: publication_uncertain", result["summary"])
                self.assertTrue(result["failures"])

    def test_prior_attempt_marker_and_non_bot_identity_do_not_suppress(self):
        marker = "<!-- acme-agent-failure:7:100:1 -->"
        for user in [{"login": "github-actions[bot]", "type": "User"},
                     {"login": "other-bot[bot]", "type": "Bot"}]:
            with self.subTest(user=user):
                self.comments([{"body": marker, "user": user}])
                self.assertEqual(len(self.execute()["posts"]), 1)
        self.comments([{"body": "<!-- acme-agent-failure:7:100:2 -->",
                        "user": {"login": "github-actions[bot]", "type": "Bot"}}])
        self.assertEqual(len(self.execute()["posts"]), 1)

    def test_duplicate_inventory_identity_fails_before_read_or_write(self):
        for field in ["display_name", "source_path", "lock_path"]:
            with self.subTest(field=field):
                inventory = copy.deepcopy(INVENTORY)
                inventory[1][field] = inventory[0][field]
                result = self.execute(inventory=inventory)
                self.assert_no_post(result, "invalid_event", failed=True)
                self.assertEqual(result["requests"], [])

    def test_markdown_configured_name_is_data_and_api_text_never_publishes(self):
        name = "PR *review* `code` [x](url) <tag> &text"
        inventory = copy.deepcopy(INVENTORY)
        inventory[1]["display_name"] = name
        self.as_pr()
        self.update_source(name=name, display_title=f"[acme-source:pr:390] {name}")
        self.item["title"] = "PRIVATE issue title"
        self.item["body"] = "PRIVATE issue body"
        result = self.execute(inventory=inventory)
        body = result["posts"][0]["body"]
        self.assertIn(r"PR \*review\* \`code\` \[x\]\(url\) \<tag\> &amp;text", body)
        self.assertNotIn("PRIVATE", body)
        self.assertNotIn(name, result["summary"])

    def test_second_configured_repository_controls_coordinates_link_and_key(self):
        repository = {"id": 42, "full_name": "another/target"}
        self.update_source(repository=repository)
        self.context["payload"]["repository"] = repository
        self.context["repo"] = {"owner": "another", "repo": "target"}
        self.own["repository"] = repository
        self.own["display_title"] = "[acme-agent-failure:42:100:1]"
        self.item["url"] = "https://api.github.com/repos/another/target/issues/390"
        result = self.execute(repository="another/target")
        self.assertEqual(len(result["posts"]), 1)
        self.assertIn("https://github.com/another/target/actions/runs/100/attempts/1",
                      result["posts"][0]["body"])
        self.assertIn("<!-- acme-agent-failure:42:100:1 -->", result["posts"][0]["body"])
        for request in result["requests"]:
            self.assertEqual(request["args"]["owner"], "another")
            self.assertEqual(request["args"]["repo"], "target")

    def test_mixed_case_repository_metadata_uses_validated_canonical_coordinates(self):
        self.as_pr(prefix=False)
        self.source["pull_requests"] = [association()]
        self.context["payload"]["repository"] = {"id": 7, "full_name": "Owner/Project"}
        self.context["repo"] = {"owner": "oWnEr", "repo": "pRoJeCt"}
        self.source["repository"] = {"id": 7, "full_name": "OWNER/PROJECT"}
        self.context["payload"]["workflow_run"]["repository"] = {
            "id": 7, "full_name": "owner/project"}
        self.own["repository"] = {"id": 7, "full_name": "owner/Project"}
        self.item["url"] = "https://api.github.com/repos/OWNER/project/issues/390"
        unrelated = [{**self.own, "id": 300 + index, "display_title": "other"}
                     for index in range(100)]
        self.runs(unrelated + [self.own])
        self.comments([{"body": "body", "user": {"login": "user", "type": "User"}}] * 100)
        result = self.execute(repository="owner/project")
        self.assertEqual(len(result["posts"]), 1)
        self.assertIn("https://github.com/Owner/Project/actions/runs/100/attempts/1",
                      result["posts"][0]["body"])
        for request in result["requests"]:
            self.assertEqual(request["args"]["owner"], "Owner")
            self.assertEqual(request["args"]["repo"], "Project")
        self.source["repository"]["id"] = 8
        self.assert_no_post(self.execute(), "attempt_verification_failed", failed=True)

    def test_comment_pagination_gap_fails_closed(self):
        self.comments([{"body": "body", "user": {"login": "user", "type": "User"}}] * 100)
        headers = self.responses["issues.listComments:390:1"]["headers"]
        headers["link"] = headers["link"].replace("page=2", "page=3")
        self.assert_no_post(self.execute(), "marker_lookup_failed", failed=True)

    def test_exactly_full_terminal_comment_page_without_next_link_is_complete(self):
        self.comments([{"body": "body", "user": {"login": "user", "type": "User"}}] * 100)
        self.responses["issues.listComments:390:1"]["headers"] = {}
        result = self.execute()
        self.assertEqual(len(result["posts"]), 1)
        self.assertEqual(len([r for r in result["requests"] if r["name"] == "listComments"]), 1)

    def test_pr_association_checks_reduced_repository_id_name_url_and_pr_url(self):
        self.as_pr(prefix=False)
        original = association()
        for key, value in [
            ("id", 8), ("name", "other"),
            ("url", "https://api.github.com/repos/other/project"),
        ]:
            with self.subTest(key=key):
                candidate = copy.deepcopy(original)
                candidate["base"]["repo"][key] = value
                self.source["pull_requests"] = [candidate]
                self.assert_no_post(self.execute(), "invalid_pr_association")
        candidate = copy.deepcopy(original)
        candidate["url"] = "https://api.github.com/repos/other/project/pulls/390"
        self.source["pull_requests"] = [candidate]
        self.assert_no_post(self.execute(), "invalid_pr_association")


if __name__ == "__main__":
    unittest.main()
