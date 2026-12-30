# Trial Unreleased Acme Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** `just trial` puts unreleased Acme on this repository through an ordinary-looking upgrade PR.

**Architecture:** One standard-library Python script holds small pure helpers and a linear `trial()` flow. Every external command goes through one `run()` function, which tests replace. All local work succeeds before anything is published.

**Tech Stack:** Python 3 standard library, `unittest`, `just`, `git`, `gh`, `mise`, `cargo`.

**Spec:** [Trial unreleased Acme](../specs/2026-12-30-trial-unreleased-acme-design.md)

## Global Constraints

- Version: `<base>-dev.g<short commit>`; tag: `v<version>`.
- Branch: `chore/adopt-acme-v<version>`; commit and PR title: `chore(factory): adopt acme v<version>`.
- Archive: `acme-x86_64-unknown-linux-gnu.tar.xz`, containing `acme-x86_64-unknown-linux-gnu/{acme,LICENSE-MIT,LICENSE-APACHE}`.
- Do not change `src/`, `modules/`, or installed managed files.
- Follow `.claude/rules/code-comments.md` for comments and docstrings.
- Implementation and tests must not publish: never run `just trial` without the owner's request.

## Review Focus

1. A real release or unrelated prerelease appears in the list: cleanup must never select it.
2. Compile, sync or the baseline check fails: nothing is pushed or published.
3. A run stops after pushing the tag: a second run finishes instead of failing on the tag.
4. No unreleased fragments exist just after a release: the base is the next patch version.
5. `main` already pins this commit's dev version, or its branch exists: stop with a clear message before building.

---

### Task 1: The trial script

**Files:**
- Create: `scripts/trial-acme.py`
- Test: `tests/test_trial_acme.py`

**Interfaces:**
- `class TrialError(RuntimeError)`
- `run(*args: str, cwd: Path, env: dict | None = None) -> str`: runs a command, returns stripped stdout, lets stderr through, raises `TrialError` naming the command on failure.
- `dev_version(base: str, commit: str) -> str`
- `pin_version(text: str, version: str) -> str`
- `stale_tags(releases: list[dict], keep: set[str]) -> list[str]`
- `trial(root: Path) -> str`: returns the PR URL.
- `main() -> int`: prints `Trial failed: <error>` to stderr and returns 1 on `TrialError`.

- [ ] **Step 1: Write failing helper tests.** Load the script with `importlib.util`, as its name has a hyphen.

```python
def test_dev_version(self):
    self.assertEqual(trial.dev_version("v0.18.0", "0328669"), "0.18.0-dev.g0328669")

def test_pin_changes_only_the_root_version(self):
    text = '[acme]\nschema_version = 2\nversion = "0.17.0" # pin\n[other]\nversion = "0.17.0"\n'
    self.assertEqual(trial.pin_version(text, "0.18.0-dev.gabc1234"),
        '[acme]\nschema_version = 2\nversion = "0.18.0-dev.gabc1234" # pin\n[other]\nversion = "0.17.0"\n')

def test_pin_requires_a_root_version(self):
    with self.assertRaises(trial.TrialError):
        trial.pin_version('[acme]\nschema_version = 2\n', "0.18.0-dev.gabc1234")

def test_stale_tags_never_select_other_releases(self):
    def release(tag, pre=True): return {"tagName": tag, "isPrerelease": pre}
    releases = [release("v0.17.0", False), release("v0.18.0-rc.1"),
                release("v0.18.0-dev.gaaaaaaa", False), release("v0.18.0-dev.gbbbbbbb"),
                release("v0.18.0-dev.gccccccc"), release("v0.18.0-dev.gddddddd")]
    self.assertEqual(trial.stale_tags(releases, {"v0.18.0-dev.gccccccc", "v0.18.0-dev.gddddddd"}),
                     ["v0.18.0-dev.gbbbbbbb"])
```

- [ ] **Step 2: Run** `python3 -m unittest discover -s tests -p 'test_trial_acme.py'`. Expected: error, script not found.
- [ ] **Step 3: Implement the helpers.** Dev tags match `v\d+\.\d+\.\d+-dev\.g[0-9a-f]{7,40}` in full. Rerun; expected: 4 tests pass.
- [ ] **Step 4: Write failing flow tests.** Replace `trial.run` with a fake that records commands, returns scripted output, and can fail a named command. It creates the temporary worktree's `Cargo.toml`, `factory/factory.toml`, licenses and built binary when `git worktree add` runs. Tests and assertions:
  - `test_publishes_only_after_local_checks`: `prepare-release --check` comes before the tag push, then `gh release create`, branch push, `gh pr create`, `gh release delete`, in that order.
  - `test_local_failure_publishes_nothing`: for each of `compile`, `sync` and `prepare-release` failing, `TrialError` is raised; no `git push` or `gh release`/`gh pr` write is recorded; `git worktree remove` is.
  - `test_existing_tag_and_release_are_reused`: with the remote tag present there is no tag push; with the release also present there is no `gh release create`; the PR is still opened.
  - `test_no_fragments_uses_next_patch`: with only `.gitkeep` in `.changes/unreleased`, `changie next patch` runs and `changie next auto` does not.
  - `test_stops_before_build_when_already_tried`: a matching pin on `main`, or an existing remote branch, raises `TrialError` and records no `cargo` command.
  - `test_cleanup_keeps_new_and_main_pins`: neither tag is deleted; an older dev tag is, with `--yes --cleanup-tag`.
- [ ] **Step 5: Run the file again.** Expected: flow tests fail because `trial` is missing.
- [ ] **Step 6: Implement `trial(root)`** in this order:
  1. Require Linux x86_64 and `git`, `gh`, `mise`, `cargo`, `actionlint` on `PATH`; name any that is missing.
  2. `git fetch origin main`; `git worktree add --detach <tmp> origin/main`. Remove it in `finally` with `git worktree remove --force`.
  3. Get the base with `mise exec -- changie next auto|patch` and the commit with `git rev-parse --short=7 HEAD`. Set `MISE_TRUSTED_CONFIG_PATHS` to the worktree for `mise` calls. Run the two "already tried" checks; use `git ls-remote --heads`.
  4. Set the `[package]` version in `Cargo.toml`, run `cargo update --workspace`, and commit both files as `chore: build acme v<version>`. Record that commit.
  5. `cargo build --locked --release --bin acme` with `CARGO_TARGET_DIR=<root>/target/trial`. Require `acme <version>` from `--version`.
  6. `git switch --detach origin/main`. Pin `factory/factory.toml`; run the dev binary's `compile --output <second tmp>`, `sync --compiled-inputs`, then `sync --check --compiled-inputs`. Run `git add -A`, commit with the adoption title, and run `prepare-release --check`, which compares against `HEAD`.
  7. Create the archive with `tarfile`. If `git ls-remote --tags` lacks the tag, push `<build commit>:refs/tags/<tag>`. If `gh release list --limit 100 --json tagName,isPrerelease` lacks it, run `gh release create <tag> <archive> --verify-tag --prerelease --latest=false --title <tag> --notes "Test build of <full main commit>. Not a release."`
  8. Push `HEAD:refs/heads/<branch>`; run `gh pr create --draft --base main --head <branch>` with the title and a body that names the source commit, says it is a test build, and says to revert the PR or adopt the next release to end the trial.
  9. Delete `stale_tags(...)`. A cleanup failure prints a warning and still returns the PR URL.
- [ ] **Step 7: Run the file again.** Expected: all tests pass.
- [ ] **Step 8: Commit** `feat(factory): add a trial script for unreleased acme`, with a brief body.

### Task 2: Recipe and rules

**Files:**
- Modify: `justfile`, `AGENTS.md` ("Build authorization", "Engineering rules", "Commands"), `CONTRIBUTING.md`

**Interfaces:**
- Consumes: `python3 scripts/trial-acme.py`, no arguments.

- [ ] **Step 1: Add the recipe** after `check-installed-factory`:

```just
# Publishes a dev prerelease of origin/main and opens its adoption PR. Owner request only.
trial:
    python3 scripts/trial-acme.py
```

- [ ] **Step 2: Edit `AGENTS.md`.** List `just trial` under Commands with the owner-only note. After "Keep installed assets on the approved version until that upgrade.", add:

```markdown
The only exception is a trial: `just trial` opens a PR that pins a dev build of
`main`, such as `0.18.0-dev.g328f669`, to test it here. It publishes a GitHub
prerelease and deletes older dev prereleases. An agent may run it only when the
owner asks for that run. The owner merges the PR.
```

  In "Build authorization", after the paragraph that lists separate operations, add: `An owner request to run just trial covers its dev prerelease, cleanup and PR, not the merge.` with code formatting on the command.
- [ ] **Step 3: Add "Trial unreleased changes" to `CONTRIBUTING.md`** after "Making changes": what the command does; how to add a new module on the PR branch (`mise install`, edit config, `mise exec -- acme compile --output DIR`, then `mise exec -- acme sync --compiled-inputs DIR`); how to end a trial; and that CI reruns fail for deleted dev builds.
- [ ] **Step 4: Verify.** Run `just --show trial`; expected: the recipe. Run the parts of `just check` as parallel jobs, keeping Cargo commands in one sequential job because they share a build lock. Expected: all pass.
- [ ] **Step 5: Commit** `docs(factory): allow owner-requested acme trials`, with a brief body.

## After the merge

The first owner-requested `just trial` is the live test. Confirm that the PR's
`CI` job installs the dev version through `mise`. If it does not, close the PR
and delete the prerelease and its tag.
