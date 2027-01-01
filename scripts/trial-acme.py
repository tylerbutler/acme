#!/usr/bin/env python3
"""Open an adoption PR for a dev build of origin/main."""

import json
import os
from pathlib import Path
import platform
import re
import shutil
import subprocess
import sys
import tarfile
import tempfile
import tomllib


ARCHIVE = "acme-x86_64-unknown-linux-gnu"
TOOLS = ("git", "gh", "mise", "cargo", "actionlint")
DEV_TAG = re.compile(r"v[0-9]+\.[0-9]+\.[0-9]+-dev\.(?:(?:0|[1-9][0-9]*)\.)?g[0-9a-f]{7,40}")
STABLE_TAG = re.compile(r"v(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)")


class TrialError(RuntimeError):
    pass


def run(*args, cwd, env=None):
    result = subprocess.run([str(arg) for arg in args], cwd=cwd, env=env,
                            stdout=subprocess.PIPE, text=True)
    if result.returncode:
        if result.stdout:
            print(result.stdout, file=sys.stderr)
        raise TrialError(f"command failed ({result.returncode}): {' '.join(map(str, args))}")
    return result.stdout.strip()


def check_tools(root):
    if (platform.system(), platform.machine()) != ("Linux", "x86_64"):
        raise TrialError("dev builds need a Linux x86_64 host, because CI runs this binary")
    missing = [tool for tool in TOOLS if shutil.which(tool) is None]
    if missing:
        raise TrialError(f"missing tools: {', '.join(missing)}")
    try:
        run("gh", "aw", "version", cwd=root)
    except TrialError as error:
        raise TrialError(f"the gh-aw extension is missing or broken: {error}") from error


def dev_version(base, count, commit):
    # The "g" keeps an all-digit commit with a leading zero valid as SemVer.
    return f"{base.removeprefix('v')}-dev.{count}.g{commit}"


def commits_since_release(work, env):
    tags = run("git", "tag", "--merged", "origin/main", cwd=work, env=env).splitlines()
    stable = [tag for tag in tags if STABLE_TAG.fullmatch(tag)]
    if not stable:
        raise TrialError("no stable release tag found on main")
    latest = max(stable, key=lambda tag: tuple(map(int, STABLE_TAG.fullmatch(tag).groups())))
    count = run("git", "rev-list", "--count", f"{latest}..origin/main", cwd=work, env=env)
    if not count.isascii() or not count.isdecimal():
        raise TrialError("git returned an invalid dev commit count")
    return int(count)


def set_table_version(text, table, version):
    """Replace the version in one TOML table and keep all other bytes."""
    pattern = re.compile(rf'(^\[{table}\]\n(?:(?!\[).*\n)*?version = ")[^"\n]*(")', re.MULTILINE)
    updated, count = pattern.subn(rf"\g<1>{version}\g<2>", text, count=1)
    if not count:
        raise TrialError(f"no version found in [{table}]")
    return updated


def pin_version(text, version):
    return set_table_version(text, "acme", version)


def pinned_version(text):
    return tomllib.loads(text)["acme"]["version"]


def stale_tags(releases, keep):
    return [
        release["tagName"] for release in releases
        if release["isPrerelease"] and DEV_TAG.fullmatch(release["tagName"])
        and release["tagName"] not in keep
    ]


def next_version(work, env):
    # Changie rejects "auto" when there are no unreleased fragments.
    fragments = [path for path in (work / ".changes/unreleased").iterdir()
                 if path.name != ".gitkeep"]
    part = "auto" if fragments else "patch"
    return run("mise", "exec", "--", "changie", "next", part, cwd=work, env=env)


def build(root, work, version, env):
    """Commit the dev version, build it, and return the binary and the commit."""
    manifest = work / "Cargo.toml"
    manifest.write_text(set_table_version(manifest.read_text(), "package", version))
    run("cargo", "update", "--workspace", cwd=work, env=env)
    run("git", "add", "Cargo.toml", "Cargo.lock", cwd=work, env=env)
    run("git", "commit", "-m", f"chore: build acme v{version}", cwd=work, env=env)
    commit = run("git", "rev-parse", "HEAD", cwd=work, env=env)
    target = root / "target/trial"
    run("cargo", "build", "--locked", "--release", "--bin", "acme", cwd=work,
        env=env | {"CARGO_TARGET_DIR": str(target)})
    binary = target / "release/acme"
    actual = run(binary, "--version", cwd=work, env=env)
    if actual != f"acme {version}":
        raise TrialError(f"expected acme {version}, found {actual!r}")
    return binary, commit


def adopt(work, compiled, binary, version, title, env):
    """Commit the synced factory on top of origin/main."""
    run("git", "switch", "--quiet", "--detach", "origin/main", cwd=work, env=env)
    config = work / "factory/factory.toml"
    config.write_text(pin_version(config.read_text(), version))
    run(binary, "compile", "--output", compiled, cwd=work, env=env)
    run(binary, "sync", "--compiled-inputs", compiled, cwd=work, env=env)
    run(binary, "sync", "--check", "--compiled-inputs", compiled, cwd=work, env=env)
    run("git", "add", "-A", cwd=work, env=env)
    run("git", "commit", "-m", title, "-m", "Trial a dev build of main in this repository.",
        cwd=work, env=env)
    # This check compares protected files with HEAD, so it must follow the commit.
    run(binary, "prepare-release", "--check", cwd=work, env=env)


def publish(work, archive, binary, tag, build_commit, main_commit, env):
    """Publish the prerelease and return all releases that existed before it."""
    with tarfile.open(archive, "w:xz") as output:
        output.add(binary, f"{ARCHIVE}/acme")
        for name in ("LICENSE-MIT", "LICENSE-APACHE"):
            output.add(work / name, f"{ARCHIVE}/{name}")
    releases = json.loads(run("gh", "release", "list", "--limit", "100",
                              "--json", "tagName,isPrerelease,isDraft", cwd=work, env=env))
    # A previous run can stop after either step. Reuse what it published.
    if not run("git", "ls-remote", "--tags", "origin", f"refs/tags/{tag}", cwd=work, env=env):
        run("git", "push", "origin", f"{build_commit}:refs/tags/{tag}", cwd=work, env=env)
    existing = next((release for release in releases if release["tagName"] == tag), None)
    if existing and existing["isDraft"]:
        # An interrupted upload leaves a draft, which mise cannot install.
        run("gh", "release", "delete", tag, "--yes", cwd=work, env=env)
        existing = None
    if existing is None:
        run("gh", "release", "create", tag, archive, "--verify-tag", "--prerelease",
            "--latest=false", "--title", tag,
            "--notes", f"Test build of {main_commit}. Not a release.", cwd=work, env=env)
    return releases


def clean_up(work, releases, keep, env):
    # A different trial can merge during the build. Read the pin of main again.
    try:
        run("git", "fetch", "origin", "main", cwd=work, env=env)
        pin = pinned_version(run("git", "show", "origin/main:factory/factory.toml",
                                 cwd=work, env=env))
    except TrialError as error:
        print(f"warning: kept older dev prereleases: {error}", file=sys.stderr)
        return
    keep = keep | {f"v{pin}"}
    for tag in stale_tags(releases, keep):
        try:
            run("gh", "release", "delete", tag, "--yes", "--cleanup-tag", cwd=work, env=env)
        except TrialError as error:
            print(f"warning: could not delete {tag}: {error}", file=sys.stderr)
    # A run that stops between the tag push and the release leaves only a tag.
    released = {release["tagName"] for release in releases}
    try:
        refs = run("git", "ls-remote", "--tags", "origin", "refs/tags/v*-dev.*",
                   cwd=work, env=env)
        for ref in refs.splitlines():
            tag = ref.split("\t")[1].removeprefix("refs/tags/")
            if DEV_TAG.fullmatch(tag) and tag not in released | keep:
                run("git", "push", "origin", "--delete", f"refs/tags/{tag}", cwd=work, env=env)
    except TrialError as error:
        print(f"warning: could not delete unused dev tags: {error}", file=sys.stderr)


def trial(root):
    check_tools(root)
    with tempfile.TemporaryDirectory(prefix="acme-trial-") as temporary:
        work = Path(temporary) / "checkout"
        # Mise rejects config files in a new directory unless the caller trusts it.
        env = os.environ | {"MISE_TRUSTED_CONFIG_PATHS": str(work)}
        shallow = run("git", "rev-parse", "--is-shallow-repository", cwd=root)
        run("git", "fetch", *(["--unshallow"] if shallow == "true" else []),
            "--tags", "origin", "main", cwd=root)
        try:
            run("git", "worktree", "add", "--detach", work, "origin/main", cwd=root)
            main_commit = run("git", "rev-parse", "HEAD", cwd=work, env=env)
            short = run("git", "rev-parse", "--short=7", "HEAD", cwd=work, env=env)
            version = dev_version(next_version(work, env), commits_since_release(work, env), short)
            tag, branch = f"v{version}", f"chore/adopt-acme-v{version}"
            title = f"chore(factory): adopt acme v{version}"
            current = pinned_version((work / "factory/factory.toml").read_text())
            if current == version:
                raise TrialError(f"main already pins acme {version}")
            if run("git", "ls-remote", "--heads", "origin", f"refs/heads/{branch}",
                   cwd=work, env=env):
                raise TrialError(f"branch {branch} already exists; use its PR, "
                                 "open one from it, or delete the branch")

            print(f"building acme {version}", file=sys.stderr)
            binary, build_commit = build(root, work, version, env)
            print("compiling workflows and syncing", file=sys.stderr)
            adopt(work, Path(temporary) / "compiled", binary, version, title, env)
            print(f"publishing prerelease {tag}", file=sys.stderr)
            releases = publish(work, Path(temporary) / f"{ARCHIVE}.tar.xz", binary, tag,
                               build_commit, main_commit, env)
            run("git", "push", "origin", f"HEAD:refs/heads/{branch}", cwd=work, env=env)
            body = (
                f"Trial Acme from {main_commit} in this repository. "
                f"`{version}` is a test build, not a release.\n\n"
                "To end the trial, revert this PR or adopt the next release.\n"
            )
            url = run("gh", "pr", "create", "--draft", "--base", "main", "--head", branch,
                      "--title", title, "--body", body, cwd=work, env=env)
            clean_up(work, releases, {tag, f"v{current}"}, env)
            return url
        finally:
            if work.exists():
                try:
                    run("git", "worktree", "remove", "--force", work, cwd=root)
                except TrialError as error:
                    # Do not replace the PR URL or the original error.
                    print(f"warning: could not remove the worktree: {error}", file=sys.stderr)


def main():
    try:
        print(trial(Path(__file__).resolve().parents[1]))
    except (TrialError, OSError) as error:
        print(f"Trial failed: {error}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
