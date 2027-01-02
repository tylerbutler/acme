#!/usr/bin/env python3
"""Check specs, link prerequisites, and open spec-authoring issues."""

import argparse
import base64
from http.client import HTTPException, HTTPSConnection
import json
import os
import re
import subprocess
import sys
import unicodedata
from urllib.parse import quote

RESPONSE_BYTES = 16 * 1024 * 1024
LINK = re.compile(r"https://github\.com/([\w.-]+/[\w.-]+)/(issues|pull)/([1-9]\d*)(?!\w)")
DECLARATION = re.compile(r"\s*(?:[-*+]\s+)?[*_]*Implementation issues?[*_]*\s*:[*_]*\s*(.*)", re.IGNORECASE)
EXAMPLE = "`Implementation issue: https://github.com/OWNER/REPO/issues/NUMBER`"
BOT = "github-actions[bot]"
SPEC_BODY = """Task type: spec-authoring

Spec for: {url}

### Goal

Settle the design for #{number} in a new or amended spec.

### Acceptance scenarios

- The spec settles each open decision and each gap listed on #{number}.
- It covers each acceptance scenario of #{number}, or says why one changed.
- It defines bounded implementation work and names #{number} as an implementation issue.

### Spec and prerequisites

This task blocks #{number}.

### Non-goals

Implementation, and the exclusions in #{number}.

### Risks and human gates

The owner reviews and merges the spec.
"""
SKIP_COMMENTS = {
    "outside-label": "No spec issue was opened, because someone without write access added the label. "
                     "To continue, a maintainer removes `needs-spec` and adds it again.",
    "existing-spec": "No spec issue was opened, because a spec names this issue. "
                     "A maintainer removes `needs-spec` if the spec settles the issue, "
                     "or opens a spec issue for an amendment.",
}
TOOL_NAME = r"[A-Za-z0-9](?:[A-Za-z0-9 ._-]{0,62}[A-Za-z0-9])?"
TOOL_ENTRY = re.compile(
    rf"[-*+]\s+({TOOL_NAME}):\s+claim\s+\"([^\"\r\n]+)\";\s+"
    r"(?:pin\s+`([^`\r\n]+)`;\s+test\s+"
    r"(`[^`\r\n]+`(?:\s*,\s*`[^`\r\n]+`)*);\s+check\s+\"([^\"\r\n]+)\""
    r"|untested,\s*live-only,\s*(.+))"
)


class SpecError(Exception):
    pass


class APIError(SpecError):
    def __init__(self, message, status=None):
        super().__init__(message)
        self.status = status


# Specification text.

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
    match = re.match(r" {0,3}(#{1,6})\s+", line)
    if not match:
        return None
    text = line[match.end():].rstrip()
    without_hashes = text.rstrip("#")
    if without_hashes and without_hashes[-1].isspace():
        text = without_hashes.rstrip()
    return len(match[1]), text


def declarations(text):
    """Return the value of each implementation issue line."""
    values, state = [], None
    for line, visible in outline(text):
        if match := DECLARATION.fullmatch(line) if visible else None:
            values.append(match[1].strip())
            state = "wrapped" if values[-1] else "empty"
        elif not visible or heading(line) or (not line.strip() and state != "empty"):
            state = None
        elif line.strip() and (state in ("empty", "block") or state == "wrapped" and values[-1][-1] in ",:"):
            values[-1] = f"{values[-1]} {line.strip()}".strip()
            # A value that starts below the label continues to the next empty line.
            state = "wrapped" if state == "wrapped" else "block"
        elif line.strip():
            state = None
    return values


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
        elif match := re.match(r"\s*(?:[-*+]|\d+[.)])\s+(.*)", line):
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


def outside_tool_names(value):
    """Read configured names. Keep omitted settings separate from an empty list."""
    try:
        names = json.loads(value)
        if (not isinstance(names, list)
                or any(not isinstance(name, str) or not re.fullmatch(TOOL_NAME, name) for name in names)
                or len({name.casefold() for name in names}) != len(names)):
            raise ValueError
        return names
    except (ValueError, TypeError) as error:
        raise argparse.ArgumentTypeError("Outside tools must be a JSON list of unique valid tool names") from error


def outside_sections(text):
    """Separate declaration sections from text used for mention warnings."""
    sections, mentions, level, fence, comment = [], [], None, None, False
    for line in text.splitlines():
        if fence:
            if re.fullmatch(rf" {{0,3}}{re.escape(fence[0])}{{{len(fence)},}}\s*", line):
                fence = None
            continue
        if not comment:
            if match := re.match(r" {0,3}(`{3,}|~{3,})", line):
                fence = match[1]
                continue
            if not level and line.startswith(("    ", "\t")):
                continue
        visible, position = [], 0
        while position < len(line):
            if comment:
                end = line.find("-->", position)
                if end < 0:
                    break
                position, comment = end + 3, False
            elif line.startswith("<!--", position):
                position, comment = position + 4, True
            elif line[position] == "`":
                ticks = re.match(r"`+", line[position:])[0]
                end = re.search(rf"(?<!`){ticks}(?!`)", line[position + len(ticks):])
                if end:
                    end = position + len(ticks) + end.end()
                    visible.append(line[position:end])
                    position = end
                else:
                    visible.append(ticks)
                    position += len(ticks)
            else:
                visible.append(line[position])
                position += 1
        line = "".join(visible)
        found = heading(line)
        if found and found[1].casefold() == "outside tools":
            sections.append([])
            level = found[0]
        elif found and level and found[0] <= level:
            level = None
            mentions.append(line)
        elif level:
            if line.strip():
                sections[-1].append(line.strip())
        else:
            mentions.append(line)
    return sections, re.sub(r"https?://[^\s<>]+", "", "\n".join(mentions))


def check_outside_tools(spec, text, required, names, report):
    sections, mentions = outside_sections(text)
    listed = set()
    if len(sections) > 1:
        raise SpecError("Keep exactly one Outside tools section")
    if not sections:
        report.add("error" if required else "warning",
                   f"{spec}: Add an Outside tools section with claims, pins, tests and CI checks, or `None, REASON`")
    elif not sections[0]:
        raise SpecError("The Outside tools section is empty")
    elif len(sections[0]) == 1 and re.fullmatch(r"none,\s*\S.*", sections[0][0], re.IGNORECASE):
        if not re.search(r"\w", sections[0][0].split(",", 1)[1]):
            raise SpecError("Give a reason for no outside tools")
    else:
        for position, line in enumerate(sections[0], 1):
            match = TOOL_ENTRY.fullmatch(line)
            if not match or not match[2].strip() or (match[5] is not None and not match[5].strip()):
                report.add("error", f"{spec}: Outside tools entry {position} needs the specified claim, pin, test, "
                           "check format or `untested, live-only, REASON`")
                continue
            listed.add(match[1].casefold())
            if match[6] is not None:
                if not re.search(r"\w", match[6]):
                    report.add("error", f"{spec}: Outside tools entry {position} needs a live-only reason")
                else:
                    report.add("warning", f"{spec}: Outside tools entry {position} is unverified, live-only. "
                               "The owner must review the gap; runnable local-tool claims need tests")
                continue
            for path in [match[3], *re.findall(r"`([^`]+)`", match[4])]:
                if not regular_commit_file("HEAD", path):
                    report.add("error", f"{spec}: Outside tools entry {position} needs safe regular pin and test "
                               "files in the PR commit")
                    break
    for name in names:
        if name.casefold() not in listed and re.search(
                rf"(?<![\w.-]){re.escape(name)}(?![\w-]|\.\w)", mentions, re.IGNORECASE):
            report.add("warning", f"{spec}: Outside tools does not list configured tool {name}")


# Repository and GitHub access.

def git(*arguments):
    try:
        return subprocess.run(["git", *arguments], check=True, capture_output=True).stdout.decode()
    except (OSError, subprocess.CalledProcessError, UnicodeDecodeError) as error:
        raise SpecError(f"Git {arguments[0]} failed: {type(error).__name__}") from error


def regular_commit_file(commit, path):
    """Check the Git tree, not checkout files. Never follow symbolic links."""
    if (not path or "\\" in path or ":" in path or any(ord(char) < 32 or ord(char) == 127 for char in path)
            or any(part in ("", ".", "..") for part in path.split("/"))):
        return False
    records = git("ls-tree", "-z", commit, "--", f":(literal){path}").split("\0")
    for record in records:
        if "\t" in record:
            metadata, name = record.split("\t", 1)
            mode, kind, _ = metadata.split()
            if name == path and mode in ("100644", "100755") and kind == "blob":
                return True
    return False


def previous_spec_numbers(repository, base, path):
    """Read the same spec at the comparison commit, including its old name."""
    fields = iter(git("diff", "--name-status", "-z", "-M", f"{base}...HEAD", "--", "docs/specs").split("\0"))
    old_path = path
    for status in fields:
        if not status:
            continue
        source = next(fields)
        if status[0] in "RC":
            target = next(fields)
            if target == path:
                old_path = source
                break
    if not regular_commit_file(base, old_path):
        return set()
    numbers = set()
    for value in declarations(git("show", f"{base}:{old_path}")):
        if not re.match(r"none\b", value, re.IGNORECASE):
            numbers.update(int(number) for owner, kind, number in LINK.findall(value)
                           if owner.casefold() == repository.casefold() and kind == "issues")
    return numbers


def changed_specs(base):
    """Return each spec that the commits after the base add or edit, and whether it is new."""
    try:
        fields = iter(git("diff", "--name-status", "-z", "-M", f"{base}...HEAD", "--", "docs/specs").split("\0"))
    except SpecError as error:
        raise SpecError("Cannot compare the specs with the base commit") from error
    specs = {}
    for status in fields:
        if not status:
            continue
        path = next(fields)
        if status[0] in "RC":
            path = next(fields)
        name = path.rsplit("/", 1)[-1].casefold()
        if status[0] != "D" and name.endswith(".md") and name != "readme.md":
            specs[path] = status[0] == "A"
    return specs


def previously_named(repository, base):
    """Return local implementation issue numbers from every spec at the base commit."""
    numbers = set()
    paths = git("ls-tree", "-r", "--name-only", "-z", base, "--", "docs/specs").split("\0")
    for path in paths:
        name = path.rsplit("/", 1)[-1].casefold()
        if not name.endswith(".md") or name == "readme.md":
            continue
        for value in declarations(git("show", f"{base}:{path}")):
            if re.match(r"none\b", value, re.IGNORECASE):
                continue
            numbers.update(int(number) for owner, kind, number in LINK.findall(value)
                           if owner.casefold() == repository.casefold() and kind == "issues")
    return numbers


def send(method, endpoint, data):
    if not os.environ.get("GH_TOKEN"):
        raise APIError("Set GH_TOKEN to a GitHub token")
    connection = HTTPSConnection("api.github.com", timeout=30)
    try:
        connection.request(method, "/" + endpoint, None if data is None else json.dumps(data), {
            "Authorization": "Bearer " + os.environ["GH_TOKEN"], "User-Agent": "acme-spec-issues",
            "Accept": "application/vnd.github+json", "X-GitHub-Api-Version": "2022-11-28",
            "Content-Type": "application/json",
        })
        response = connection.getresponse()
        raw = response.read(RESPONSE_BYTES + 1)
        if not 200 <= response.status < 300:
            raise APIError(f"GitHub returned HTTP {response.status}", response.status)
        if len(raw) > RESPONSE_BYTES:
            raise APIError("The GitHub response is too large")
        return json.loads(raw)
    except (OSError, HTTPException, ValueError) as error:
        raise APIError(f"GitHub request failed: {type(error).__name__}") from error
    finally:
        connection.close()


class GitHub:
    """Read issues, add "blocked by" links, and remove only eligible needs-spec labels."""

    def __init__(self, repository):
        if not re.fullmatch(r"[\w.-]+/[\w.-]+", repository):
            raise SpecError("Repository must be OWNER/REPO")
        self.repository, self.known = repository, {}
        self.label_targets = set()

    def request(self, method, endpoint, data=None):
        path = rf"repos/{re.escape(self.repository)}/issues/[1-9]\d*"
        allowed = {"GET": rf"{path}(?:/dependencies/blocked_by\?[\w=&]+)?", "POST": rf"{path}/dependencies/blocked_by"}
        if method == "DELETE":
            if data is not None or endpoint not in {
                f"repos/{self.repository}/issues/{number}/labels/needs-spec" for number in self.label_targets
            }:
                raise SpecError(f"{method} {endpoint} is outside this workflow")
            return send(method, endpoint, data)
        if not re.fullmatch(allowed.get(method, r"(?!)"), endpoint):
            raise SpecError(f"{method} {endpoint} is outside this workflow")
        return send(method, endpoint, data)

    def url(self, number):
        return f"https://github.com/{self.repository}/issues/{number}"

    def issue(self, number):
        if number not in self.known:
            try:
                self.known[number] = self.request("GET", f"repos/{self.repository}/issues/{number}")
            except APIError as error:
                if error.status in (404, 410):
                    raise SpecError(f"{self.url(number)} does not exist") from error
                raise SpecError(f"Cannot read {self.url(number)}: {error}") from error
        return self.known[number]

    def blockers(self, number):
        found = set()
        for page in range(1, 101):
            rows = self.request("GET", f"repos/{self.repository}/issues/{number}/dependencies/blocked_by"
                                       f"?per_page=100&page={page}")
            found |= {row["id"] for row in rows}
            if len(rows) < 100:
                return found
        raise SpecError(f"{self.url(number)} has too many links")

    def block(self, number, blocker):
        """Add one link. Report whether this run added it."""
        identity = blocker["id"]
        try:
            if identity in self.blockers(number):
                return False
            try:
                self.request("POST", f"repos/{self.repository}/issues/{number}/dependencies/blocked_by",
                             {"issue_id": identity})
            except APIError:
                # GitHub can add the link and then lose the response.
                if identity not in self.blockers(number):
                    raise
            return True
        except APIError as error:
            raise SpecError(f"Cannot link {self.url(number)} to {self.url(blocker['number'])}: {error}. "
                            "Correct the cause, then run this job again") from error

    def needs_spec(self, number):
        issue = self.request("GET", f"repos/{self.repository}/issues/{number}")
        return (issue["state"] == "open" and "pull_request" not in issue
                and any(label["name"] == "needs-spec" for label in issue["labels"]))

    def clear_needs_spec(self, number, write):
        """Remove the label only after the caller validates the spec and its links."""
        if number not in self.label_targets:
            raise SpecError(f"{self.url(number)} is not eligible for needs-spec removal")
        try:
            if not self.needs_spec(number):
                return False
            if write:
                try:
                    self.request("DELETE", f"repos/{self.repository}/issues/{number}/labels/needs-spec")
                except APIError:
                    # Read fresh labels after an uncertain write or a concurrent removal.
                    if self.needs_spec(number):
                        raise
            return True
        except APIError as error:
            raise SpecError(f"Cannot remove needs-spec from {self.url(number)}: {error}. "
                            "Correct the cause, then run this job again") from error


# Spec-authoring issues.

def authoring(text):
    quoted = False
    for line, visible in outline(text):
        if not line.strip() or re.match(r"^ {0,3}(`{3,}|~{3,})", line):
            quoted = False
        if re.match(r"^ {0,3}>", line):
            quoted = True
        if visible and not quoted and line == "Task type: spec-authoring":
            return True
    return False


def spec_payload(api, source):
    title = "".join(char for char in source["title"] if not unicodedata.category(char).startswith("C"))
    title = re.sub(r"^\s*\[[^]]*\]\s*", "", title)
    return {"title": ("[spec] " + title)[:200], "labels": ["task", "documentation"],
            "body": SPEC_BODY.format(url=api.url(source["number"]), number=source["number"])}


class OpeningGitHub(GitHub):
    """Limit writes to fixed spec issues, their links, and fixed skip comments."""

    def __init__(self, repository):
        super().__init__(repository)
        self.creates, self.comments, self.links = {}, {}, {}
        self.comment_count = 0

    def request(self, method, endpoint, data=None):
        root = f"repos/{self.repository}"
        paths = (r"issues(?:/[1-9]\d*(?:/timeline|/comments|/dependencies/blocked_by)?)?",
                 r"labels", r"collaborators/(?:[\w.-]|%5B|%5D)+/permission",
                 r"pulls(?:/[1-9]\d*(?:/files)?)?", r"contents/docs/specs/[^?]+")
        read = method == "GET" and data is None and re.fullmatch(
            re.escape(root) + "/(?:" + "|".join(paths) + r")(?:\?[\w=%&.-]+)?", endpoint)
        write = method == "POST" and (
            endpoint == root + "/issues" and data in self.creates.values()
            or endpoint in self.comments and data == self.comments[endpoint]
            or endpoint in self.links and data == {"issue_id": self.links[endpoint]}
        )
        if not read and not write:
            raise SpecError(f"{method} {endpoint} is outside this workflow")
        return send(method, endpoint, data)

    def rows(self, path, query=""):
        found = []
        page = 1
        while True:
            rows = self.request("GET", f"repos/{self.repository}/{path}?{query}per_page=100&page={page}")
            if not isinstance(rows, list) or any(not isinstance(row, dict) for row in rows):
                raise SpecError("GitHub returned incomplete data")
            found.extend(rows)
            if len(rows) < 100:
                return found
            page += 1

    def labeler_can_write(self, number):
        events = self.rows(f"issues/{number}/timeline")
        labels = [row for row in events if row["event"] == "labeled" and row["label"]["name"] == "needs-spec"]
        if not labels:
            raise SpecError("Cannot read who last added needs-spec")
        actor = labels[-1]["actor"]["login"]
        if actor == BOT:
            return True
        permission = self.request("GET", f"repos/{self.repository}/collaborators/{quote(actor, safe='')}/permission")
        return permission["permission"] in ("admin", "maintain", "write")

    def blockers(self, number):
        rows = self.rows(f"issues/{number}/dependencies/blocked_by")
        if any(type(row.get("id")) is not int or row["id"] <= 0 for row in rows):
            raise SpecError("GitHub returned incomplete blocker data")
        return {row["id"] for row in rows}

    def named_specs(self, branch):
        named = {}

        def collect(text, url):
            for value in declarations(text):
                if re.match(r"none\b", value, re.IGNORECASE):
                    continue
                for repository, kind, number in LINK.findall(value):
                    if repository.casefold() == self.repository.casefold() and kind == "issues":
                        named.setdefault(int(number), []).append(url)

        for path in git("ls-tree", "-r", "--name-only", "-z", "HEAD", "--", "docs/specs").split("\0"):
            if path.casefold().endswith(".md") and path.rsplit("/", 1)[-1].casefold() != "readme.md":
                collect(git("show", f"HEAD:{path}"),
                        f"https://github.com/{self.repository}/blob/{quote(branch, safe='')}/{quote(path)}")
        for pr in self.rows("pulls", "state=open&"):
            number = pr["number"]
            files = self.rows(f"pulls/{number}/files")
            if len(files) >= 3000:
                raise SpecError("Cannot read every file in an open PR")
            for file in files:
                path = file["filename"]
                if (not path.startswith("docs/specs/") or not path.casefold().endswith(".md")
                        or path.rsplit("/", 1)[-1].casefold() == "readme.md" or file["status"] == "removed"):
                    continue
                content = self.request("GET", f"repos/{self.repository}/contents/{quote(path)}"
                                             f"?ref={pr['head']['sha']}")
                if content["encoding"] != "base64":
                    raise SpecError("Cannot read a spec in an open PR")
                text = base64.b64decode("".join(content["content"].split()), validate=True).decode("utf-8")
                collect(text, f"https://github.com/{self.repository}/pull/{number}")
        return named

    def link_spec(self, number, spec):
        endpoint = f"repos/{self.repository}/issues/{number}/dependencies/blocked_by"
        self.links[endpoint] = spec["id"]
        return self.block(number, spec)

    def comment(self, number, reason, specs):
        marker = f"<!-- acme-spec-issues: {reason} -->"
        if any(row["user"]["login"] == BOT and marker in (row["body"] or "")
               for row in self.rows(f"issues/{number}/comments")):
            return False
        if self.comment_count >= 10:
            return None
        body = SKIP_COMMENTS[reason]
        if specs:
            body += "\n\n" + "\n".join(dict.fromkeys(specs))
        endpoint = f"repos/{self.repository}/issues/{number}/comments"
        self.comments[endpoint] = {"body": body + "\n\n" + marker}
        self.comment_count += 1
        try:
            self.request("POST", endpoint, self.comments[endpoint])
        except APIError as error:
            if error.status is not None and 400 <= error.status < 500:
                self.comment_count -= 1
            raise
        return True


def open_spec_issues(api, branch, comment_on_skip, report):
    issues = [row for row in api.rows("issues", "state=all&sort=created&direction=asc&")
              if "pull_request" not in row]
    sources = []
    for row in issues:
        try:
            if row["state"] == "open" and any(label["name"] == "needs-spec" for label in row["labels"]):
                if type(row["number"]) is not int or not isinstance(row["created_at"], str):
                    raise SpecError("GitHub returned incomplete issue data")
                sources.append(row)
        except (SpecError, AttributeError, KeyError, TypeError):
            identity = api.url(row["number"]) if type(row.get("number")) is int else "An issue"
            report.add("error", f"{identity}: unreadable issue data")
    sources.sort(key=lambda row: (row["created_at"], row["number"]))
    if not sources:
        report.add("note", "No open issue needs a spec")
        return
    named, scan_error = {}, None
    try:
        named = api.named_specs(branch)
    except (SpecError, AttributeError, KeyError, TypeError, ValueError) as error:
        scan_error = str(error) if isinstance(error, SpecError) else "GitHub returned incomplete spec data"
    created, labels = 0, None
    for source in sources:
        number, reason, specs = source["number"], None, []
        url = api.url(number)
        try:
            if authoring(source["body"] or "") or any(label["name"] == "tracking" for label in source["labels"]):
                report.add("note", f"{url}: skipped a spec-authoring or tracking issue")
                continue
            if not api.labeler_can_write(number):
                reason = "outside-label"
                report.add("note", f"{url}: skipped because someone without write access added needs-spec")
            else:
                blockers = api.blockers(number)
                matches = [row for row in issues if row["number"] != number and authoring(row["body"] or "")
                           and (row["id"] in blockers or row["user"]["login"] == BOT
                                and f"Spec for: {url}" in (row["body"] or "").splitlines())]
                opened = [row for row in matches if row["state"] == "open"]
                if opened:
                    spec = opened[0]
                    state = "linked" if api.link_spec(number, spec) else "already linked"
                    report.add("note", f"{url}: {state} to existing spec issue {api.url(spec['number'])}")
                    continue
                if matches:
                    report.add("note", f"{url}: skipped because its spec issue is closed")
                    continue
                if scan_error:
                    raise SpecError(scan_error)
                if specs := named.get(number, []):
                    reason = "existing-spec"
                    report.add("note", f"{url}: skipped because a spec names it; needs-spec can be stale "
                                      "or the spec needs an amendment. " + ", ".join(dict.fromkeys(specs)))
                elif created >= 10:
                    report.add("note", f"{url}: skipped because this run reached the 10-issue limit")
                    continue
                else:
                    if labels is None:
                        labels = {row["name"] for row in api.rows("labels")}
                    if not {"task", "documentation"} <= labels:
                        raise SpecError("Create the task and documentation repository labels before running this job")
                    source = api.request("GET", f"repos/{api.repository}/issues/{number}")
                    if (source["state"] != "open" or "pull_request" in source
                            or not any(label["name"] == "needs-spec" for label in source["labels"])
                            or any(label["name"] == "tracking" for label in source["labels"])
                            or authoring(source["body"] or "")):
                        report.add("note", f"{url}: skipped because the source is no longer eligible")
                        continue
                    if not api.labeler_can_write(number):
                        report.add("note", f"{url}: skipped because someone without write access added needs-spec")
                        if comment_on_skip:
                            commented = api.comment(number, "outside-label", [])
                            if commented is None:
                                report.add("note", f"{url}: skipped comment because this run reached the 10-comment limit")
                            elif commented:
                                report.add("note", f"{url}: added fixed outside-label comment")
                        continue
                    payload = spec_payload(api, source)
                    api.creates[number] = payload
                    created += 1
                    spec = api.request("POST", f"repos/{api.repository}/issues", payload)
                    issues.append(spec)
                    report.add("note", f"{url}: created spec issue {api.url(spec['number'])}")
                    api.link_spec(number, spec)
                    report.add("note", f"{url}: linked to {api.url(spec['number'])}")
                    continue
            if comment_on_skip and reason:
                commented = api.comment(number, reason, specs)
                if commented is None:
                    report.add("note", f"{url}: skipped comment because this run reached the 10-comment limit")
                elif commented:
                    report.add("note", f"{url}: added fixed {reason} comment")
        except (SpecError, AttributeError, KeyError, TypeError, ValueError) as error:
            message = str(error) if isinstance(error, SpecError) else "GitHub returned incomplete data"
            report.add("error", f"{url}: unreadable or failed operation: {message}. Run this job again")


# Results.

class Report:
    """Collect messages. Do not put spec text in them, because Actions reads commands from logs."""

    def __init__(self):
        self.failed, self.summary = False, []

    def add(self, level, message):
        self.failed = self.failed or level == "error"
        actions = os.environ.get("GITHUB_ACTIONS") == "true"
        prefix = {"note": ""}.get(level, f"::{level}::" if actions else f"{level}: ")
        print(prefix + message)
        self.summary.append(f"- {'' if level == 'note' else f'**{level.capitalize()}:** '}{message}")

    def finish(self):
        if path := os.environ.get("GITHUB_STEP_SUMMARY"):
            with open(path, "a", encoding="utf-8") as file:
                file.write("\n".join(["## Spec issues", "", *self.summary, ""]))
        return int(self.failed)


def implementation_issues(api, text, must_be_open):
    """Return the issues that a spec names, and a warning. Return no issues for a decision record."""
    values = declarations(text)
    if not values:
        raise SpecError(f"Add a line such as {EXAMPLE}, or `Implementation issue: none, REASON`")
    numbers = []
    for value in values:
        if match := re.match(r"none\b(.*)", value, re.IGNORECASE):
            if not re.search(r"\w", match[1]):
                raise SpecError("Give the reason for no issue: `Implementation issue: none, REASON`")
            continue
        links = [link for link in LINK.findall(value) if link[1] == "issues"]
        if not links:
            raise SpecError(f"The implementation issue line needs a full link, such as {EXAMPLE}")
        if any(repository.casefold() != api.repository.casefold() for repository, _, _ in links):
            raise SpecError("The implementation issue is in another repository")
        numbers += [int(number) for _, _, number in links]
    numbers = list(dict.fromkeys(numbers))
    issues = [api.issue(number) for number in numbers]
    for number, issue in zip(numbers, issues):
        if "pull_request" in issue:
            raise SpecError(f"{api.url(number)} is a pull request, not an issue")
        if must_be_open and issue["state"] != "open":
            raise SpecError(f"{api.url(number)} is closed. A new spec needs an open implementation issue")
    warning = None
    if issues and all(issue["state"] != "open" for issue in issues):
        warning = "Each implementation issue is closed. If this edit adds work, open an issue for it and name it here"
    return issues, warning


def process(api, spec, text, new, write, report, outside_tools=None, previous_numbers=None):
    issues, warning = implementation_issues(api, text, new and not write)
    targets = {issue["number"] for issue in issues if issue["state"] == "open"}
    failed = set()
    names = ", ".join(api.url(issue["number"]) for issue in issues)
    report.add("note", f"{spec}: " + (f"tracked by {names}" if issues else "needs no implementation issue"))
    if warning:
        report.add("warning", f"{spec}: {warning}")
    if outside_tools is not None and not write:
        sections, _ = outside_sections(text)
        if issues or sections:
            check_outside_tools(spec, text, new or bool(targets - (previous_numbers or set())), outside_tools, report)
    if not issues:
        return targets, failed
    items = [LINK.findall(item) for item in prerequisites(text)]
    if manual := items.count([]):
        words = "prerequisite has" if manual == 1 else "prerequisites have"
        report.add("note", f"{spec}: {manual} {words} no issue link. A person must check that before a build starts")
    for repository, kind, number in dict.fromkeys(link for links in items for link in links):
        number, url = int(number), f"https://github.com/{repository}/{kind}/{number}"
        try:
            if repository.casefold() != api.repository.casefold():
                report.add("warning", f"{spec}: {url} is in another repository. Add that link by hand")
                continue
            blocker = api.issue(number) if kind == "issues" else {"pull_request": {}}
            if "pull_request" in blocker:
                report.add("warning", f"{spec}: {url} is a pull request. Link the issue that it closes")
                continue
            if blocker["state"] != "open" or number in [issue["number"] for issue in issues]:
                continue
        except SpecError as error:
            report.add("error", f"{spec}: {error}")
            failed.update(targets)
            continue
        for target in sorted(targets):
            try:
                state = "will be" if not write else "is now" if api.block(target, blocker) else "is already"
                report.add("note", f"{spec}: {api.url(target)} {state} blocked by {url}")
            except SpecError as error:
                report.add("error", f"{spec}: {error}")
                failed.add(target)
    return targets, failed


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("command", choices=("check", "link", "open"), help="link and open write bounded changes on GitHub")
    parser.add_argument("--repository", required=True, metavar="OWNER/REPO")
    parser.add_argument("--base", help="commit to compare with HEAD")
    parser.add_argument("--default-branch", help="default branch checked out by the open job")
    parser.add_argument("--comment-on-skip", choices=("true", "false"), default="false")
    parser.add_argument("--outside-tools", type=outside_tool_names, metavar="JSON",
                        help="check outside-tool declarations; an empty list enables the requirement")
    arguments = parser.parse_args(argv)
    if arguments.command == "open" and not arguments.default_branch:
        parser.error("open requires --default-branch")
    if arguments.command != "open" and not arguments.base:
        parser.error("check and link require --base")
    report = Report()
    try:
        if arguments.command == "open":
            open_spec_issues(OpeningGitHub(arguments.repository), arguments.default_branch,
                             arguments.comment_on_skip == "true", report)
            return report.finish()
        api, specs = GitHub(arguments.repository), changed_specs(arguments.base)
        if not specs:
            report.add("note", "No spec changed")
            return report.finish()
        write = arguments.command == "link"
        base = arguments.base if write else git("merge-base", arguments.base, "HEAD").strip()
        previous = previously_named(api.repository, base)
        targets, failed, incomplete = set(), set(), False
        for path, new in specs.items():
            spec = re.sub(r"[^\w ./-]", "?", path)
            try:
                previous_numbers = (previous_spec_numbers(api.repository, base, path)
                                    if arguments.outside_tools is not None and not write and not new else set())
                named, errors = process(api, spec, git("show", f"HEAD:{path}"), new, write, report,
                                        arguments.outside_tools, previous_numbers)
                targets.update(named)
                failed.update(errors)
            except SpecError as error:
                report.add("error", f"{spec}: {error}")
                incomplete = True
            except (AttributeError, KeyError, TypeError):
                report.add("error", f"{spec}: GitHub returned incomplete data")
                incomplete = True
        api.label_targets = targets - previous - failed if not incomplete else set()
        for number in sorted(api.label_targets):
            try:
                if api.clear_needs_spec(number, write):
                    state = "no longer has" if write else "will lose"
                    report.add("note", f"{api.url(number)} {state} needs-spec")
            except SpecError as error:
                report.add("error", str(error))
            except (AttributeError, KeyError, TypeError):
                report.add("error", f"{api.url(number)}: GitHub returned incomplete data")
    except (SpecError, AttributeError, KeyError, TypeError, ValueError) as error:
        report.add("error", str(error) if isinstance(error, SpecError) else "GitHub returned incomplete data")
    return report.finish()


if __name__ == "__main__":
    sys.exit(main())
