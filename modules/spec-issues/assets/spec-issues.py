#!/usr/bin/env python3
"""Check implementation issues, link prerequisites, and remove stale needs-spec labels."""

import argparse
from http.client import HTTPException, HTTPSConnection
import json
import os
import re
import subprocess
import sys

RESPONSE_BYTES = 16 * 1024 * 1024
LINK = re.compile(r"https://github\.com/([\w.-]+/[\w.-]+)/(issues|pull)/([1-9]\d*)(?!\w)")
DECLARATION = re.compile(r"\s*(?:[-*+]\s+)?[*_]*Implementation issues?[*_]*\s*:[*_]*\s*(.*)", re.IGNORECASE)
EXAMPLE = "`Implementation issue: https://github.com/OWNER/REPO/issues/NUMBER`"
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
    match = re.fullmatch(r" {0,3}(#{1,6})\s+(.*?)(?:\s+#+)?\s*", line)
    return (len(match[1]), match[2]) if match else None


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
    parser.add_argument("command", choices=("check", "link"), help="link also adds links and removes needs-spec on GitHub")
    parser.add_argument("--repository", required=True, metavar="OWNER/REPO")
    parser.add_argument("--base", required=True, help="commit to compare with HEAD")
    parser.add_argument("--outside-tools", type=outside_tool_names, metavar="JSON",
                        help="check outside-tool declarations; an empty list enables the requirement")
    arguments = parser.parse_args(argv)
    report = Report()
    try:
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
    except SpecError as error:
        report.add("error", str(error))
    return report.finish()


if __name__ == "__main__":
    sys.exit(main())
