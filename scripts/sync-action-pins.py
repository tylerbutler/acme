#!/usr/bin/env python3
"""Sync and validate GitHub Actions pins from action-pins.toml."""

import hashlib
import json
import re
import sys
import tomllib
from pathlib import Path

SYNCED_FILES = (
    ".github/workflows/ci.yml",
    "modules/ci/assets/ci.yml",
    ".github/actions/setup-rust/action.yml",
    "modules/ci/assets/setup-rust-action.yml",
)

MANAGED_RECORD_PATHS = (
    ".github/workflows/ci.yml",
    ".github/actions/setup-rust/action.yml",
)

KEY_RE = re.compile(r"^[a-z0-9_]+$")
SHA_RE = re.compile(r"^[0-9a-f]{40}$")
USES_LINE_RE = re.compile(r"^(\s*(?:-\s+)?uses:\s+)(\S+)(.*)$")
PIN_PLACEHOLDER_RE = re.compile(r"@@ACME_(PIN_[A-Z0-9_]+)@@")


def load_pins(pins_path: Path) -> tuple[dict[str, dict[str, str]], dict[str, dict[str, str]]]:
    """Load and validate action-pins.toml, keyed by placeholder and by action name."""
    with open(pins_path, "rb") as handle:
        data = tomllib.load(handle)

    raw_pins = data.get("pins")
    if not isinstance(raw_pins, dict) or not raw_pins:
        raise ValueError("action-pins.toml must define a nonempty [pins] table")

    by_placeholder: dict[str, dict[str, str]] = {}
    by_action: dict[str, dict[str, str]] = {}
    for key, entry in raw_pins.items():
        if not KEY_RE.match(key):
            raise ValueError(f"invalid pin key {key!r}")
        if not isinstance(entry, dict) or set(entry.keys()) != {"action", "sha", "ref"}:
            raise ValueError(f"pin {key!r} must define exactly action, sha, and ref")
        action = entry["action"]
        sha = entry["sha"]
        ref = entry["ref"]
        if (
            not isinstance(action, str)
            or "/" not in action
            or "@" in action
            or any(ch.isspace() for ch in action)
        ):
            raise ValueError(f"pin {key!r} has invalid action {action!r}")
        if not isinstance(sha, str) or not SHA_RE.match(sha):
            raise ValueError(f"pin {key!r} must use a 40-character lowercase hex SHA")
        if not isinstance(ref, str) or not ref or any(ch.isspace() for ch in ref):
            raise ValueError(f"pin {key!r} has invalid ref {ref!r}")
        if action in by_action:
            raise ValueError(f"duplicate action entry {action!r} in action-pins.toml")

        pin = {
            "key": key,
            "placeholder": f"PIN_{key.upper()}",
            "action": action,
            "sha": sha,
            "ref": ref,
            "rendered": f"{action}@{sha} # ratchet:{action}@{ref}",
        }
        by_placeholder[pin["placeholder"]] = pin
        by_action[action] = pin

    return by_placeholder, by_action


def check_templates(root: Path, by_placeholder: dict[str, dict[str, str]]) -> list[str]:
    """Ensure module templates reference pins only through action-pins.toml placeholders."""
    errors: list[str] = []
    for template_path in sorted((root / "modules").glob("**/assets/*.tmpl")):
        rel = template_path.relative_to(root).as_posix()
        text = template_path.read_text(encoding="utf-8")
        for line_no, line in enumerate(text.splitlines(), start=1):
            for match in PIN_PLACEHOLDER_RE.finditer(line):
                placeholder = match.group(1)
                if placeholder not in by_placeholder:
                    errors.append(
                        f"{rel}:{line_no}: unknown action pin placeholder @@ACME_{placeholder}@@"
                    )
            uses_match = USES_LINE_RE.match(line)
            if not uses_match:
                continue
            target = uses_match.group(2)
            if target.startswith("./"):
                continue
            if not re.fullmatch(r"@@ACME_PIN_[A-Z0-9_]+@@", target):
                errors.append(
                    f"{rel}:{line_no}: hardcoded external uses {target!r}; use an @@ACME_PIN_*@@ placeholder from action-pins.toml"
                )
    return errors


def rewrite_workflow_pins(
    text: str, rel: str, by_action: dict[str, dict[str, str]]
) -> tuple[str, list[str]]:
    """Replace external uses lines with canonical pins from action-pins.toml."""
    errors: list[str] = []
    out_lines: list[str] = []
    for line_no, line in enumerate(text.splitlines(), start=1):
        match = USES_LINE_RE.match(line)
        if not match:
            out_lines.append(line)
            continue
        prefix, target, _suffix = match.groups()
        if target.startswith("./"):
            out_lines.append(line)
            continue
        action = target.split("@", 1)[0]
        pin = by_action.get(action)
        if pin is None:
            errors.append(
                f"{rel}:{line_no}: external action {action!r} is missing from action-pins.toml"
            )
            out_lines.append(line)
            continue
        out_lines.append(f"{prefix}{pin['rendered']}")
    rendered = "\n".join(out_lines) + ("\n" if text.endswith("\n") else "")
    return rendered, errors


def sync_managed_record(
    record_path: Path, expected_bytes: dict[str, bytes], check_only: bool
) -> list[str]:
    """Keep factory/managed-files.json hashes aligned with synced repository files."""
    if not record_path.exists():
        return []
    raw = record_path.read_text(encoding="utf-8")
    record = json.loads(raw)
    changed = False
    for entry in record.get("entries", []):
        path = entry.get("path")
        if path in expected_bytes:
            digest = hashlib.sha256(expected_bytes[path]).hexdigest()
            if entry.get("sha256") != digest:
                entry["sha256"] = digest
                changed = True
    if not changed:
        return []
    if check_only:
        return [
            "factory/managed-files.json hashes out of sync with action-pins.toml. Run: python3 scripts/sync-action-pins.py"
        ]
    record_path.write_text(json.dumps(record, indent=2) + "\n", encoding="utf-8")
    return []


def sync_repository(root: Path, check_only: bool = False) -> list[str]:
    """Validate templates and sync or check all pinned fixture and workflow files."""
    by_placeholder, by_action = load_pins(root / "action-pins.toml")
    errors = check_templates(root, by_placeholder)
    expected_managed_bytes: dict[str, bytes] = {}

    for rel in SYNCED_FILES:
        path = root / rel
        if not path.exists():
            errors.append(f"{rel} does not exist")
            continue
        actual = path.read_text(encoding="utf-8")
        expected, file_errors = rewrite_workflow_pins(actual, rel, by_action)
        errors.extend(file_errors)
        if rel in MANAGED_RECORD_PATHS:
            expected_managed_bytes[rel] = expected.encode("utf-8")
        if actual != expected:
            if check_only:
                errors.append(
                    f"{rel} out of sync with action-pins.toml. Run: python3 scripts/sync-action-pins.py"
                )
            else:
                path.write_text(expected, encoding="utf-8")

    errors.extend(
        sync_managed_record(
            root / "factory" / "managed-files.json",
            expected_managed_bytes,
            check_only=check_only,
        )
    )
    return errors


def main(argv: list[str] | None = None) -> int:
    args = sys.argv[1:] if argv is None else argv
    check_only = "--check" in args or "--dry-run" in args
    root = Path(__file__).parent.parent
    try:
        errors = sync_repository(root, check_only=check_only)
    except ValueError as error:
        print(f"Action pin validation failed: {error}", file=sys.stderr)
        return 1

    if errors:
        print("Action pin sync check failed:\n")
        for error in errors:
            print(f"  - {error}")
        return 1

    if check_only:
        print("All action pins are in sync with action-pins.toml")
    else:
        print("Synced action pins from action-pins.toml")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
