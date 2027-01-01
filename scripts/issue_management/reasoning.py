"""Validate captured semantic assessments without running inference."""

from collections import Counter, defaultdict
from dataclasses import dataclass
import json
import re
from pathlib import Path

from .executor import InvalidProposal, LABELS, SPEC_PATH, validate_proposal_shape
from .inventory import REPOSITORY, SETTINGS, digest, pull_text


REQUESTED_MODEL = "GPT-6 Luna"
MODEL_ID = "gpt-6-luna"


class AssessmentError(ValueError):
    """Describe a rejected assessment. A quote error has the quote and its source."""

    def __init__(self, message, **details):
        super().__init__(message)
        self.details = details


@dataclass(frozen=True)
class Review:
    """Keep only valid issue results. Give a reason for each rejected result."""

    assessment: dict
    rejected: tuple[dict, ...]
    missing: tuple[int, ...]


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


def _normalize_whitespace(value):
    return re.sub(r"\s+", " ", value)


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
        text(item["url"], "evidence url")
        source = sources.get(item["url"])
        if source is None or source[0] is None or item["revision"] != source[0]:
            raise AssessmentError("Evidence source or revision was not captured")
        quote = text(item["quote"], "evidence quote")
        if _normalize_whitespace(quote) not in _normalize_whitespace(source[1]):
            raise AssessmentError(
                "Evidence quote does not match captured bytes", quote=quote, url=item["url"]
            )
        text(item["explanation"], "evidence explanation")


def require_subject_fact(items, urls):
    if not any(item["kind"] == "fact" and item["url"] in urls for item in items):
        raise AssessmentError("A correction requires a captured fact about its subject")


def _check_run(inventory, assessment):
    expected_digest = digest({k: v for k, v in inventory.items() if k != "digest"})
    if inventory.get("digest") != expected_digest:
        raise AssessmentError("Inventory digest mismatch")
    if type(inventory.get("complete")) is not bool or (
        inventory["complete"] and inventory.get("gaps", [])
    ):
        raise AssessmentError("Invalid inventory completeness")
    exact(
        assessment,
        ("repository", "inventory_digest", "policy_revision", "issues", "proposal"),
        "assessment",
    )
    if (
        assessment["repository"] != REPOSITORY
        or inventory.get("repository") != REPOSITORY
        or assessment["inventory_digest"] != inventory["digest"]
        or assessment["policy_revision"] != inventory.get("revision")
    ):
        raise AssessmentError("Assessment does not match the captured inventory")
    proposal = assessment["proposal"]
    exact(proposal, ("repository", "policy_revision", "operations", "findings"), "proposal")
    if (
        proposal["repository"] != REPOSITORY
        or proposal["policy_revision"] != inventory["revision"]
    ):
        raise AssessmentError("Invalid executor proposal")
    for value in (assessment["issues"], proposal["operations"], proposal["findings"]):
        if not isinstance(value, list) or not all(isinstance(item, dict) for item in value):
            raise AssessmentError("Expected lists of issue results, operations and findings")


def _check_authority(operations, assessed):
    """Stop the run if an operation is outside the permitted write set."""
    for operation in operations:
        if operation.get("kind") not in ("labels", "reference"):
            raise AssessmentError("Disallowed operation")
        number = operation.get("issue")
        if type(number) is not int or number not in assessed or number == SETTINGS["report_issue"]:
            raise AssessmentError("Disallowed operation target")
        for field in ("add", "remove"):
            labels = operation.get(field)
            if isinstance(labels, list) and any(
                isinstance(label, str) and label not in LABELS for label in labels
            ):
                raise AssessmentError("Disallowed operation label")
        path = operation.get("spec_path")
        if isinstance(path, str) and not SPEC_PATH.fullmatch(path):
            raise AssessmentError("Disallowed operation target")


def _finding_issue(finding, numbers):
    key = finding.get("key")
    number = key.removeprefix("issue:") if isinstance(key, str) else ""
    if key != f"issue:{number}" or number not in numbers:
        raise AssessmentError("Findings require a stable captured issue scope")
    return numbers[number]


def contradicts_operation(counterevidence, operation):
    if operation["kind"] == "reference":
        judgments = {"specification"}
    else:
        labels = set(operation["add"] + operation["remove"])
        judgments = set()
        if labels & {"task", "tracking"}:
            judgments.add("role")
        if labels & {"bug", "idea"}:
            judgments.add("category")
        if "needs-spec" in labels:
            judgments.add("specification")
    return any(entry["contradicts"] in judgments for entry in counterevidence)


def _check_issue(item, operations, findings, issue, sources, specs):
    exact(
        item,
        (
            "number", "role", "category", "specification", "human_decision",
            "rationale", "evidence", "counterevidence",
        ),
        "issue assessment",
    )
    if item["role"] not in ("task", "tracking", "unverified"):
        raise AssessmentError("Invalid semantic role")
    if item["category"] not in ("bug", "idea", "none", "unverified"):
        raise AssessmentError("Invalid semantic category")
    if item["specification"] not in ("covered", "missing", "unverified", "not-required"):
        raise AssessmentError("Invalid specification assessment")
    if item["human_decision"] not in ("preserved", "none", "conflicting"):
        raise AssessmentError("Invalid human-decision assessment")
    text(item["rationale"], "classification rationale")
    if not isinstance(item["counterevidence"], list):
        raise AssessmentError("Invalid classification counterevidence")
    for entry in item["counterevidence"]:
        exact(entry, ("statement", "contradicts"), "counterevidence")
        text(entry["statement"], "counterevidence statement")
        if entry["contradicts"] not in ("role", "category", "specification", "none"):
            raise AssessmentError("Invalid counterevidence judgment")
    validate_evidence(item["evidence"], sources)
    try:
        validate_proposal_shape({
            "repository": REPOSITORY, "policy_revision": "captured",
            "operations": operations, "findings": findings,
        })
    except InvalidProposal as error:
        raise AssessmentError(str(error)) from error
    for operation in operations:
        if (item["human_decision"] == "conflicting"
                or contradicts_operation(item["counterevidence"], operation)):
            raise AssessmentError("Correction lacks an unambiguous semantic decision")
        urls = {
            f"https://github.com/{REPOSITORY}/issues/{operation['issue']}",
            *(comment.get("html_url") for comment in issue["comments_evidence"]),
        }
        require_subject_fact(item["evidence"], urls)
        if operation["kind"] == "labels":
            _check_labels(operation, item, specs)
        elif operation["spec_path"] not in specs:
            raise AssessmentError("Reference target was not captured")
    if not findings and (
        "unverified" in (item["role"], item["category"], item["specification"])
        or item["human_decision"] == "conflicting"
    ):
        raise AssessmentError("Ambiguous issue requires an actionable finding")


def _check_labels(operation, item, specs):
    for label in operation["add"]:
        if label in ("task", "tracking") and item["role"] != label:
            raise AssessmentError("Role operation contradicts the assessment")
        if label in ("bug", "idea") and item["category"] != label:
            raise AssessmentError("Category operation contradicts the assessment")
        if label == "needs-spec" and item["specification"] != "missing":
            raise AssessmentError("needs-spec requires an established gap")
    for label in operation["remove"]:
        if (
            label in ("task", "tracking") and item["role"] in (label, "unverified")
            or label in ("bug", "idea") and item["category"] in (label, "unverified")
        ):
            raise AssessmentError("Label removal contradicts the assessment")
    if "needs-spec" in operation["remove"]:
        if item["specification"] not in ("covered", "not-required"):
            raise AssessmentError("Unverified evidence cannot remove needs-spec")
        if item["specification"] == "covered" and not any(
            evidence["kind"] == "fact" and evidence["url"] in specs.values()
            for evidence in item["evidence"]
        ):
            raise AssessmentError("Covered scope requires a quote from its default-branch spec")


def review_assessment(inventory, assessment, assessed=None):
    """Check evidence bindings, not the truth of semantic judgments.

    Raise an error for a problem that affects the run. Reject one issue for its own problem.
    Set `assessed` to the open issues in the scope. The default is all open issues.
    """
    _check_run(inventory, assessment)
    issues = {issue["number"]: issue for issue in inventory["issues"]}
    if assessed is None:
        assessed = [number for number, issue in issues.items() if issue["state"] == "open"]
    sources = evidence_sources(inventory)
    specs = {spec["path"]: spec["url"] for spec in inventory["specs"]}
    proposal = assessment["proposal"]
    _check_authority(proposal["operations"], assessed)

    rows, operations, findings = defaultdict(list), defaultdict(list), defaultdict(list)
    for item in assessment["issues"]:
        if type(item.get("number")) is not int:
            raise AssessmentError("An issue result has no issue number")
        rows[item["number"]].append(item)
    for operation in proposal["operations"]:
        operations[operation["issue"]].append(operation)
    numbers = {str(number): number for number in issues}
    for finding in proposal["findings"]:
        findings[_finding_issue(finding, numbers)].append(finding)
    decisions = Counter(
        operation["decision_id"] for operation in proposal["operations"]
        if isinstance(operation.get("decision_id"), str)
    )

    accepted, rejected = [], []
    for number in sorted(rows.keys() | findings.keys()):
        try:
            if number not in assessed:
                raise AssessmentError(
                    "Assessed issue is not in the scope" if number in rows
                    else "Findings require a stable captured issue scope"
                )
            if number not in rows:
                continue
            if len(rows[number]) > 1:
                raise AssessmentError("Issue result is repeated")
            _check_issue(
                rows[number][0], operations[number], findings[number], issues[number], sources, specs
            )
            if any(decisions[operation["decision_id"]] > 1 for operation in operations[number]):
                raise AssessmentError("Duplicate decision identity")
        except AssessmentError as error:
            rejected.append({"number": number, "reason": str(error)} | error.details)
        else:
            accepted.append(number)

    def keep(items, number_of):
        return [item for item in items if number_of(item) in accepted]

    return Review(
        assessment | {
            "issues": keep(assessment["issues"], lambda item: item["number"]),
            "proposal": proposal | {
                "operations": keep(proposal["operations"], lambda item: item["issue"]),
                "findings": keep(proposal["findings"], lambda item: _finding_issue(item, numbers)),
            },
        },
        tuple(rejected),
        tuple(sorted(set(assessed) - rows.keys())),
    )


def validate_assessment(inventory, assessment, assessed=None):
    """Return the proposal only if each issue in the scope has a valid result."""
    review = review_assessment(inventory, assessment, assessed)
    if review.rejected:
        raise AssessmentError(f"#{review.rejected[0]['number']}: {review.rejected[0]['reason']}")
    if review.missing:
        raise AssessmentError("Every open issue in the scope needs semantic review")
    return assessment["proposal"]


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
