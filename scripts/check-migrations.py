#!/usr/bin/env python3
"""Check new config records against the newest stable release."""

from pathlib import Path
import re
import subprocess
import sys
import tomllib


ROOT = Path(__file__).resolve().parents[1]
STABLE = re.compile(r"refs/tags/v(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)")
HISTORICAL = {
    "0.14.0-release-intent.toml": "0.14.0",
    "0.15.0-issue-coverage.toml": "0.15.0",
    "0.16.0-issue-schedule.toml": "0.16.0",
}


def git(root, *args):
    return subprocess.check_output(["git", *args], cwd=root, text=True).strip()


def check(root=ROOT):
    refs = git(root, "ls-remote", "--tags", "--refs", "origin").splitlines()
    stable = []
    for ref in refs:
        oid, name = ref.split()
        if match := STABLE.fullmatch(name):
            stable.append((tuple(map(int, match.groups())), oid, name))
    if not stable:
        raise ValueError("no stable release tags found on origin")
    version, oid, tag = max(stable)
    exists = subprocess.run(
        ["git", "cat-file", "-e", f"{oid}^{{commit}}"], cwd=root,
        stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
    )
    if exists.returncode:
        git(root, "fetch", "--no-tags", "--depth=1", "origin", tag)
    released = set(git(root, "ls-tree", "-r", "--name-only", oid, "--", "migrations").splitlines())
    expected = ".".join(map(str, version))
    for path in sorted((root / "migrations").glob("*.toml")):
        if path.relative_to(root).as_posix() in released:
            continue
        with path.open("rb") as source:
            record = tomllib.load(source)
        # Seed the specified history before the first release with upgrade records.
        if not released and HISTORICAL.get(path.name) == record.get("last_version"):
            continue
        if record.get("last_version") != expected:
            raise ValueError(
                f"{path.relative_to(root)}: new record last_version must be {expected}, "
                f"the newest stable release ({tag})"
            )
    print(f"New config upgrade records match the newest stable release, v{expected}.")


def main():
    try:
        check()
    except (OSError, ValueError, subprocess.CalledProcessError) as error:
        print(f"Config upgrade record check failed: {error}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
