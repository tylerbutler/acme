from contextlib import contextmanager
from dataclasses import asdict, replace
import unittest

from scripts.issue_management.executor import (
    Comment,
    ConfirmedNoMutation,
    ConfirmedNonCreation,
    Context,
    Decision,
    Executor,
    ExecutorConfig,
    FindingEvidence,
    Issue,
    Lifecycle,
    MutationRecord,
    Page,
    Review,
    RunIdentity,
    Spec,
    digest,
    inventory_digest,
)


class FakeGitHub:
    def __init__(self):
        self.run = RunIdentity("100", "12", ".github/workflows/management.yml", "policy-1", "workflow_dispatch")
        self.context = Context("tylerbutler/acme", "main", "policy-1", "2026-12-18T00:00:00Z", self.run)
        self.issues = {
            1: Issue(1, "i1", "Bounded work", "Goal and checks", frozenset({"task", "ready-for-agent", "foreign"})),
            99: Issue(99, "report-1", "Reports", "Owner-selected report issue", frozenset({"tracking"})),
        }
        self.specs = {"docs/specs/0099-example.md": Spec(
            "docs/specs/0099-example.md", "spec-1", "Accepted or proposed existing scope",
            status="accepted",
        )}
        self.comments = {1: [], 99: []}
        self.decisions = {}
        self.operations = {}
        self.mutation_records = {}
        self.lifecycle = {}
        self.hooks = {}
        self.calls = {}
        self.mutations = []
        self.lock_available = True
        self.lock_acquired = True
        self.source_available = False
        self.repo_locked = False
        self.sources_locked = set()
        self.page_size = 100
        self.next_comment = 1000
        self.next_issue = 200
        self.untrusted_runs = set()

    def set_deadline(self, deadline):
        self.deadline = deadline

    def request_count(self):
        return sum(self.calls.values())

    def call(self, name):
        self.calls[name] = self.calls.get(name, 0) + 1
        hook = self.hooks.get((name, self.calls[name]))
        if hook:
            hook()

    def mutate(self, name):
        if not self.repo_locked:
            raise AssertionError("A write escaped repository serialization")
        self.mutations.append(name)
        self.call(name)

    def repository_lock(self):
        if not self.lock_available:
            return None

        @contextmanager
        def lock():
            self.repo_locked = self.lock_acquired
            try:
                yield self.lock_acquired
            finally:
                self.repo_locked = False
        return lock()

    def source_lock(self, source):
        if not self.source_available:
            return None

        @contextmanager
        def lock():
            self.sources_locked.add(source)
            try:
                yield True
            finally:
                self.sources_locked.remove(source)
        return lock()

    def read_context(self):
        self.call("read_context")
        return self.context

    def verify_run(self, run):
        self.call("verify_run")
        return None if run.run_id in self.untrusted_runs else run

    def read_issue(self, number):
        self.call("read_issue")
        return self.issues[number]

    def read_spec(self, path):
        self.call("read_spec")
        return self.specs[path]

    def read_decision(self, decision_id):
        self.call("read_decision")
        return self.decisions[decision_id]

    def read_source(self, url):
        self.call("read_source")
        issue = self.issues[int(url.rsplit("/", 1)[1])]
        return issue.revision, digest(issue.body)

    def list_issues(self, cursor):
        self.call("list_issues")
        offset = int(cursor or 0)
        issues = sorted(self.issues.values(), key=lambda issue: issue.number)
        end = offset + self.page_size
        return Page(tuple(issues[offset:end]), str(end) if end < len(issues) else None)

    def list_comments(self, issue, cursor):
        self.call("list_comments")
        offset = int(cursor or 0)
        comments = self.comments.get(issue, [])
        end = offset + self.page_size
        return Page(tuple(comments[offset:end]), str(end) if end < len(comments) else None)

    def read_lifecycle(self, source):
        self.call("read_lifecycle")
        return self.lifecycle.get(source)

    def read_operation(self, key):
        self.call("read_operation")
        return self.operations.get(key)

    def read_mutation(self, key):
        self.call("read_mutation")
        return self.mutation_records.get(key)

    def retain_mutation(self, record):
        self.mutate("retain_mutation")
        self.mutation_records[record.key] = record

    def retain_operation(self, record):
        self.mutate("retain_operation")
        self.operations[record.key] = record

    def add_labels(self, issue, labels):
        self.mutate("add_labels")
        current = self.issues[issue]
        self.issues[issue] = replace(current, revision=current.revision + "+", labels=current.labels | set(labels))

    def remove_label(self, issue, label):
        self.mutate("remove_label")
        current = self.issues[issue]
        self.issues[issue] = replace(current, revision=current.revision + "+", labels=current.labels - {label})

    def add_comment(self, issue, body):
        self.mutate("add_comment")
        comment = Comment(self.next_comment, body)
        self.next_comment += 1
        self.comments.setdefault(issue, []).append(comment)
        return comment

    def create_tracker(self, title, body):
        self.mutate("create_tracker")
        issue = Issue(self.next_issue, "created-1", title, body, frozenset({"tracking", "blocked"}))
        self.next_issue += 1
        self.issues[issue.number] = issue
        self.comments[issue.number] = []
        return issue

    def assess(self, operation, **changes):
        decision = Review(
            operation["decision_id"], "decision-1", digest(operation),
            True, True, False, (), ("Captured goal, checks, human discussion, spec, and candidate evidence",),
        )
        self.decisions[decision.id] = replace(decision, **changes)


class ExecutorTests(unittest.TestCase):
    def setUp(self):
        self.github = FakeGitHub()
        self.config = ExecutorConfig(
            "tylerbutler/acme", 99, "12", ".github/workflows/management.yml",
            max_reads=500, max_writes=20, max_creates=3, max_seconds=600,
            max_operations=20, max_findings=100, max_issue_records=5000,
            max_open_issues=2000, max_comments=5000, max_specs=200,
            max_pages=500, max_proposal_bytes=200_000,
        )

    def labels(self, **changes):
        return {
            "kind": "labels", "decision_id": "classification", "issue": 1,
            "add": ["tracking", "bug"], "remove": ["task"], **changes,
        }

    def reference(self, **changes):
        return {
            "kind": "reference", "decision_id": "reference", "issue": 1,
            "spec_path": "docs/specs/0099-example.md", "incorrect_reference": "old-spec.md",
            **changes,
        }

    def coverage(self, **changes):
        return {
            "kind": "coverage", "decision_id": "coverage",
            "spec_path": "docs/specs/0099-example.md",
            "title": "Track existing missing coverage",
            "goal": "Coordinate the remaining accepted scope.",
            "checks": ["Identify remaining scenarios", "Link existing work", "Record manual evidence gaps"],
            "non_goals": ["Do not execute or assign work"],
            "prerequisites": [], **changes,
        }

    def proposal(self, *operations, findings=None):
        self.decisions = {}
        for operation in operations:
            self.github.assess(operation)
            target = self.github.issues.get(operation.get("issue"))
            spec = self.github.specs.get(operation.get("spec_path"))
            self.decisions[operation["decision_id"]] = Decision(
                digest(operation), inventory_digest(tuple(self.github.issues.values())),
                target.revision if target else None, spec.revision if spec else None,
                digest([asdict(c) for c in self.github.comments.get(target.number, [])]) if target else None,
                (),
            )
        self.finding_evidence = {}
        for finding in findings or []:
            key = finding["key"]
            if key == "issue:1":
                self.finding_evidence[key] = FindingEvidence(
                    digest(finding), (self.github.issues[1].revision,),
                    digest([asdict(item) for item in self.github.comments[1]]),
                )
            elif key.startswith("spec:") and key[5:] in self.github.specs:
                self.finding_evidence[key] = FindingEvidence(
                    digest(finding), (self.github.specs[key[5:]].revision,), None,
                )
        return {
            "repository": "tylerbutler/acme", "policy_revision": "policy-1",
            "operations": list(operations), "findings": findings or [],
        }

    def execute(self, proposal, **options):
        return Executor(self.github, self.config).execute(
            proposal, decisions=self.decisions, finding_evidence=self.finding_evidence, **options
        )

    def assert_no_writes(self, result, status="incomplete"):
        self.assertEqual(result.status, status, result.recovery)
        self.assertEqual(result.writes, 0)
        self.assertEqual(self.github.mutations, [])

    def test_role_delta_preserves_foreign_readiness_and_human_content(self):
        before = self.github.issues[1]
        result = self.execute(self.proposal(self.labels()))
        self.assertEqual(result.status, "complete/changes", result.recovery)
        after = self.github.issues[1]
        self.assertEqual(after.labels, frozenset({"tracking", "bug", "ready-for-agent", "foreign"}))
        self.assertEqual((after.body, after.title, after.assignees, after.state), (before.body, before.title, before.assignees, before.state))
        self.assertEqual([name for name in self.github.mutations if name != "retain_mutation"], ["add_labels", "remove_label"])
        self.assertEqual(len(result.changes), 6)
        first, second = result.observations
        self.assertEqual(first["before_labels"], sorted(before.labels))
        self.assertEqual(first["observed_labels"], first["expected_labels"])
        self.assertEqual(second["before_labels"], first["observed_labels"])
        self.assertEqual(second["observed_labels"], sorted(after.labels))

    def test_idempotent_label_delta_has_no_mutations(self):
        result = self.execute(self.proposal(self.labels(add=["task"], remove=["bug"])))
        self.assert_no_writes(result, "complete/no changes")

    def test_verified_repairs_do_not_invalidate_independent_decisions(self):
        self.github.issues[2] = replace(self.github.issues[1], number=2, revision="second")
        result = self.execute(self.proposal(
            self.coverage(), self.labels(),
            self.labels(issue=2, decision_id="second", add=["idea"], remove=[]),
        ))
        self.assertEqual(result.status, "complete/changes", result.recovery)
        self.assertEqual(result.creates, 1)
        self.assertIn("tracking", self.github.issues[1].labels)
        self.assertIn("idea", self.github.issues[2].labels)

    def test_executor_rejects_missing_capture_even_with_a_trusted_review(self):
        proposal = self.proposal(self.labels())
        self.assert_no_writes(Executor(self.github, self.config).execute(proposal))

    def test_human_reversal_of_confirmed_repair_is_not_hidden(self):
        original = self.github.issues[1]
        self.github.issues[2] = replace(original, number=2, revision="second")
        proposal = self.proposal(
            self.labels(add=["bug"], remove=[]),
            self.labels(issue=2, decision_id="second", add=["idea"], remove=[]),
        )
        self.github.hooks["retain_mutation", 2] = lambda: self.github.issues.update({
            1: replace(original, revision="human"),
        })
        result = self.execute(proposal)
        self.assertEqual(result.status, "incomplete")
        self.assertNotIn("bug", self.github.issues[1].labels)
        self.assertNotIn("idea", self.github.issues[2].labels)

    def test_role_change_requires_capacity_for_both_requests_and_reporting(self):
        for writes in (5, 6):
            with self.subTest(writes=writes):
                self.config = replace(self.config, max_writes=writes)
                before = self.github.issues[1]
                self.assert_no_writes(self.execute(self.proposal(self.labels())))
                self.assertEqual(self.github.issues[1], before)
        self.config = replace(self.config, max_writes=7)
        result = self.execute(self.proposal(self.labels()))
        self.assertEqual(result.status, "complete/changes", result.recovery)
        self.assertEqual(result.writes, 6)

    def test_pending_removal_blocks_the_entire_role_swap(self):
        key = f"labels:1:remove_label:{digest('task')}"
        self.github.mutation_records[key] = MutationRecord(
            key, 1, "remove_label", digest("task"), self.github.run, "pending",
        )
        self.assert_no_writes(self.execute(self.proposal(self.labels())))

    def test_short_role_budget_preserves_space_for_independent_report(self):
        self.config = replace(self.config, max_writes=8)
        finding = {"key": "spec:docs/specs/0099-example.md", "content": "Check evidence", "resolved": False}
        before = self.github.issues[1]
        result = self.execute(self.proposal(self.labels(), findings=[finding]))
        self.assertEqual(result.status, "incomplete")
        self.assertEqual(self.github.issues[1], before)
        self.assertEqual(len(self.github.comments[99]), 1)

    def test_role_preflight_accounts_for_repeated_inventory_scans(self):
        for limits in ({"max_issue_records": 10}, {"max_pages": 26}, {"max_reads": 64}):
            with self.subTest(limits=limits):
                self.setUp()
                self.github.page_size = 1
                self.github.comments[1] = [Comment(n, "Discussion") for n in range(3)]
                self.config = replace(self.config, **limits)
                self.assert_no_writes(self.execute(self.proposal(self.labels())))

    def test_strict_schema_rejects_smuggled_payloads_before_reads(self):
        cases = []
        for key, value in (
            ("kind", "assign"), ("issue", True), ("issue", -1),
            ("add", ["ready-for-agent"]), ("remove", ["blocked"]),
            ("add", ["bug", "bug"]), ("endpoint", "/repos/other/repo/issues"),
            ("assignees", ["copilot"]), ("add", ["task", "tracking"]),
        ):
            operation = self.labels(**{key: value})
            if key == "add" and value == ["task", "tracking"]:
                operation["remove"] = ["task"]
            cases.append(operation)
        for operation in cases:
            with self.subTest(operation=operation):
                result = self.execute(self.proposal(operation))
                self.assert_no_writes(result, "failed")
                self.assertEqual(result.reads, 0)

    def test_strict_envelope_and_finite_types(self):
        for change in (
            {"repository": "attacker/repo"}, {"extra": "arbitrary"},
            {"findings": [{"key": "issue:1", "content": "y", "resolved": 1}]},
            {"operations": [{"kind": ["labels"]}]},
            {"policy_revision": float("nan")},
        ):
            with self.subTest(change=change):
                proposal = self.proposal()
                proposal.update(change)
                self.assert_no_writes(self.execute(proposal), "failed")

    def test_unbound_decision_or_conflicting_human_choice_blocks(self):
        for changes in (
            {"operation_digest": "forged"}, {"clear": False}, {"complete": False},
            {"human_conflict": True}, {"evidence": ()},
        ):
            with self.subTest(changes=changes):
                operation = self.labels()
                proposal = self.proposal(operation)
                self.github.assess(operation, **changes)
                self.assert_no_writes(self.execute(proposal))

    def test_closed_issue_and_pull_request_are_not_repair_targets(self):
        for changes in ({"state": "closed"}, {"is_pull_request": True}):
            with self.subTest(changes=changes):
                self.github.issues[1] = replace(self.github.issues[1], **changes)
                self.assert_no_writes(self.execute(self.proposal(self.labels())))

    def test_role_correction_must_leave_exactly_one_role(self):
        for operation in (
            self.labels(add=["bug"], remove=["task"]),
            self.labels(add=["tracking"], remove=[]),
        ):
            with self.subTest(operation=operation):
                self.assert_no_writes(self.execute(self.proposal(operation)))

    def test_repository_lock_is_mandatory_even_for_manual_invocation(self):
        for available, acquired in ((False, True), (True, False)):
            with self.subTest(available=available):
                self.github.lock_available = available
                self.github.lock_acquired = acquired
                self.assert_no_writes(self.execute(self.proposal(self.labels())))

    def test_run_provenance_and_policy_must_be_verified(self):
        proposal = self.proposal(self.labels())
        self.github.untrusted_runs.add("100")
        self.assert_no_writes(self.execute(proposal))
        self.github.untrusted_runs.clear()
        self.github.context = replace(self.github.context, policy_revision="new-policy")
        self.assert_no_writes(self.execute(proposal))

    def test_fresh_human_edit_discards_operation(self):
        proposal = self.proposal(self.labels())
        self.github.hooks["read_context", 3] = lambda: self.github.issues.update({
            1: replace(self.github.issues[1], revision="human-2", body="A new explicit human choice")
        })
        self.assert_no_writes(self.execute(proposal))

    def test_spec_policy_and_decision_change_before_mutation(self):
        for kind in ("spec", "policy", "decision"):
            with self.subTest(kind=kind):
                self.setUp()
                operation = self.reference()
                proposal = self.proposal(operation)

                def change():
                    if kind == "spec":
                        spec = self.github.specs[operation["spec_path"]]
                        self.github.specs[spec.path] = replace(spec, revision="changed")
                    elif kind == "policy":
                        self.github.context = replace(self.github.context, policy_revision="changed")
                    else:
                        self.github.decisions["reference"] = replace(self.github.decisions["reference"], revision="changed")

                self.github.hooks["read_context", 3] = change
                self.assert_no_writes(self.execute(proposal))

    def test_concurrent_human_edit_during_label_write_is_not_undone(self):
        def human_edit():
            self.github.issues[1] = replace(
                self.github.issues[1], body="Human amendment", revision="human",
                labels=self.github.issues[1].labels | {"human-label"},
            )
        self.github.hooks["add_labels", 1] = human_edit
        result = self.execute(self.proposal(self.labels()))
        self.assertEqual(result.status, "failed", result.recovery)
        self.assertEqual(self.github.mutations, ["retain_mutation", "add_labels"])
        self.assertEqual(self.github.issues[1].body, "Human amendment")
        self.assertIn("human-label", self.github.issues[1].labels)
        self.assertIn("task", self.github.issues[1].labels)
        self.assertIn("human-label", result.observations[0]["observed_labels"])
        self.assertNotIn("human-label", result.observations[0]["before_labels"])

    def test_partial_role_repair_stops_subsequent_repairs(self):
        def denied():
            raise PermissionError("Label removal denied")
        self.github.hooks["remove_label", 1] = denied
        result = self.execute(self.proposal(self.labels(), self.reference()))
        self.assertEqual(result.status, "failed", result.recovery)
        self.assertEqual(self.github.mutations, [
            "retain_mutation", "add_labels", "retain_mutation",
            "retain_mutation", "remove_label",
        ])
        self.assertIn("tracking", self.github.issues[1].labels)
        self.assertEqual(self.github.comments[1], [])

    def test_reference_comment_is_append_only_and_deduplicated(self):
        self.github.comments[1] = [Comment(7, "Human content")]
        proposal = self.proposal(self.reference())
        first = self.execute(proposal)
        second = self.execute(self.proposal(self.reference()))
        self.assertEqual(first.status, "complete/changes", first.recovery)
        self.assertEqual(second.status, "complete/no changes", second.recovery)
        self.assertEqual(len(self.github.comments[1]), 2)
        self.assertEqual(self.github.comments[1][0].body, "Human content")
        self.assertIn("https://github.com/tylerbutler/acme/blob/main/docs/specs/0099-example.md", self.github.comments[1][1].body)
        self.assertIn("old-spec.md", self.github.comments[1][1].body)
        self.assertIn("spec-1", self.github.comments[1][1].body)
        self.assertNotIn("authorization", self.github.comments[1][1].body)

    def test_lost_comment_response_is_not_retried_and_next_run_rereads(self):
        original = self.github.add_comment

        def lost(issue, body):
            comment = original(issue, body)
            self.github.add_comment = original
            raise TimeoutError("Lost comment response")

        self.github.add_comment = lost
        proposal = self.proposal(self.reference())
        result = self.execute(proposal)
        self.assertEqual(result.status, "failed")
        self.assertEqual(len(self.github.comments[1]), 1)
        self.assertTrue(any("uncertain" in item for item in result.recovery))
        result = self.execute(self.proposal(self.reference()))
        self.assertEqual(result.status, "complete/no changes", result.recovery)
        self.assertEqual(len(self.github.comments[1]), 1)

    def test_create_confirms_pending_and_retained_binding_before_creation(self):
        result = self.execute(self.proposal(self.coverage()))
        self.assertEqual(result.status, "complete/changes", result.recovery)
        self.assertEqual(self.github.mutations, [
            "retain_mutation", "add_comment", "retain_mutation", "retain_operation",
            "create_tracker", "retain_operation", "retain_mutation", "add_comment",
            "retain_mutation", "retain_operation",
        ])
        created = self.github.issues[200]
        self.assertEqual(created.labels, frozenset({"tracking", "blocked"}))
        self.assertEqual(created.assignees, ())
        self.assertIn("## Completion checks", created.body)
        self.assertIn("## Prerequisites", created.body)
        self.assertNotIn("grants no", created.body)
        record = next(iter(self.github.operations.values()))
        self.assertEqual(record.state, "created")
        self.assertEqual(record.issue_number, 200)
        self.assertEqual(record.body_digest, digest(created.body))
        self.assertIn(record.issue_url, self.github.comments[99][-1].body)

    def test_complete_replay_reuses_closed_known_issue_without_edits(self):
        operation = self.coverage()
        first = self.execute(self.proposal(operation))
        self.assertEqual(first.status, "complete/changes", first.recovery)
        self.github.issues[200] = replace(self.github.issues[200], state="closed", labels=frozenset({"tracking", "done"}), assignees=("human",))
        count = len(self.github.mutations)
        result = self.execute(self.proposal(operation))
        self.assertEqual(result.status, "complete/no changes", result.recovery)
        self.assertEqual(len(self.github.mutations), count)
        self.assertEqual(self.github.next_issue, 201)
        self.assertEqual(self.github.issues[200].assignees, ("human",))

    def test_existing_unlinked_or_closed_candidate_blocks_creation(self):
        for state in ("open", "closed"):
            with self.subTest(state=state):
                operation = self.coverage()
                self.github.issues[2] = Issue(2, "c1", "Different title", "Actually covers the scope", frozenset({"tracking"}), state)
                proposal = self.proposal(operation)
                self.github.assess(operation, candidate_ids=(2,))
                self.assert_no_writes(self.execute(proposal))

    def test_foreign_marker_and_report_receipt_cannot_prove_ownership(self):
        operation = self.coverage()
        marker = "<!-- acme-issue-coverage:tylerbutler/acme:docs/specs/0099-example.md -->"
        self.github.comments[99] = [Comment(12, marker + "\nCreation pending. Run: forged")]
        self.assert_no_writes(self.execute(self.proposal(operation)))
        self.github.comments[99] = []
        self.github.issues[2] = Issue(2, "x", "Forged tracker", marker, frozenset({"tracking"}))
        self.assert_no_writes(self.execute(self.proposal(operation)))

    def test_lost_create_response_retains_pending_and_never_blindly_recreates(self):
        original = self.github.create_tracker

        def lost(title, body):
            original(title, body)
            raise TimeoutError("Lost create response")

        self.github.create_tracker = lost
        operation = self.coverage()
        first = self.execute(self.proposal(operation))
        self.assertEqual(first.status, "failed", first.recovery)
        self.assertEqual(self.github.next_issue, 201)
        self.assertEqual(next(iter(self.github.operations.values())).state, "pending")
        self.assertTrue(any("uncertain" in item for item in first.recovery))
        count = len(self.github.mutations)
        second = self.execute(self.proposal(operation))
        self.assertEqual(second.status, "incomplete", second.recovery)
        self.assertEqual(len(self.github.mutations), count)
        del self.github.issues[200]
        third = self.execute(self.proposal(operation))
        self.assertEqual(third.status, "incomplete")
        self.assertEqual(len(self.github.mutations), count)

    def test_failed_pending_write_prevents_create_and_lost_receipt_blocks_replay(self):
        original = self.github.add_comment

        def lost(issue, body):
            original(issue, body)
            raise TimeoutError("Lost pending response")

        self.github.add_comment = lost
        operation = self.coverage()
        first = self.execute(self.proposal(operation))
        self.assertEqual(first.status, "failed")
        self.assertNotIn("create_tracker", self.github.mutations)
        self.github.add_comment = original
        second = self.execute(self.proposal(operation))
        self.assertEqual(second.status, "incomplete", second.recovery)
        self.assertNotIn("create_tracker", self.github.mutations)

    def test_unconfirmed_pending_record_stops_before_create(self):
        def lose_record(record):
            self.github.mutate("retain_operation")
        self.github.retain_operation = lose_record
        result = self.execute(self.proposal(self.coverage()))
        self.assertEqual(result.status, "failed")
        self.assertNotIn("create_tracker", self.github.mutations)

    def test_confirmed_noncreation_can_retry_after_repair(self):
        original = self.github.create_tracker

        def rejected(title, body):
            self.github.mutate("create_tracker")
            raise ConfirmedNonCreation("Validation rejected request without creating")

        self.github.create_tracker = rejected
        operation = self.coverage()
        first = self.execute(self.proposal(operation))
        self.assertEqual(first.status, "failed", first.recovery)
        self.assertEqual(next(iter(self.github.operations.values())).state, "rejected")
        self.github.create_tracker = original
        self.github.run = replace(self.github.run, run_id="101")
        self.github.context = replace(self.github.context, run=self.github.run)
        second = self.execute(self.proposal(operation))
        self.assertEqual(second.status, "complete/changes", second.recovery)
        self.assertEqual(self.github.next_issue, 201)

    def test_return_link_failure_preserves_known_issue_and_replay_repairs_only_link(self):
        def failure():
            raise ConfirmedNoMutation("GitHub rejected the terminal comment without writing")
        self.github.hooks["add_comment", 2] = failure
        operation = self.coverage()
        first = self.execute(self.proposal(operation))
        self.assertEqual(first.status, "failed", first.recovery)
        record = next(iter(self.github.operations.values()))
        self.assertEqual((record.state, record.issue_number), ("links pending", 200))
        second = self.execute(self.proposal(operation))
        self.assertEqual(second.status, "complete/changes", second.recovery)
        self.assertEqual(self.github.calls["create_tracker"], 1)
        self.assertEqual(next(iter(self.github.operations.values())).state, "created")

    def test_forged_expired_or_inconsistent_provenance_blocks_replay(self):
        operation = self.coverage()
        self.execute(self.proposal(operation))
        original = next(iter(self.github.operations.values()))
        count = len(self.github.mutations)
        for record in (
            replace(original, body_digest="f" * 64),
            replace(original, receipt_digest="f" * 64),
            replace(original, evidence_digest="f" * 64),
            replace(original, run=replace(original.run, workflow_id="forged")),
        ):
            with self.subTest(record=record):
                self.github.operations[original.key] = record
                result = self.execute(self.proposal(operation))
                self.assertEqual(result.status, "incomplete", result.recovery)
                self.assertEqual(len(self.github.mutations), count)
        self.github.operations[original.key] = original
        self.github.untrusted_runs.add(original.run.run_id)
        result = self.execute(self.proposal(operation))
        self.assertEqual(result.status, "incomplete")
        self.assertEqual(len(self.github.mutations), count)

    def test_deleted_known_issue_does_not_create_replacement(self):
        operation = self.coverage()
        self.execute(self.proposal(operation))
        del self.github.issues[200]
        count = len(self.github.mutations)
        result = self.execute(self.proposal(operation))
        self.assertEqual(result.status, "incomplete", result.recovery)
        self.assertEqual(len(self.github.mutations), count)

    def test_new_candidate_after_pending_receipt_stops_creation(self):
        operation = self.coverage()

        def concurrent_tracker():
            self.github.issues[7] = Issue(7, "manual", "Manual tracker", "Covers this scope", frozenset({"tracking"}))

        self.github.hooks["retain_operation", 1] = concurrent_tracker
        result = self.execute(self.proposal(operation))
        self.assertEqual(result.status, "incomplete", result.recovery)
        self.assertNotIn("create_tracker", self.github.mutations)
        self.assertEqual(next(iter(self.github.operations.values())).state, "pending")

    def test_lifecycle_pending_or_missing_runtime_never_gets_fallback(self):
        operation = self.coverage()
        path = operation["spec_path"]
        self.github.specs[path] = replace(self.github.specs[path], lifecycle_source=5)
        for state in (
            None,
            Lifecycle(5, None, True, "https://github.com/tylerbutler/acme/pull/8", "pending receipt 17", "pending"),
        ):
            with self.subTest(state=state):
                self.github.lifecycle[5] = state
                result = self.execute(self.proposal(operation))
                self.assert_no_writes(result)
                self.assertTrue(any("Lifecycle 0022" in item for item in result.recovery))

    def test_lifecycle_reference_requires_per_source_serialization(self):
        operation = self.reference()
        self.github.specs[operation["spec_path"]] = replace(self.github.specs[operation["spec_path"]], lifecycle_source=5)
        self.github.lifecycle[5] = Lifecycle(5, 1, False, "https://github.com/tylerbutler/acme/pull/8", "created 1", "created")
        proposal = self.proposal(operation)
        self.assert_no_writes(self.execute(proposal))
        self.github.source_available = True

        def check_lock():
            self.assertIn(5, self.github.sources_locked)
        self.github.hooks["add_comment", 1] = check_lock
        result = self.execute(proposal)
        self.assertEqual(result.status, "complete/changes", result.recovery)

    def test_lifecycle_label_target_also_requires_coordination(self):
        self.github.issues[1] = replace(self.github.issues[1], lifecycle_source=5)
        self.github.lifecycle[5] = Lifecycle(5, 1, False, "accepted-pr", "created 1", "created")
        self.assert_no_writes(self.execute(self.proposal(self.labels(add=["bug"], remove=[]))))

    def test_rename_requires_verified_identity_mapping(self):
        operation = self.coverage()
        self.github.specs[operation["spec_path"]] = replace(self.github.specs[operation["spec_path"]], renamed_from="docs/specs/old.md")
        self.assert_no_writes(self.execute(self.proposal(operation)))

    def test_no_write_mode_has_zero_mutations_including_receipts_and_reports(self):
        finding = {"key": "issue:1", "content": "A decision is needed", "resolved": False}
        result = self.execute(self.proposal(self.labels(), self.reference(), self.coverage(), findings=[finding]), no_write=True)
        self.assert_no_writes(result, "complete/no changes")
        self.assertTrue(result.no_write)
        self.assertEqual(len(result.findings), 1)
        self.assertTrue(any("would_create" in item for item in result.observations))

    def test_findings_changed_resolved_and_returned_content_publish_once(self):
        a = {"key": "issue:1", "content": "Needs review", "resolved": False}
        b = {"key": "issue:1", "content": "Needs a different review", "resolved": False}
        resolved = {**b, "resolved": True}
        for finding in (a, a, b, b, resolved, resolved, a, a):
            result = self.execute(self.proposal(findings=[finding]))
            self.assertIn(result.status, {"complete/changes", "complete/no changes"}, result.recovery)
        self.assertEqual(len(self.github.comments[99]), 4)
        self.assertIn("Resolved:", self.github.comments[99][2].body)

    def test_stale_resolution_is_not_published_or_previewed(self):
        for key in ("issue:1", "spec:docs/specs/0099-example.md"):
            for preview in (False, True):
                with self.subTest(key=key, preview=preview):
                    self.setUp()
                    proposal = self.proposal(findings=[{"key": key, "content": "Gap closed", "resolved": True}])
                    if key.startswith("issue:"):
                        self.github.issues[1] = replace(self.github.issues[1], body="Gap reopened", revision="new")
                    else:
                        path = key.split(":", 1)[1]
                        self.github.specs[path] = replace(self.github.specs[path], revision="new")
                    result = self.execute(proposal, no_write=preview)
                    self.assert_no_writes(result)
                    self.assertEqual(result.findings, [])
                    self.assertIn("stale", result.recovery[0])

    def test_changed_discussion_after_finding_intent_blocks_publication(self):
        self.github.comments[1].append(Comment(7, "Gap closed"))
        proposal = self.proposal(findings=[{"key": "issue:1", "content": "Gap closed", "resolved": True}])
        self.github.hooks["retain_mutation", 1] = lambda: self.github.comments[1].append(Comment(8, "Reopened"))
        result = self.execute(proposal)
        self.assertEqual(result.status, "incomplete", result.recovery)
        self.assertEqual(result.findings, [])
        self.assertEqual(self.github.comments[99], [])
        self.assertIn("stale", result.recovery[0])

    def test_changed_resolution_cannot_reuse_an_evidence_binding(self):
        proposal = self.proposal(findings=[{"key": "issue:1", "content": "Review", "resolved": False}])
        proposal["findings"][0]["resolved"] = True
        self.assert_no_writes(self.execute(proposal))

    def test_reporting_failure_is_failed_not_durable_success(self):
        def denied():
            raise PermissionError("Report denied")
        self.github.hooks["add_comment", 1] = denied
        result = self.execute(self.proposal(findings=[{"key": "issue:1", "content": "A finding", "resolved": False}]))
        self.assertEqual(result.status, "failed")
        self.assertEqual(self.github.comments[99], [])

    def test_denied_reads_stop_without_alternative_endpoints(self):
        def denied():
            raise PermissionError("Evidence denied")
        self.github.hooks["list_issues", 1] = denied
        result = self.execute(self.proposal(self.coverage()))
        self.assert_no_writes(result)
        self.assertIn("PermissionError", result.recovery[0])
        self.assertEqual(self.github.calls["list_issues"], 1)

    def test_pagination_and_request_record_comment_bounds(self):
        for changes in (
            {"max_reads": 3}, {"max_pages": 1}, {"max_issue_records": 1},
            {"max_open_issues": 1}, {"max_comments": 1}, {"max_writes": 6},
        ):
            with self.subTest(changes=changes):
                self.setUp()
                self.github.page_size = 1
                self.github.comments[99] = [Comment(7, "one"), Comment(8, "two")]
                self.config = replace(self.config, **changes)
                result = self.execute(self.proposal(self.coverage()))
                self.assert_no_writes(result)
                self.assertLessEqual(result.reads, self.config.max_reads)

    def test_repeated_cursor_is_incomplete_not_absence(self):
        def truncated(cursor):
            self.github.call("list_issues")
            return Page((), "same")
        self.github.list_issues = truncated
        self.assert_no_writes(self.execute(self.proposal(self.coverage())))

    def test_deadline_reserves_terminal_time(self):
        proposal = self.proposal(self.coverage())
        ticks = iter([0, 591, 591, 591, 591])
        executor = Executor(self.github, self.config, clock=lambda: next(ticks, 591))
        self.assert_no_writes(executor.execute(proposal, decisions=self.decisions))

    def test_invalid_budget_configuration_is_rejected(self):
        for changes in (
            {"max_reads": True}, {"max_writes": 0}, {"terminal_seconds": 600},
            {"max_seconds": float("inf")}, {"repository": "other/repo"},
        ):
            with self.subTest(changes=changes):
                with self.assertRaises(ValueError):
                    replace(self.config, **changes)

    def test_limits_are_required_not_accepted_rollout_defaults(self):
        with self.assertRaises(TypeError):
            ExecutorConfig("tylerbutler/acme", 99, "12", ".github/workflows/management.yml")

    def test_lost_comment_with_absent_or_delayed_result_never_blindly_retries(self):
        original = self.github.add_comment

        def lost(issue, body):
            self.github.mutate("add_comment")
            raise TimeoutError("Unknown request outcome")

        self.github.add_comment = lost
        operation = self.reference()
        first = self.execute(self.proposal(operation))
        self.assertEqual(first.status, "failed")
        self.assertEqual(self.github.comments[1], [])
        self.github.add_comment = original
        writes = len(self.github.mutations)
        second = self.execute(self.proposal(operation))
        self.assertEqual(second.status, "incomplete", second.recovery)
        self.assertEqual(len(self.github.mutations), writes)
        self.assertEqual(self.github.calls["add_comment"], 1)

    def test_lost_label_response_with_absent_result_never_blindly_retries(self):
        original = self.github.add_labels

        def lost(issue, labels):
            self.github.mutate("add_labels")
            raise TimeoutError("Unknown label outcome")

        self.github.add_labels = lost
        operation = self.labels()
        first = self.execute(self.proposal(operation))
        self.assertEqual(first.status, "failed")
        self.github.add_labels = original
        writes = len(self.github.mutations)
        second = self.execute(self.proposal(operation))
        self.assertEqual(second.status, "incomplete", second.recovery)
        self.assertEqual(len(self.github.mutations), writes)

    def test_lost_applied_label_response_rereads_before_remaining_delta(self):
        original = self.github.add_labels

        def lost(issue, labels):
            original(issue, labels)
            self.github.add_labels = original
            raise TimeoutError("Lost applied label response")

        self.github.add_labels = lost
        operation = self.labels()
        self.assertEqual(self.execute(self.proposal(operation)).status, "failed")
        result = self.execute(self.proposal(operation))
        self.assertEqual(result.status, "complete/changes", result.recovery)
        self.assertEqual(self.github.calls["add_labels"], 1)
        self.assertNotIn("task", self.github.issues[1].labels)
        self.assertIn("tracking", self.github.issues[1].labels)

    def test_human_comment_deletion_is_reported_not_recreated(self):
        operation = self.reference()
        self.assertEqual(self.execute(self.proposal(operation)).status, "complete/changes")
        self.github.comments[1] = []
        writes = len(self.github.mutations)
        result = self.execute(self.proposal(operation))
        self.assertEqual(result.status, "incomplete", result.recovery)
        self.assertEqual(len(self.github.mutations), writes)

    def test_missing_known_return_receipt_is_not_silently_complete(self):
        operation = self.coverage()
        self.assertEqual(self.execute(self.proposal(operation)).status, "complete/changes")
        self.github.comments[99].pop()
        writes = len(self.github.mutations)
        result = self.execute(self.proposal(operation))
        self.assertEqual(result.status, "incomplete", result.recovery)
        self.assertEqual(len(self.github.mutations), writes)

    def test_lost_finding_publication_does_not_retry_absent_comment(self):
        original = self.github.add_comment

        def lost(issue, body):
            self.github.mutate("add_comment")
            raise TimeoutError("Unknown report outcome")

        self.github.add_comment = lost
        proposal = self.proposal(findings=[{"key": "issue:1", "content": "Review this scope", "resolved": False}])
        first = self.execute(proposal)
        self.assertEqual(first.status, "failed")
        self.github.add_comment = original
        writes = len(self.github.mutations)
        second = self.execute(proposal)
        self.assertEqual(second.status, "incomplete", second.recovery)
        self.assertEqual(len(self.github.mutations), writes)

    def test_coverage_for_spec_0023_reuses_186_even_if_model_claims_a_gap(self):
        path = "docs/specs/0023-scheduled-issue-management.md"
        self.github.specs[path] = Spec(path, "spec-0023", "Existing coverage is #186", status="proposed")
        self.github.issues[186] = Issue(186, "existing", "Implementation tracker", "Coordinates this spec", frozenset({"tracking"}))
        result = self.execute(self.proposal(self.coverage(spec_path=path)))
        self.assert_no_writes(result)
        self.assertTrue(any("#186" in item for item in result.recovery))

    def test_proposed_paused_and_superseded_scopes_remain_visible_without_authorization(self):
        for status in ("proposed", "paused", "deferred", "superseded"):
            with self.subTest(status=status):
                self.setUp()
                operation = self.coverage()
                path = operation["spec_path"]
                revision = "a" * 40
                self.github.specs[path] = replace(
                    self.github.specs[path], status=status,
                    proposed_url=f"https://github.com/tylerbutler/acme/blob/{revision}/{path}",
                    proposed_revision=revision,
                )
                result = self.execute(self.proposal(operation))
                self.assertEqual(result.status, "complete/changes", result.recovery)
                body = self.github.issues[200].body
                self.assertIn(f"Observed scope status: {status}", body)
                self.assertIn("Proposed spec URL:", body)
                self.assertIn(f"Captured PR revision: {revision}", body)
                self.assertEqual(self.github.issues[200].labels, frozenset({"tracking", "blocked"}))

    def test_unverified_scope_or_unbound_proposed_revision_prevents_create(self):
        for change in (
            {"status": "unverified"},
            {"proposed_url": "https://github.com/other/repo/blob/head/docs/specs/a.md"},
            {"proposed_revision": "a" * 40},
        ):
            with self.subTest(change=change):
                self.setUp()
                path = self.coverage()["spec_path"]
                self.github.specs[path] = replace(self.github.specs[path], **change)
                self.assert_no_writes(self.execute(self.proposal(self.coverage())))

    def test_stable_finding_keys_cannot_be_run_ids_or_arbitrary_reminder_ids(self):
        for key in ("run:100", "reminder:2026-12-18", "issue:1:100", "spec:../../outside"):
            with self.subTest(key=key):
                result = self.execute(self.proposal(findings=[{"key": key, "content": "Unchanged", "resolved": False}]))
                self.assert_no_writes(result, "failed")
        result = self.execute(self.proposal(findings=[{"key": "issue:500", "content": "Unknown scope", "resolved": False}]))
        self.assert_no_writes(result)

    def test_terminal_receipts_finish_inside_reserved_time_without_new_repairs(self):
        current = [0]
        original = self.github.create_tracker

        def near_deadline(title, body):
            created = original(title, body)
            current[0] = 595
            return created

        self.github.create_tracker = near_deadline
        proposal = self.proposal(self.coverage())
        result = Executor(self.github, self.config, clock=lambda: current[0]).execute(proposal, decisions=self.decisions)
        self.assertEqual(result.status, "complete/changes", result.recovery)
        self.assertEqual(next(iter(self.github.operations.values())).state, "created")
        self.assertEqual(self.github.deadline, 600)

    def test_late_backend_read_is_incomplete_before_any_write(self):
        current = [0]
        self.github.hooks["read_context", 1] = lambda: current.__setitem__(0, 601)
        proposal = self.proposal(self.coverage())
        result = Executor(self.github, self.config, clock=lambda: current[0]).execute(proposal, decisions=self.decisions)
        self.assert_no_writes(result)
        self.assertEqual(result.reads, 1)

    def test_denied_read_after_label_write_preserves_partial_outcome(self):
        def denied():
            raise PermissionError("Readback denied after the confirmed write")

        original = self.github.add_labels

        def apply_then_deny(issue, labels):
            original(issue, labels)
            self.github.hooks["read_issue", self.github.calls["read_issue"] + 1] = denied

        self.github.add_labels = apply_then_deny
        result = self.execute(self.proposal(self.labels(), self.reference()))
        self.assertEqual(result.status, "incomplete", result.recovery)
        self.assertEqual(self.github.calls["add_labels"], 1)
        self.assertNotIn("remove_label", self.github.mutations)
        self.assertIn("tracking", self.github.issues[1].labels)
        self.assertEqual(result.last_confirmed_write, "add_labels")
        self.assertEqual(result.observations[0]["observed_labels"], None)
        self.assertGreater(result.reads, 0)
        self.assertEqual(self.github.comments[1], [])

    def test_denied_publication_readback_is_failed_delivery(self):
        original = self.github.add_comment

        def publish_then_deny(issue, body):
            comment = original(issue, body)

            def denied():
                raise PermissionError("Publication readback denied")

            self.github.hooks["list_comments", self.github.calls["list_comments"] + 1] = denied
            return comment

        self.github.add_comment = publish_then_deny
        result = self.execute(self.proposal(findings=[{
            "key": "issue:1", "content": "A finding", "resolved": False,
        }]))
        self.assertEqual(result.status, "failed", result.recovery)
        self.assertEqual(len(self.github.comments[99]), 1)
        self.assertEqual(self.github.calls["add_comment"], 1)
        self.assertTrue(any("publication readback" in item for item in result.recovery))


if __name__ == "__main__":
    unittest.main()
