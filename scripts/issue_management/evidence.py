"""Build the bounded prompt and the local files that the model can open."""

from contextlib import contextmanager
from dataclasses import dataclass
import json
import os
from pathlib import Path

from .inventory import JOURNAL, REPOSITORY, SETTINGS, pull_text
from .reasoning import task_text


PROMPT_BYTES = 360_000
OPEN_ISSUES = "\nOpen issues to assess, one JSON object on each line:\n"
INDEX = "\nIndex of other evidence, one JSON object on each line:\n"
INDEX_FILE = "index.jsonl"


@dataclass(frozen=True)
class Scope:
    label: str | None
    assessed: tuple[int, ...]
    unassessed: tuple[int, ...]
    not_selected: tuple[int, ...] = ()


@dataclass(frozen=True)
class Prompt:
    text: bytes
    files: dict[str, bytes]
    scope: Scope


def _encode(text):
    # GitHub text can contain a lone surrogate, which has no UTF-8 form.
    return text.encode("utf-8", "replace")


def _line(value):
    return json.dumps(value, ensure_ascii=False) + "\n"


def _issue_file(number):
    return f"issue-{number}.md"


def _labels(issue):
    return [label["name"] for label in issue["labels"]]


def _issue_text(issue):
    url = f"https://github.com/{REPOSITORY}/issues/{issue['number']}"
    parts = [
        f"Issue: {url}\nRevision: {issue['updated_at']}\nState: {issue['state']}\n"
        f"Labels: {', '.join(_labels(issue))}\nTitle: {issue['title']}\n\n{issue['body'] or ''}\n"
    ]
    for comment in issue["comments_evidence"]:
        parts.append(
            f"\nComment: {comment['html_url']}\nRevision: {comment['updated_at']}\n"
            f"Author: {_author(comment)}\n\n{comment['body'] or ''}\n"
        )
    return "".join(parts)


def _author(item):
    return (item.get("user") or {}).get("login")


def _is_record(issue, comment, report_issue):
    return (
        issue["number"] == report_issue and _author(comment) == "github-actions[bot]"
        and (comment["body"] or "").startswith(JOURNAL)
    )


def _issue_row(issue, unknown, report_issue):
    return {
        "number": issue["number"], "title": issue["title"],
        "url": f"https://github.com/{REPOSITORY}/issues/{issue['number']}",
        "revision": issue["updated_at"], "labels": _labels(issue),
        "assignees": [user["login"] for user in issue["assignees"]],
        "author": _author(issue), "association": issue.get("author_association"),
        "body": issue["body"] or "", "file": _issue_file(issue["number"]),
        "unknown_references": unknown,
        "comments": [
            {
                "url": comment["html_url"], "revision": comment["updated_at"],
                "author": _author(comment), "association": comment.get("author_association"),
                "body": comment["body"] or "",
            }
            # Journal records are signed data for the executor, not discussion.
            for comment in issue["comments_evidence"] if not _is_record(issue, comment, report_issue)
        ],
    }


def _title(spec):
    return next((line[2:].strip() for line in spec["text"].splitlines() if line.startswith("# ")), "")


def build_prompt(inventory, label=None, limit=PROMPT_BYTES, report_issue=SETTINGS["report_issue"]):
    """Move the index to a file, then drop the oldest issues, until the prompt fits."""
    opened = [issue for issue in inventory["issues"] if issue["state"] == "open"]
    selected = [
        issue for issue in opened
        if label is None or label.casefold() in {name.casefold() for name in _labels(issue)}
    ]
    selected.sort(key=lambda issue: (issue["updated_at"], issue["number"]), reverse=True)
    chosen = {issue["number"] for issue in selected}
    unknown = {}
    for item in inventory["unknown_references"]:
        unknown.setdefault(item["issue"], []).append(item["reference"])

    files = {_issue_file(issue["number"]): _encode(_issue_text(issue)) for issue in inventory["issues"]}
    specs, pulls = [], []
    for position, spec in enumerate(inventory["specs"], 1):
        name = f"spec-{position:03}.md"
        files[name] = _encode(spec["text"])
        specs.append(_line({
            "file": name, "path": spec["path"], "title": _title(spec),
            "url": spec["url"], "revision": spec["revision"],
        }))
    linked = {item["pull"]["number"]: item for item in inventory["linked_pulls"]}
    for pull in inventory["pulls"]:
        name = f"pull-{pull['number']}.md"
        item = linked.get(pull["number"], {"pull": pull})
        files[name] = _encode(pull_text(item))
        pulls.append(_line({
            "file": name, "pull": pull["number"], "title": pull["title"], "state": pull["state"],
            "merged": pull["merged_at"] is not None, "revision": item["pull"]["updated_at"],
        }))

    def index(assessed):
        issues = [
            _line({
                "file": _issue_file(issue["number"]), "number": issue["number"], "title": issue["title"],
                "state": issue["state"], "labels": _labels(issue),
            })
            for issue in inventory["issues"] if issue["number"] not in assessed
        ]
        return "".join(issues + specs + pulls)

    head = _encode(
        task_text() + "\nRun:\n" + _line({
            "repository": REPOSITORY, "inventory_digest": inventory["digest"],
            "policy_revision": inventory["revision"], "label": label,
        }) + "\nTrusted instructions at the policy revision:\n" + "".join(
            _line({key: item[key] for key in ("path", "url", "revision", "text")})
            for item in inventory["instructions"]
        )
    )
    rows = [
        (issue["number"], _encode(_line(_issue_row(issue, unknown.get(issue["number"], []), report_issue))))
        for issue in selected
    ]
    text = head + _encode(INDEX + index(chosen) + OPEN_ISSUES) + b"".join(row for _, row in rows)
    assessed = chosen
    if len(text) > limit:
        text = head + _encode(f"{INDEX}The index is in {INDEX_FILE}. Search that file.\n{OPEN_ISSUES}")
        assessed = set()
        for number, row in rows:
            if len(text) + len(row) <= limit:
                text += row
                assessed.add(number)
        files[INDEX_FILE] = _encode(index(assessed))
    return Prompt(text, files, Scope(
        label, tuple(sorted(assessed)), tuple(sorted(chosen - assessed)),
        tuple(sorted(issue["number"] for issue in opened if issue["number"] not in chosen)),
    ))


@contextmanager
def evidence_directory(directory, files):
    """Write the files to a new read-only directory. Restore access for cleanup."""
    directory = Path(directory)
    directory.mkdir(mode=0o700)
    try:
        for name, content in files.items():
            path = directory / name
            path.write_bytes(content)
            path.chmod(0o400)
        directory.chmod(0o500)
        yield directory
    finally:
        directory.chmod(0o700)


def check_evidence(directory, files):
    """Compare the bytes on disk with the captured bytes."""
    with os.scandir(directory) as entries:
        found = {entry.name: entry.is_file(follow_symlinks=False) for entry in entries}
    if set(found) != set(files) or not all(found.values()) or any(
        (Path(directory) / name).read_bytes() != content for name, content in files.items()
    ):
        raise ValueError("Evidence files changed during the assessment")
