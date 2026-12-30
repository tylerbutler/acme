"""Validate captured semantic assessments without running inference."""

import json
from pathlib import Path

from .executor import InvalidProposal, validate_proposal_shape
from .inventory import REPOSITORY, digest, pull_text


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
    for issue in inventory["issues"]:
        url = f"https://github.com/{REPOSITORY}/issues/{issue['number']}"
        sources[url] = (issue.get("updated_at"), issue.get("body") or "")
        for comment in issue["comments_evidence"]:
            sources[comment.get("html_url")] = (
                comment.get("updated_at"),
                comment.get("body") or "",
            )
    for item in [{"pull": pull} for pull in inventory["pulls"]] + inventory["linked_pulls"]:
        pull = item["pull"]
        url = f"https://github.com/{REPOSITORY}/pull/{pull['number']}"
        sources[url] = (pull["updated_at"], pull_text(item))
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


def validate_assessment(inventory, assessment, assessed=None):
    """Check evidence bindings, not the truth of semantic judgments.

    Set `assessed` to the open issues in the prompt. The default is all open issues.
    """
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
            "repository", "inventory_digest", "policy_revision", "issues", "proposal",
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
    if assessed is None:
        assessed = [number for number, issue in issues.items() if issue["state"] == "open"]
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
        if type(number) is not int or number not in assessed or number in reviewed:
            raise AssessmentError("Assessed issue is repeated or not in the prompt")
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
    if set(reviewed) != set(assessed):
        raise AssessmentError("Every open issue in the prompt needs semantic review")
    specs = {spec["path"]: spec["url"] for spec in inventory["specs"]}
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
    for operation in proposal["operations"]:
        item = reviewed.get(operation["issue"])
        if item is None or item["human_decision"] == "conflicting" or item["counterevidence"]:
            raise AssessmentError("Correction lacks an unambiguous semantic decision")
        urls = {
            f"https://github.com/{REPOSITORY}/issues/{operation['issue']}",
            *(comment.get("html_url") for comment in issues[operation["issue"]]["comments_evidence"]),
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
            if "needs-spec" in operation["remove"] and item["specification"] == "covered" and not any(
                evidence["kind"] == "fact" and evidence["url"] in specs.values()
                for evidence in item["evidence"]
            ):
                raise AssessmentError("Covered scope requires a quote from its default-branch spec")
            for label in operation["remove"]:
                if (
                    label in ("task", "tracking") and item["role"] in (label, "unverified")
                    or label in ("bug", "idea") and item["category"] in (label, "unverified")
                ):
                    raise AssessmentError("Label removal contradicts the assessment")
        elif operation["kind"] == "reference" and operation["spec_path"] not in specs:
            raise AssessmentError("Reference target was not captured")
    finding_keys = {finding["key"] for finding in proposal["findings"]}
    if not finding_keys <= {f"issue:{number}" for number in reviewed}:
        raise AssessmentError("Findings require a stable captured issue scope")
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
    )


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
