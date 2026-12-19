"""Reconcile a captured inventory with an injected assessor and trusted backend."""

from collections import defaultdict
from copy import deepcopy
from dataclasses import asdict

from .executor import (
    Decision, Executor, FindingEvidence, Issue, RunResult, inventory_digest,
)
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
            lifecycle_source=item.get("lifecycle_source"),
        )
        discussions[number] = digest([
            {"id": comment["id"], "body": comment["body"]}
            for comment in item["comments_evidence"]
        ])
    snapshot = inventory_digest(tuple(issues.values()))
    sources = evidence_sources(inventory)
    evidence = defaultdict(set)
    revisions = defaultdict(set)
    specs = inventory["specs"] + [spec for pull in inventory["proposals"] for spec in pull["specs"]]
    for spec in specs:
        revisions[spec["path"]].add(spec["revision"])
        evidence[f"spec:{spec['path']}"].add((spec["url"], spec["revision"], digest(spec["text"])))
    for row in assessment["issues"] + assessment["coverage"]:
        if "number" in row:
            key = f"issue:{row['number']}"
        else:
            key = f"spec:{row['path']}"
        for citation in row["evidence"]:
            url = citation["url"]
            revision, text = sources[url]
            evidence[key].add((url, revision, digest(text)))

    def spec_revision(path):
        if len(revisions[path]) != 1:
            raise AssessmentError(f"Ambiguous specification revision: {path}")
        return next(iter(revisions[path]))

    decisions = {}
    for op in assessment["proposal"]["operations"]:
        identity = op["decision_id"]
        if identity in decisions:
            raise AssessmentError("Duplicate decision identity")
        number = op.get("issue")
        path = op.get("spec_path")
        key = f"issue:{number}" if number else f"spec:{path}"
        decisions[identity] = Decision(
            digest(op), snapshot, issues[number].revision if number else None,
            spec_revision(path) if path else None, discussions.get(number),
            tuple(sorted(evidence[key])),
            tuple(discussions.items()) if op["kind"] == "coverage" else (),
        )
    findings = {}
    for finding in assessment["proposal"]["findings"]:
        key = finding["key"]
        kind, subject = key.split(":", 1)
        number = int(subject) if kind == "issue" else None
        findings[key] = FindingEvidence(
            digest(finding), (issues[number].revision,) if number else tuple(sorted(revisions[subject])),
            discussions.get(number), tuple(sorted(evidence[key])), issues.get(number),
        )
    return decisions, findings


def reconcile(reader, assess, backend, limits, config, *, observed_at, no_write):
    inventory = Inventory(reader, limits).capture(observed_at)
    return reconcile_inventory(inventory, assess, backend, config, no_write=no_write)


def reconcile_inventory(inventory, assess, backend, config, *, no_write):
    report = {
        "inventory": {k: v for k, v in inventory.items() if k in {
            "repository", "repository_id", "revision", "observed_at", "complete",
            "counts", "pages", "exclusions", "gaps", "digest",
        }},
        "model": {"requested": REQUESTED_MODEL, "configured": None, "observed_serving_model": None},
    }
    if not inventory["complete"]:
        result = RunResult(status="incomplete", recovery=inventory["gaps"], no_write=no_write)
    else:
        try:
            assessment = deepcopy(assess(deepcopy(inventory)))
            proposal = validate_assessment(inventory, assessment)
            decisions, findings = _bindings(inventory, assessment)
        except (KeyError, TypeError, ValueError, OSError) as error:
            result = RunResult(status="failed", recovery=[f"Assessment unavailable: {error}"], no_write=no_write)
        else:
            report.update(
                coverage=assessment["coverage"], issue_assessments=assessment["issues"],
                proposed_actions=proposal["operations"],
            )
            result = Executor(backend, config).execute(
                proposal, no_write=no_write, decisions=decisions, finding_evidence=findings,
                captured_branch=inventory["branch"],
            )
    return report | asdict(result)
