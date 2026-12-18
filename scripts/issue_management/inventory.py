"""Capture bounded evidence without granting the assessor write access."""

import base64
import hashlib
import json
import re
import time
from dataclasses import dataclass
from urllib.parse import quote


REPOSITORY = "tylerbutler/acme"
INSTRUCTIONS = ("AGENTS.md", "factory/brief.md", "docs/specs/0001-bootstrap.md")


def digest(value):
    return hashlib.sha256(
        json.dumps(value, sort_keys=True, separators=(",", ":"), ensure_ascii=True).encode()
    ).hexdigest()


class InventoryError(ValueError):
    pass


@dataclass(frozen=True)
class Limits:
    requests: int
    records: int
    open_issues: int
    specs: int
    pages: int
    bytes: int
    seconds: float

    def __post_init__(self):
        for name in ("requests", "records", "open_issues", "specs", "pages", "bytes"):
            if type(getattr(self, name)) is not int or getattr(self, name) <= 0:
                raise ValueError(f"{name} must be a positive integer")
        if (
            type(self.seconds) not in (int, float)
            or not 0 < self.seconds <= 86400
        ):
            raise ValueError("seconds must be finite and positive")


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
        self.sources = {}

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
        self.bytes += len(json.dumps(value, ensure_ascii=True).encode())
        if self.bytes > self.limits.bytes:
            raise InventoryError("Evidence byte budget exhausted")
        self.sources[endpoint] = digest(value)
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
        return {
            "path": path,
            "revision": revision,
            "blob": value["sha"],
            "text": text,
            "url": f"https://github.com/{REPOSITORY}/blob/{revision}/{path}",
        }

    def capture(self, observed_at):
        result = {
            "repository": REPOSITORY,
            "observed_at": observed_at,
            "issues": [],
            "specs": [],
            "proposals": [],
            "instructions": [],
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
                if "pull_request" in issue:
                    self.exclusions.append({"pull_request": issue.get("number")})
                    continue
                number = issue.get("number")
                if type(number) is not int or number <= 0 or number in seen:
                    raise InventoryError("Invalid or repeated issue identity")
                seen.add(number)
                if issue.get("state") not in ("open", "closed"):
                    raise InventoryError(f"Missing issue state: #{number}")
                opened += issue["state"] == "open"
                if opened > self.limits.open_issues:
                    raise InventoryError("Open issue budget exhausted")
                captured = dict(issue)
                captured["comments_evidence"] = list(
                    self.paginate(f"repos/{REPOSITORY}/issues/{number}/comments")
                )
                result["issues"].append(captured)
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
            seen_pulls = set()
            for pull in self.paginate(f"repos/{REPOSITORY}/pulls?state=open"):
                number = pull.get("number")
                if type(number) is not int or number <= 0 or number in seen_pulls:
                    raise InventoryError("Invalid proposal identity")
                seen_pulls.add(number)
                if (
                    pull.get("base", {}).get("repo", {}).get("full_name") != REPOSITORY
                    or pull.get("base", {}).get("ref") != branch
                ):
                    self.exclusions.append({"pull_request": number, "reason": "other base"})
                    continue
                details = self.read(f"repos/{REPOSITORY}/pulls/{number}")
                if (
                    details.get("number") != number
                    or details.get("head", {}).get("sha") != pull.get("head", {}).get("sha")
                    or details.get("base", {}).get("ref") != branch
                    or details.get("base", {}).get("repo", {}).get("full_name") != REPOSITORY
                ):
                    raise InventoryError("Proposal changed during inventory")
                files = list(self.paginate(f"repos/{REPOSITORY}/pulls/{number}/files"))
                if (
                    type(details.get("changed_files")) is not int
                    or details["changed_files"] != len(files)
                ):
                    raise InventoryError("Proposed PR file enumeration is incomplete")
                changed = [
                    item for item in files
                    if item.get("filename", "").startswith("docs/specs/")
                    and item["filename"].endswith(".md")
                ]
                if changed:
                    head = pull.get("head", {}).get("sha")
                    if not isinstance(head, str) or not re.fullmatch("[0-9a-f]{40}", head):
                        raise InventoryError("Missing proposed spec revision")
                    proposed = []
                    for item in changed:
                        if item.get("status") == "removed":
                            continue
                        path = item["filename"]
                        if not re.fullmatch(r"docs/specs/[A-Za-z0-9_.-]+\.md", path):
                            raise InventoryError("Unsafe proposed spec path")
                        if len(result["specs"]) + sum(
                            len(pr["specs"]) for pr in result["proposals"]
                        ) + len(proposed) >= self.limits.specs:
                            raise InventoryError("Proposed spec budget exhausted")
                        proposed.append(self.content(path, head))
                    result["proposals"].append(
                        {"pull": pull, "files": changed, "specs": proposed}
                    )
            references = set()
            texts = [spec["text"] for spec in result["specs"]]
            for issue in result["issues"]:
                texts.append(issue.get("body") or "")
                texts.extend(c.get("body") or "" for c in issue["comments_evidence"])
            for text in texts:
                references.update(
                    int(number) for number in re.findall(
                        rf"https://github\.com/{re.escape(REPOSITORY)}/pull/([1-9][0-9]*)",
                        text,
                    )
                )
                references.update(
                    int(number) for number in re.findall(
                        r"(?<![A-Za-z0-9_/])#([1-9][0-9]*)\b", text
                    )
                )
                for external in re.findall(
                    r"https://github\.com/([^/\s]+/[^/\s]+)/(?:issues|pull)/[1-9][0-9]*",
                    text,
                ):
                    if external != REPOSITORY:
                        self.exclusions.append({"external_prerequisite": external})
            result["linked_pulls"] = []
            for number in sorted(references):
                if number in seen:
                    continue
                pull = self.read(f"repos/{REPOSITORY}/pulls/{number}")
                if (
                    pull.get("number") != number
                    or pull.get("base", {}).get("repo", {}).get("full_name") != REPOSITORY
                ):
                    raise InventoryError("Linked PR identity mismatch")
                files = list(self.paginate(f"repos/{REPOSITORY}/pulls/{number}/files"))
                if (
                    type(pull.get("changed_files")) is not int
                    or pull["changed_files"] != len(files)
                ):
                    raise InventoryError("Linked PR file enumeration is incomplete")
                result["linked_pulls"].append({"pull": pull, "files": files})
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
            sources=self.sources,
        )
        result["digest"] = digest(result)
        return result
