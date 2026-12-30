"""Capture bounded evidence without granting the assessor write access."""

import base64
import hashlib
import json
import re
import time
from dataclasses import dataclass
from pathlib import Path
from urllib.parse import quote


SETTINGS = json.loads(Path(__file__).with_name("settings.json").read_text(encoding="utf-8"))
REPOSITORY = SETTINGS["repository"]
INSTRUCTIONS = tuple(SETTINGS["instructions"])
JOURNAL = "<!-- acme-issue-record:v1:"


def digest(value):
    return hashlib.sha256(
        json.dumps(value, sort_keys=True, separators=(",", ":"), ensure_ascii=True).encode()
    ).hexdigest()


class InventoryError(ValueError):
    pass


def pull_revision(pull):
    base = pull["base"]
    head_sha = pull["head"]["sha"]
    if (
        base["repo"]["full_name"] != REPOSITORY
        or not isinstance(base["ref"], str) or not base["ref"]
        or not re.fullmatch("[0-9a-f]{40}", base["sha"])
        or not re.fullmatch("[0-9a-f]{40}", head_sha)
    ):
        raise InventoryError("Invalid PR identity or revision")
    return pull["number"], base["ref"], base["sha"], head_sha


def _keep(item, *names):
    return {name: item.get(name) for name in names}


def _user(item):
    return _keep(item.get("user") or {}, "login", "type")


def keep_issue(item):
    """Keep only the fields that the assessment, executor and reports use."""
    return _keep(item, "number", "title", "body", "state", "updated_at", "author_association") | {
        "labels": [_keep(label, "name") for label in item["labels"]],
        "assignees": [_keep(user, "login") for user in item["assignees"]],
        "user": _user(item),
    }


def keep_comment(item):
    return _keep(item, "id", "html_url", "updated_at", "body", "author_association") | {"user": _user(item)}


def keep_listed_pull(item):
    return _keep(item, "number", "title", "state", "updated_at") | {
        "merged_at": item["pull_request"].get("merged_at"),
    }


def keep_pull(item):
    return _keep(
        item, "number", "title", "body", "state", "merged", "merge_commit_sha", "updated_at", "changed_files",
    ) | {
        "base": _keep(item["base"], "ref", "sha"), "head": _keep(item["head"], "sha"),
    }


def keep_file(item):
    return _keep(item, "filename", "previous_filename", "status", "patch")


def pull_text(item):
    """Give one text form to the evidence file, the quote check and the fresh read."""
    pull = item["pull"]
    merged = pull.get("merged_at") or ("yes" if pull.get("merged") else "no")
    text = (
        f"PR: https://github.com/{REPOSITORY}/pull/{pull['number']}\nRevision: {pull['updated_at']}\n"
        f"State: {pull['state']}\nMerged: {merged}\nTitle: {pull['title']}\n"
    )
    if "files" not in item:
        return text + "Files: not captured\n"
    text += (
        f"Base: {pull['base']['ref']} at {pull['base']['sha']}\nHead: {pull['head']['sha']}\n"
        f"Merge commit: {pull['merge_commit_sha']}\n\n{pull['body'] or ''}\n"
    )
    for file in item["files"]:
        origin = f" from {file['previous_filename']}" if file["previous_filename"] else ""
        text += f"\nFile: {file['filename']}{origin} ({file['status']})\n{file['patch'] or 'No diff text'}\n"
    return text


@dataclass(frozen=True)
class Limits:
    requests: int
    records: int
    open_issues: int
    specs: int
    pages: int
    bytes: int
    seconds: float
    response_bytes: int = 8_000_000

    def __post_init__(self):
        for name in ("requests", "records", "open_issues", "specs", "pages", "bytes", "response_bytes"):
            if type(getattr(self, name)) is not int or getattr(self, name) <= 0:
                raise ValueError(f"{name} must be a positive integer")
        if (
            type(self.seconds) not in (int, float)
            or not 0 < self.seconds <= 86400
        ):
            raise ValueError("seconds must be finite and positive")


RUN_LIMITS = Limits(500, 5000, 2000, 200, 500, 8_000_000, 1800)


class Inventory:
    """Use a trusted read adapter, not model-selected endpoints."""

    def __init__(self, reader, limits, clock=time.monotonic):
        self.reader = reader
        self.limits = limits
        self.clock = clock
        self.started = clock()
        self.requests = 0
        self.bytes = 0
        self.records = 0
        self.pages = []
        self.exclusions = []

    def read(self, endpoint):
        if self.clock() - self.started >= self.limits.seconds:
            raise InventoryError("Inventory deadline exhausted")
        if self.requests >= self.limits.requests:
            raise InventoryError("Read request budget exhausted")
        self.requests += 1
        try:
            value = self.reader(endpoint)
        except Exception as error:
            raise InventoryError(f"Evidence unavailable: {endpoint}: {error}") from error
        if self.clock() - self.started >= self.limits.seconds:
            raise InventoryError(f"Inventory deadline exhausted after read: {endpoint}")
        if len(json.dumps(value)) > self.limits.response_bytes:
            raise InventoryError(f"Response byte limit exceeded: {endpoint}")
        return value

    def store(self, value):
        """Count the evidence that this run keeps, not the raw response."""
        self.bytes += len(json.dumps(value))
        if self.bytes > self.limits.bytes:
            raise InventoryError("Stored evidence byte budget exhausted")
        return value

    def paginate(self, endpoint):
        """Require explicit pagination evidence from the trusted adapter."""
        for page in range(1, self.limits.pages + 1):
            separator = "&" if "?" in endpoint else "?"
            path = f"{endpoint}{separator}per_page=100&page={page}"
            response = self.read(path)
            if (
                not isinstance(response, dict)
                or set(response) != {"items", "next", "complete"}
                or not isinstance(response["items"], list)
                or len(response["items"]) > 100
                or type(response["complete"]) is not bool
            ):
                raise InventoryError(f"Invalid pagination evidence: {path}")
            self.pages.append({"endpoint": path, "records": len(response["items"])})
            if any(not isinstance(item, dict) for item in response["items"]):
                raise InventoryError(f"Invalid records: {path}")
            self.records += len(response["items"])
            if self.records > self.limits.records:
                raise InventoryError("Inventory record budget exhausted")
            yield from response["items"]
            if response["next"] is None:
                if response["complete"] is not True:
                    raise InventoryError(f"Truncated pagination: {path}")
                return
            if (
                type(response["next"]) is not int
                or response["next"] != page + 1
                or response["complete"] is not False
            ):
                raise InventoryError(f"Inconsistent pagination: {path}")
        raise InventoryError(f"Page budget exhausted: {endpoint}")

    def content(self, path, revision):
        endpoint = f"repos/{REPOSITORY}/contents/{path}?ref={quote(revision, safe='')}"
        value = self.read(endpoint)
        if (
            not isinstance(value, dict)
            or value.get("type") != "file"
            or value.get("path") != path
            or value.get("encoding") != "base64"
            or not isinstance(value.get("sha"), str)
        ):
            raise InventoryError(f"Invalid file evidence: {path}")
        try:
            raw = base64.b64decode("".join(value["content"].split()), validate=True)
            text = raw.decode("utf-8")
        except (KeyError, TypeError, ValueError, UnicodeError) as error:
            raise InventoryError(f"Unreadable content: {path}") from error
        return self.store({
            "path": path,
            "revision": revision,
            "blob": value["sha"],
            "text": text,
            "url": f"https://github.com/{REPOSITORY}/blob/{revision}/{path}",
        })

    def pull_files(self, number):
        endpoint = f"repos/{REPOSITORY}/pulls/{number}"
        pull = self.read(endpoint)
        revision = pull_revision(pull)
        if pull["number"] != number:
            raise InventoryError(f"PR #{number} identity mismatch")
        count = pull.get("changed_files")
        files = [self.store(keep_file(item)) for item in self.paginate(f"{endpoint}/files")]
        current = self.read(endpoint)
        if pull_revision(current) != revision or current.get("changed_files") != count:
            raise InventoryError(f"PR #{number} changed during file enumeration")
        if type(count) is not int or count != len(files):
            raise InventoryError(f"PR #{number} file enumeration is incomplete")
        return {"pull": self.store(keep_pull(pull)), "files": files}

    def comments(self, numbers):
        """Read all comments in one listing and group them by issue."""
        result = {number: [] for number in numbers}
        prefix = f"https://api.github.com/repos/{REPOSITORY}/issues/"
        for item in self.paginate(f"repos/{REPOSITORY}/issues/comments?sort=created&direction=asc"):
            url = item.get("issue_url") or ""
            if not re.fullmatch(re.escape(prefix) + "[1-9][0-9]*", url):
                raise InventoryError("Comment has no issue in this repository")
            number = int(url[len(prefix):])
            if number in result:
                result[number].append(self.store(keep_comment(item)))
        for items in result.values():
            items.sort(key=lambda item: item["id"])
        return result

    def references(self, issue):
        """Return the same-repository numbers that one issue and its comments name."""
        numbers = set()
        for text in [issue["body"], *(comment["body"] for comment in issue["comments_evidence"])]:
            text = text or ""
            for repository, number in re.findall(
                r"https://github\.com/([^/\s]+/[^/\s]+)/(?:issues|pull)/([1-9][0-9]*)", text
            ):
                exclusion = {"external_prerequisite": repository}
                if repository == REPOSITORY:
                    numbers.add(int(number))
                elif exclusion not in self.exclusions:
                    self.exclusions.append(exclusion)
            numbers.update(int(n) for n in re.findall(r"(?<![A-Za-z0-9_/])#([1-9][0-9]*)\b", text))
        return numbers

    def capture(self, observed_at):
        result = {
            "repository": REPOSITORY,
            "observed_at": observed_at,
            "issues": [],
            "specs": [],
            "instructions": [],
            "pulls": [],
            "linked_pulls": [],
            "unknown_references": [],
            "complete": False,
            "gaps": [],
        }
        try:
            repo = self.read(f"repos/{REPOSITORY}")
            if repo.get("full_name") != REPOSITORY or type(repo.get("id")) is not int:
                raise InventoryError("Repository identity mismatch")
            branch = repo.get("default_branch")
            if not isinstance(branch, str) or not branch:
                raise InventoryError("Missing default branch")
            tip = self.read(f"repos/{REPOSITORY}/commits/{quote(branch, safe='')}")
            revision = tip.get("sha")
            if (
                not isinstance(revision, str)
                or len(revision) != 40
                or any(c not in "0123456789abcdef" for c in revision)
            ):
                raise InventoryError("Missing policy revision")
            result.update(repository_id=repo["id"], branch=branch, revision=revision)
            for path in INSTRUCTIONS:
                result["instructions"].append(self.content(path, revision))
            seen = set()
            opened = 0
            for issue in self.paginate(f"repos/{REPOSITORY}/issues?state=all"):
                number = issue.get("number")
                if type(number) is not int or number <= 0 or number in seen:
                    raise InventoryError("Invalid or repeated issue identity")
                seen.add(number)
                if "pull_request" in issue:
                    result["pulls"].append(self.store(keep_listed_pull(issue)))
                    continue
                if issue.get("state") not in ("open", "closed"):
                    raise InventoryError(f"Missing issue state: #{number}")
                opened += issue["state"] == "open"
                if opened > self.limits.open_issues:
                    raise InventoryError("Open issue budget exhausted")
                result["issues"].append(self.store(keep_issue(issue)))
            comments = self.comments(issue["number"] for issue in result["issues"])
            for issue in result["issues"]:
                issue["comments_evidence"] = comments[issue["number"]]
            listing = self.read(
                f"repos/{REPOSITORY}/contents/docs/specs?ref={revision}"
            )
            if not isinstance(listing, list) or len(listing) >= 1000:
                raise InventoryError("Missing spec directory inventory")
            for entry in listing:
                path = entry.get("path", "")
                if (
                    entry.get("type") != "file"
                    or not re.fullmatch(r"docs/specs/[A-Za-z0-9_.-]+\.md", path)
                ):
                    raise InventoryError("Unrecognized spec directory entry")
                if any(spec["path"] == path for spec in result["specs"]):
                    raise InventoryError("Repeated spec identity")
                if len(result["specs"]) >= self.limits.specs:
                    raise InventoryError("Spec inventory budget exhausted")
                result["specs"].append(self.content(path, revision))
            pulls = {pull["number"] for pull in result["pulls"]}
            linked = set()
            for issue in result["issues"]:
                if issue["state"] == "open":
                    references = self.references(issue)
                    linked |= references & pulls
                    result["unknown_references"].extend(
                        {"issue": issue["number"], "reference": number}
                        for number in sorted(references - seen)
                    )
            for number in sorted(linked):
                result["linked_pulls"].append(self.pull_files(number))
            current = self.read(f"repos/{REPOSITORY}/commits/{quote(branch, safe='')}")
            if current.get("sha") != revision:
                raise InventoryError("Policy/spec revision changed during inventory")
            result["complete"] = True
        except (InventoryError, AttributeError, TypeError, KeyError) as error:
            result["gaps"].append(str(error))
        result.update(
            counts={"requests": self.requests, "records": self.records, "bytes": self.bytes},
            pages=self.pages,
            exclusions=self.exclusions,
        )
        result["digest"] = digest(result)
        return result
