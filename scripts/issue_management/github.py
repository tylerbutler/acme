"""Adapt authenticated GitHub responses to the bounded executor."""

from contextlib import nullcontext
from dataclasses import asdict
from datetime import datetime, timezone
import hmac
import json
import os
import re
from urllib.parse import quote

from .executor import (
    Comment, Context, Incomplete, Issue, MutationRecord, OperationRecord, Page, Review,
    RunIdentity, Spec, digest,
)
from .inventory import Inventory, REPOSITORY, RUN_LIMITS, SETTINGS, pull_revision
from .reasoning import evidence_sources


WORKFLOW = ".github/workflows/issue-management.yml"
ROOT = f"repos/{REPOSITORY}"
URL = f"https://github.com/{REPOSITORY}/"
REPORT = SETTINGS["report_issue"]
JOURNAL = "<!-- acme-issue-record:v1:"


def issue(item):
    return Issue(
        item["number"], item["updated_at"], item["title"], item["body"] or "",
        frozenset(label["name"] for label in item["labels"]), item["state"],
        tuple(user["login"] for user in item["assignees"]), "pull_request" in item,
        comment_count=item.get("comments") if type(item.get("comments")) is int else None,
    )


class Backend:
    def __init__(self, api, identity):
        self.api = api
        self.identity = identity
        self.authorized = False
        self.records = {}
        self.last = 0
        self.pending = None

    def get(self, path):
        return self.api(ROOT + path)

    def authorize(self):
        identity = self.identity
        observed = self.get(f"/actions/runs/{identity['run_id']}")
        self.run = RunIdentity(identity["run_id"], str(observed["workflow_id"]), WORKFLOW,
                               identity["revision"], identity["event"])
        if (not self.valid_run(observed, self.run) or observed["run_attempt"] != identity["attempt"]
                or observed["actor"]["login"] != os.environ["GITHUB_ACTOR"]
                or observed["triggering_actor"]["login"] != os.environ["GITHUB_TRIGGERING_ACTOR"]):
            raise Incomplete("Untrusted workflow run or actor")
        if self.run.event == "workflow_dispatch":
            for name in {observed[key]["login"] for key in ("actor", "triggering_actor")}:
                role = self.get(f"/collaborators/{quote(name, safe='')}/permission")
                if role["role_name"] not in ("admin", "maintain"):
                    raise Incomplete("Manual run requires maintainer authority")
        if self.read_context().policy_revision != identity["revision"]:
            raise Incomplete("The workflow is not at the default branch tip")
        target = self.read_issue(REPORT)
        if (target.is_pull_request or target.state != "open" or "tracking" not in target.labels
                or "task" in target.labels):
            raise Incomplete("Report destination must be an open tracking issue")
        self.authorized = True

    def valid_run(self, observed, run):
        return (
            str(observed["id"]) == run.run_id
            and str(observed["workflow_id"]) == run.workflow_id == self.run.workflow_id
            and observed["path"] == run.workflow_path == WORKFLOW
            and observed["head_sha"] == run.trusted_revision
            and observed["head_branch"] == self.identity["branch"]
            and observed["event"] == run.event and run.event in ("schedule", "workflow_dispatch")
            and observed["repository"]["id"] == self.identity["repository_id"]
        )

    def verify_run(self, run):
        observed = self.get(f"/actions/runs/{int(run.run_id)}")
        return run if self.valid_run(observed, run) else None

    def read_context(self):
        repo = self.get("")
        branch = repo["default_branch"]
        if (repo["full_name"] != REPOSITORY or repo["id"] != self.identity["repository_id"]
                or branch != self.identity["branch"]):
            raise Incomplete("Default branch or repository changed")
        revision = self.get(f"/commits/{quote(branch, safe='')}")["sha"]
        return Context(REPOSITORY, branch, revision, datetime.now(timezone.utc).isoformat(), self.run)

    def repository_lock(self):
        # Actions holds the workflow concurrency group across both jobs.
        return nullcontext(self.authorized)

    def set_deadline(self, deadline):
        self.api.deadline = min(self.api.deadline, deadline)

    def request_count(self):
        return self.api.state["reads"]

    def source_lock(self, source):
        return None

    def read_lifecycle(self, source):
        return None

    def prepare(self, inventory, assessment):
        self.sources = evidence_sources(inventory)
        self.ops = {op["decision_id"]: op for op in assessment["proposal"]["operations"]}
        self.rows = {item["number"]: item for item in assessment["issues"]}
        self.coverage = {(row["path"], row["revision"]): row for row in assessment["coverage"]}
        self.issues = {item["number"]: item for item in inventory["issues"]}
        self.specs = {item["path"]: item for item in inventory["specs"]}
        self.proposals = {}
        for proposal in inventory["proposals"]:
            for item in proposal["specs"]:
                self.proposals[item["url"]] = proposal["pull"]
                self.specs.setdefault(item["path"], item)
        self.reader = Inventory(self.api, RUN_LIMITS)
        self.origins = {}
        if self.api.write:
            self.key = os.environ["ACME_ISSUE_JOURNAL_KEY"].encode()
            if len(self.key) < 32:
                raise Incomplete("An approved journal key of at least 32 bytes is required")
            for comment in self.reader.paginate(f"{ROOT}/issues/{REPORT}/comments"):
                if comment["body"].startswith(JOURNAL):
                    self.accept_record(comment)

    def read_issue(self, number):
        item = issue(self.get(f"/issues/{number}"))
        if item.number != number:
            raise Incomplete("Issue identity changed")
        return item

    def list_issues(self, cursor):
        page = self.get(f"/issues?state=all&per_page=100&page={cursor or 1}")
        return Page(tuple(issue(item) for item in page["items"] if "pull_request" not in item),
                    str(page["next"]) if page["next"] else None)

    def list_comments(self, number, cursor):
        page = self.get(f"/issues/{number}/comments?per_page=100&page={cursor or 1}")
        return Page(tuple(Comment(item["id"], item["body"]) for item in page["items"]),
                    str(page["next"]) if page["next"] else None)

    def read_source(self, url):
        if not url.startswith(URL) or url not in self.sources:
            raise Incomplete("Unknown or cross-repository evidence")
        path = url[len(URL):]
        if match := re.fullmatch(r"issues/([1-9]\d*)(?:#issuecomment-([1-9]\d*))?", path):
            number, comment = match.groups()
            if comment:
                item = self.get(f"/issues/comments/{comment}")
                if item["html_url"] != url:
                    raise Incomplete("Comment moved")
                return item["updated_at"], digest(item["body"])
            target = self.read_issue(int(number))
            return target.revision, digest(target.body)
        if match := re.fullmatch(r"pull/([1-9]\d*)", path):
            pull, files = self.reader.pull_files(int(match[1]))
            return pull["updated_at"], digest(json.dumps({"pull": pull, "files": files}, sort_keys=True))
        if match := re.fullmatch(r"blob/([a-f0-9]{40})/(AGENTS\.md|docs/specs/[A-Za-z0-9_.-]+\.md)", path):
            if url in self.proposals:
                original = self.proposals[url]
                current = self.get(f"/pulls/{original['number']}")
                if current["state"] != "open" or pull_revision(current) != pull_revision(original):
                    raise Incomplete("Proposed spec revision changed")
            elif match[1] != self.identity["revision"]:
                raise Incomplete("Untrusted content revision")
            item = self.reader.content(match[2], match[1])
            return item["revision"], digest(item["text"])
        raise Incomplete("Unsupported source URL")

    def spec_origin(self, path, revision):
        # Check the first commit at this path before creating a new identity.
        history = list(self.reader.paginate(f"{ROOT}/commits?sha={revision}&path={quote(path)}"))
        if not history or not re.fullmatch("[a-f0-9]{40}", history[-1]["sha"]):
            raise Incomplete(f"{path}: missing spec history; check for a rename")
        first = self.reader.read(f"{ROOT}/commits/{history[-1]['sha']}")
        entry = next((item for item in first["files"] if item["filename"] == path), None)
        if first["sha"] != history[-1]["sha"] or not entry or entry["status"] not in ("added", "renamed"):
            raise Incomplete(f"{path}: cannot verify the original spec path")
        return entry["previous_filename"] if entry["status"] == "renamed" else None

    def read_spec(self, path):
        item = self.specs[path]
        if self.read_source(item["url"]) != (item["revision"], digest(item["text"])):
            raise Incomplete("Spec evidence changed")
        if re.search(r"(?im)^#+\s+implementation handoff\b|<!-- acme-spec-implementation:", item["text"]):
            raise Incomplete(f"{path}: lifecycle 0022 coordination unavailable; reconcile the handoff")
        row = self.coverage[path, item["revision"]]
        proposed = item["url"] in self.proposals
        if row["next_action"] == "create" and path not in self.origins:
            self.origins[path] = self.spec_origin(path, item["revision"])
        return Spec(path, item["revision"], item["text"], status=row["acceptance"],
                    renamed_from=self.origins.get(path),
                    proposed_url=item["url"] if proposed else None,
                    proposed_revision=item["revision"] if proposed else None)

    def read_decision(self, decision_id):
        op = self.ops[decision_id]
        candidates = []
        if "issue" in op:
            number = op["issue"]
            item = self.issues[number]
            body = item["body"] or ""
            row = self.rows[number]
            if ("<!-- acme-spec-implementation:" in body or "Task type: spec-authoring" in body
                    or any("acme-spec-implementation:" in c["body"] for c in item["comments_evidence"])):
                raise Incomplete(f"#{number}: lifecycle 0022 coordination unavailable")
            if op["kind"] == "labels":
                labels = set(op["add"] + op["remove"])
                discussion = [body] + [
                    c["body"] for c in item["comments_evidence"]
                    if c.get("user", {}).get("type") != "Bot"
                ]
                if any(re.search(r"(?i)\b(?:label|role|categor(?:y|ize)|classif(?:y|ication)|needs-spec)\b", text)
                       for text in discussion):
                    raise Incomplete(f"#{number}: review explicit classification discussion")
                for event in self.reader.paginate(f"{ROOT}/issues/{number}/events"):
                    if (event["event"] in ("labeled", "unlabeled") and event["label"]["name"] in labels
                            and (event.get("actor") or {}).get("type") != "Bot"):
                        raise Incomplete(f"#{number}: preserve human label decisions")
                if row["human_decision"] != "none":
                    raise Incomplete(f"#{number}: explicit human decision requires review")
                if "needs-spec" in op["remove"] and row["specification"] == "covered" and not any(
                    e["kind"] == "fact" and e["url"].startswith(f"{URL}blob/{self.identity['revision']}/docs/specs/")
                    for e in row["evidence"]
                ):
                    raise Incomplete(f"#{number}: missing default-branch specification evidence")
            if op["kind"] == "reference" and op["incorrect_reference"] and op["incorrect_reference"] not in body:
                raise Incomplete("Incorrect reference was not in the issue")
        else:
            path = op["spec_path"]
            row = self.coverage[path, self.specs[path]["revision"]]
            for number, item in self.issues.items():
                texts = [item["body"] or ""] + [c["body"] for c in item["comments_evidence"]]
                if number != REPORT and any(path in text for text in texts):
                    if any("acme-spec-implementation:" in text for text in texts):
                        raise Incomplete("Lifecycle mapping requires reconciliation")
                    if "tracking" in {label["name"] for label in item["labels"]}:
                        candidates.append(number)
        facts = tuple(e["url"] for e in row["evidence"] if e["kind"] == "fact")
        # The executor compares each source, discussion and candidate snapshot before any write.
        return Review(decision_id, self.identity["revision"], digest(op), bool(facts),
                      not row["counterevidence"], row.get("human_decision") == "conflicting",
                      tuple(candidates), facts)

    def signature(self, data):
        binding = (self.identity["repository_id"], REPOSITORY, REPORT, data)
        return hmac.digest(self.key, digest(binding).encode(), "sha256").hex()

    def accept_record(self, comment):
        match = re.fullmatch(re.escape(JOURNAL) + r"([0-9a-f]+):([0-9a-f]{64}) -->", comment["body"])
        if not match or comment["user"]["login"] != "github-actions[bot]" or comment["id"] <= self.last:
            raise Incomplete("Untrusted issue journal entry")
        data = json.loads(bytes.fromhex(match[1]))
        if not hmac.compare_digest(self.signature(data), match[2]) or data["previous"] != self.last:
            raise Incomplete("Invalid or discontinuous issue journal; reconcile before retrying")
        fields = data["record"]
        fields["run"] = RunIdentity(**fields["run"])
        record = OperationRecord(**fields) if "receipt_id" in fields else MutationRecord(**fields)
        self.records[record.key] = record
        self.last = comment["id"]

    def retain(self, record):
        data = {"previous": self.last, "record": asdict(record)}
        body = f"{JOURNAL}{json.dumps(data).encode().hex()}:{self.signature(data)} -->"
        comment = self.add_comment(REPORT, body)
        self.pending = comment
        return comment

    def pending_coverage(self):
        for record in self.records.values():
            if isinstance(record, OperationRecord) and record.state in ("pending", "links pending"):
                yield (f"{record.key}: {record.state}; reconcile receipt #{record.receipt_id} "
                       f"from run {record.run.run_id} for {record.issue_url or 'unknown issue'} before retrying")

    def read_record(self, key):
        if self.pending:
            observed = self.get(f"/issues/comments/{self.pending.id}")
            if observed["id"] != self.pending.id or observed["body"] != self.pending.body:
                raise Incomplete("Journal readback changed")
            self.accept_record(observed)
            self.pending = None
        return self.records.get(key)

    retain_operation = retain_mutation = retain
    read_operation = read_mutation = read_record

    def add_labels(self, number, labels):
        self.api(f"{ROOT}/issues/{number}/labels", "POST", {"labels": list(labels)})

    def remove_label(self, number, label):
        self.api(f"{ROOT}/issues/{number}/labels/{quote(label, safe='')}", "DELETE")

    def add_comment(self, number, body):
        item = self.api(f"{ROOT}/issues/{number}/comments", "POST", {"body": body})
        return Comment(item["id"], item["body"])

    def create_tracker(self, title, body):
        return issue(self.api(f"{ROOT}/issues", "POST", {
            "title": title, "body": body, "labels": ["tracking", "blocked"],
        }))
