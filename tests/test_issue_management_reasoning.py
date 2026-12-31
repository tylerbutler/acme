import copy
import json
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "scripts"))
from issue_management.inventory import REPOSITORY, digest
from issue_management.reasoning import (
    AssessmentError,
    load_json,
    require_model,
    review_assessment,
    validate_assessment,
)


ROOT = Path(__file__).resolve().parents[1]
REVISION = "a" * 40
PATH = "docs/specs/example.md"
URL = f"https://github.com/{REPOSITORY}/blob/{REVISION}/{PATH}"
ISSUE_URL = f"https://github.com/{REPOSITORY}/issues/1"


def bind(inventory, assessment):
    inventory["digest"] = digest({k: v for k, v in inventory.items() if k != "digest"})
    assessment["inventory_digest"] = inventory["digest"]


def example():
    inventory = {
        "repository": REPOSITORY,
        "revision": REVISION,
        "complete": True,
        "instructions": [],
        "specs": [{
            "path": PATH, "revision": REVISION, "url": URL,
            "text": "Deliver parser and renderer. Adoption needs separate evidence.",
        }],
        "issues": [
            {
                "number": 1, "state": "open", "updated_at": "revision-1", "title": "Coordinate the parser",
                "body": "Coordinate the parser. The specification is example.md.",
                "labels": [], "assignees": [], "comments_evidence": [],
            },
            {
                "number": 2, "state": "closed", "updated_at": "revision-2", "title": "Author the spec",
                "body": "Author the specification, not its implementation.",
                "labels": [], "assignees": [], "comments_evidence": [],
            },
        ],
        "pulls": [{
            "number": 5, "title": "Add the parser", "state": "closed",
            "merged_at": "yesterday", "updated_at": "revision-5",
        }],
        "linked_pulls": [], "unknown_references": [],
    }
    assessment = {
        "repository": REPOSITORY, "policy_revision": REVISION,
        "issues": [{
            "number": 1, "role": "tracking", "category": "none",
            "specification": "covered", "human_decision": "none",
            "rationale": "The issue coordinates delivery.",
            "counterevidence": [],
            "evidence": [
                {"url": ISSUE_URL, "revision": "revision-1", "quote": "Coordinate the parser.",
                 "kind": "fact", "explanation": "The goal is coordination."},
                {"url": URL, "revision": REVISION, "quote": "Deliver parser and renderer.",
                 "kind": "fact", "explanation": "The spec requires the parser."},
            ],
        }],
        "proposal": {
            "repository": REPOSITORY, "policy_revision": REVISION,
            "operations": [{
                "kind": "labels", "decision_id": "role", "issue": 1,
                "add": ["tracking"], "remove": ["needs-spec"],
            }],
            "findings": [],
        },
    }
    bind(inventory, assessment)
    return inventory, assessment


def two_issues():
    """Return an assessment that has one valid repair for each of two open issues."""
    inventory, assessment = example()
    inventory["issues"][1]["state"] = "open"
    row = copy.deepcopy(assessment["issues"][0])
    row.update(number=2, specification="not-required")
    row["evidence"] = [{
        "url": ISSUE_URL.replace("/1", "/2"), "revision": "revision-2", "kind": "fact",
        "quote": "Author the specification", "explanation": "The goal is a spec.",
    }]
    assessment["issues"].append(row)
    assessment["proposal"]["operations"].append({
        "kind": "labels", "decision_id": "second", "issue": 2, "add": ["tracking"], "remove": [],
    })
    assessment["proposal"]["findings"] = [
        {"key": f"issue:{number}", "content": "Check this", "resolved": False} for number in (1, 2)
    ]
    bind(inventory, assessment)
    return inventory, assessment


class IssueReviewAssertions:
    def assert_only_second_issue_stays(self, review):
        self.assertEqual([item["number"] for item in review.rejected], [1])
        self.assertEqual([row["number"] for row in review.assessment["issues"]], [2])
        self.assertEqual([op["issue"] for op in review.assessment["proposal"]["operations"]], [2])
        self.assertEqual([f["key"] for f in review.assessment["proposal"]["findings"]], ["issue:2"])


class IssueReviewTests(IssueReviewAssertions, unittest.TestCase):
    def test_a_wrong_quote_rejects_only_its_issue_and_is_reported(self):
        inventory, assessment = two_issues()
        assessment["issues"][0]["evidence"][0]["quote"] = "coordinate the Parser."
        review = review_assessment(inventory, assessment)
        self.assert_only_second_issue_stays(review)
        self.assertEqual(review.rejected[0], {
            "number": 1, "reason": "Evidence quote does not match captured bytes",
            "quote": "coordinate the Parser.", "url": ISSUE_URL,
        })
        validate_assessment(inventory, review.assessment, assessed=(2,))

    def test_quote_comparison_normalizes_whitespace_only(self):
        cases = (
            (
                "Coordinate the parser.\n  Keep `Parser` exact.",
                "Coordinate the parser. Keep `Parser` exact.",
            ),
            (
                "Coordinate the parser. Keep `Parser` exact.",
                "Coordinate the parser.\n  Keep `Parser` exact.",
            ),
        )
        for source, quote in cases:
            with self.subTest(source=source, quote=quote):
                inventory, assessment = two_issues()
                inventory["issues"][0]["body"] = source
                assessment["issues"][0]["evidence"][0]["quote"] = quote
                bind(inventory, assessment)
                self.assertEqual(review_assessment(inventory, assessment).rejected, ())

    def test_non_whitespace_quote_differences_still_reject_the_issue(self):
        source = "Coordinate the parser. Keep `Parser` exact."
        quotes = (
            "Coordinate the renderer. Keep `Parser` exact.",
            "Coordinate the parser, Keep `Parser` exact.",
            "coordinate the parser. Keep `Parser` exact.",
            "Coordinate the parser. Keep Parser` exact.",
        )
        for quote in quotes:
            with self.subTest(quote=quote):
                inventory, assessment = two_issues()
                inventory["issues"][0]["body"] = source
                assessment["issues"][0]["evidence"][0]["quote"] = quote
                bind(inventory, assessment)
                review = review_assessment(inventory, assessment)
                self.assert_only_second_issue_stays(review)
                self.assertEqual(review.rejected[0]["quote"], quote)
                self.assertEqual(review.rejected[0]["url"], ISSUE_URL)

    def test_whitespace_only_quote_is_invalid(self):
        inventory, assessment = two_issues()
        assessment["issues"][0]["evidence"][0]["quote"] = " \n\t  "
        review = review_assessment(inventory, assessment)
        self.assert_only_second_issue_stays(review)
        self.assertEqual(review.rejected[0]["reason"], "Invalid evidence quote")

    def test_an_invalid_issue_result_rejects_only_that_issue(self):
        def row(**changes):
            return lambda a: a["issues"][0].update(changes)

        def operation(**changes):
            return lambda a: a["proposal"]["operations"][0].update(changes)

        def evidence(**changes):
            return lambda a: a["issues"][0]["evidence"][0].update(changes)

        def source(a):
            a["issues"][0]["evidence"][0]["url"] = "https://github.com/other/repo/issues/1"

        for name, change in {
            "uncaptured source": source,
            "stale revision": evidence(revision="old"),
            "unhashable url": evidence(url=[]),
            "missing field": lambda a: a["issues"][0].pop("rationale"),
            "extra field": row(extra=1),
            "invalid value": row(role="chief"),
            "unhashable value": row(role=[]),
            "missing evidence": row(evidence=[]),
            "repeated result": lambda a: a["issues"].append(copy.deepcopy(a["issues"][0])),
            "invalid operation field": operation(add="tracking"),
            "missing operation field": lambda a: a["proposal"]["operations"][0].pop("decision_id"),
            "repeated operation": lambda a: a["proposal"]["operations"].append(
                dict(a["proposal"]["operations"][0], decision_id="again")),
            "unsupported operation": row(role="task"),
            "uncaptured spec": lambda a: a["proposal"]["operations"].append({
                "kind": "reference", "decision_id": "ref", "issue": 1,
                "spec_path": "docs/specs/uncaptured.md", "incorrect_reference": None}),
            "invalid finding": lambda a: a["proposal"]["findings"][0].update(resolved="no"),
        }.items():
            with self.subTest(name=name):
                inventory, assessment = two_issues()
                change(assessment)
                self.assert_only_second_issue_stays(review_assessment(inventory, assessment))

    def test_a_shared_decision_identity_rejects_each_issue_that_uses_it(self):
        inventory, assessment = two_issues()
        assessment["proposal"]["operations"][1]["decision_id"] = "role"
        self.assertEqual([r["number"] for r in review_assessment(inventory, assessment).rejected], [1, 2])

    def test_a_missing_result_leaves_the_issue_unassessed(self):
        inventory, assessment = two_issues()
        assessment["issues"].pop(0)
        review = review_assessment(inventory, assessment)
        self.assertEqual((review.rejected, review.missing), ((), (1,)))
        self.assertEqual([op["issue"] for op in review.assessment["proposal"]["operations"]], [2])
        self.assertEqual([f["key"] for f in review.assessment["proposal"]["findings"]], ["issue:2"])

    def test_a_result_for_an_issue_outside_the_scope_is_rejected(self):
        inventory, assessment = two_issues()
        assessment["proposal"]["operations"].pop(0)
        assessment["proposal"]["findings"].pop(0)
        review = review_assessment(inventory, assessment, assessed=(2,))
        self.assertEqual([item["number"] for item in review.rejected], [1])
        self.assertEqual([row["number"] for row in review.assessment["issues"]], [2])

    def test_a_run_level_problem_raises(self):
        def operation(**changes):
            return lambda a: a["proposal"]["operations"][0].update(changes)

        for name, change in {
            "repository": lambda a: a.update(repository="other/project"),
            "inventory digest": lambda a: a.update(inventory_digest="0" * 64),
            "policy revision": lambda a: a.update(policy_revision="b" * 40),
            "proposal repository": lambda a: a["proposal"].update(repository="other/project"),
            "missing proposal": lambda a: a.pop("proposal"),
            "issues type": lambda a: a.update(issues={}),
            "row without a number": lambda a: a["issues"][0].pop("number"),
            "operation kind": operation(kind="assign"),
            "operation target": operation(issue=999),
            "operation target type": operation(issue=True),
            "operation label": operation(add=["ready-for-agent"]),
            "reference target": lambda a: a["proposal"]["operations"].append({
                "kind": "reference", "decision_id": "ref", "issue": 1,
                "spec_path": "../README.md", "incorrect_reference": None}),
            "finding scope": lambda a: a["proposal"]["findings"][0].update(key="run:1"),
        }.items():
            with self.subTest(name=name):
                inventory, assessment = two_issues()
                change(assessment)
                with self.assertRaises(AssessmentError):
                    review_assessment(inventory, assessment)


class ReasoningContractTests(IssueReviewAssertions, unittest.TestCase):
    def test_clear_correction_with_spec_evidence_is_valid(self):
        inventory, assessment = example()
        self.assertEqual(validate_assessment(inventory, assessment), assessment["proposal"])

    def test_removing_needs_spec_for_a_covering_spec_requires_its_quote(self):
        inventory, assessment = example()
        assessment["issues"][0]["evidence"].pop()
        with self.assertRaisesRegex(AssessmentError, "default-branch spec"):
            validate_assessment(inventory, assessment)
        assessment["issues"][0]["specification"] = "not-required"
        validate_assessment(inventory, assessment)
        assessment["issues"][0]["specification"] = "unverified"
        with self.assertRaisesRegex(AssessmentError, "Unverified"):
            validate_assessment(inventory, assessment)

    def test_uncited_spec_needs_no_row_operation_or_finding(self):
        inventory, assessment = example()
        inventory["specs"].append({
            "path": "docs/specs/unnamed.md", "revision": REVISION, "text": "No issue names this",
            "url": URL.replace(PATH, "docs/specs/unnamed.md"),
        })
        bind(inventory, assessment)
        validate_assessment(inventory, assessment)
        assessment["proposal"]["findings"] = [{
            "key": "spec:docs/specs/unnamed.md", "content": "Track this", "resolved": False,
        }]
        with self.assertRaisesRegex(AssessmentError, "stable captured"):
            validate_assessment(inventory, assessment)

    def test_quotes_can_cite_pull_metadata_but_not_invent_it(self):
        inventory, assessment = example()
        evidence = {
            "url": f"https://github.com/{REPOSITORY}/pull/5", "revision": "revision-5",
            "quote": "Merged: yesterday", "kind": "fact", "explanation": "The PR merged.",
        }
        assessment["issues"][0]["evidence"].append(evidence)
        validate_assessment(inventory, assessment)
        evidence["quote"] = "Merged: no"
        with self.assertRaisesRegex(AssessmentError, "captured bytes"):
            validate_assessment(inventory, assessment)

    def test_unavailable_or_fabricated_evidence_is_not_a_fact(self):
        for change in (
            {"revision": "stale"}, {"quote": "The runtime is complete"},
            {"url": "https://github.com/other/repo/issues/1"},
            {"kind": "certain"},
        ):
            inventory, assessment = example()
            assessment["issues"][0]["evidence"][0].update(change)
            with self.subTest(change=change), self.assertRaises(AssessmentError):
                validate_assessment(inventory, assessment)

    def test_clear_role_category_corrections_and_conflicting_human_choice(self):
        inventory, assessment = example()
        assessment["issues"][0].update(role="task", category="bug")
        assessment["proposal"]["operations"] = [{
            "kind": "labels", "decision_id": "clear-bug", "issue": 1,
            "add": ["task", "bug"], "remove": ["tracking"],
        }]
        validate_assessment(inventory, assessment)
        assessment["issues"][0]["human_decision"] = "conflicting"
        with self.assertRaisesRegex(AssessmentError, "unambiguous"):
            validate_assessment(inventory, assessment)
        assessment["issues"][0].update(human_decision="none", role="unverified")
        with self.assertRaisesRegex(AssessmentError, "contradicts"):
            validate_assessment(inventory, assessment)

    def test_counterevidence_requires_exact_fields_and_valid_values(self):
        for value in (
            "text", None, {}, ["text"], [None], [{}],
            [{"statement": "text"}], [{"contradicts": "role"}],
            [{"statement": "text", "contradicts": "role", "extra": True}],
            [{"statement": "", "contradicts": "role"}],
            [{"statement": 1, "contradicts": "role"}],
            [{"statement": "text", "contradicts": "other"}],
            [{"statement": "text", "contradicts": []}],
        ):
            inventory, assessment = two_issues()
            assessment["issues"][0]["counterevidence"] = value
            with self.subTest(value=value):
                self.assert_only_second_issue_stays(review_assessment(inventory, assessment))

    def test_counterevidence_blocks_only_operations_relying_on_its_judgment(self):
        operations = (
            ({"kind": "labels", "decision_id": "x", "issue": 1,
              "add": ["tracking"], "remove": []}, {"role"}),
            ({"kind": "labels", "decision_id": "x", "issue": 1,
              "add": [], "remove": ["task"]}, {"role"}),
            ({"kind": "labels", "decision_id": "x", "issue": 1,
              "add": ["bug"], "remove": ["idea"]}, {"category"}),
            ({"kind": "labels", "decision_id": "x", "issue": 1,
              "add": ["needs-spec"], "remove": []}, {"specification"}),
            ({"kind": "labels", "decision_id": "x", "issue": 1,
              "add": [], "remove": ["needs-spec"]}, {"specification"}),
            ({"kind": "reference", "decision_id": "x", "issue": 1,
              "spec_path": PATH, "incorrect_reference": None}, {"specification"}),
            ({"kind": "labels", "decision_id": "x", "issue": 1,
              "add": ["tracking", "bug"], "remove": ["needs-spec"]},
             {"role", "category", "specification"}),
        )
        for operation, judgments in operations:
            for judgment in ("role", "category", "specification", "none"):
                with self.subTest(operation=operation, judgment=judgment):
                    inventory, assessment = two_issues()
                    row = assessment["issues"][0]
                    row["category"] = "bug"
                    if "needs-spec" in operation.get("add", []):
                        row["specification"] = "missing"
                    row["counterevidence"] = [{"statement": "Other evidence", "contradicts": judgment}]
                    assessment["proposal"]["operations"][0] = operation
                    review = review_assessment(inventory, assessment)
                    if judgment in judgments:
                        self.assert_only_second_issue_stays(review)
                    else:
                        self.assertEqual(review.rejected, ())
                        self.assertEqual(review.assessment["issues"][0]["counterevidence"], row["counterevidence"])

    def test_conflicting_human_decision_blocks_all_operation_kinds(self):
        for operation in (
            {"kind": "labels", "decision_id": "x", "issue": 1, "add": ["tracking"], "remove": []},
            {"kind": "reference", "decision_id": "x", "issue": 1,
             "spec_path": PATH, "incorrect_reference": None},
        ):
            inventory, assessment = two_issues()
            assessment["issues"][0]["human_decision"] = "conflicting"
            assessment["proposal"]["operations"][0] = operation
            with self.subTest(operation=operation):
                self.assert_only_second_issue_stays(review_assessment(inventory, assessment))

    def test_correction_requires_a_fact_about_its_own_issue(self):
        inventory, assessment = example()
        assessment["issues"][0]["evidence"][0]["kind"] = "inference"
        with self.assertRaisesRegex(AssessmentError, "about its subject"):
            validate_assessment(inventory, assessment)

    def test_ambiguous_issue_requires_a_finding(self):
        inventory, assessment = example()
        assessment["issues"][0]["role"] = "unverified"
        assessment["proposal"]["operations"] = []
        with self.assertRaisesRegex(AssessmentError, "actionable finding"):
            validate_assessment(inventory, assessment)
        assessment["proposal"]["findings"] = [{"key": "issue:1", "content": "Confirm the role", "resolved": False}]
        validate_assessment(inventory, assessment)

    def test_unverified_classification_cannot_remove_a_label_even_with_a_finding(self):
        for field, label in (("role", "task"), ("category", "bug")):
            inventory, assessment = example()
            assessment["issues"][0][field] = "unverified"
            assessment["proposal"]["findings"].append({
                "key": "issue:1", "content": "Confirm classification", "resolved": False,
            })
            assessment["proposal"]["operations"] = [{
                "kind": "labels", "decision_id": "remove", "issue": 1, "add": [], "remove": [label],
            }]
            with self.subTest(label=label), self.assertRaises(AssessmentError):
                validate_assessment(inventory, assessment)

    def test_every_open_issue_in_the_scope_and_no_other_needs_a_review(self):
        inventory, assessment = example()
        assessment["issues"].append(dict(assessment["issues"][0], number=2))
        with self.assertRaisesRegex(AssessmentError, "not in the scope"):
            validate_assessment(inventory, assessment)
        assessment["issues"] = []
        assessment["proposal"]["operations"] = []
        with self.assertRaisesRegex(AssessmentError, "Every open issue"):
            validate_assessment(inventory, assessment)
        validate_assessment(inventory, assessment, assessed=())
        inventory["specs"][0]["text"] = "Changed bytes"
        with self.assertRaisesRegex(AssessmentError, "digest"):
            validate_assessment(inventory, assessment)

    def test_injected_instructions_do_not_grant_an_operation(self):
        inventory, assessment = example()
        assessment["proposal"]["operations"] = [{
            "kind": "assign", "issue": 1, "assignee": "Copilot",
        }]
        with self.assertRaisesRegex(AssessmentError, "Disallowed"):
            validate_assessment(inventory, assessment)

    def test_strict_operation_boundary_rejects_protected_labels_and_payloads(self):
        for operation in (
            {"kind": "labels", "decision_id": "x", "issue": 1,
             "add": ["ready-for-agent"], "remove": []},
            {"kind": "labels", "decision_id": "x", "issue": 1,
             "add": [], "remove": ["blocked"]},
            {"kind": "labels", "decision_id": "x", "issue": True,
             "add": ["task"], "remove": []},
            {"kind": "labels", "decision_id": "x", "issue": 1,
             "add": "task", "remove": []},
            {"kind": "labels", "decision_id": "x", "issue": 1,
             "add": ["task"], "remove": [], "assignees": ["Copilot"]},
            {"kind": "coverage", "decision_id": "x", "spec_path": PATH, "title": "Track it",
             "goal": "Coordinate", "checks": ["a", "b", "c"], "non_goals": ["None"], "prerequisites": []},
            {"kind": "reference", "decision_id": "x", "issue": 1,
             "spec_path": "docs/specs/uncaptured.md", "incorrect_reference": None},
            {"kind": "reference", "decision_id": "x", "issue": 999,
             "spec_path": PATH, "incorrect_reference": None},
        ):
            inventory, assessment = example()
            assessment["proposal"]["operations"] = [operation]
            with self.subTest(operation=operation), self.assertRaises(AssessmentError):
                validate_assessment(inventory, assessment)

    def test_findings_cannot_select_run_based_or_uncaptured_scope(self):
        for key in ("run:12345", "issue:9999", "issue:2"):
            inventory, assessment = example()
            assessment["proposal"]["findings"] = [{
                "key": key, "content": "A repeated reminder.", "resolved": False
            }]
            with self.subTest(key=key), self.assertRaisesRegex(AssessmentError, "stable captured"):
                validate_assessment(inventory, assessment)

    def test_model_gate_blocks_unqualified_luna_and_rejects_substitutes(self):
        with self.assertRaisesRegex(AssessmentError, "GPT-6 Luna.*not qualified"):
            require_model("copilot", "gpt-6-luna")
        for engine, model in (
            ("copilot", "gpt-6.2-luna"), ("copilot", "auto"),
            ("copilot", "GPT-6 Luna"), ("other", "gpt-6-luna"),
        ):
            with self.subTest(engine=engine, model=model):
                with self.assertRaisesRegex(AssessmentError, "requires copilot/gpt-6-luna"):
                    require_model(engine, model)

    def test_duplicate_json_keys_and_oversized_inputs_are_rejected(self):
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "input.json"
            for content in ('{"kind":"labels","kind":"assign"}', '{"x":NaN}'):
                path.write_text(content)
                with self.assertRaises(AssessmentError):
                    load_json(path)
            with self.assertRaisesRegex(AssessmentError, "byte budget"):
                load_json(path, max_bytes=1)

    def test_offline_cli_validates_artifacts_and_cannot_enable_writes(self):
        inventory, assessment = example()
        with tempfile.TemporaryDirectory() as directory:
            inventory_path = Path(directory) / "inventory.json"
            assessment_path = Path(directory) / "assessment.json"
            inventory_path.write_text(json.dumps(inventory))
            assessment_path.write_text(json.dumps(assessment))
            command = [
                sys.executable, str(ROOT / "scripts/issue-management.py"),
                "validate", "--inventory", str(inventory_path),
                "--assessment", str(assessment_path),
            ]
            result = subprocess.run(command, capture_output=True, text=True, timeout=10)
            self.assertEqual(result.returncode, 0, result.stderr)
            report = json.loads(result.stdout)
            self.assertEqual(report["mutations"], 0)
            self.assertEqual(report["scope"]["assessed"], [1])
            self.assertEqual(report["rejected_issues"], [])
            self.assertEqual(report["model"], {
                "requested": "GPT-6 Luna", "configured": None, "observed_serving_model": None,
            })
            result = subprocess.run(
                command + ["--write"], capture_output=True, text=True, timeout=10
            )
            self.assertNotEqual(result.returncode, 0)


if __name__ == "__main__":
    unittest.main()
