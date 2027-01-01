#!/usr/bin/env python3
"""Resolve latest GitHub Actions SHAs for action-pins.toml via an ephemeral ratchet workflow."""

import argparse
import importlib.util
import re
import subprocess
import sys
import tempfile
import tomllib
from pathlib import Path

_SYNC_SPEC = importlib.util.spec_from_file_location(
    "sync_action_pins", Path(__file__).parent / "sync-action-pins.py"
)
assert _SYNC_SPEC is not None and _SYNC_SPEC.loader is not None
_SYNC = importlib.util.module_from_spec(_SYNC_SPEC)
_SYNC_SPEC.loader.exec_module(_SYNC)

EXACT_SEMVER_RE = re.compile(r"^v(\d+)\.(\d+)\.(\d+)$")
MAJOR_TAG_RE = re.compile(r"^v(\d+)$")
RATCHET_USES_RE = re.compile(
    r"uses:\s+([^@\s]+)@([0-9a-f]{40})\s+#\s*ratchet:([^@\s]+)@(\S+)"
)
TABLE_HEADER_RE = re.compile(r"^\[pins\.([a-z0-9_]+)\]\s*$")


def build_ephemeral_workflow(pins: dict[str, dict[str, str]]) -> str:
    """Create a valid workflow YAML listing every pin for ratchet update."""
    step_lines = []
    reusable_jobs = []
    for key, pin in pins.items():
        rendered = f"{pin['action']}@{pin['sha']} # ratchet:{pin['action']}@{pin['ref']}"
        if "/.github/workflows/" in pin["action"]:
            reusable_jobs.append(f"  reusable_{key}:\n    uses: {rendered}\n")
        else:
            step_lines.append(f"      - uses: {rendered}\n")

    lines = [
        "name: ephemeral-action-pins\n",
        "on: workflow_dispatch\n",
        "jobs:\n",
    ]
    if step_lines:
        lines.extend(
            [
                "  step_pins:\n",
                "    runs-on: ubuntu-latest\n",
                "    steps:\n",
                *step_lines,
            ]
        )
    lines.extend(reusable_jobs)
    return "".join(lines)


def parse_ephemeral_workflow(text: str) -> dict[str, tuple[str, str]]:
    """Extract (sha, ref) per action from a ratchet-updated workflow."""
    resolved: dict[str, tuple[str, str]] = {}
    for line in text.splitlines():
        match = RATCHET_USES_RE.search(line)
        if not match:
            continue
        action, sha, ratchet_action, ref = match.groups()
        if action != ratchet_action:
            raise ValueError(f"mismatched ratchet target {ratchet_action!r} for {action!r}")
        resolved[action] = (sha, ref)
    return resolved


def repo_from_action(action: str) -> str:
    """Return owner/repo from an action or reusable-workflow path."""
    parts = action.split("/")
    return f"{parts[0]}/{parts[1]}"


def latest_release_tag(repo: str) -> str | None:
    """Fetch the latest non-prerelease GitHub release tag via gh api."""
    result = subprocess.run(
        ["gh", "api", f"repos/{repo}/releases/latest", "--jq", ".tag_name"],
        capture_output=True,
        text=True,
        check=False,
    )
    if result.returncode != 0:
        return None
    tag = result.stdout.strip()
    return tag or None


def tag_exists(repo: str, tag: str) -> bool:
    """Return True when the repository publishes the given Git tag."""
    result = subprocess.run(
        ["gh", "api", f"repos/{repo}/git/ref/tags/{tag}"],
        capture_output=True,
        text=True,
        check=False,
    )
    return result.returncode == 0


def upgrade_release_refs(pins: dict[str, dict[str, str]]) -> dict[str, dict[str, str]]:
    """Advance semver and major tag refs when GitHub publishes a newer stable release."""
    updated = {key: dict(pin) for key, pin in pins.items()}
    release_cache: dict[str, str | None] = {}
    for pin in updated.values():
        ref = pin["ref"]
        exact = EXACT_SEMVER_RE.match(ref)
        major = MAJOR_TAG_RE.match(ref)
        if not exact and not major:
            continue
        repo = repo_from_action(pin["action"])
        if repo not in release_cache:
            release_cache[repo] = latest_release_tag(repo)
        latest = release_cache[repo]
        if not latest:
            continue
        latest_semver = EXACT_SEMVER_RE.match(latest)
        if not latest_semver:
            continue
        latest_tuple = tuple(int(part) for part in latest_semver.groups())
        if exact:
            current_tuple = tuple(int(part) for part in exact.groups())
            if latest_tuple > current_tuple:
                pin["ref"] = latest
        elif major:
            current_major = int(major.group(1))
            if latest_tuple[0] > current_major:
                candidate = f"v{latest_tuple[0]}"
                if tag_exists(repo, candidate):
                    pin["ref"] = candidate
    return updated


def run_ratchet_update(workflow_text: str) -> str:
    """Run ratchet update on an ephemeral workflow file and return the updated YAML."""
    with tempfile.TemporaryDirectory() as tmpdir:
        path = Path(tmpdir) / "pins.yml"
        path.write_text(workflow_text, encoding="utf-8")
        result = subprocess.run(
            ["ratchet", "update", "pins.yml"],
            cwd=tmpdir,
            capture_output=True,
            text=True,
            check=False,
        )
        if result.returncode != 0:
            details = (result.stderr or result.stdout).strip()
            raise RuntimeError(f"ratchet update failed: {details}")
        return path.read_text(encoding="utf-8")


def rewrite_pins_toml(text: str, updates: dict[str, tuple[str, str]]) -> str:
    """Update sha and ref values in action-pins.toml while keeping comments and layout."""
    out_lines: list[str] = []
    current_key: str | None = None
    for line in text.splitlines():
        header = TABLE_HEADER_RE.match(line)
        if header:
            current_key = header.group(1)
            out_lines.append(line)
            continue
        if current_key in updates:
            new_sha, new_ref = updates[current_key]
            if re.match(r'^sha\s*=\s*"[0-9a-f]{40}"\s*$', line):
                out_lines.append(f'sha = "{new_sha}"')
                continue
            if re.match(r'^ref\s*=\s*"[^"]+"\s*$', line):
                out_lines.append(f'ref = "{new_ref}"')
                continue
        out_lines.append(line)
    return "\n".join(out_lines) + ("\n" if text.endswith("\n") else "")


def load_keyed_pins(pins_path: Path) -> dict[str, dict[str, str]]:
    """Load validated pins keyed by their TOML table name."""
    by_placeholder, _ = _SYNC.load_pins(pins_path)
    return {pin["key"]: pin for pin in by_placeholder.values()}


def files_with_shas(root: Path, shas: set[str]) -> list[str]:
    """List the text files under tests/ that contain one of the SHAs."""
    matches: list[str] = []
    for path in sorted((root / "tests").rglob("*")):
        if not path.is_file():
            continue
        try:
            text = path.read_text(encoding="utf-8")
        except UnicodeDecodeError:
            continue
        if any(sha in text for sha in shas):
            matches.append(path.relative_to(root).as_posix())
    return matches


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(
        description="Update GitHub Actions pins in action-pins.toml using ratchet."
    )
    parser.add_argument(
        "--check",
        "--dry-run",
        dest="check_only",
        action="store_true",
        help="Report available pin updates without writing files.",
    )
    parser.add_argument(
        "--upgrade-releases",
        action="store_true",
        help="Check GitHub Releases via gh api for newer semver or major tags before running ratchet.",
    )
    args = parser.parse_args(argv)

    root = Path(__file__).parent.parent
    pins_path = root / "action-pins.toml"
    original_pins = load_keyed_pins(pins_path)
    candidate_pins = (
        upgrade_release_refs(original_pins) if args.upgrade_releases else original_pins
    )

    workflow = build_ephemeral_workflow(candidate_pins)
    updated_workflow = run_ratchet_update(workflow)
    resolved = parse_ephemeral_workflow(updated_workflow)

    updates: dict[str, tuple[str, str]] = {}
    for key, original in original_pins.items():
        new_sha, new_ref = resolved[original["action"]]
        if new_sha != original["sha"] or new_ref != original["ref"]:
            updates[key] = (new_sha, new_ref)

    if not updates:
        # Module assets can be stale when action-pins.toml is current.
        sync_errors = _SYNC.sync_repository(root, check_only=args.check_only)
        if sync_errors:
            for error in sync_errors:
                print(f"  - {error}")
            return 1
        print("All action pins are up to date")
        return 0

    for key, (new_sha, new_ref) in updates.items():
        old = original_pins[key]
        print(
            f"{old['action']}: {old['sha'][:12]} ({old['ref']}) -> {new_sha[:12]} ({new_ref})"
        )

    if args.check_only:
        return 1

    updated_toml = rewrite_pins_toml(pins_path.read_text(encoding="utf-8"), updates)
    # Validate rewritten TOML before syncing module assets.
    tomllib.loads(updated_toml)
    pins_path.write_text(updated_toml, encoding="utf-8")

    sync_errors = _SYNC.sync_repository(root, check_only=False)
    if sync_errors:
        for error in sync_errors:
            print(f"  - {error}", file=sys.stderr)
        return 1
    print("Updated action-pins.toml and synced module assets")
    _SYNC.print_gh_aw_notices(root)
    replaced = {
        original_pins[key]["sha"]
        for key, (new_sha, _) in updates.items()
        if new_sha != original_pins[key]["sha"]
    }
    stale_tests = files_with_shas(root, replaced)
    if stale_tests:
        print("Tests that contain replaced SHAs (review; gh-aw pins may be unchanged):")
        for rel in stale_tests:
            print(f"  - {rel}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
