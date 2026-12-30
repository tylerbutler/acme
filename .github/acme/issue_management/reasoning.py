"""Validate captured semantic assessments without running inference."""

import json
from pathlib import Path

from .executor import InvalidProposal, validate_proposal_shape
from .inventory import REPOSITORY, SETTINGS, digest


REQUESTED_MODEL = "GPT-6 Luna"
MODEL_ID = "gpt-6-luna"


class AssessmentError(ValueError):
    pass


def require_model(engine, model):
    if (engine, model) != ("copilot", MODEL_ID):
        raise AssessmentError(
            f"{REQUESTED_MODEL} requires copilot/{MODEL_ID}; "
            f"received engine={engine!r}, model={model!r}. "
            "No substitution or fallback is permitted."
        )
    raise AssessmentError(
        f"{REQUESTED_MODEL} is not qualified for this workflow. Inference is disabled."
    )


def exact(value, fields, context):
    if not isinstance(value, dict) or set(value) != set(fields):
        raise AssessmentError(f"Invalid {context} fields")


def text(value, context):
    if not isinstance(value, str) or not value.strip() or len(value) > 16000:
        raise AssessmentError(f"Invalid {context}")
    return value


def strings(value, context):
    if not isinstance(value, list):
        raise AssessmentError(f"Invalid {context}")
    for item in value:
        text(item, context)


def evidence_sources(inventory):
    sources = {}
    for spec in inventory["instructions"] + inventory["specs"]:
        sources[spec["url"]] = (spec["revision"], spec["text"])
    for proposal in inventory["proposals"]:
        for spec in proposal["specs"]:
            sources[spec["url"]] = (spec["revision"], spec["text"])
    for issue in inventory["issues"]:
        url = f"https://github.com/{REPOSITORY}/issues/{issue['number']}"
        sources[url] = (issue.get("updated_at"), issue.get("body") or "")
        for comment in issue["comments_evidence"]:
            sources[comment.get("html_url")] = (
                comment.get("updated_at"),
                comment.get("body") or "",
            )
    for item in inventory.get("linked_pulls", []):
        pull = item["pull"]
        url = f"https://github.com/{REPOSITORY}/pull/{pull['number']}"
        sources[url] = (pull.get("updated_at"), json.dumps(item, sort_keys=True))
    sources.pop(None, None)
    return sources


def validate_evidence(items, sources):
    if not isinstance(items, list) or not items:
        raise AssessmentError("A judgment requires captured evidence")
    for item in items:
        exact(item, ("url", "revision", "quote", "kind", "explanation"), "evidence")
        if item["kind"] not in ("fact", "inference", "unknown"):
            raise AssessmentError("Evidence must distinguish facts, inference and unknowns")
        source = sources.get(item["url"])
        if source is None or source[0] is None or item["revision"] != source[0]:
            raise AssessmentError("Evidence source or revision was not captured")
        quote = text(item["quote"], "evidence quote")
        if quote not in source[1]:
            raise AssessmentError("Evidence quote does not match captured bytes")
        text(item["explanation"], "evidence explanation")


def require_subject_fact(items, urls):
    if not any(item["kind"] == "fact" and item["url"] in urls for item in items):
        raise AssessmentError("A correction requires a captured fact about its subject")


def validate_assessment(inventory, assessment):
    """Check evidence bindings, not the truth of semantic judgments."""
    expected_digest = digest({k: v for k, v in inventory.items() if k != "digest"})
    if inventory.get("digest") != expected_digest:
        raise AssessmentError("Inventory digest mismatch")
    if type(inventory.get("complete")) is not bool or (
        inventory["complete"] and inventory.get("gaps", [])
    ):
        raise AssessmentError("Invalid inventory completeness")
    exact(
        assessment,
        (
            "repository", "inventory_digest", "policy_revision", "issues",
            "coverage", "proposal",
        ),
        "assessment",
    )
    if (
        assessment["repository"] != REPOSITORY
        or inventory.get("repository") != REPOSITORY
        or assessment["inventory_digest"] != inventory["digest"]
        or assessment["policy_revision"] != inventory.get("revision")
    ):
        raise AssessmentError("Assessment does not match the captured inventory")
    sources = evidence_sources(inventory)
    issues = {issue["number"]: issue for issue in inventory["issues"]}
    if not isinstance(assessment["issues"], list):
        raise AssessmentError("Missing issue assessments")
    reviewed = {}
    for item in assessment["issues"]:
        exact(
            item,
            (
                "number", "role", "category", "specification", "human_decision",
                "rationale", "evidence", "counterevidence",
            ),
            "issue assessment",
        )
        number = item["number"]
        if type(number) is not int or number not in issues or number in reviewed:
            raise AssessmentError("Unknown or repeated assessed issue")
        if item["role"] not in ("task", "tracking", "unverified"):
            raise AssessmentError("Invalid semantic role")
        if item["category"] not in ("bug", "idea", "none", "unverified"):
            raise AssessmentError("Invalid semantic category")
        if item["specification"] not in ("covered", "missing", "unverified", "not-required"):
            raise AssessmentError("Invalid specification assessment")
        if item["human_decision"] not in ("preserved", "none", "conflicting"):
            raise AssessmentError("Invalid human-decision assessment")
        text(item["rationale"], "classification rationale")
        strings(item["counterevidence"], "classification counterevidence")
        validate_evidence(item["evidence"], sources)
        reviewed[number] = item
    if set(reviewed) != set(issues):
        raise AssessmentError("Every captured issue needs semantic review")
    captured_specs = list(inventory["specs"])
    proposed_keys = set()
    for proposal in inventory["proposals"]:
        for spec in proposal["specs"]:
            captured_specs.append(spec)
            proposed_keys.add((spec["path"], spec["revision"]))
    specs = {(spec["path"], spec["revision"]): spec for spec in captured_specs}
    spec_paths = {spec["path"] for spec in captured_specs}
    if not isinstance(assessment["coverage"], list):
        raise AssessmentError("Missing coverage rows")
    coverage = {}
    for row in assessment["coverage"]:
        exact(
            row,
            (
                "path", "revision", "acceptance", "coverage", "completion",
                "candidates", "remaining", "rationale", "evidence",
                "counterevidence", "next_action",
            ),
            "coverage row",
        )
        path = text(row["path"], "coverage path")
        key = (path, text(row["revision"], "coverage revision"))
        if key not in specs or key in coverage:
            raise AssessmentError("Unknown, stale or repeated spec identity")
        if row["acceptance"] not in (
            "accepted", "proposed", "paused", "deferred", "superseded", "unverified"
        ):
            raise AssessmentError("Invalid spec status")
        if key in proposed_keys and row["acceptance"] not in ("proposed", "unverified"):
            raise AssessmentError("PR-head bytes do not establish accepted scope")
        if row["coverage"] not in ("covered", "missing", "unverified"):
            raise AssessmentError("Coverage is independent of completion")
        if row["completion"] not in (
            "unimplemented", "partial", "implemented", "pending-release",
            "pending-adoption", "unknown",
        ):
            raise AssessmentError("Invalid completion assessment")
        if row["next_action"] not in ("create", "reuse", "report", "none"):
            raise AssessmentError("Invalid coverage action")
        strings(row["remaining"], "remaining scope")
        strings(row["counterevidence"], "coverage counterevidence")
        text(row["rationale"], "coverage rationale")
        validate_evidence(row["evidence"], sources)
        if not isinstance(row["candidates"], list):
            raise AssessmentError("Missing linked and unlinked candidate review")
        candidates = set()
        unresolved = False
        suitable = False
        for candidate in row["candidates"]:
            exact(candidate, ("issue", "relation", "reason"), "candidate")
            number = candidate["issue"]
            if type(number) is not int or number not in reviewed or number in candidates:
                raise AssessmentError("Unknown or repeated coverage candidate")
            candidates.add(number)
            if candidate["relation"] not in ("suitable", "rejected", "unresolved", "authoring"):
                raise AssessmentError("Invalid candidate relationship")
            text(candidate["reason"], "candidate reason")
            unresolved |= candidate["relation"] == "unresolved"
            suitable |= candidate["relation"] == "suitable"
        if unresolved and (row["coverage"] != "unverified" or row["next_action"] != "report"):
            raise AssessmentError("Unresolved candidates require human review")
        if row["coverage"] == "covered" and not suitable:
            raise AssessmentError("Covered scope requires a suitable issue")
        if row["next_action"] == "create" and (
            inventory["complete"] is not True
            or row["coverage"] != "missing"
            or row["acceptance"] == "unverified"
            or not row["remaining"]
            or row["counterevidence"]
            or suitable
            or unresolved
            or row["completion"] == "unknown"
            or candidates != set(reviewed)
            or sum(spec["path"] == path for spec in specs.values()) != 1
        ):
            raise AssessmentError("A create requires a clear, complete remaining-scope assessment")
        coverage[key] = row
    if set(coverage) != set(specs):
        raise AssessmentError("Every captured spec revision needs a coverage row")
    proposal = assessment["proposal"]
    try:
        validate_proposal_shape(proposal)
    except InvalidProposal as error:
        raise AssessmentError(str(error)) from error
    if (
        proposal["repository"] != REPOSITORY
        or proposal["policy_revision"] != inventory["revision"]
    ):
        raise AssessmentError("Invalid executor proposal")
    creates = {row["path"]: row for row in coverage.values() if row["next_action"] == "create"}
    if creates.keys() != {op["spec_path"] for op in proposal["operations"] if op["kind"] == "coverage"}:
        raise AssessmentError("Each create row requires one matching coverage operation")
    for operation in proposal["operations"]:
        if operation.get("kind") == "coverage":
            row = creates[operation["spec_path"]]
            require_subject_fact(
                row["evidence"], {specs[(row["path"], row["revision"])]["url"]}
            )
        else:
            item = reviewed.get(operation.get("issue"))
            if item is None or item["human_decision"] == "conflicting" or item["counterevidence"]:
                raise AssessmentError("Correction lacks an unambiguous semantic decision")
            issue = issues[operation["issue"]]
            urls = {
                f"https://github.com/{REPOSITORY}/issues/{operation['issue']}",
                *(comment.get("html_url") for comment in issue["comments_evidence"]),
            }
            require_subject_fact(item["evidence"], urls)
        if operation["kind"] == "labels":
            for label in operation.get("add", []):
                if label in ("task", "tracking") and item["role"] != label:
                    raise AssessmentError("Role operation contradicts the assessment")
                if label in ("bug", "idea") and item["category"] != label:
                    raise AssessmentError("Category operation contradicts the assessment")
                if label == "needs-spec" and item["specification"] != "missing":
                    raise AssessmentError("needs-spec requires an established gap")
            if "needs-spec" in operation.get("remove", []) and item["specification"] not in (
                "covered", "not-required"
            ):
                raise AssessmentError("Unverified evidence cannot remove needs-spec")
            for label in operation["remove"]:
                if (
                    label in ("task", "tracking") and item["role"] in (label, "unverified")
                    or label in ("bug", "idea") and item["category"] in (label, "unverified")
                ):
                    raise AssessmentError("Label removal contradicts the assessment")
        elif operation["kind"] == "reference" and operation["spec_path"] not in spec_paths:
            raise AssessmentError("Reference target was not captured")
    finding_keys = {finding["key"] for finding in proposal["findings"]}
    allowed_finding_keys = {f"issue:{number}" for number in issues} | {
        f"spec:{path}" for path in spec_paths
    }
    if not finding_keys <= allowed_finding_keys:
        raise AssessmentError("Findings require a stable captured issue or spec scope")
    for row in coverage.values():
        if (
            row["next_action"] == "report"
            or row["coverage"] == "unverified"
            or row["completion"] == "unknown"
        ) and f"spec:{row['path']}" not in finding_keys:
            raise AssessmentError("Unverified scope requires an actionable finding")
    for item in reviewed.values():
        if (
            item["role"] == "unverified"
            or item["category"] == "unverified"
            or item["specification"] == "unverified"
            or item["human_decision"] == "conflicting"
        ) and f"issue:{item['number']}" not in finding_keys:
            raise AssessmentError("Ambiguous issue requires an actionable finding")
    return proposal


def task_text():
    return Path(__file__).with_name("task.txt").read_text().replace(
        "{repository}", REPOSITORY
    ) + "\nKnown coverage: " + json.dumps(SETTINGS["coverage"], sort_keys=True)


def load_json(path, max_bytes=8_000_000):
    with Path(path).open("rb") as stream:
        raw = stream.read(max_bytes + 1)
    if len(raw) > max_bytes:
        raise AssessmentError("Input byte budget exhausted")
    return parse_json(raw)


def parse_json(raw):
    def unique(pairs):
        result = {}
        for key, value in pairs:
            if key in result:
                raise AssessmentError(f"Duplicate JSON key: {key}")
            result[key] = value
        return result

    try:
        return json.loads(
            raw,
            object_pairs_hook=unique,
            parse_constant=lambda value: (_ for _ in ()).throw(
                AssessmentError(f"Invalid JSON number: {value}")
            ),
        )
    except (ValueError, UnicodeError, RecursionError) as error:
        raise AssessmentError(f"Invalid JSON input: {error}") from error
