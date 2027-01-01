"""Build the bounded evidence files that the model can open."""

from dataclasses import dataclass
import hashlib
import json

from .inventory import JOURNAL, REPOSITORY, SETTINGS, digest, pull_text


EVIDENCE_BYTES = 360_000
ASSESS_FILE = "assess.md"
INDEX_FILE = "index.jsonl"


@dataclass(frozen=True)
class Scope:
    label: str | None
    assessed: tuple[int, ...]
    unassessed: tuple[int, ...]
    not_selected: tuple[int, ...] = ()


@dataclass(frozen=True)
class Evidence:
    files: dict[str, bytes]
    scope: Scope

    def digest(self):
        return digest({name: hashlib.sha256(content).hexdigest() for name, content in self.files.items()})


def _encode(text):
    # GitHub text can contain a lone surrogate, which has no UTF-8 form.
    return text.encode("utf-8", "replace")


def _line(value):
    return json.dumps(value) + "\n"


def _issue_file(number):
    return f"issue-{number}.md"


def _labels(issue):
    return [label["name"] for label in issue["labels"]]


def _author(item):
    return (item.get("user") or {}).get("login")


def _is_record(issue, comment, report_issue):
    return (
        issue["number"] == report_issue and _author(comment) == "github-actions[bot]"
        and (comment["body"] or "").startswith(JOURNAL)
    )


def _issue_text(issue, unknown, report_issue, marker):
    """Write each body on real lines. The view tool cannot show a long JSON line."""
    def item(values, body):
        return f"{marker} {json.dumps(values)}\n\n{body or ''}\n\n"

    return item({
        "number": issue["number"], "url": f"https://github.com/{REPOSITORY}/issues/{issue['number']}",
        "revision": issue["updated_at"], "state": issue["state"], "title": issue["title"],
        "labels": _labels(issue), "assignees": [user["login"] for user in issue["assignees"]],
        "author": _author(issue), "association": issue.get("author_association"),
        "unknown_references": unknown,
    }, issue["body"]) + "".join(
        item({
            "comment": comment["html_url"], "revision": comment["updated_at"],
            "author": _author(comment), "association": comment.get("author_association"),
        }, comment["body"])
        # Journal records are signed data for the executor, not discussion.
        for comment in issue["comments_evidence"] if not _is_record(issue, comment, report_issue)
    )


def _title(spec):
    return next((line[2:].strip() for line in spec["text"].splitlines() if line.startswith("# ")), "")


def build_evidence(inventory, label=None, limit=EVIDENCE_BYTES, report_issue=SETTINGS["report_issue"]):
    """Limit the files that the agent must read.

    If all of them do not fit, the agent searches the index. Then the oldest issues are left out.
    """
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

    # Issue text cannot contain this marker, because the digest depends on that text.
    marker = f"=== {inventory['digest'][:16]}"
    files, rows, instructions, others = {}, {}, [], []
    for position, item in enumerate(inventory["instructions"], 1):
        name = f"instructions-{position:03}.md"
        files[name] = _encode(item["text"])
        instructions.append(_line({"file": name} | {key: item[key] for key in ("path", "url", "revision")}))
    size = sum(map(len, files.values()))
    for issue in inventory["issues"]:
        number = issue["number"]
        files[_issue_file(number)] = _encode(_issue_text(issue, unknown.get(number, []), report_issue, marker))
        rows[number] = _encode(_line({
            "file": _issue_file(number), "number": number, "title": issue["title"],
            "state": issue["state"], "labels": _labels(issue),
        }))
    for position, spec in enumerate(inventory["specs"], 1):
        name = f"spec-{position:03}.md"
        files[name] = _encode(spec["text"])
        others.append(_encode(_line({
            "file": name, "path": spec["path"], "title": _title(spec),
            "url": spec["url"], "revision": spec["revision"],
        })))
    linked = {item["pull"]["number"]: item for item in inventory["linked_pulls"]}
    for pull in inventory["pulls"]:
        name = f"pull-{pull['number']}.md"
        item = linked.get(pull["number"], {"pull": pull})
        files[name] = _encode(pull_text(item))
        others.append(_encode(_line({
            "file": name, "pull": pull["number"], "title": pull["title"], "state": pull["state"],
            "merged": pull["merged_at"] is not None, "revision": item["pull"]["updated_at"],
        })))

    def issue_size(numbers):
        return sum(len(files[_issue_file(number)]) for number in numbers)

    unselected = sum(len(row) for number, row in rows.items() if number not in chosen)
    search = size + issue_size(chosen) + unselected + sum(map(len, others)) > limit
    assessed = []
    for issue in selected:
        added = issue_size([issue["number"]])
        if not search or size + added <= limit:
            size += added
            assessed.append(issue["number"])
            del rows[issue["number"]]
    files[INDEX_FILE] = b"".join([*rows.values(), *others])
    files[ASSESS_FILE] = _encode(
        f"Repository: {REPOSITORY}\nInventory digest: {inventory['digest']}\n"
        f"Policy revision: {inventory['revision']}\nItem marker: {marker}\n"
        "\nTrusted instructions at the policy revision:\n" + "".join(instructions)
        + ("\nSearch index.jsonl for other evidence. Do not read all of it.\n" if search
           else "\nRead index.jsonl for other evidence.\n")
        + "\nOpen issues to assess:\n" + "".join(f"- {_issue_file(number)}\n" for number in assessed)
    )
    return Evidence(files, Scope(
        label, tuple(sorted(assessed)), tuple(sorted(chosen.difference(assessed))),
        tuple(sorted(issue["number"] for issue in opened if issue["number"] not in chosen)),
    ))
