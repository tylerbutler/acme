#!/usr/bin/env python3
"""Create and link one implementation issue for a merged, opted-in spec."""

import argparse
import base64
import binascii
from contextlib import contextmanager
import hashlib
from http.client import HTTPException, HTTPSConnection
import json
import os
import re
import sys
from pathlib import Path
from urllib.parse import quote

WORKFLOW = ".github/workflows/acme-spec-handoff.yml"
SECTIONS = {"goal": "Goal", "acceptance scenarios": "Acceptance scenarios",
            "non-goals": "Non-goals", "prerequisites": "Prerequisites"}
FIELDS = ("Source issue", "Implementation readiness", "Implementation title")
# GitHub creates nothing when it returns one of these responses.
REJECTED = {400, 401, 403, 404, 405, 410, 413, 415, 422, 429}
RESPONSE_BYTES = 16 * 1024 * 1024
CLOSING_QUERY = """
query($owner: String!, $name: String!, $number: Int!) {
  repository(owner: $owner, name: $name) {
    pullRequest(number: $number) {
      closingIssuesReferences(first: 2) {
        totalCount
        nodes { number repository { nameWithOwner } }
      }
    }
  }
}
"""


class HandoffError(Exception):
    kind = "Handoff failed"
    recovery = "Review the run, then run this workflow manually for the same PR."
    progress = None


class Invalid(HandoffError):
    kind = "Invalid input"
    recovery = ("Correct the input, then run this workflow manually for the same PR. If the merged "
                "handoff text is wrong, merge a corrected spec through a new PR that closes the "
                "source issue.")


class Unverified(HandoffError):
    kind = "Unverified evidence"
    recovery = "Restore access to the evidence, then run this workflow manually for the same PR."


class Reconcile(HandoffError):
    kind = "Needs reconciliation"
    recovery = ("A maintainer must check the issue history. Then run this workflow manually for the "
                "same PR, with the implementation issue to use or with evidence that no issue exists.")


class APIError(Unverified):
    def __init__(self, message, status=None):
        super().__init__(message)
        self.status = status


def require(condition, message, error=Invalid):
    if not condition:
        raise error(message)


def digest(text):
    return hashlib.sha256(text.encode()).hexdigest()


# Specification format.

def outline(text):
    """Yield each line, and whether Markdown reads it as normal text."""
    fence, comment = None, False
    for line in text.splitlines():
        if fence:
            if re.fullmatch(rf" {{0,3}}{re.escape(fence[0])}{{{len(fence)},}}\s*", line):
                fence = None
            yield line, False
        elif comment:
            comment = "-->" not in line
            yield line, False
        elif match := re.match(r" {0,3}(`{3,}|~{3,})", line):
            fence = match[1]
            yield line, False
        else:
            start = line.rfind("<!--")
            comment = start >= 0 and "-->" not in line[start:]
            yield line, not line.lstrip().startswith("<!--")


def heading(line):
    match = re.fullmatch(r" {0,3}(#{1,6})\s+(.*?)(?:\s+#+)?\s*", line)
    return (len(match[1]), match[2]) if match else None


def list_items(text):
    items = []
    for line in text.splitlines():
        if match := re.match(r"(?:[-*]|\d+[.)])\s+(.*)", line):
            items.append(match[1].strip())
        elif line.strip() and line[0].isspace() and items:
            items[-1] += " " + line.strip()
        elif line.strip():
            return None
    return items


def parse_prerequisites(text):
    if re.fullmatch(r"none\.?", text, re.IGNORECASE):
        return []
    items = list_items(text)
    require(items, "Prerequisites must be None or a list")
    result = []
    for item in items:
        links = re.findall(r"https://github\.com/([\w.-]+/[\w.-]+)/(issues|pull)/([1-9]\d*)(?![\w/])", item)
        if match := re.match(r"(Manual evidence|Paused):\s*\S", item):
            result.append({"kind": "manual" if match[1] == "Manual evidence" else "pause", "text": item})
        else:
            require(len(links) == 1 and len(re.findall(r"https?://", item)) == 1,
                    "Each prerequisite needs one full issue or PR link, 'Manual evidence:' or 'Paused:'")
            repository, kind, number = links[0]
            result.append({"kind": kind, "text": item, "repository": repository, "number": int(number),
                           "url": f"https://github.com/{repository}/{kind}/{number}"})
    return result


def handoff_sections(lines):
    """Return each Implementation handoff section as its heading and content lines."""
    result, level = [], None
    for line, visible in lines:
        found = heading(line) if visible else None
        if found and found[1].casefold() == "implementation handoff":
            level = found[0]
            result.append([])
        elif found and level and found[0] <= level:
            level = None
        if level:
            result[-1].append((line, visible))
    return result


def parse_handoff(text, repository):
    """Return the handoff in a spec, or None if the spec does not opt in."""
    lines = list(outline(text))
    found_sections = handoff_sections(lines)
    if not found_sections:
        return None
    require(len(found_sections) == 1, "The spec has competing Implementation handoff sections")
    readiness = [line for line, visible in lines
                 if visible and re.match(r"\s*(?:[-*]\s+)?implementation readiness\s*:", line, re.IGNORECASE)]
    require(len(readiness) == 1, "The spec must declare Implementation readiness one time")

    title, *section = found_sections[0]
    level = heading(title[0])[0]
    fields, sections, current = {}, {}, None
    for line, visible in section:
        found = heading(line) if visible else None
        if found and found[0] == level + 1:
            current = found[1].casefold()
            require(current in SECTIONS, f"Unknown handoff section: {found[1]}")
            require(current not in sections, f"Repeated handoff section: {found[1]}")
            sections[current] = []
        elif current:
            sections[current].append(line)
        elif line.strip():
            match = re.fullmatch(r"(?:[-*]\s+)?([^:]+?)\s*:\s*(.*?)\s*", line)
            require(visible and match and match[1] in FIELDS,
                    "Put only the source issue, readiness and title before the first handoff section")
            require(match[1] not in fields, f"Repeated handoff field: {match[1]}")
            fields[match[1]] = match[2]
    sections = {name: "\n".join(value).strip() for name, value in sections.items()}
    for name in FIELDS:
        require(fields.get(name), f"Missing handoff field: {name}")
    for name, title in SECTIONS.items():
        require(sections.get(name), f"Missing handoff section: {title}")
    require(fields["Implementation readiness"] == "implementation-ready",
            "Implementation readiness is not implementation-ready")
    source = re.fullmatch(re.escape(f"https://github.com/{repository}/issues/") + r"([1-9]\d*)",
                          fields["Source issue"])
    require(source, "Source issue must be one full issue URL in this repository")
    require(len(fields["Implementation title"]) <= 256, "The implementation title is too long")
    scenarios = list_items(sections["acceptance scenarios"])
    require(scenarios and 3 <= len(scenarios) <= 5, "List three to five acceptance scenarios")
    copied = "\n".join(sections.values())
    require(len(copied) <= 50_000, "The handoff is too long for an issue")
    # These lines change how the build approval check reads the generated issue.
    require("<!-- acme-spec-" not in copied and not re.search(
        r"(?im)^\W*(?:task\s+type|(?:(?:merged|approved|proposed)\s+)?spec\s+pr)\s*:", copied),
        "The handoff has a line that is reserved for the generated issue")
    return {
        "source": int(source[1]), "title": fields["Implementation title"], "goal": sections["goal"],
        "scenarios": sections["acceptance scenarios"], "non_goals": sections["non-goals"],
        "prerequisites_text": sections["prerequisites"],
        "prerequisites": parse_prerequisites(sections["prerequisites"]),
    }


# GitHub access.

def send(method, endpoint, data):
    connection = HTTPSConnection("api.github.com", timeout=30)
    try:
        connection.request(method, "/" + endpoint, None if data is None else json.dumps(data), {
            "Authorization": "Bearer " + os.environ["GH_TOKEN"], "User-Agent": "acme-spec-handoff",
            "Accept": "application/vnd.github+json", "X-GitHub-Api-Version": "2022-11-28",
            "Content-Type": "application/json",
        })
        response = connection.getresponse()
        raw = response.read(RESPONSE_BYTES + 1)
        if not 200 <= response.status < 300:
            raise APIError(f"GitHub {method} {endpoint}: HTTP {response.status}", response.status)
        if len(raw) > RESPONSE_BYTES:
            raise APIError(f"GitHub {method} {endpoint}: the response is too large")
        return json.loads(raw)
    except (OSError, HTTPException, ValueError) as error:
        raise APIError(f"GitHub {method} {endpoint}: {type(error).__name__}") from error
    finally:
        connection.close()


class GitHub:
    """Read GitHub, and write only handoff records in one repository."""

    def __init__(self, repository):
        require(re.fullmatch(r"[\w.-]+/[\w.-]+", repository), "Repository must be OWNER/REPO")
        self.repository = repository

    def request(self, method, endpoint, data=None):
        issues = re.escape(f"repos/{self.repository}/issues")
        allowed = {
            "GET": r"repos/[\w.-]+/[\w.-]+(?:[/?].*)?",
            "POST": rf"{issues}(?:/[1-9]\d*/(?:comments|dependencies/blocked_by))?",
            "PATCH": rf"{issues}/comments/[1-9]\d*",
        }
        query = method == "POST" and endpoint == "graphql" and data["query"] == CLOSING_QUERY
        require(query or re.fullmatch(allowed.get(method, r"(?!)"), endpoint),
                f"{method} {endpoint} is outside this handoff")
        return send(method, endpoint, data)


def pages(api, endpoint):
    result = []
    for page in range(1, 1001):
        separator = "&" if "?" in endpoint else "?"
        rows = api.request("GET", f"{endpoint}{separator}per_page=100&page={page}")
        require(isinstance(rows, list), f"Invalid GitHub list: {endpoint}", Unverified)
        result += rows
        if len(rows) < 100:
            return result
    raise Unverified(f"GitHub list is too long: {endpoint}")


def optional(api, endpoint):
    try:
        return api.request("GET", endpoint)
    except APIError as error:
        if error.status in (404, 410):
            return None
        raise


def content(api, path, revision):
    item = optional(api, f"repos/{api.repository}/contents/{quote(path)}?ref={revision}")
    if item is None:
        return None
    try:
        require(item["type"] == "file" and item["encoding"] == "base64", f"Cannot read {path}", Unverified)
        return base64.b64decode(item["content"]).decode()
    except (KeyError, TypeError, ValueError, binascii.Error) as error:
        raise Unverified(f"Cannot read {path}") from error


def role(api, login):
    return api.request("GET", f"repos/{api.repository}/collaborators/{quote(login, safe='')}/permission")["role_name"]


@contextmanager
def tracked(progress):
    """Keep the known identity with each failure."""
    try:
        yield
    except HandoffError as error:
        error.progress = progress
        raise
    except (AttributeError, KeyError, TypeError) as error:
        failure = Unverified("GitHub returned incomplete metadata")
        failure.progress = progress
        raise failure from error


# Accepted spec.

def new_handoffs(api, pull, root):
    """Find handoffs that this PR adds or changes."""
    files = pages(api, f"{root}/pulls/{pull['number']}/files")
    require(len(files) >= pull["changed_files"], "GitHub did not list every changed file", Unverified)
    found = []
    for item in files:
        path = item["filename"]
        if (not re.fullmatch(r"docs/specs/[A-Za-z0-9_./-]+\.md", path)
                or item["status"] not in ("added", "modified", "renamed", "changed")):
            continue
        text = content(api, path, pull["merge_commit_sha"])
        require(text is not None, f"The merge commit does not contain {path}", Unverified)
        sections = handoff_sections(outline(text))
        if not sections:
            continue
        before = content(api, item.get("previous_filename", path), pull["base"]["sha"])
        # An older spec can use the same heading for something else.
        if before is None or handoff_sections(outline(before)) != sections:
            found.append((path, parse_handoff(text, api.repository)))
    return found


def resolve(api, number):
    """Verify the accepted spec. Return None if this PR has no handoff to process."""
    repository, root = api.repository, f"repos/{api.repository}"
    progress = {"pull_url": f"https://github.com/{repository}/pull/{number}"}
    with tracked(progress):
        repo = api.request("GET", root)
        require(repo["full_name"] == repository, "The repository identity changed", Unverified)
        branch = repo["default_branch"]
        pull = api.request("GET", f"{root}/pulls/{number}")
        require(pull["number"] == number, "The PR identity changed", Unverified)
        if (pull["merged"] is not True or pull["base"]["ref"] != branch
                or pull["base"]["repo"]["id"] != repo["id"]):
            return None
        commit = pull["merge_commit_sha"]
        require(re.fullmatch(r"[0-9a-f]{40}", commit), "The merge commit is unknown", Unverified)
        progress["commit"] = commit
        found = new_handoffs(api, pull, root)
        if not found or content(api, WORKFLOW, commit) is None:
            return None
        require(len(found) == 1, "Only one changed spec can have an implementation handoff")
        path, accepted = found[0]
        progress["source_url"] = f"https://github.com/{repository}/issues/{accepted['source']}"

        merger = pull["merged_by"]
        require(merger, "GitHub does not name the person who merged the PR", Unverified)
        require(merger["type"] == "User", "A person must merge the spec PR")
        require(role(api, merger["login"]) in ("admin", "maintain", "write"),
                "Cannot verify the merge authority of the person who merged the PR", Unverified)
        compare = api.request("GET", f"{root}/compare/{commit}...{quote(branch, safe='')}")
        require(compare["status"] in ("ahead", "identical")
                and compare["merge_base_commit"]["sha"] == commit,
                "The merge commit is not on the default branch", Unverified)

        owner, name = repository.split("/")
        closing = api.request("POST", "graphql", {
            "query": CLOSING_QUERY, "variables": {"owner": owner, "name": name, "number": number},
        })["data"]["repository"]["pullRequest"]["closingIssuesReferences"]
        targets = [(item["repository"]["nameWithOwner"], item["number"]) for item in closing["nodes"]]
        require(closing["totalCount"] == 1 and targets == [(repository, accepted["source"])],
                "The spec PR must close only the source issue in its handoff")
        source = api.request("GET", f"{root}/issues/{accepted['source']}")
        labels = {label["name"] for label in source["labels"]}
        require("pull_request" not in source and source["number"] == accepted["source"],
                "The source must be an issue")
        require("task" in labels and "tracking" not in labels,
                "The source issue needs the task role without tracking")

        tip = api.request("GET", f"{root}/commits/{quote(branch, safe='')}")["sha"]
        current = content(api, path, tip)
        try:
            same = current is not None and parse_handoff(current, repository) == accepted
        except Invalid:
            same = False
        require(same, "The handoff changed or is missing on the default branch", Reconcile)
    return {**accepted, **progress, "pull": number, "spec": path, "branch": branch,
            "merger": merger["login"], "key": f"{repository}#{accepted['source']}",
            "scope": digest(json.dumps(accepted, sort_keys=True))}


# Issue and status content.

def check_prerequisites(api, accepted):
    """Return the readiness notes, the open issues, and whether something blocks the work."""
    notes, open_issues, blocked = [], [], False
    for item in accepted["prerequisites"]:
        state = "not verified"
        if item["kind"] == "manual":
            state = "not verified; a person must record this evidence"
        elif item["kind"] == "pause":
            state = "paused; a person must end this pause"
        else:
            endpoint = "issues" if item["kind"] == "issues" else "pulls"
            try:
                found = api.request("GET", f"repos/{item['repository']}/{endpoint}/{item['number']}")
                if found["html_url"].casefold() != item["url"].casefold():
                    pass
                elif item["kind"] == "issues":
                    if found["state"] == "open":
                        state = "open"
                        open_issues.append(item["url"])
                    else:
                        state = ("complete" if found["state_reason"] == "completed"
                                 else "closed, but not completed")
                elif found["merged"] is not True:
                    state = "not merged"
                else:
                    state = ("complete" if (found["merged_by"] or {}).get("type") == "User"
                             else "not merged by a human")
            except (APIError, AttributeError, KeyError, TypeError):
                state = "not verified"
        blocked = blocked or state != "complete"
        notes.append(f"- {item.get('url') or item['text']} ({state})")
    return notes, open_issues, blocked


def scope_text(accepted):
    return (f"## Goal\n\n{accepted['goal']}\n\n## Acceptance scenarios\n\n{accepted['scenarios']}\n\n"
            f"## Non-goals\n\n{accepted['non_goals']}\n\n## Prerequisites\n\n"
            f"{accepted['prerequisites_text']}\n")


def marker(accepted):
    return f"<!-- acme-spec-implementation:{accepted['key']} -->"


def provenance(accepted):
    root = accepted["pull_url"].rsplit("/pull/", 1)[0]
    return [f"Source issue: {accepted['source_url']}",
            f"Spec: {root}/blob/{quote(accepted['branch'])}/{accepted['spec']}",
            f"Spec PR: {accepted['pull_url']}",
            f"Accepted version: {root}/blob/{accepted['commit']}/{accepted['spec']}",
            marker(accepted)]


def issue_body(accepted, notes, run_url):
    *links, mark = provenance(accepted)
    return "\n".join([
        scope_text(accepted), "## Accepted spec", "", *(f"{line}\n" for line in links),
        f"Merged by: [{accepted['merger']}](https://github.com/{accepted['merger']}), "
        f"commit {accepted['commit']}\n", f"Handoff run: {run_url}\n",
        "## Readiness when this issue was created", "",
        *(notes or ["Prerequisites: none."]), "",
        "Check the merged spec, the scope, the current prerequisites and duplicate work before a build "
        "starts. This issue adds no scope or approval.", "", mark, ""])


def plain(text):
    return (text or "").replace("\r\n", "\n")


def has_provenance(item, accepted):
    lines = plain(item["body"]).splitlines()
    return "pull_request" not in item and all(lines.count(line) == 1 for line in provenance(accepted))


def is_bot(user):
    return user["type"] == "Bot" and user["login"] == "github-actions[bot]"


def render_receipt(receipt):
    escape = lambda text: text.replace("&", "&amp;").replace("<", "&lt;").replace(">", "&gt;")
    lines = [f"**Implementation handoff:** {receipt['state']}", "",
             f"- Implementation issue: {receipt['issue_url'] or 'none recorded'}",
             f"- Accepted spec PR: {receipt['pull_url']}", f"- Accepted commit: {receipt['commit']}",
             f"- Handoff run: {receipt['run']}"]
    if receipt["reason"]:
        lines.append(f"- Problem: {escape(receipt['reason'])}")
    if receipt["reconciled"]:
        lines.append(f"- Reconciled: {escape(receipt['reconciled'])}")
    text = "\n".join(lines)
    data = json.dumps(receipt, sort_keys=True)
    for character in "<>&":
        data = data.replace(character, f"\\u{ord(character):04x}")
    return f"<!-- acme-spec-handoff:{data}:{digest(data + text)} -->\n{text}"


def parse_receipt(body):
    """Return a receipt, or None if someone changed its comment."""
    match = re.fullmatch(r"<!-- acme-spec-handoff:(\{.*\}):([0-9a-f]{64}) -->\n(.*)", plain(body).strip(),
                         re.DOTALL)
    return json.loads(match[1]) if match and digest(match[1] + match[3]) == match[2] else None


# Handoff.

def create_issue(api, title, body, labels):
    item = api.request("POST", f"repos/{api.repository}/issues",
                       {"title": title, "body": body, "labels": labels})
    try:
        require(type(item["number"]) is int
                and item["html_url"] == f"https://github.com/{api.repository}/issues/{item['number']}",
                "", APIError)
    except (APIError, KeyError, TypeError) as error:
        raise APIError("GitHub returned an unknown issue identity") from error
    return item


class Handoff:
    def __init__(self, api, accepted, run_url):
        self.api, self.accepted, self.run_url = api, accepted, run_url
        self.root = f"repos/{api.repository}"
        self.progress = {name: accepted[name] for name in ("source_url", "pull_url", "commit")}
        self.comment = self.receipt = None

    def new_receipt(self):
        names = ("key", "pull_url", "commit", "scope")
        return {**{name: self.accepted[name] for name in names}, "state": "creation pending",
                "attempted": False, "issue": None, "issue_url": None, "blocked_by": [],
                "reason": None, "reconciled": None, "chosen": False}

    def save(self, state, **changes):
        self.receipt = {**self.receipt, "state": state, "reason": None, **changes, "run": self.run_url}
        body = render_receipt(self.receipt)
        if self.comment is None:
            path = f"{self.root}/issues/{self.accepted['source']}/comments"
            self.comment = self.api.request("POST", path, {"body": body})["id"]
        else:
            self.api.request("PATCH", f"{self.root}/issues/comments/{self.comment}", {"body": body})
        observed = self.api.request("GET", f"{self.root}/issues/comments/{self.comment}")
        require(plain(observed["body"]).strip() == body, "Cannot confirm the status comment", Unverified)
        self.progress["last_write"] = f"status comment: {state}"

    def try_save(self, state, **changes):
        try:
            self.save(state, **changes)
        except HandoffError:
            # The failed run keeps the evidence when GitHub rejects the status update.
            pass

    def stop(self, state, reason):
        if self.receipt is None:
            self.receipt = self.new_receipt()
        if self.receipt["state"] != "created" and (self.comment is None or self.receipt["state"] != state):
            self.try_save(state, reason=reason)
        raise Reconcile(reason)

    def use(self, item):
        url = f"https://github.com/{self.api.repository}/issues/{item['number']}"
        self.progress.update(issue=item["number"], issue_url=url)
        return {"issue": item["number"], "issue_url": url, "attempted": True}

    def read_receipt(self, chosen):
        comments = [item for item in pages(self.api, f"{self.root}/issues/{self.accepted['source']}/comments")
                    if is_bot(item["user"]) and "<!-- acme-spec-handoff:" in plain(item["body"])]
        require(len(comments) < 2, "The source issue has more than one status comment", Reconcile)
        if not comments:
            return
        self.comment = comments[0]["id"]
        self.receipt = parse_receipt(comments[0]["body"])
        if self.receipt is None:
            require(chosen, "Someone changed the status comment", Reconcile)
            self.receipt = {**self.new_receipt(), "attempted": True}
        require(self.receipt["key"] == self.accepted["key"], "The status comment has another source", Reconcile)
        if self.receipt["issue"]:
            self.progress.update(issue=self.receipt["issue"], issue_url=self.receipt["issue_url"])
        if any(self.receipt[name] != self.accepted[name] for name in ("pull_url", "commit", "scope")):
            require(not self.receipt["attempted"],
                    f"The source issue already has a handoff from {self.receipt['pull_url']}", Reconcile)
            self.receipt = self.new_receipt()

    def candidates(self):
        items = pages(self.api, f"{self.root}/issues?state=all&sort=created&direction=asc")
        found = {item["number"]: item for item in items if marker(self.accepted) in plain(item["body"])}
        return list(found.values())

    def choose(self, number, actor):
        item = optional(self.api, f"{self.root}/issues/{number}")
        labels = {label["name"] for label in item["labels"]} if item else set()
        require(item and "pull_request" not in item and number != self.accepted["source"]
                and "task" in labels and "tracking" not in labels,
                f"Issue #{number} is not a separate task in this repository")
        if self.receipt is None:
            self.receipt = self.new_receipt()
        blocked_by = self.receipt["blocked_by"] or check_prerequisites(self.api, self.accepted)[1]
        self.save("links pending", **self.use(item), blocked_by=blocked_by, chosen=True,
                  reconciled=f"{actor} chose issue #{number}")

    def permit_retry(self, candidates, evidence, actor):
        require(self.receipt and self.receipt["attempted"], "No earlier attempt needs evidence")
        recorded = self.receipt["issue"]
        require(not candidates and not (recorded and optional(self.api, f"{self.root}/issues/{recorded}")),
                "An implementation issue still exists", Reconcile)
        self.progress.pop("issue", None)
        self.progress.pop("issue_url", None)
        self.receipt = {**self.new_receipt(), "reconciled": f"{actor} permitted another attempt: {evidence}"}

    def create(self):
        notes, open_issues, blocked = check_prerequisites(self.api, self.accepted)
        if self.receipt is None:
            self.receipt = self.new_receipt()
        labels = ["task", "blocked"] if blocked else ["task"]
        body = issue_body(self.accepted, notes, self.run_url)
        self.save("creation pending", attempted=True, blocked_by=open_issues)
        try:
            item = create_issue(self.api, self.accepted["title"], body, labels)
        except APIError as error:
            if error.status in REJECTED:
                self.try_save("creation rejected", attempted=False, reason=str(error))
                raise
            self.stop("creation uncertain", f"The result of the creation request is uncertain: {error}")
        identity = self.use(item)
        self.progress["last_write"] = "implementation issue"
        self.save("links pending", **identity)
        require({label["name"] for label in item["labels"]} == set(labels),
                f"GitHub did not add these labels: {', '.join(labels)}. Add them by hand", Unverified)

    def link(self):
        path = f"{self.root}/issues/{self.receipt['issue']}/dependencies/blocked_by"
        if self.receipt["blocked_by"]:
            linked = {item["html_url"].casefold() for item in pages(self.api, path)}
            for url in self.receipt["blocked_by"]:
                if url.casefold() not in linked:
                    target = self.api.request("GET", "repos/" + url.removeprefix("https://github.com/"))
                    self.api.request("POST", path, {"issue_id": target["id"]})
                    self.progress["last_write"] = f"blocked by {url}"
        self.save("created")

    def run(self, chosen=None, not_created=None, actor=None):
        self.read_receipt(chosen)
        if chosen:
            self.choose(chosen, actor)
            self.link()
            return self.progress
        candidates = self.candidates()
        if not_created:
            self.permit_retry(candidates, not_created, actor)
        receipt = self.receipt or {"issue": None, "attempted": False, "chosen": False}
        if not receipt["chosen"] and len(candidates) > 1:
            self.stop("blocked", "The source issue has more than one implementation issue")
        if receipt["issue"]:
            item = optional(self.api, f"{self.root}/issues/{receipt['issue']}")
            if (item is None or "pull_request" in item
                    or not receipt["chosen"] and not has_provenance(item, self.accepted)):
                self.stop("blocked", "The recorded issue is missing or no longer identifies this handoff")
            if receipt["state"] == "created":
                return self.progress
        elif candidates:
            item = candidates[0]
            if not (is_bot(item["user"]) and has_provenance(item, self.accepted)
                    and plain(item["body"]).startswith(scope_text(self.accepted))):
                self.stop("blocked", f"Issue #{item['number']} has the handoff marker, but it does not match "
                          "the accepted handoff")
            if self.receipt is None:
                self.receipt = {**self.new_receipt(),
                                "blocked_by": check_prerequisites(self.api, self.accepted)[1]}
            self.save("links pending", **self.use(item))
        elif receipt["attempted"]:
            self.stop("creation uncertain", "The result of an earlier creation request is uncertain")
        else:
            self.create()
        self.link()
        return self.progress


def run_handoff(api, accepted, run_url, **options):
    handoff = Handoff(api, accepted, run_url)
    with tracked(handoff.progress):
        return handoff.run(**options)


# Command line.

def positive(value, name):
    require(re.fullmatch(r"[1-9]\d{0,9}", value or ""), f"{name} must be a positive number")
    return int(value)


def summarize(title, progress, *lines):
    names = {"source_url": "Source issue", "pull_url": "Spec PR", "commit": "Accepted commit",
             "issue_url": "Implementation issue", "last_write": "Last confirmed write"}
    rows = [f"- {label}: {(progress or {}).get(name) or 'none known'}" for name, label in names.items()]
    text = "\n".join([f"## Spec handoff: {title}", "", *lines, "", *rows, ""])
    print(text)
    with Path(os.environ["GITHUB_STEP_SUMMARY"]).open("a") as output:
        output.write(text)


def recovery_options(api, env):
    """Accept reconciliation inputs from a maintainer only."""
    chosen, evidence = env.get("IMPLEMENTATION_ISSUE"), env.get("NOT_CREATED_EVIDENCE")
    if env["GITHUB_EVENT_NAME"] != "workflow_dispatch":
        require(not chosen and not evidence, "Only a manual run can reconcile a handoff")
        return {}
    for login in {env["GITHUB_ACTOR"], env["GITHUB_TRIGGERING_ACTOR"]}:
        require(role(api, login) in ("admin", "maintain"), "A maintainer must start a manual run")
    require(not (chosen and evidence), "Give an issue or evidence that no issue exists, not both")
    options = {"actor": env["GITHUB_ACTOR"]}
    if chosen:
        options["chosen"] = positive(chosen, "Implementation issue")
    if evidence:
        require(len(evidence) <= 500 and evidence.isprintable() and evidence.strip(),
                "Give the evidence in one line of at most 500 characters")
        options["not_created"] = evidence.strip()
    return options


def workflow(stage):
    env = os.environ
    progress = {}
    try:
        with tracked(progress):
            repository = env["ACME_REPOSITORY"]
            require(env["GITHUB_REPOSITORY"] == repository, "The workflow belongs to another repository")
            number = positive(env.get("PR_NUMBER"), "The PR")
            progress["pull_url"] = f"https://github.com/{repository}/pull/{number}"
            api = GitHub(repository)
            options = recovery_options(api, env)
        accepted = resolve(api, number)
        if accepted is None:
            summarize("nothing to do", progress, "This PR has no new implementation handoff that this "
                      "workflow can process. No issue was created.")
            return 0
        if stage == "resolve":
            with Path(env["GITHUB_OUTPUT"]).open("a") as output:
                output.write(f"source={accepted['source']}\n")
            return 0
        with tracked(progress):
            # The workflow lock uses this number. Do not write under a different lock.
            require(env.get("SOURCE_ISSUE") == str(accepted["source"]),
                    "The source issue changed after the first job", Unverified)
        run_url = f"https://github.com/{repository}/actions/runs/{env['GITHUB_RUN_ID']}"
        result = run_handoff(api, accepted, run_url, **options)
        summarize("created", result, "The source issue has one linked implementation issue.")
        return 0
    except HandoffError as error:
        summarize(error.kind, error.progress, str(error), "", f"Recovery: {error.recovery}")
        return 1


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    commands.add_parser("resolve", help="Verify the merged spec without writes")
    commands.add_parser("handoff", help="Create or repair the implementation issue")
    check = commands.add_parser("check", help="Check the handoff format in a local spec")
    check.add_argument("--repository", required=True, help="OWNER/REPO")
    check.add_argument("spec", type=Path)
    args = parser.parse_args(argv)
    if args.command != "check":
        return workflow(args.command)
    try:
        accepted = parse_handoff(args.spec.read_text(), args.repository)
        require(accepted, "The spec has no Implementation handoff section")
    except HandoffError as error:
        print(f"{args.spec}: {error}", file=sys.stderr)
        return 1
    print(f"{args.spec}: the handoff format is valid for source issue #{accepted['source']}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
