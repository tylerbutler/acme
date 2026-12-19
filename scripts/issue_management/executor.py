"""Apply bounded issue proposals through an explicitly trusted backend."""

from __future__ import annotations

from contextlib import AbstractContextManager, ExitStack
from dataclasses import asdict, dataclass, field, replace
import hashlib
import json
import math
import re
import time
from typing import Any, Callable, Protocol

from .inventory import REPOSITORY, SETTINGS


LABELS = frozenset({"task", "tracking", "bug", "idea", "needs-spec"})
ROLES = frozenset({"task", "tracking"})
STATUSES = (
    "complete/no changes", "complete/changes", "incomplete", "failed"
)


def digest(value: Any) -> str:
    """Hash canonical JSON, not a model-supplied digest."""
    return hashlib.sha256(
        json.dumps(value, sort_keys=True, separators=(",", ":"), ensure_ascii=True).encode()
    ).hexdigest()


@dataclass(frozen=True)
class RunIdentity:
    run_id: str
    workflow_id: str
    workflow_path: str
    trusted_revision: str
    event: str


@dataclass(frozen=True)
class Context:
    repository: str
    default_branch: str
    policy_revision: str
    observed_at: str
    run: RunIdentity


@dataclass(frozen=True)
class Issue:
    number: int
    revision: str
    title: str
    body: str
    labels: frozenset[str]
    state: str = "open"
    assignees: tuple[str, ...] = ()
    is_pull_request: bool = False
    lifecycle_source: int | None = None
    comment_count: int | None = field(default=None, compare=False)


@dataclass(frozen=True)
class Comment:
    id: int
    body: str


@dataclass(frozen=True)
class Spec:
    path: str
    revision: str
    body: str
    lifecycle_source: int | None = None
    renamed_from: str | None = None
    status: str = "unverified"
    proposed_url: str | None = None
    proposed_revision: str | None = None


@dataclass(frozen=True)
class Page:
    items: tuple[Any, ...]
    next_cursor: str | None = None


@dataclass(frozen=True)
class Review:
    """Bind reviewed evidence to one operation outside the proposal channel.

    The backend must reread all cited facts and human decisions on each call.
    A model confidence value cannot supply these fields.
    candidate_ids contains viable, unresolved, or known mappings, not rejected leads.
    """

    id: str
    revision: str
    operation_digest: str
    clear: bool
    complete: bool
    human_conflict: bool
    candidate_ids: tuple[int, ...] = ()
    evidence: tuple[str, ...] = ()


@dataclass(frozen=True)
class Decision:
    operation_digest: str
    inventory_digest: str
    target_revision: str | None
    spec_revision: str | None
    comments_digest: str | None
    sources: tuple[tuple[str, str, str], ...]
    candidate_discussions: tuple[tuple[int, str], ...] = ()


@dataclass(frozen=True)
class FindingEvidence:
    payload_digest: str
    subject_revisions: tuple[str, ...]
    comments_digest: str | None
    sources: tuple[tuple[str, str, str], ...] = ()
    subject: Issue | None = None


@dataclass(frozen=True)
class Lifecycle:
    source: int
    known_issue: int | None
    pending: bool
    accepted_pr: str
    last_confirmed_write: str
    status: str


@dataclass(frozen=True)
class OperationRecord:
    """Retain this binding beyond the expiry of a run artifact."""

    key: str
    spec_revision: str
    evidence_digest: str
    body_digest: str
    receipt_id: int
    receipt_digest: str
    run: RunIdentity
    state: str
    issue_number: int | None = None
    issue_url: str | None = None


@dataclass(frozen=True)
class MutationRecord:
    key: str
    target: int
    kind: str
    payload_digest: str
    run: RunIdentity
    state: str


class GitHubBackend(Protocol):
    """Use authenticated reads and narrow writes, never arbitrary endpoints.

    Locks must serialize external writers, not just threads in this process.
    Lock contexts expose existing workflow coordination and make no API requests.
    Return None when coordination or verified evidence is unavailable.
    Count each request in aggregate reads against the shared budget.
    Page methods must expose every page, including empty intermediate pages.
    Decision reads expose a trusted, validated aggregate with source bindings.
    The adapter must reject stale facts and model-supplied certification flags.
    Verified run reads must reject untrusted code, events, and workflow revisions.
    Manual runs must also have verified maintainer authority.
    Operation records must use durable storage with authenticated ownership.
    A missing record must not hide an older receipt or known issue.
    Honor the monotonic deadline for every request and lock context.
    """

    def set_deadline(self, deadline: float) -> None: ...
    def request_count(self) -> int: ...
    def repository_lock(self) -> AbstractContextManager[bool] | None: ...
    def source_lock(self, source: int) -> AbstractContextManager[bool] | None: ...
    def read_context(self) -> Context: ...
    def read_issue(self, number: int) -> Issue: ...
    def read_spec(self, path: str) -> Spec: ...
    def read_decision(self, decision_id: str) -> Review: ...
    def read_source(self, url: str) -> tuple[str, str]:
        """Return the current source revision and the digest of its captured text."""
        ...
    def list_issues(self, cursor: str | None) -> Page: ...
    def list_comments(self, issue: int, cursor: str | None) -> Page: ...
    def read_lifecycle(self, source: int) -> Lifecycle | None: ...
    def read_operation(self, key: str) -> OperationRecord | None: ...
    def read_mutation(self, key: str) -> MutationRecord | None: ...
    def verify_run(self, run: RunIdentity) -> RunIdentity | None: ...
    def retain_operation(self, record: OperationRecord) -> Comment | None: ...
    def retain_mutation(self, record: MutationRecord) -> Comment | None: ...
    def add_labels(self, issue: int, labels: tuple[str, ...]) -> None: ...
    def remove_label(self, issue: int, label: str) -> None: ...
    def add_comment(self, issue: int, body: str) -> Comment: ...
    def create_tracker(self, title: str, body: str) -> Issue:
        """Create an unassigned open issue with only tracking and blocked."""
        ...


class ConfirmedNoMutation(Exception):
    """The backend confirmed that GitHub did not apply the request."""


class ConfirmedNonCreation(ConfirmedNoMutation):
    """The backend confirmed that GitHub did not create an issue."""


class Incomplete(Exception):
    pass


class InvalidProposal(ValueError):
    pass


@dataclass(frozen=True)
class ExecutorConfig:
    repository: str
    report_issue: int
    workflow_id: str
    workflow_path: str
    max_reads: int
    max_writes: int
    max_creates: int
    max_seconds: float
    max_operations: int
    max_findings: int
    max_issue_records: int
    max_open_issues: int
    max_comments: int
    max_specs: int
    max_pages: int
    max_proposal_bytes: int
    terminal_seconds: float = 10
    events: tuple[str, ...] = ("schedule", "workflow_dispatch")

    def __post_init__(self) -> None:
        if self.repository != REPOSITORY or SETTINGS["report_issue"] not in (None, self.report_issue):
            raise ValueError("Executor target does not match the approved repository settings")
        for name in (
            "report_issue", "max_reads", "max_writes", "max_creates",
            "max_operations", "max_findings", "max_issue_records",
            "max_open_issues", "max_comments", "max_specs", "max_pages",
            "max_proposal_bytes",
        ):
            if type(getattr(self, name)) is not int or getattr(self, name) <= 0:
                raise ValueError(f"{name} must be a positive integer")
        if (
            type(self.max_seconds) not in {int, float}
            or type(self.terminal_seconds) not in {int, float}
            or not math.isfinite(self.max_seconds)
            or not math.isfinite(self.terminal_seconds)
            or not 0 < self.terminal_seconds < self.max_seconds
        ):
            raise ValueError("Reserve terminal time within the deadline")
        if not self.workflow_id or not self.workflow_path or not self.events:
            raise ValueError("Trusted workflow identity is required")


@dataclass
class RunResult:
    status: str = "complete/no changes"
    reads: int = 0
    writes: int = 0
    creates: int = 0
    pages: int = 0
    records: int = 0
    comments: int = 0
    observations: list[dict[str, Any]] = field(default_factory=list)
    changes: list[dict[str, Any]] = field(default_factory=list)
    findings: list[dict[str, Any]] = field(default_factory=list)
    recovery: list[str] = field(default_factory=list)
    last_confirmed_write: str | None = None
    context: dict[str, Any] | None = None
    no_write: bool = False


def inventory_digest(issues: tuple[Issue, ...]) -> str:
    """Exclude comment timestamps, but bind issue content and protected state."""
    return digest([
        {
            "number": issue.number, "title": issue.title, "body": issue.body,
            "labels": sorted(issue.labels), "state": issue.state,
            "assignees": issue.assignees, "is_pull_request": issue.is_pull_request,
            "lifecycle_source": issue.lifecycle_source,
        }
        for issue in sorted(issues, key=lambda item: item.number)
    ])


def _object(value: Any, keys: set[str]) -> dict[str, Any]:
    if type(value) is not dict or set(value) != keys:
        raise InvalidProposal(f"Expected exactly these fields: {sorted(keys)}")
    return value


def _text(value: Any, *, limit: int = 10_000) -> str:
    if type(value) is not str or not value.strip() or len(value) > limit:
        raise InvalidProposal("Expected bounded nonempty text")
    if any(ord(char) < 32 and char not in "\n\t" for char in value):
        raise InvalidProposal("Control characters are not permitted")
    return value


def _number(value: Any) -> int:
    if type(value) is not int or value <= 0:
        raise InvalidProposal("Expected a positive issue number")
    return value


def _strings(value: Any, *, minimum: int = 0, maximum: int = 20) -> list[str]:
    if type(value) is not list or not minimum <= len(value) <= maximum:
        raise InvalidProposal("Invalid text list length")
    for item in value:
        _text(item)
    if len(set(value)) != len(value):
        raise InvalidProposal("Duplicate values are not permitted")
    return value


def validate_proposal_shape(value: Any) -> None:
    _object(value, {"repository", "policy_revision", "operations", "findings"})
    _text(value["repository"])
    _text(value["policy_revision"], limit=200)
    operations = value["operations"]
    if type(operations) is not list:
        raise InvalidProposal("Expected an operation list")
    identities: set[tuple[str, Any]] = set()
    for op in operations:
        if type(op) is not dict:
            raise InvalidProposal("Operation must be an object")
        kind = op.get("kind")
        fields = {
            "labels": {"issue", "add", "remove"},
            "reference": {"issue", "spec_path", "incorrect_reference"},
            "coverage": {"spec_path", "title", "goal", "checks", "non_goals", "prerequisites"},
        }
        if type(kind) is not str or kind not in fields:
            raise InvalidProposal("Disallowed operation")
        _object(op, {"kind", "decision_id"} | fields[kind])
        _text(op["decision_id"], limit=200)
        if kind in {"labels", "reference"}:
            _number(op["issue"])
        if kind == "labels":
            add, remove = _strings(op["add"]), _strings(op["remove"])
            if not (set(add) | set(remove)) <= LABELS or set(add) & set(remove):
                raise InvalidProposal("Disallowed or conflicting label delta")
            if not add and not remove:
                raise InvalidProposal("Empty label delta")
        else:
            path = _text(op["spec_path"], limit=300)
            if not re.fullmatch(r"docs/specs/[A-Za-z0-9][A-Za-z0-9_.-]*\.md", path):
                raise InvalidProposal("Expected a canonical spec path")
        if kind == "reference":
            if op["incorrect_reference"] is not None:
                _text(op["incorrect_reference"], limit=2000)
        if kind == "coverage":
            _text(op["title"], limit=240)
            _text(op["goal"])
            _strings(op["checks"], minimum=3, maximum=5)
            _strings(op["non_goals"], minimum=1)
            _strings(op["prerequisites"])
        identity = (kind, op.get("issue", op.get("spec_path")))
        if identity in identities:
            raise InvalidProposal("Duplicate operation target")
        identities.add(identity)
    findings = value["findings"]
    if type(findings) is not list:
        raise InvalidProposal("Expected a finding list")
    seen: set[str] = set()
    for finding in findings:
        _object(finding, {"key", "content", "resolved"})
        _text(finding["key"], limit=300)
        _text(finding["content"])
        if not re.fullmatch(
            r"(issue:[1-9][0-9]*|spec:docs/specs/[A-Za-z0-9][A-Za-z0-9_.-]*\.md)",
            finding["key"],
        ):
            raise InvalidProposal("Findings require a stable captured issue or spec scope")
        if type(finding["resolved"]) is not bool or finding["key"] in seen:
            raise InvalidProposal("Invalid finding identity or resolution")
        seen.add(finding["key"])


def validate_proposal(value: Any, config: ExecutorConfig) -> dict[str, Any]:
    try:
        encoded = json.dumps(value, allow_nan=False)
    except (TypeError, ValueError, RecursionError) as error:
        raise InvalidProposal("Proposal must be finite JSON") from error
    if len(encoded.encode()) > config.max_proposal_bytes:
        raise InvalidProposal("Proposal exceeds the byte limit")
    validate_proposal_shape(value)
    if value["repository"] != config.repository:
        raise InvalidProposal("Repository does not match")
    operations = value["operations"]
    if len(operations) > config.max_operations:
        raise InvalidProposal("Too many operations")
    if len(value["findings"]) > config.max_findings:
        raise InvalidProposal("Too many findings")
    if len({op["spec_path"] for op in operations if "spec_path" in op}) > config.max_specs:
        raise InvalidProposal("Too many specs")
    if any(op.get("issue") == config.report_issue for op in operations):
        raise InvalidProposal("The report issue is not a repair target")
    return json.loads(encoded)


class Executor:
    def __init__(
        self, backend: GitHubBackend, config: ExecutorConfig,
        *, clock: Callable[[], float] = time.monotonic,
    ) -> None:
        self.backend = backend
        self.config = config
        self.clock = clock

    def _time(self, *, terminal: bool = False) -> None:
        reserve = 0 if terminal else self.config.terminal_seconds
        if self.clock() - self.started >= self.config.max_seconds - reserve:
            raise Incomplete("Time budget exhausted; retain pending receipts")

    def _read(self, name: str, *args: Any, terminal: bool = False) -> Any:
        self._time(terminal=terminal or self.finishing)
        if self.result.reads >= self.config.max_reads:
            raise Incomplete("Read budget exhausted")
        before = self.backend.request_count()
        try:
            value = getattr(self.backend, name)(*args)
        except Incomplete:
            raise
        except Exception as error:
            raise Incomplete(f"Evidence read {name} is unavailable: {type(error).__name__}: {error}") from error
        finally:
            self.result.reads += max(1, self.backend.request_count() - before)
        self._time(terminal=terminal or self.finishing)
        return value

    def _write(self, name: str, *args: Any, terminal: bool = False) -> Any:
        self._time(terminal=terminal or self.finishing)
        if self.no_write:
            raise RuntimeError("No-write mode reached a write")
        if self.result.writes >= self.config.max_writes:
            raise Incomplete("Write budget exhausted")
        self.result.writes += 1
        value = getattr(self.backend, name)(*args)
        if isinstance(value, Comment) and (name != "add_comment" or args[0] == self.config.report_issue):
            self.report_comments.add(value)
        self.result.last_confirmed_write = name
        self.result.changes.append({"method": name, "target": args[0] if type(args[0]) is int else name})
        return value

    def _reserve(self, writes: int, reads: int = 1) -> None:
        self._time()
        if self.config.max_writes - self.result.writes < writes:
            raise Incomplete("Insufficient write budget for terminal receipts and reporting")
        if self.config.max_reads - self.result.reads < reads:
            raise Incomplete("Insufficient read budget for terminal verification")

    def _pages(self, name: str, *args: Any) -> tuple[Any, ...]:
        start = self.result.pages
        cursor = None
        seen: set[str] = set()
        items: list[Any] = []
        numbers: set[int] = set()
        while True:
            if self.result.pages >= self.config.max_pages:
                raise Incomplete("Pagination budget exhausted")
            page = self._read(name, *args, cursor)
            self.result.pages += 1
            if not isinstance(page, Page) or type(page.items) is not tuple:
                raise Incomplete("Invalid or truncated page")
            if name == "list_issues":
                self.result.records += len(page.items)
                if self.result.records > self.config.max_issue_records:
                    raise Incomplete("All-state issue bound exhausted")
                for issue in page.items:
                    if not isinstance(issue, Issue) or issue.number in numbers:
                        raise Incomplete("Issue scan changed or contains duplicate records")
                    numbers.add(issue.number)
                if sum(issue.state == "open" and not issue.is_pull_request for issue in items + list(page.items)) > self.config.max_open_issues:
                    raise Incomplete("Open issue bound exhausted")
            else:
                self.result.comments += len(page.items)
                if self.result.comments > self.config.max_comments:
                    raise Incomplete("Comment bound exhausted")
                if any(not isinstance(item, Comment) for item in page.items):
                    raise Incomplete("Invalid comment page")
            items.extend(page.items)
            if page.next_cursor is None:
                if name == "list_comments":
                    self.comment_scans[args[0]] = (self.result.pages - start, len(items))
                return tuple(items)
            if type(page.next_cursor) is not str or not page.next_cursor or page.next_cursor in seen:
                raise Incomplete("Pagination did not advance")
            seen.add(page.next_cursor)
            cursor = page.next_cursor

    def _context(self) -> Context:
        context = self._read("read_context")
        if not isinstance(context, Context) or context.repository != self.config.repository:
            raise Incomplete("Authenticated repository identity does not match")
        if context.policy_revision != self.proposal["policy_revision"]:
            raise Incomplete("Policy revision changed; reassessment is required")
        if hasattr(self, "context") and (
            context.default_branch != self.context.default_branch
            or context.run != self.context.run
        ):
            raise Incomplete("Default branch or trusted run changed")
        run = context.run
        if (
            run.workflow_id != self.config.workflow_id
            or run.workflow_path != self.config.workflow_path
            or run.event not in self.config.events
            or run.trusted_revision != context.policy_revision
            or self._read("verify_run", run) != run
        ):
            raise Incomplete("Trusted workflow/run provenance is unavailable")
        return context

    def _report_target(self) -> Issue:
        target = self._read("read_issue", self.config.report_issue)
        if (
            target.number != self.config.report_issue or target.state != "open"
            or target.is_pull_request or "tracking" not in target.labels
            or "task" in target.labels
        ):
            raise Incomplete("The designated report issue is not an open tracking issue")
        return target

    def _check_sources(
        self, sources: tuple[tuple[str, str, str], ...], target: Issue | None = None,
    ) -> None:
        for url, revision, text_digest in sources:
            if (
                target and (target.number in self.confirmed or target.number == self.config.report_issue)
                and url == f"https://github.com/{self.config.repository}/issues/{target.number}"
            ):
                # Confirmed writes can change the revision without changing the cited body.
                revision = target.revision
            if self._read("read_source", url) != (revision, text_digest):
                raise Incomplete(f"Evidence is stale: {url}; reassess before writing")

    def _discussion(self, number: int) -> str:
        comments = self._pages("list_comments", number)
        if number == self.config.report_issue and self.report_comments:
            if not self.report_comments.issubset(comments):
                raise Incomplete("A report comment changed or disappeared; reconcile before writing")
            comments = tuple(item for item in comments if item not in self.report_comments)
        return digest([asdict(item) for item in comments])

    def _fresh(
        self, op: dict[str, Any], baseline: Review | None = None,
        expected_target: Issue | None = None,
    ) -> tuple[Review, Issue | None, Spec | None, tuple[Issue, ...]]:
        self._context()
        decision = self.decisions.get(op["decision_id"])
        if decision is None or decision.operation_digest != digest(op):
            raise Incomplete("Missing or inconsistent captured decision")
        review = self._read("read_decision", op["decision_id"])
        if (
            not isinstance(review, Review) or review.id != op["decision_id"]
            or review.operation_digest != decision.operation_digest
            or not review.clear or not review.complete or review.human_conflict
            or not review.evidence
        ):
            raise Incomplete("Clear, complete decision evidence is unavailable or conflicts with a human choice")
        if baseline is not None and review != baseline:
            raise Incomplete("Decision evidence changed")
        issues = self._pages("list_issues")
        # Compare the original inventory only after each confirmed change still matches.
        restored = {item.number: item for item in issues}
        for number, (original, confirmed) in self.confirmed.items():
            if restored.get(number) != confirmed:
                raise Incomplete(f"Confirmed issue #{number} changed; preserve it and reconcile")
            if original is None:
                del restored[number]
            else:
                restored[number] = original
        if inventory_digest(tuple(restored.values())) != decision.inventory_digest:
            raise Incomplete("Candidate inventory changed")
        for number, discussion in decision.candidate_discussions:
            if number != self.config.report_issue and restored[number].comment_count == 0 and discussion == digest([]):
                continue
            if self._discussion(number) != discussion:
                raise Incomplete(f"Candidate #{number} discussion changed; reassess coverage")
        target = None
        if "issue" in op:
            target = self._read("read_issue", op["issue"])
            if self._discussion(target.number) != decision.comments_digest:
                raise Incomplete("Issue discussion changed; reassess before writing")
            if target.number != op["issue"] or target.state != "open" or target.is_pull_request:
                raise Incomplete("Repair target is not an open issue")
            expected_revision = expected_target.revision if expected_target else decision.target_revision
            if target.revision != expected_revision or (expected_target and target != expected_target):
                raise Incomplete("Target changed; preserve the current human state")
            if next((item for item in issues if item.number == target.number), None) != target:
                raise Incomplete("Target changed during the candidate scan")
        spec = None
        if "spec_path" in op:
            spec = self._read("read_spec", op["spec_path"])
            if (
                not isinstance(spec, Spec) or spec.path != op["spec_path"]
                or spec.revision != decision.spec_revision or spec.renamed_from is not None
                or spec.status not in {"accepted", "proposed", "paused", "deferred", "superseded"}
                or (spec.proposed_url is None) != (spec.proposed_revision is None)
            ):
                raise Incomplete("Spec changed, is missing, or needs rename reconciliation")
            if spec.proposed_url is not None and (
                not re.fullmatch(r"[a-f0-9]{40}", spec.proposed_revision or "")
                or spec.proposed_url != (
                    f"https://github.com/{self.config.repository}/blob/"
                    f"{spec.proposed_revision}/{spec.path}"
                )
            ):
                raise Incomplete("Proposed spec URL lacks its captured same-repository revision")
        source = self._source(target, spec)
        if source is not None:
            self._lifecycle(source, target)
        self._check_sources(decision.sources, target)
        return review, target, spec, issues

    def _source(self, target: Issue | None, spec: Spec | None) -> int | None:
        sources = {item.lifecycle_source for item in (target, spec) if item and item.lifecycle_source is not None}
        if len(sources) > 1:
            raise Incomplete("Conflicting lifecycle mappings require reconciliation")
        return next(iter(sources), None)

    def _lifecycle(self, source: int, target: Issue | None) -> None:
        state = self._read("read_lifecycle", source)
        if state is None:
            raise Incomplete(f"Lifecycle 0022 runtime/mapping unavailable for source #{source}; no fallback")
        if state.source != source:
            raise Incomplete("Lifecycle source identity changed; reconcile the original mapping")
        self.result.observations.append({"lifecycle": asdict(state)})
        if state.pending or state.known_issue is None:
            raise Incomplete(
                f"Lifecycle 0022 recovery required: {state.accepted_pr}; "
                f"last write {state.last_confirmed_write}; no fallback"
            )
        known = self._read("read_issue", state.known_issue)
        if known.number != state.known_issue:
            raise Incomplete("Known lifecycle issue is missing; reconcile, never replace")
        if target and target.number not in {source, state.known_issue}:
            raise Incomplete("Target does not match the known lifecycle mapping")

    def _reference_body(self, op: dict[str, Any], spec: Spec) -> str:
        url = f"https://github.com/{self.config.repository}/blob/{self.context.default_branch}/{spec.path}"
        incorrect = op["incorrect_reference"]
        return (
            f"Canonical specification: {url}\n\n"
            + (f"Incorrect reference: {incorrect}\n\n" if incorrect else "")
            + f"Evidence: {spec.path} at {spec.revision}."
        )

    def _tracker_body(self, op: dict[str, Any], spec: Spec) -> str:
        return (
            f"## Goal\n\n{op['goal']}\n\n## Completion checks\n\n"
            + "\n".join(f"- [ ] {item}" for item in op["checks"])
            + "\n\n## Non-goals\n\n"
            + "\n".join(f"- {item}" for item in op["non_goals"])
            + "\n\n## Prerequisites\n\n"
            + ("\n".join(f"- {item}" for item in op["prerequisites"]) or "None")
            + f"\n\nSpec: https://github.com/{self.config.repository}/blob/"
            f"{self.context.default_branch}/{spec.path}\n\n"
            f"Observed spec revision: {spec.revision}.\n\n"
            f"Observed scope status: {spec.status}.\n\n"
            + (
                f"Proposed spec URL: {spec.proposed_url}\n\n"
                f"Captured PR revision: {spec.proposed_revision}.\n\n"
                if spec.proposed_url else ""
            )
            + self._coverage_key(spec.path)
        )

    def _coverage_key(self, path: str) -> str:
        return f"<!-- acme-issue-coverage:{self.config.repository}:{path} -->"

    def _before_write(self, finding: dict[str, Any] | None) -> None:
        if self.active is not None:
            self._fresh(*self.active)
        else:
            self._context()
            self._report_target()
            if finding is not None:
                self._fresh_finding(finding)

    def _check_mutation(self, key: str, target: int, kind: str, payload: Any) -> None:
        existing = self._read("read_mutation", key)
        if existing is not None:
            if (
                not isinstance(existing, MutationRecord) or existing.key != key
                or existing.target != target or existing.kind != kind
                or existing.payload_digest != digest(payload)
                or existing.run.workflow_id != self.config.workflow_id
                or existing.run.workflow_path != self.config.workflow_path
                or existing.run.event not in self.config.events
                or self._read("verify_run", existing.run) != existing.run
                or existing.state not in {"pending", "confirmed", "rejected"}
            ):
                raise Incomplete("Mutation record provenance is inconsistent; reconcile")
            if existing.state != "rejected":
                raise Incomplete(
                    f"Mutation {key} has a retained {existing.state} outcome but its desired state is absent; "
                    "reconcile the original request or a human reversal before any retry"
                )

    def _journal(
        self, key: str, target: int, kind: str, payload: Any,
        finding: dict[str, Any] | None = None,
    ) -> MutationRecord:
        self._check_mutation(key, target, kind, payload)
        record = MutationRecord(key, target, kind, digest(payload), self.context.run, "pending")
        self._before_write(finding)
        self._write("retain_mutation", record, terminal=self.finishing)
        if self._read("read_mutation", key) != record:
            raise RuntimeError("Mutation intent was not durably confirmed")
        return record

    def _confirm_mutation(self, record: MutationRecord) -> None:
        confirmed = MutationRecord(
            record.key, record.target, record.kind, record.payload_digest, record.run, "confirmed"
        )
        self._write("retain_mutation", confirmed, terminal=self.finishing)
        if self._read("read_mutation", record.key) != confirmed:
            raise RuntimeError("Mutation outcome was not durably confirmed")

    def _comment(
        self, issue: int, body: str, *, deduplicate: bool = True,
        journal_key: str | None = None, finding: dict[str, Any] | None = None,
    ) -> Comment | None:
        comments = self._pages("list_comments", issue)
        if deduplicate and any(comment.body == body for comment in comments):
            return None
        record = self._journal(
            journal_key or f"comment:{issue}:{digest(body)}", issue, "comment", body, finding,
        )
        self._before_write(finding)
        try:
            comment = self._write("add_comment", issue, body)
        except ConfirmedNoMutation:
            rejected = MutationRecord(
                record.key, record.target, record.kind, record.payload_digest, record.run, "rejected"
            )
            self._write("retain_mutation", rejected, terminal=True)
            if self._read("read_mutation", record.key, terminal=True) != rejected:
                raise RuntimeError("Confirmed comment rejection was not durably recorded")
            raise
        except Exception:
            self.result.recovery.append(f"Comment outcome on #{issue} is uncertain; reread exact content before any retry")
            raise
        try:
            confirmed = self._pages("list_comments", issue)
        except Incomplete as error:
            raise RuntimeError(f"Comment publication readback is unavailable on #{issue}: {error}") from error
        if comment not in confirmed or comment.body != body:
            raise RuntimeError(f"Comment readback failed on #{issue}; do not retry blindly")
        self._confirm_mutation(record)
        return comment

    def _report_scans(self, findings: list[dict[str, Any]], scans: int) -> tuple[int, int]:
        pages = comments = 0
        for prior, finding in enumerate(findings):
            subjects = [self.config.report_issue]
            if finding["key"].startswith("issue:"):
                subjects.append(int(finding["key"].split(":")[1]))
            for number in subjects:
                if number not in self.comment_scans:
                    self._pages("list_comments", number)
                count, records = self.comment_scans[number]
                growth = prior if number == self.config.report_issue else 0
                pages += scans * (count + growth)
                comments += scans * (records + growth)
            # A new comment can add one page to the publication readback.
            pages += 1
            comments += 1
        return pages, comments

    def _labels(self, op: dict[str, Any], review: Review, target: Issue, before: RunResult) -> None:
        original = target
        actions = []
        additions = tuple(sorted(set(op["add"]) - target.labels))
        if additions:
            actions.append(("add_labels", additions))
        actions.extend(("remove_label", label) for label in sorted(set(op["remove"]) & target.labels))
        if not actions:
            return
        # Each request repeats the initial scan before preparation, journaling and the label write.
        scans = 3 * len(actions)
        scan_reads = scans * (self.result.reads - before.reads)
        scan_pages = scans * (self.result.pages - before.pages)
        scan_records = scans * (self.result.records - before.records)
        scan_comments = scans * (self.result.comments - before.comments)
        requests = [
            (f"labels:{target.number}:{method}:{digest(labels)}", target.number, method, labels)
            for method, labels in actions
        ]
        for request in requests:
            self._check_mutation(*request)
        reports = self.proposal["findings"]
        pages, comments = self._report_scans(reports, 3)
        if (
            self.result.pages + scan_pages + pages > self.config.max_pages
            or self.result.records + scan_records > self.config.max_issue_records
            or self.result.comments + scan_comments + comments > self.config.max_comments
        ):
            raise Incomplete("Insufficient inventory budget for the complete label correction")
        # Each label request and report needs a pending record and a confirmed record.
        report_reads = sum(16 + 3 * len(binding.sources) for binding in self.finding_evidence.values())
        self._reserve(
            3 * len(actions) + max(1, 3 * len(reports)),
            scan_reads + 5 * len(actions) + report_reads + pages,
        )
        for request in requests:
            _, _, method, labels = request
            _, current, _, _ = self._fresh(op, review, target)
            expected = current.labels | set(labels) if method == "add_labels" else current.labels - {labels}
            record = self._journal(*request)
            self._fresh(op, review, target)
            observation = {
                "issue": target.number, "before_labels": sorted(current.labels),
                "expected_labels": sorted(expected), "observed_labels": None,
                "before_revision": current.revision, "observed_revision": None,
            }
            self.result.observations.append(observation)
            try:
                self._write(method, target.number, labels)
            except Exception:
                try:
                    actual = self._read("read_issue", target.number, terminal=True)
                    observation["observed_labels"] = sorted(actual.labels)
                    observation["observed_revision"] = actual.revision
                except Exception:
                    pass
                self.result.recovery.append(f"Label outcome on #{target.number} is uncertain; reread labels before reassessment")
                raise
            observed = self._read("read_issue", target.number)
            observation["observed_labels"] = sorted(observed.labels)
            observation["observed_revision"] = observed.revision
            if (
                observed.labels != expected
                or asdict(observed) | {"revision": current.revision, "labels": current.labels} != asdict(current)
            ):
                raise RuntimeError("Concurrent edit or partial label repair; stop without undoing human changes")
            target = observed
            self.active = (op, review, target)
            self._confirm_mutation(record)
            self.confirmed[target.number] = (original, observed)

    def _validate_record(
        self, record: OperationRecord, comments: tuple[Comment, ...],
        key: str, body: str, spec: Spec,
    ) -> None:
        if (
            not isinstance(record, OperationRecord) or record.key != key
            or record.body_digest != digest(body) or record.spec_revision != spec.revision
            or not re.fullmatch(r"[a-f0-9]{64}", record.evidence_digest)
            or record.state not in {"pending", "rejected", "links pending", "created"}
            or record.run.workflow_id != self.config.workflow_id
            or record.run.workflow_path != self.config.workflow_path
            or record.run.event not in self.config.events
            or self._read("verify_run", record.run) != record.run
            or not any(item.id == record.receipt_id and digest(item.body) == record.receipt_digest for item in comments)
        ):
            raise Incomplete("Receipt provenance or retained content binding is inconsistent; reconcile")
        expected = (
            f"{key}\n\nCreation pending.\nSpec revision: {record.spec_revision}\n"
            f"Evidence digest: {record.evidence_digest}\n"
            f"Body digest: {record.body_digest}\nRun: {record.run.run_id}"
        )
        if digest(expected) != record.receipt_digest:
            raise Incomplete("Pending receipt content does not match the retained operation")

    def _terminal_body(self, record: OperationRecord) -> str:
        return (
            f"{record.key}\n\nCreation {'created' if record.state == 'links pending' else record.state}.\n"
            f"Known issue: {record.issue_url or 'unknown'}\n"
            f"Pending receipt: {record.receipt_id}\n"
            f"Body digest: {record.body_digest}"
        )

    def _terminal(self, record: OperationRecord) -> None:
        was_finishing = self.finishing
        self.finishing = True
        self._context()
        self._report_target()
        body = self._terminal_body(record)
        comment = self._comment(
            self.config.report_issue, body, journal_key=f"{record.key}:terminal:{record.receipt_id}",
        )
        if comment is not None:
            self.result.last_confirmed_write = f"receipt #{comment.id}: {record.state}"
        self.finishing = was_finishing

    def _reserve_coverage(self, before: RunResult, scans: int, writes: int) -> None:
        # Include repeated candidate scans, receipt reads and growth from the new tracker and journal.
        pages, comments = self.comment_scans[self.config.report_issue]
        extra_pages = scans * (self.result.pages - before.pages + 2) + 5 * (pages + 1)
        extra_comments = scans * (self.result.comments - before.comments + writes) + 5 * (comments + writes)
        if (
            self.result.pages + extra_pages > self.config.max_pages
            or self.result.comments + extra_comments > self.config.max_comments
            or self.result.records + scans * (self.result.records - before.records + 1) > self.config.max_issue_records
        ):
            raise Incomplete("Insufficient inventory budget for coverage receipts")
        self._reserve(writes, scans * (self.result.reads - before.reads + 2) + 5 * (pages + 1) + 30)

    def _coverage(
        self, op: dict[str, Any], decision: Review, spec: Spec,
        issues: tuple[Issue, ...], before: RunResult,
    ) -> None:
        key = self._coverage_key(spec.path)
        body = self._tracker_body(op, spec)
        if spec.path in SETTINGS["coverage"]:
            number = SETTINGS["coverage"][spec.path]
            known = self._read("read_issue", number)
            self.result.observations.append({"known_issue": number, "state": known.state})
            raise Incomplete(f"{spec.path} already has coverage in #{number}; reconcile there")
        comments = self._pages("list_comments", self.config.report_issue)
        record = self._read("read_operation", key)
        candidates = tuple(
            issue for issue in issues if not issue.is_pull_request
            and (key in issue.body or issue.number in decision.candidate_ids)
        )
        if record:
            self._validate_record(record, comments, key, body, spec)
            if record.issue_number is not None:
                known = self._read("read_issue", record.issue_number)
                expected_url = f"https://github.com/{self.config.repository}/issues/{known.number}"
                if (
                    known.number != record.issue_number or record.issue_url != expected_url
                    or key not in known.body or digest(known.body) != record.body_digest
                    or any(item.number != known.number for item in candidates)
                ):
                    raise Incomplete("Known issue mapping changed or has multiple candidates; reconcile")
                self.result.observations.append({"known_issue": expected_url, "state": known.state})
                if record.state == "created":
                    if not any(item.body == self._terminal_body(record) for item in comments):
                        raise Incomplete("Known issue return receipt is missing; reconcile the human deletion or failed link")
                    return
                if record.state != "links pending":
                    raise Incomplete("Recorded create outcome requires reconciliation")
                if not self.no_write:
                    self._reserve_coverage(before, 3, 4)
                    self._fresh(op, decision)
                    self._terminal(record)
                    completed = OperationRecord(**(asdict(record) | {"run": record.run, "state": "created"}))
                    self._write("retain_operation", completed, terminal=True)
                    if self._read("read_operation", key, terminal=True) != completed:
                        raise RuntimeError("Recovered terminal record was not confirmed")
                return
            if record.state != "rejected":
                raise Incomplete("Creation pending or uncertain; reconcile the original operation, never create again")
        if candidates or decision.candidate_ids:
            raise Incomplete("Existing, closed, or ambiguous coverage candidates require reuse or reconciliation")
        if record is None and any(key in comment.body for comment in comments):
            raise Incomplete("Receipt marker has no verified retained provenance; reconcile")
        if self.no_write:
            self.result.observations.append({"would_create": spec.path})
            return
        if self.result.creates >= self.config.max_creates:
            raise Incomplete("Creation bound exhausted")
        self._reserve_coverage(before, 8, 10 + 3)
        self._fresh(op, decision)
        self._report_target()
        evidence_digest = digest([asdict(decision), asdict(self.decisions[op["decision_id"]])])
        pending_body = (
            f"{key}\n\nCreation pending.\nSpec revision: {spec.revision}\n"
            f"Evidence digest: {evidence_digest}\n"
            f"Body digest: {digest(body)}\nRun: {self.context.run.run_id}"
        )
        pending = self._comment(
            self.config.report_issue, pending_body,
            journal_key=f"{key}:pending:{record.receipt_id if record else 'initial'}",
        )
        if pending is None:
            raise Incomplete("Pending receipt already exists without a completed mapping; reconcile")
        record = OperationRecord(
            key, spec.revision, evidence_digest, digest(body),
            pending.id, digest(pending_body), self.context.run, "pending",
        )
        self._fresh(op, decision)
        self._write("retain_operation", record)
        if self._read("read_operation", key) != record:
            raise RuntimeError("Pending operation record was not durably confirmed")
        self._validate_record(record, self._pages("list_comments", self.config.report_issue), key, body, spec)
        self._fresh(op, decision)
        self.result.creates += 1
        try:
            created = self._write("create_tracker", op["title"], body)
        except ConfirmedNonCreation:
            rejected = OperationRecord(**(asdict(record) | {"run": record.run, "state": "rejected"}))
            self._write("retain_operation", rejected, terminal=True)
            self._terminal(rejected)
            raise
        except Exception:
            self.result.recovery.append(
                f"{key}: creation outcome is uncertain; retain pending receipt #{pending.id}; "
                "reconcile the original run or record a maintainer resolution before another create"
            )
            raise
        url = f"https://github.com/{self.config.repository}/issues/{created.number}"
        self.result.observations.append({"created_issue": url})
        self.finishing = True
        record = OperationRecord(**(
            asdict(record) | {
                "run": record.run, "state": "links pending",
                "issue_number": created.number, "issue_url": url,
            }
        ))
        self._context()
        self._write("retain_operation", record, terminal=True)
        if self._read("read_operation", key, terminal=True) != record:
            raise RuntimeError(f"Known issue {url} was not durably confirmed")
        observed = self._read("read_issue", created.number, terminal=True)
        if (
            observed != created or created.body != body
            or created.labels != frozenset({"tracking", "blocked"})
            or created.assignees or created.state != "open" or created.is_pull_request
        ):
            raise RuntimeError(f"Created issue {url} differs from the bounded payload; reconcile")
        self.confirmed[created.number] = (None, observed)
        self._terminal(record)
        record = OperationRecord(**(asdict(record) | {"run": record.run, "state": "created"}))
        self._fresh(op, decision)
        self._write("retain_operation", record, terminal=True)
        if self._read("read_operation", key, terminal=True) != record:
            raise RuntimeError(f"Terminal operation for {url} was not durably confirmed")

    def _operation(self, op: dict[str, Any]) -> None:
        before = replace(self.result)
        decision, target, spec, issues = self._fresh(op)
        self.active = (op, decision, target)
        source = self._source(target, spec)
        with ExitStack() as stack:
            if source is not None:
                self._lifecycle(source, target)
                if op["kind"] == "coverage":
                    raise Incomplete("Lifecycle 0022 owns this mapping; no fallback coverage tracker")
                lock = self.backend.source_lock(source)
                if lock is None or stack.enter_context(lock) is not True:
                    raise Incomplete("Per-source lifecycle coordination unavailable; skip mapping repair")
                self._lifecycle(source, target)
                decision, target, spec, issues = self._fresh(op, decision)
            if op["kind"] == "labels":
                final = (target.labels | set(op["add"])) - set(op["remove"])
                if (set(op["add"]) | set(op["remove"])) & ROLES and len(final & ROLES) != 1:
                    raise Incomplete("A role correction must leave exactly one role")
                if not self.no_write:
                    self._labels(op, decision, target, before)
                else:
                    self.result.observations.append({"would_label": target.number, "labels": sorted(final)})
            elif op["kind"] == "reference":
                body = self._reference_body(op, spec)
                if not self.no_write:
                    self._reserve(4, 30)
                    self._fresh(op, decision)
                    self._comment(target.number, body)
            else:
                self._coverage(op, decision, spec, issues, before)

    def _fresh_finding(self, finding: dict[str, Any]) -> None:
        key = finding["key"]
        binding = self.finding_evidence.get(key)
        stale = f"Finding {key} is stale or lacks evidence; reassess before publication"
        if not binding or binding.payload_digest != digest(finding) or not binding.subject_revisions:
            raise Incomplete(stale)
        kind, subject = key.split(":", 1)
        report = None
        if kind == "issue":
            issue = self._read("read_issue", int(subject))
            if issue.number == self.config.report_issue and self.report_comments:
                if replace(issue, revision=binding.subject_revisions[0]) != binding.subject:
                    raise Incomplete(stale)
                report = issue
            if (
                issue.number != int(subject) or issue.is_pull_request
                or (not report and (issue.revision,) != binding.subject_revisions)
                or self._discussion(issue.number) != binding.comments_digest
            ):
                raise Incomplete(stale)
        else:
            spec = self._read("read_spec", subject)
            if spec.path != subject or spec.revision not in binding.subject_revisions:
                raise Incomplete(stale)
        self._check_sources(binding.sources, report)

    def _publish(self) -> None:
        for finding in self.proposal["findings"]:
            marker = f"<!-- acme-issue-finding:{digest(finding['key'])}:"
            body = f"{marker}{digest(finding)} -->\n\n"
            body += ("Resolved: " if finding["resolved"] else "") + finding["content"]
            self._context()
            self._report_target()
            comments = self._pages("list_comments", self.config.report_issue)
            previous = next((item for item in reversed(comments) if item.body.startswith(marker)), None)
            self._fresh_finding(finding)
            if not self.no_write and (previous is None or previous.body != body):
                pages, records = self._report_scans([finding], 2)
                if (
                    self.result.pages + pages > self.config.max_pages
                    or self.result.comments + records > self.config.max_comments
                ):
                    raise Incomplete("Insufficient pagination budget for reporting")
                self._reserve(3, 12 + pages + 2 * len(self.finding_evidence[finding["key"]].sources))
                self._comment(
                    self.config.report_issue, body, deduplicate=False, finding=finding,
                    journal_key=f"finding:{digest(finding['key'])}:{previous.id if previous else 'initial'}",
                )
            self.result.findings.append(finding)

    def execute(
        self, proposal: dict[str, Any], *, no_write: bool = False,
        decisions: dict[str, Decision] | None = None,
        finding_evidence: dict[str, FindingEvidence] | None = None,
        captured_branch: str | None = None,
    ) -> RunResult:
        self.started = self.clock()
        self.result = RunResult(no_write=no_write)
        self.no_write = no_write
        self.decisions = decisions or {}
        self.finding_evidence = finding_evidence or {}
        self.finishing = False
        self.active = None
        self.comment_scans: dict[int, tuple[int, int]] = {}
        self.report_comments: set[Comment] = set()
        self.confirmed: dict[int, tuple[Issue | None, Issue]] = {}
        if hasattr(self, "context"):
            del self.context
        try:
            if type(no_write) is not bool:
                raise InvalidProposal("no_write must be boolean")
            self.proposal = validate_proposal(proposal, self.config)
            self.backend.set_deadline(self.started + self.config.max_seconds)
            lock = self.backend.repository_lock()
            if lock is None:
                raise Incomplete("Repository-wide writer coordination is unavailable; no writes")
            with lock as acquired:
                if acquired is not True:
                    raise Incomplete("Repository-wide writer coordination was not acquired; no writes")
                self.context = self._context()
                self.result.context = asdict(self.context)
                if captured_branch is not None and self.context.default_branch != captured_branch:
                    raise Incomplete("Default branch changed since inventory capture")
                self._report_target()
                for op in self.proposal["operations"]:
                    writes_before = self.result.writes
                    try:
                        self._operation(op)
                    except Incomplete as error:
                        self.result.status = "incomplete"
                        self.result.recovery.append(str(error))
                        if self.result.writes != writes_before:
                            break
                    finally:
                        self.active = None
                        self.finishing = False
                self._publish()
        except Incomplete as error:
            self.result.status = "incomplete"
            self.result.recovery.insert(0, str(error))
        except Exception as error:
            self.result.status = "failed"
            self.result.recovery.insert(0, f"{type(error).__name__}: {error}")
        if self.result.status.startswith("complete/") and self.result.writes:
            self.result.status = "complete/changes"
        return self.result
