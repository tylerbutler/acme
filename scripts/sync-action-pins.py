#!/usr/bin/env python3
"""Sync and validate GitHub Actions pins from action-pins.toml."""

import re
import sys
import tomllib
from pathlib import Path

ASSET_SUFFIXES = {".yml", ".yaml", ".toml"}
DIST_PINS_HEADER = "[dist.github-action-commits]"

KEY_RE = re.compile(r"^[a-z0-9_]+$")
SHA_RE = re.compile(r"^[0-9a-f]{40}$")
USES_LINE_RE = re.compile(r"^(\s*(?:-\s+)?uses:\s+)(\S+)(.*)$")
DIST_PIN_RE = re.compile(
    r'^("([^"]+)"\s*=\s*)"[0-9a-f]{40} # ratchet:[^@\s"]+@[^\s"]+"\s*$'
)
RATCHET_REF_RE = re.compile(r"#\s*ratchet:[^@\s]+@(\S+)")
MAJOR_RE = re.compile(r"^v(\d+)")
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


def rewrite_dist_pins(
    text: str, rel: str, by_action: dict[str, dict[str, str]]
) -> tuple[str, list[str]]:
    """Replace cargo-dist action commits with canonical pins from action-pins.toml."""
    errors: list[str] = []
    out_lines: list[str] = []
    in_pins = False
    for line_no, line in enumerate(text.splitlines(), start=1):
        out_lines.append(line)
        stripped = line.strip()
        if stripped.startswith("["):
            in_pins = stripped.split("#", 1)[0].strip() == DIST_PINS_HEADER
            continue
        if not in_pins or not stripped or stripped.startswith("#"):
            continue
        match = DIST_PIN_RE.match(line)
        if match is None:
            errors.append(f"{rel}:{line_no}: invalid action commit {stripped!r}")
            continue
        prefix, action = match.groups()
        pin = by_action.get(action)
        if pin is None:
            errors.append(
                f"{rel}:{line_no}: external action {action!r} is missing from action-pins.toml"
            )
            continue
        out_lines[-1] = f'{prefix}"{pin["sha"]} # ratchet:{action}@{pin["ref"]}"'
    rendered = "\n".join(out_lines) + ("\n" if text.endswith("\n") else "")
    return rendered, errors


def pinned_assets(root: Path) -> list[Path]:
    """List the module assets that can contain literal action pins."""
    return sorted(
        path
        for path in (root / "modules").glob("*/assets/**/*")
        if path.is_file() and path.suffix in ASSET_SUFFIXES
    )


def gh_aw_notices(root: Path, by_action: dict[str, dict[str, str]]) -> list[str]:
    """Report gh-aw pins that differ from action-pins.toml.

    These pins change only with the gh-aw compiler version.
    """
    notices: list[str] = []
    for path in sorted((root / "modules").glob("*/assets/*.md")):
        rel = path.relative_to(root).as_posix()
        for line_no, line in enumerate(path.read_text(encoding="utf-8").splitlines(), start=1):
            match = USES_LINE_RE.match(line)
            if not match:
                continue
            action, _, sha = match.group(2).partition("@")
            pin = by_action.get(action)
            if pin is None:
                continue
            ref_match = RATCHET_REF_RE.search(match.group(3))
            ref = ref_match.group(1) if ref_match else ""
            major = MAJOR_RE.match(ref)
            pin_major = MAJOR_RE.match(pin["ref"])
            majors_differ = major and pin_major and major.group(1) != pin_major.group(1)
            if sha != pin["sha"] or majors_differ:
                notices.append(
                    f"{rel}:{line_no}: {action} {sha[:12]} ({ref or 'no ref'}); "
                    f"action-pins.toml has {pin['sha'][:12]} ({pin['ref']})"
                )
    return notices


def print_gh_aw_notices(root: Path) -> None:
    """Print each gh-aw pin that differs from action-pins.toml."""
    _, by_action = load_pins(root / "action-pins.toml")
    for notice in gh_aw_notices(root, by_action):
        print(f"gh-aw (not updated): {notice}")


def sync_repository(root: Path, check_only: bool = False) -> list[str]:
    """Validate templates and sync or check the pins in all module assets.

    Installed files change only through an Acme upgrade.
    """
    by_placeholder, by_action = load_pins(root / "action-pins.toml")
    errors = check_templates(root, by_placeholder)

    for path in pinned_assets(root):
        rel = path.relative_to(root).as_posix()
        actual = path.read_text(encoding="utf-8")
        rewrite = rewrite_dist_pins if path.suffix == ".toml" else rewrite_workflow_pins
        expected, file_errors = rewrite(actual, rel, by_action)
        errors.extend(file_errors)
        if actual != expected:
            if check_only:
                errors.append(
                    f"{rel} out of sync with action-pins.toml. Run: python3 scripts/sync-action-pins.py"
                )
            else:
                path.write_text(expected, encoding="utf-8")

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

    print_gh_aw_notices(root)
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
