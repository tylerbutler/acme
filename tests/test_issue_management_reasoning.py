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
    validate_assessment,
)


ROOT = Path(__file__).resolve().parents[1]
REVISION = "a" * 40
PATH = "docs/specs/example.md"
URL = f"https://github.com/{REPOSITORY}/blob/{REVISION}/{PATH}"
ISSUE_URL = f"https://github.com/{REPOSITORY}/issues/1"


def example(status="accepted", completion="partial"):
    inventory = {
        "repository": REPOSITORY,
        "revision": REVISION,
        "complete": True,
        "instructions": [],
        "specs": [{
            "path": PATH, "revision": REVISION, "url": URL,
            "text": "Deliver parser and renderer. Adoption needs separate evidence.",
        }],
        "proposals": [],
        "issues": [{
            "number": 1, "state": "closed", "updated_at": "revision-1",
            "body": "Author the accepted specification, not its implementation.",
            "comments_evidence": [],
        }],
        "linked_pulls": [],
    }
    inventory["digest"] = digest(inventory)
    evidence = [{
        "url": URL, "revision": REVISION, "quote": "Deliver parser and renderer.",
        "kind": "fact", "explanation": "The captured spec requires parser and renderer.",
    }]
    assessment = {
        "repository": REPOSITORY, "inventory_digest": inventory["digest"],
        "policy_revision": REVISION,
        "issues": [{
            "number": 1, "role": "task", "category": "none",
            "specification": "covered", "human_decision": "preserved",
            "rationale": "The closed authoring task does not track delivery.",
            "counterevidence": [],
            "evidence": [{
                "url": ISSUE_URL, "revision": "revision-1",
                "quote": "not its implementation.", "kind": "fact",
                "explanation": "The author explicitly excludes delivery.",
            }],
        }],
        "coverage": [{
            "path": PATH, "revision": REVISION, "acceptance": status,
            "coverage": "missing", "completion": completion,
            "candidates": [{
                "issue": 1, "relation": "authoring", "reason": "Excludes implementation."
            }],
            "remaining": ["Renderer acceptance scenario; then adoption evidence."],
            "rationale": "The authoring task excludes remaining implementation.",
            "evidence": evidence, "counterevidence": [], "next_action": "create",
        }],
        "proposal": {
            "repository": REPOSITORY, "policy_revision": REVISION,
            "operations": [{
                "kind": "coverage", "decision_id": "remaining-renderer",
                "spec_path": PATH, "title": "Track remaining renderer coverage",
                "goal": "Coordinate the existing remaining renderer scope.",
                "checks": ["Track renderer delivery", "Track release", "Record adoption"],
                "non_goals": ["No new implementation or authorization"],
                "prerequisites": [],
            }],
            "findings": [],
        },
    }
    return inventory, assessment


class ReasoningContractTests(unittest.TestCase):
    def test_authored_remaining_scope_examples_are_not_model_qualification(self):
        for status, completion in (
            ("accepted", "unimplemented"), ("accepted", "partial"),
            ("proposed", "unimplemented"), ("paused", "unimplemented"),
            ("deferred", "unimplemented"), ("superseded", "partial"),
            ("accepted", "pending-release"), ("accepted", "pending-adoption"),
        ):
            with self.subTest(status=status, completion=completion):
                inventory, assessment = example(status, completion)
                self.assertEqual(
                    validate_assessment(inventory, assessment),
                    assessment["proposal"],
                )

    def test_unlinked_suitable_tracker_prevents_creation(self):
        inventory, assessment = example()
        row = assessment["coverage"][0]
        row["candidates"][0]["relation"] = "suitable"
        row["candidates"][0]["reason"] = "Scope covers this spec without a link."
        row["coverage"] = "covered"
        with self.assertRaisesRegex(AssessmentError, "clear, complete"):
            validate_assessment(inventory, assessment)
        row["next_action"] = "reuse"
        assessment["proposal"]["operations"] = []
        validate_assessment(inventory, assessment)

    def test_ambiguous_candidate_requires_report_not_routine_confirmation(self):
        inventory, assessment = example()
        row = assessment["coverage"][0]
        row["candidates"][0]["relation"] = "unresolved"
        with self.assertRaisesRegex(AssessmentError, "human review"):
            validate_assessment(inventory, assessment)
        row.update(coverage="unverified", next_action="report")
        assessment["proposal"]["operations"] = []
        with self.assertRaisesRegex(AssessmentError, "actionable finding"):
            validate_assessment(inventory, assessment)
        assessment["proposal"]["findings"] = [{
            "key": f"spec:{PATH}", "resolved": False,
            "content": "Candidate scope conflicts with its exclusions. A human must resolve coverage.",
        }]
        validate_assessment(inventory, assessment)

    def test_incomplete_inventory_never_supports_absence_creation(self):
        inventory, assessment = example()
        inventory["complete"] = False
        inventory["digest"] = digest({k: v for k, v in inventory.items() if k != "digest"})
        assessment["inventory_digest"] = inventory["digest"]
        with self.assertRaisesRegex(AssessmentError, "clear, complete"):
            validate_assessment(inventory, assessment)

    def test_unavailable_or_fabricated_evidence_is_not_a_fact(self):
        for change in (
            {"revision": "stale"}, {"quote": "The runtime is complete"},
            {"url": "https://github.com/other/repo/issues/1"},
            {"kind": "certain"},
        ):
            inventory, assessment = example()
            assessment["coverage"][0]["evidence"][0].update(change)
            with self.subTest(change=change), self.assertRaises(AssessmentError):
                validate_assessment(inventory, assessment)

    def test_stale_needs_spec_requires_verified_coverage_not_unknown_evidence(self):
        inventory, assessment = example()
        assessment["proposal"]["operations"].append({
            "kind": "labels", "decision_id": "stale-spec-gap", "issue": 1,
            "add": [], "remove": ["needs-spec"],
        })
        validate_assessment(inventory, assessment)
        assessment["issues"][0]["specification"] = "unverified"
        with self.assertRaisesRegex(AssessmentError, "Unverified"):
            validate_assessment(inventory, assessment)

    def test_clear_role_category_corrections_and_conflicting_human_choice(self):
        inventory, assessment = example()
        assessment["issues"][0].update(role="task", category="bug", human_decision="none")
        assessment["proposal"]["operations"].append({
            "kind": "labels", "decision_id": "clear-bug", "issue": 1,
            "add": ["task", "bug"], "remove": ["tracking"],
        })
        validate_assessment(inventory, assessment)
        assessment["issues"][0]["human_decision"] = "conflicting"
        with self.assertRaisesRegex(AssessmentError, "unambiguous"):
            validate_assessment(inventory, assessment)
        assessment["issues"][0].update(human_decision="none", role="unverified")
        with self.assertRaisesRegex(AssessmentError, "contradicts"):
            validate_assessment(inventory, assessment)

    def test_unverified_classification_cannot_remove_a_label_even_with_a_finding(self):
        for field, label in (("role", "task"), ("category", "bug")):
            inventory, assessment = example()
            assessment["issues"][0][field] = "unverified"
            assessment["proposal"]["findings"].append({
                "key": "issue:1", "content": "Confirm classification", "resolved": False,
            })
            assessment["proposal"]["operations"].append({
                "kind": "labels", "decision_id": "remove", "issue": 1, "add": [], "remove": [label],
            })
            with self.subTest(label=label), self.assertRaises(AssessmentError):
                validate_assessment(inventory, assessment)

    def test_all_specs_and_issues_require_reviews_and_inventory_binding(self):
        for field in ("issues", "coverage"):
            inventory, assessment = example()
            assessment[field] = []
            with self.subTest(field=field), self.assertRaises(AssessmentError):
                validate_assessment(inventory, assessment)
        inventory, assessment = example()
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
            {"kind": "reference", "decision_id": "x", "issue": 999,
             "spec_path": PATH, "incorrect_reference": None},
        ):
            inventory, assessment = example()
            assessment["proposal"]["operations"].append(operation)
            with self.subTest(operation=operation), self.assertRaises(AssessmentError):
                validate_assessment(inventory, assessment)

    def test_create_rows_and_operations_must_match_in_both_directions(self):
        inventory, assessment = example()
        operations = assessment["proposal"]["operations"]
        operation = operations.pop()
        with self.assertRaises(AssessmentError):
            validate_assessment(inventory, assessment)
        operations.append(operation)
        assessment["coverage"][0]["next_action"] = "none"
        with self.assertRaises(AssessmentError):
            validate_assessment(inventory, assessment)

    def test_offline_validation_enforces_executor_tracker_limits(self):
        inventory, assessment = example()
        op = assessment["proposal"]["operations"][0]
        op["title"] = "a" * 240
        validate_assessment(inventory, assessment)
        for field, value in (("title", "a" * 241), ("goal", "bad\0text"), ("checks", ["a", "a", "b"])):
            with self.subTest(field=field), self.assertRaises(AssessmentError):
                candidate = copy.deepcopy(assessment)
                candidate["proposal"]["operations"][0][field] = value
                validate_assessment(inventory, candidate)

    def test_create_requires_subject_facts_and_semantic_candidate_review(self):
        for change in ("unknown", "unrelated", "empty_candidates", "duplicate"):
            inventory, assessment = example()
            row = assessment["coverage"][0]
            if change == "unknown":
                row["evidence"][0]["kind"] = "unknown"
            elif change == "unrelated":
                row["evidence"] = assessment["issues"][0]["evidence"]
            elif change == "empty_candidates":
                row["candidates"] = []
            else:
                assessment["proposal"]["operations"] *= 2
            with self.subTest(change=change), self.assertRaises(AssessmentError):
                validate_assessment(inventory, assessment)

    def test_proposed_spec_revisions_need_coverage_without_implying_acceptance(self):
        inventory, assessment = example()
        proposed = copy.deepcopy(inventory["specs"][0])
        proposed.update(revision="b" * 40, url=URL.replace(REVISION, "b" * 40))
        inventory["proposals"] = [{"specs": [proposed]}]
        inventory["digest"] = digest({k: v for k, v in inventory.items() if k != "digest"})
        assessment["inventory_digest"] = inventory["digest"]
        row = assessment["coverage"][0]
        row["next_action"] = "report"
        assessment["proposal"]["operations"] = []
        assessment["proposal"]["findings"] = [{
            "key": f"spec:{PATH}", "resolved": False,
            "content": "The proposed revision changes scope. A human must settle the revision.",
        }]
        with self.assertRaisesRegex(AssessmentError, "Every captured spec"):
            validate_assessment(inventory, assessment)
        proposed_row = copy.deepcopy(row)
        proposed_row.update(revision="b" * 40, acceptance="proposed")
        proposed_row["evidence"][0].update(url=proposed["url"], revision="b" * 40)
        assessment["coverage"].append(proposed_row)
        validate_assessment(inventory, assessment)
        proposed_row["acceptance"] = "accepted"
        with self.assertRaisesRegex(AssessmentError, "PR-head"):
            validate_assessment(inventory, assessment)

    def test_findings_cannot_select_run_based_or_uncaptured_scope(self):
        for key in ("run:12345", "issue:9999", "spec:docs/specs/uncaptured.md"):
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
            self.assertEqual(report["coverage"], assessment["coverage"])
            self.assertEqual(report["model"], {
                "requested": "GPT-6 Luna", "configured": None, "observed_serving_model": None,
            })
            result = subprocess.run(
                command + ["--write"], capture_output=True, text=True, timeout=10
            )
            self.assertNotEqual(result.returncode, 0)


if __name__ == "__main__":
    unittest.main()
