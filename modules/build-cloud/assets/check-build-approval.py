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


def github_api(endpoint):
    try:
        result = subprocess.run(
            ["gh", "api", "--method", "GET", endpoint],
            capture_output=True,
            text=True,
            check=True,
            timeout=30,
        )
        return json.loads(result.stdout)
    except (subprocess.SubprocessError, OSError, json.JSONDecodeError) as error:
        raise ValueError(f"Cannot read GitHub approval evidence: {endpoint}") from error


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
    if is_spec_authoring(issue["body"]):
        label_names = issue_labels(issue, "Spec-authoring")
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
            "scope": "documentation-only",
        }
    label_names = issue_labels(issue, "Build approval")
    if any(name.casefold() == "needs-spec" for name in label_names):
        raise ValueError(
            "Issue has label needs-spec. Write and merge a spec and remove "
            "needs-spec before build approval."
        )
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
        summary = f"## Build approval blocked\n\n{error}\n"
        result = 1
    else:
        if not preflight:
            with Path(os.environ["GITHUB_OUTPUT"]).open("a") as output:
                output.write(f"approved=true\nevidence={json.dumps(evidence)}\n")
        if evidence.get("task_type") == "spec-authoring":
            summary = (
                "## Spec-authoring eligibility checked\n\n"
                "Task type: spec-authoring; scope: documentation-only.\n\n"
                "No existing or merged spec is required for this authoring task. "
                "This check does not authorize implementation or replace owner approval.\n"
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
            summary = f"## {heading}\n\n{spec_line}\n\n{pull_line}\n"
        result = 0
    if not preflight:
        with Path(os.environ["GITHUB_STEP_SUMMARY"]).open("a") as output:
            output.write(summary)
    print(summary, file=sys.stderr if result else sys.stdout)
    return result


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
