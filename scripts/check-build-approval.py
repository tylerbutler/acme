#!/usr/bin/env python3
"""Check Build-cloud task eligibility and optional spec evidence without assigning work."""

import argparse
import json
import os
import re
import subprocess
import sys
from pathlib import Path
from urllib.parse import quote, urlsplit


CHECK_LIMITATIONS = (
    "Not checked: spec coverage, manual evidence, unlinked pull requests, or "
    "blockers named only in text."
)


def github_api(endpoint):
    if endpoint.startswith("graphql:"):
        command = ["gh", "api", "graphql", "-f", f"query={endpoint[8:]}"]
        context = "GraphQL approval evidence"
    else:
        command = ["gh", "api", "--method", "GET", endpoint]
        context = endpoint
    try:
        result = subprocess.run(
            command,
            capture_output=True,
            text=True,
            check=True,
            timeout=30,
        )
        return json.loads(result.stdout)
    except (subprocess.SubprocessError, OSError, json.JSONDecodeError) as error:
        raise ValueError(f"Cannot read GitHub approval evidence: {context}") from error


def is_spec_authoring(body):
    fields = []
    fence = None
    quoted = False
    for line in body.splitlines():
        if fence:
            if re.fullmatch(rf" {{0,3}}{fence[0]}{{{len(fence)},}}\s*", line):
                fence = None
            continue
        opening = re.match(r"^ {0,3}(`{3,}|~{3,})", line)
        if opening:
            fence = opening[1]
            quoted = False
            continue
        if not line.strip():
            quoted = False
        if re.match(r"^ {0,3}>", line):
            quoted = True
        if quoted:
            continue
        if re.match(r"^ {0,3}task\s+type\s*:", line, re.IGNORECASE):
            fields.append(line)
    if fields and fields != ["Task type: spec-authoring"]:
        raise ValueError("Task type must be one exact line: Task type: spec-authoring")
    return bool(fields)


def issue_labels(issue, context):
    labels = issue.get("labels")
    if not isinstance(labels, list) or any(
        not isinstance(label, dict)
        or not isinstance(label.get("name"), str)
        or not label["name"].strip()
        for label in labels
    ):
        raise ValueError(f"{context} requires valid issue labels metadata")
    return {label["name"] for label in labels}


def issue_assignees(issue):
    assignees = issue.get("assignees")
    if not isinstance(assignees, list) or any(
        not isinstance(assignee, dict)
        or not isinstance(assignee.get("login"), str)
        or not assignee["login"].strip()
        for assignee in assignees
    ):
        raise ValueError("Build approval requires valid issue assignee metadata")
    return [assignee["login"] for assignee in assignees]


def blocked_by_total(issue):
    summary = issue.get("issue_dependencies_summary")
    total = summary.get("total_blocked_by") if isinstance(summary, dict) else None
    if type(total) is not int or total < 0:
        raise ValueError("Cannot verify the blocked-by issue count")
    return total


def blocked_by_issues(repository, issue_number, total, api):
    blockers = []
    seen = set()
    for page in range(1, 31):
        issues = api(
            f"repos/{repository}/issues/{issue_number}/dependencies/blocked_by"
            f"?per_page=100&page={page}"
        )
        if not isinstance(issues, list) or any(not isinstance(item, dict) for item in issues):
            raise ValueError("Cannot verify blocked-by issue dependencies")
        for item in issues:
            number = item.get("number")
            state = item.get("state")
            repo = item.get("repository")
            full_name = repo.get("full_name") if isinstance(repo, dict) else None
            if (
                type(number) is not int
                or number <= 0
                or state not in ("open", "closed")
                or not isinstance(full_name, str)
                or not full_name.strip()
            ):
                raise ValueError("Cannot verify blocked-by issue metadata")
            identity = (full_name, number)
            if identity in seen:
                raise ValueError("Blocked-by issue data contains duplicate entries")
            seen.add(identity)
            if state == "open":
                blockers.append((full_name, number))
        if len(issues) < 100:
            # GitHub omits blockers that the token cannot read and reports no error.
            if not blockers and len(seen) != total:
                raise ValueError(
                    f"Cannot verify all blocked-by issues: GitHub reports {total} "
                    f"but lists {len(seen)}. The token may not have access to a blocker."
                )
            return blockers
    raise ValueError("Cannot verify all blocked-by issue dependencies")


def open_closing_pull_requests(repository, issue_number, api):
    owner, name = repository.split("/", 1)
    cursor = None
    seen_cursors = set()
    open_pulls = []
    for _ in range(30):
        after = "null" if cursor is None else json.dumps(cursor)
        query = (
            "query { repository(owner: "
            f"{json.dumps(owner)}, name: {json.dumps(name)}) {{ "
            f"issue(number: {issue_number}) {{ "
            f"closedByPullRequestsReferences(first: 100, after: {after}) {{ "
            "nodes { number state repository { nameWithOwner } } "
            "pageInfo { hasNextPage endCursor } } } } }"
        )
        response = api(f"graphql:{query}")
        if not isinstance(response, dict) or response.get("errors"):
            raise ValueError("Cannot verify linked pull request closing references")
        data = response.get("data")
        repo_data = data.get("repository") if isinstance(data, dict) else None
        issue = repo_data.get("issue") if isinstance(repo_data, dict) else None
        links = (
            issue.get("closedByPullRequestsReferences")
            if isinstance(issue, dict)
            else None
        )
        nodes = links.get("nodes") if isinstance(links, dict) else None
        page_info = links.get("pageInfo") if isinstance(links, dict) else None
        if (
            not isinstance(nodes, list)
            or not isinstance(page_info, dict)
            or not isinstance(page_info.get("hasNextPage"), bool)
            or "endCursor" not in page_info
        ):
            raise ValueError("Cannot verify linked pull request closing references")
        for pull in nodes:
            repo = pull.get("repository") if isinstance(pull, dict) else None
            full_name = repo.get("nameWithOwner") if isinstance(repo, dict) else None
            if (
                not isinstance(full_name, str)
                or not full_name.strip()
                or type(pull.get("number")) is not int
                or pull["number"] <= 0
                or pull.get("state") not in ("OPEN", "CLOSED", "MERGED")
            ):
                raise ValueError("Cannot verify linked pull request metadata")
            if pull["state"] == "OPEN":
                open_pulls.append((full_name, pull["number"]))
        if not page_info["hasNextPage"]:
            return open_pulls
        next_cursor = page_info.get("endCursor")
        if (
            not isinstance(next_cursor, str)
            or not next_cursor
            or next_cursor in seen_cursors
        ):
            raise ValueError("Cannot verify all linked pull request references")
        seen_cursors.add(next_cursor)
        cursor = next_cursor
    raise ValueError("Cannot verify all linked pull request references")


def check_existing_work(repository, issue_number, labels, issue, api):
    if any(name.casefold() == "blocked" for name in labels):
        raise ValueError("Issue has label blocked")
    assignees = issue_assignees(issue)
    if assignees:
        names = ", ".join(f"@{login}" for login in assignees)
        raise ValueError(f"Issue is already assigned to {names}")
    blockers = blocked_by_issues(
        repository, issue_number, blocked_by_total(issue), api
    )
    if blockers:
        repo, number = blockers[0]
        raise ValueError(f"Issue is blocked by open issue {repo}#{number}")
    open_pulls = open_closing_pull_requests(repository, issue_number, api)
    if open_pulls:
        repo, number = open_pulls[0]
        raise ValueError(f"Open pull request {repo}#{number} closes this issue")


def spec_links(body, repository, *, required=True):
    specs = set()
    pulls = set()
    for line in body.splitlines():
        is_spec_pr = re.match(
            r"^\s*(?:[-*]\s+)?(?:\[\s*)?(?:(?:merged|approved|proposed)\s+)?"
            r"spec\s+pr\s*:",
            line,
            re.IGNORECASE,
        ) is not None
        urls = re.findall(r"https://github\.com/[^\s<>()\[\]]+", line)
        found_spec_pr = False
        for value in urls:
            url = urlsplit(value.rstrip(".,;"))
            path = url.path.removeprefix("/")
            prefix = f"{repository}/blob/"
            if path.startswith(prefix) and "/docs/specs/" in path[len(prefix):]:
                spec = "docs/specs/" + path.split("/docs/specs/", 1)[1]
                parts = spec.split("/")
                if (
                    not re.fullmatch(r"[A-Za-z0-9_./-]+\.md", spec)
                    or any(part in ("", ".", "..") for part in parts)
                ):
                    raise ValueError("Invalid linked spec path")
                specs.add(spec)
            if is_spec_pr:
                match = re.fullmatch(r"([^/]+/[^/]+)/pull/([1-9][0-9]*)", path)
                if match:
                    if match[1] != repository:
                        raise ValueError("Spec PR belongs to another repository")
                    pulls.add(int(match[2]))
                    found_spec_pr = True
        if is_spec_pr and not found_spec_pr:
            raise ValueError("Missing or invalid explicit spec PR link")
    if required and not specs:
        raise ValueError(
            "Missing linked spec under docs/specs/ in this repository. "
            "Add a full GitHub file URL, for example "
            f"https://github.com/{repository}/blob/HEAD/docs/specs/NAME.md. "
            "A bare path or PR link is not sufficient."
        )
    return sorted(specs), sorted(pulls)


def check_approval(repository, issue_number, default_branch, api):
    if (
        not re.fullmatch(r"[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+", repository)
        or issue_number <= 0
        or not default_branch
    ):
        raise ValueError("Invalid repository, issue or default branch")
    issue = api(f"repos/{repository}/issues/{issue_number}")
    if not isinstance(issue, dict) or not isinstance(issue.get("body"), str):
        raise ValueError("Missing issue body")
    label_names = issue_labels(issue, "Build approval")
    check_existing_work(repository, issue_number, label_names, issue, api)
    if any(name.casefold() == "needs-spec" for name in label_names):
        raise ValueError(
            "Issue has label needs-spec. Settle the design gate and remove "
            "needs-spec before build approval. For a correctly classified "
            "spec-authoring issue, remove needs-spec from the authoring issue; "
            "keep it on the source issue until its design is settled."
        )
    if is_spec_authoring(issue["body"]):
        roles = label_names & {"task", "tracking"}
        if roles != {"task"}:
            raise ValueError("Spec-authoring requires the task role without tracking")
        _, pulls = spec_links(issue["body"], repository, required=False)
        if pulls:
            raise ValueError("Spec-authoring cannot include an explicit Spec PR")
        return {
            "repository": repository,
            "issue": issue_number,
            "branch": default_branch,
            "task_type": "spec-authoring",
            "scope": "spec-authoring",
        }
    specs, pulls = spec_links(issue["body"], repository, required=False)
    if pulls and not specs:
        raise ValueError(
            "Explicit Spec PR requires a linked spec under docs/specs/ in this "
            "repository. Add a full GitHub file URL, for example "
            f"https://github.com/{repository}/blob/HEAD/docs/specs/NAME.md. "
            "A bare path or PR link is not sufficient."
        )
    for spec in specs:
        evidence = api(
            f"repos/{repository}/contents/{spec}?ref={quote(default_branch, safe='')}"
        )
        if (
            not isinstance(evidence, dict)
            or evidence.get("type") != "file"
            or evidence.get("path") != spec
        ):
            raise ValueError(f"Missing spec on {default_branch}: {spec}")
    for number in pulls:
        pull = api(f"repos/{repository}/pulls/{number}")
        if not isinstance(pull, dict) or pull.get("merged") is not True:
            raise ValueError(f"Spec PR #{number} has no verified merge")
        base = pull.get("base")
        if (
            not isinstance(base, dict)
            or base.get("ref") != default_branch
            or not isinstance(base.get("repo"), dict)
            or base["repo"].get("full_name") != repository
        ):
            raise ValueError(f"Spec PR #{number} has an invalid base")
        matches_spec = False
        for page in range(1, 31):
            files = api(
                f"repos/{repository}/pulls/{number}/files?per_page=100&page={page}"
            )
            if not isinstance(files, list) or any(
                not isinstance(item, dict) for item in files
            ):
                raise ValueError(f"Cannot verify linked spec in PR #{number}")
            matches_spec = any(
                item.get("filename") in specs
                and item.get("status") in ("added", "modified", "renamed", "changed")
                for item in files
            )
            if matches_spec or len(files) < 100:
                break
        if not matches_spec:
            raise ValueError(f"Spec PR #{number} does not change a linked spec")
    return {
        "repository": repository,
        "issue": issue_number,
        "branch": default_branch,
        "task_type": "implementation",
        "specs": specs,
        "spec_pull_requests": pulls,
    }


def main(argv=()):
    preflight = bool(argv)
    if preflight:
        parser = argparse.ArgumentParser(
            description=(
                "Check an issue's task eligibility and optional spec evidence "
                "through read-only GitHub requests. "
                "This does not approve scope, assign work or change labels. "
                "With no arguments, use the existing GitHub Actions environment."
            )
        )
        parser.add_argument("--repository", required=True, help="OWNER/REPO")
        parser.add_argument("--issue", required=True, type=int, help="Issue number")
        parser.add_argument(
            "--default-branch", required=True, help="Repository default branch"
        )
        args = parser.parse_args(argv)
    try:
        evidence = check_approval(
            args.repository if preflight else os.environ["GITHUB_REPOSITORY"],
            args.issue if preflight else int(os.environ["ISSUE_NUMBER"]),
            args.default_branch if preflight else os.environ["DEFAULT_BRANCH"],
            github_api,
        )
    except (KeyError, ValueError) as error:
        summary = f"## Build approval blocked\n\n{error}\n\n{CHECK_LIMITATIONS}\n"
        result = 1
    else:
        if not preflight:
            with Path(os.environ["GITHUB_OUTPUT"]).open("a") as output:
                output.write(f"approved=true\nevidence={json.dumps(evidence)}\n")
        if evidence.get("task_type") == "spec-authoring":
            summary = (
                "## Spec-authoring eligibility checked\n\n"
                "Task type: spec-authoring; scope: spec-authoring.\n\n"
                "Scope includes listed behavioral tests and their ordinary unprivileged PR CI integration.\n\n"
                "No existing or merged spec is required for this authoring task. "
                "This check does not authorize implementation or replace owner approval.\n\n"
                f"{CHECK_LIMITATIONS}\n"
            )
        else:
            specs = ", ".join(evidence["specs"])
            pulls = ", ".join(f"#{number}" for number in evidence["spec_pull_requests"])
            heading = (
                "Build eligibility preflight passed"
                if preflight
                else "Build approval verified"
            )
            if specs:
                spec_line = f"Specs on `{evidence['branch']}`: {specs}"
                pull_line = (
                    f"Verified merged spec PRs: {pulls or 'none linked (main-only spec)'}"
                )
            else:
                spec_line = "Specs: none linked (no `needs-spec` label)"
                pull_line = "Verified merged spec PRs: none linked"
            summary = (
                f"## {heading}\n\n{spec_line}\n\n{pull_line}\n\n"
                "Work check passed: no blocked label, assignee, open blocked-by "
                "issue, or open linked pull request that closes this issue.\n\n"
                f"{CHECK_LIMITATIONS}\n"
            )
        result = 0
    if not preflight:
        with Path(os.environ["GITHUB_STEP_SUMMARY"]).open("a") as output:
            output.write(summary)
    print(summary, file=sys.stderr if result else sys.stdout)
    return result


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
