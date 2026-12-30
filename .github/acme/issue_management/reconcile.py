"""Reconcile a captured inventory with an injected assessor and trusted backend."""

from collections import defaultdict
from copy import deepcopy
from dataclasses import asdict

from .executor import (
    Decision, Executor, FindingEvidence, Issue, RunResult, inventory_digest,
)
from .evidence import build_prompt
from .inventory import Inventory, digest
from .reasoning import AssessmentError, REQUESTED_MODEL, evidence_sources, validate_assessment


def _bindings(inventory, assessment):
    issues = {}
    discussions = {}
    for item in inventory["issues"]:
        number = item["number"]
        issues[number] = Issue(
            number, item["updated_at"], item["title"], item["body"] or "",
            frozenset(label["name"] for label in item["labels"]), item["state"],
            tuple(user["login"] for user in item["assignees"]),
        )
        discussions[number] = digest([
            {"id": comment["id"], "body": comment["body"]}
            for comment in item["comments_evidence"]
        ])
    snapshot = inventory_digest(tuple(issues.values()))
    sources = evidence_sources(inventory)
    evidence = defaultdict(set)
    specs = {spec["path"]: spec["revision"] for spec in inventory["specs"]}
    for row in assessment["issues"]:
        for citation in row["evidence"]:
            url = citation["url"]
            revision, text = sources[url]
            evidence[row["number"]].add((url, revision, digest(text)))

    decisions = {}
    for op in assessment["proposal"]["operations"]:
        identity = op["decision_id"]
        if identity in decisions:
            raise AssessmentError("Duplicate decision identity")
        number = op["issue"]
        decisions[identity] = Decision(
            digest(op), snapshot, issues[number].revision, specs.get(op.get("spec_path")),
            discussions[number], tuple(sorted(evidence[number])),
        )
    findings = {}
    for finding in assessment["proposal"]["findings"]:
        number = int(finding["key"].removeprefix("issue:"))
        findings[finding["key"]] = FindingEvidence(
            digest(finding), issues[number].revision, discussions[number],
            tuple(sorted(evidence[number])), issues[number],
        )
    return decisions, findings


def reconcile(reader, assess, backend, limits, config, *, observed_at, no_write):
    inventory = Inventory(reader, limits).capture(observed_at)
    return reconcile_inventory(inventory, assess, backend, config, no_write=no_write)


def reconcile_inventory(inventory, assess, backend, config, *, no_write, scope=None):
    report = {
        "inventory": {k: v for k, v in inventory.items() if k in {
            "repository", "repository_id", "revision", "observed_at", "complete",
            "counts", "pages", "exclusions", "gaps", "digest", "unknown_references",
        }},
        "model": {"requested": REQUESTED_MODEL, "configured": None, "observed_serving_model": None},
    }
    if not inventory["complete"]:
        result = RunResult(status="incomplete", recovery=inventory["gaps"], no_write=no_write)
    else:
        try:
            scope = scope or build_prompt(inventory).scope
            report["scope"] = asdict(scope)
            assessment = deepcopy(assess(deepcopy(inventory)))
            proposal = validate_assessment(inventory, assessment, scope.assessed)
            decisions, findings = _bindings(inventory, assessment)
        except (KeyError, TypeError, ValueError, OSError) as error:
            result = RunResult(status="failed", recovery=[f"Assessment unavailable: {error}"], no_write=no_write)
        else:
            report.update(
                issue_assessments=assessment["issues"], proposed_actions=proposal["operations"],
            )
            result = Executor(backend, config).execute(
                proposal, no_write=no_write, decisions=decisions, finding_evidence=findings,
                captured_branch=inventory["branch"],
            )
            if scope.unassessed:
                result.recovery.append(
                    "The prompt limit left open issues unassessed: "
                    + ", ".join(f"#{number}" for number in scope.unassessed)
                )
                if result.status.startswith("complete/"):
                    result.status = "incomplete"
    return report | asdict(result)
