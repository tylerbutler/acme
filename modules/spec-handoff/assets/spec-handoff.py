#!/usr/bin/env python3
"""Create and link one implementation issue when a PR finishes a spec-authoring issue."""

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
# GitHub creates nothing when it returns one of these responses.
REJECTED = {400, 401, 403, 404, 405, 410, 413, 415, 422, 429}
RESPONSE_BYTES = 16 * 1024 * 1024
CLOSING_QUERY = """
query($owner: String!, $name: String!, $number: Int!) {
  repository(owner: $owner, name: $name) {
    pullRequest(number: $number) {
      closingIssuesReferences(first: 50) {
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
    recovery = "Correct the input, then run this workflow manually for the same PR."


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


def spec_title(text):
    for line, visible in outline(text):
        if visible and (found := heading(line)) and found[0] == 1 and found[1]:
            return found[1]
    return None


def is_spec_authoring(body):
    return any(visible and line == "Task type: spec-authoring" for line, visible in outline(body or ""))


def prerequisites(text):
    """Return each entry in the Prerequisites sections. Accept lists and prose."""
    items, level, extend = [], None, False
    for line, visible in outline(text):
        found = heading(line) if visible else None
        if found:
            if found[1].casefold() == "prerequisites":
                level = found[0]
            elif level and found[0] <= level:
                level = None
            extend = False
        elif not level or not visible or not line.strip():
            extend = extend and bool(line.strip())
        elif match := re.match(r"\s*(?:[-*]|\d+[.)])\s+(.*)", line):
            items.append(match[1].strip())
            extend = True
        elif extend or items and line[0].isspace():
            items[-1] += " " + line.strip()
        else:
            items.append(line.strip())
            extend = True
    # A line that only introduces a list is not a prerequisite.
    return [item for item in items if not re.fullmatch(r"none\.?", item, re.IGNORECASE)
            and (not item.endswith(":") or "https://" in item)]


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

def changed_specs(api, pull, root):
    """Return the specs that this PR adds, or else the specs that it changes."""
    files = pages(api, f"{root}/pulls/{pull['number']}/files")
    require(len(files) >= pull["changed_files"], "GitHub did not list every changed file", Unverified)
    specs = {status: sorted(item["filename"] for item in files if item["status"] in names
                            and re.fullmatch(r"docs/specs/[A-Za-z0-9_./-]+\.md", item["filename"]))
             for status, names in (("new", ["added"]), ("changed", ["modified", "renamed", "changed"]))}
    return specs["new"] or specs["changed"]


def authoring_issues(api, number, root):
    """Return the spec-authoring issues that this PR closes in this repository."""
    owner, name = api.repository.split("/")
    closing = api.request("POST", "graphql", {
        "query": CLOSING_QUERY, "variables": {"owner": owner, "name": name, "number": number},
    })["data"]["repository"]["pullRequest"]["closingIssuesReferences"]
    require(closing["totalCount"] == len(closing["nodes"]), "GitHub did not list every closing target", Unverified)
    issues = [api.request("GET", f"{root}/issues/{item['number']}") for item in closing["nodes"]
              if item["repository"]["nameWithOwner"] == api.repository]
    return [item for item in issues if "pull_request" not in item and is_spec_authoring(item["body"])]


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
        paths = changed_specs(api, pull, root)
        sources = authoring_issues(api, number, root) if paths else []
        if not sources or content(api, WORKFLOW, commit) is None:
            return None
        require(len(sources) == 1, "The PR must close only one spec-authoring issue")
        source = sources[0]["number"]
        progress["source_url"] = f"https://github.com/{repository}/issues/{source}"
        labels = {label["name"] for label in sources[0]["labels"]}
        require("task" in labels and "tracking" not in labels,
                "The source issue needs the task role without tracking")

        merger = pull["merged_by"]
        require(merger, "GitHub does not name the person who merged the PR", Unverified)
        require(merger["type"] == "User", "A person must merge the spec PR")
        require(role(api, merger["login"]) in ("admin", "maintain", "write"),
                "Cannot verify the merge authority of the person who merged the PR", Unverified)
        compare = api.request("GET", f"{root}/compare/{commit}...{quote(branch, safe='')}")
        require(compare["status"] in ("ahead", "identical")
                and compare["merge_base_commit"]["sha"] == commit,
                "The merge commit is not on the default branch", Unverified)

        texts = [content(api, path, commit) for path in paths]
        require(None not in texts, "The merge commit does not contain a changed spec", Unverified)
        tip = api.request("GET", f"{root}/commits/{quote(branch, safe='')}")["sha"]
        require(all(content(api, path, tip) is not None for path in paths),
                "A spec is missing on the default branch", Reconcile)
    title = "Implement: " + (spec_title(texts[0]) or Path(paths[0]).stem)
    return {**progress, "source": source, "pull": number, "specs": paths, "branch": branch,
            "merger": merger["login"], "key": f"{repository}#{source}", "title": title[:256],
            "prerequisites": [item for text in texts for item in prerequisites(text)]}


# Issue and status content.

def check_link(api, repository, kind, number):
    try:
        found = api.request("GET", f"repos/{repository}/{'issues' if kind == 'issues' else 'pulls'}/{number}")
        if found["html_url"].casefold() != f"https://github.com/{repository}/{kind}/{number}".casefold():
            return "not verified"
        if kind == "issues":
            if found["state"] == "open":
                return "open"
            return "complete" if found["state_reason"] == "completed" else "closed, but not completed"
        if found["merged"] is not True:
            return "not merged"
        return "complete" if (found["merged_by"] or {}).get("type") == "User" else "not merged by a human"
    except (APIError, AttributeError, KeyError, TypeError):
        return "not verified"


def check_prerequisites(api, accepted):
    """Return the readiness notes, the open issues, and whether something blocks the work."""
    notes, open_issues, blocked = [], [], False
    for item in accepted["prerequisites"]:
        links = re.findall(r"https://github\.com/([\w.-]+/[\w.-]+)/(issues|pull)/([1-9]\d*)(?![\w/])", item)
        if not links or re.match(r"(?:manual evidence|paused)\s*:", item, re.IGNORECASE):
            states = ["a person must check this"]
        else:
            states = [check_link(api, *link) for link in links]
            open_issues += [f"https://github.com/{repository}/issues/{number}"
                            for (repository, _, number), state in zip(links, states) if state == "open"]
        blocked = blocked or set(states) != {"complete"}
        # Put the state first. Then the text cannot start a line that other tools read as a field.
        text = item[:1000].replace("<!--", "&lt;!--")
        notes.append(f"- [{', '.join(dict.fromkeys(states))}] {text}")
    return notes, list(dict.fromkeys(open_issues)), blocked


def marker(accepted):
    return f"<!-- acme-spec-implementation:{accepted['key']} -->"


def provenance(accepted):
    root = accepted["pull_url"].rsplit("/pull/", 1)[0]
    return [f"Source issue: {accepted['source_url']}", f"Spec PR: {accepted['pull_url']}",
            *(f"Spec: {root}/blob/{quote(accepted['branch'])}/{path}" for path in accepted["specs"]),
            *(f"Accepted version: {root}/blob/{accepted['commit']}/{path}" for path in accepted["specs"]),
            marker(accepted)]


def issue_body(accepted, notes, run_url):
    *links, mark = provenance(accepted)
    return "\n".join([
        "## Goal", "", f"Implement the work that {accepted['pull_url']} accepted in the spec.", "",
        "## Acceptance scenarios", "", "Meet the acceptance scenarios in the accepted spec.", "",
        "## Non-goals", "", "The non-goals in the spec apply. Do not add scope. If the spec defines more "
        "than one task, split this issue before a build starts.", "",
        "## Accepted spec", "", *(f"{line}\n" for line in links),
        f"Merged by: [{accepted['merger']}](https://github.com/{accepted['merger']}), "
        f"commit {accepted['commit']}\n", f"Handoff run: {run_url}\n",
        "## Prerequisites when this issue was created", "",
        *(notes or ["The spec lists no prerequisites in a Prerequisites section."]), "",
        "Before a build starts, check the merged spec, the scope, the current prerequisites and duplicate "
        "work. This issue adds no scope or approval.", "", mark, ""])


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
        names = ("key", "pull_url", "commit")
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
        if any(self.receipt[name] != self.accepted[name] for name in ("pull_url", "commit")):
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
            if not (is_bot(item["user"]) and has_provenance(item, self.accepted)):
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
            summarize("nothing to do", progress, "This PR does not finish a spec-authoring issue "
                      "that this workflow can process. No issue was created.")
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
    return workflow(parser.parse_args(argv).command)


if __name__ == "__main__":
    sys.exit(main())
