# Simpler Changie release intent

**Status: proposed for owner review.** On merge, this spec replaces the
conflicting Changie requirements in [spec 0026](0026-release-intent-module.md),
[spec 0034](0034-exact-tool-dependencies.md) and the tool-provisioning rules in
[spec 0020](0020-github-release-execution.md). Trellis does not change.

**Amendment (2026-12-30):** the owner approved [#450](https://github.com/tylerbutler/acme/issues/450),
which stops requiring a changelog entry for refactors, together with its implementation.

**Amendment (2026-12-31):** the owner approved recording PR numbers in changelog entries
with a small script owned by the module, together with its implementation.

**Amendment (fork comments):** [Fork PR comments](#fork-pr-comments) replaces the rule that fork
PRs get no changelog comment.

Implementation issues: https://github.com/tylerbutler/acme/issues/450,
https://github.com/tylerbutler/acme/issues/480

## Goal

Generate Changie workflows that a person can read and review. Remove the inline
Python, the isolated Python install, the duplicate tool installs and the
source build of Acme.

## Design

### Tool versions

Each version has one source. `acme sync` writes it where it is needed.

| Tool | Source | Written to |
| --- | --- | --- |
| Changie | `modules/release-intent/module.toml` | root mise config, both workflows |
| cargo-dist | `modules/github-release-execution/module.toml` | root mise config, `dist-workspace.toml` |
| Acme | `[acme].version` in the factory config | root mise config, as `github:tylerbutler/acme` |

- Workflows use the rendered Changie version. They do not parse the mise config.
- `sync --check` and `doctor` find a mise pin that differs from its source.
- Manage the Acme pin when Changie release intent and cargo-dist are both
  enabled. Use the same ownership rules as the other mise pins.
- If the project does not use managed toolchain pins, require it to pin the
  same Acme version itself.
- Mise installs prebuilt Acme binaries from GitHub Releases, locally and in CI.
  This replaces the rule in spec 0026 that forbids a dependency on release
  assets. If a release has no usable binary, preparation fails.

### Changelog check

`.github/workflows/changelog-check.yml` has these steps:

1. Check out the PR head with full history and no persisted credentials.
2. Run `changie-check` with the rendered version.
3. Post its `comment` output with the sticky-comment action. Run this step after
   a failure too, with a fixed fallback message. For fork PRs, follow
   [Fork PR comments](#fork-pr-comments) instead.
4. Fail if `needs-entry` is true.

A PR needs an entry if it has a `feat`, `fix` or `security` commit, or a breaking change of
any type, such as `refactor!`. Other types, including `refactor`, do not need one, because
they do not change what a user sees. A PR can still add an entry. The module sets this list
and does not use the action's default. It is not configurable.

The workflow does not install mise or load project tools. This removes the need
to read a trusted copy of the mise config from the PR base.

`changie-check` neutralizes HTML and mentions in the preview. Other Markdown
renders. This replaces the rule in spec 0026 that escapes all Markdown.

### Fork PR comments

GitHub gives a `pull_request` run from a fork a read-only token, so that run cannot comment. A
second managed workflow posts the comment after the check finishes.

**In the `Changelog` run.** The comment text is the `comment` output. If there is no such output
for any reason, such as a failed checkout, it is the fixed fallback message. For every PR, the run
writes this text to the job summary. For a fork PR, it also uploads the text as `comment.md` with
`actions/upload-artifact`. The artifact is named `acme-changelog-comment-ATTEMPT`, where `ATTEMPT`
is the run attempt, and is kept for one day. Both steps run even after an earlier step fails, and
before the step that fails the job. A failed upload does not fail the job. The workflow
permissions do not change.

**In the commenting run.** `.github/workflows/changelog-comment.yml` runs on `workflow_run`
when a `Changelog` run completes. Its one job runs only if the completed run is for a
`pull_request` event, comes from a different repository and ended in `success`, `failure`,
`cancelled` or `timed_out`. The job:

1. Checks out the default branch, without persisted credentials.
2. Runs `.github/acme/post-changelog-comment.py`, a script that the module owns.

The job has `contents: read`, `actions: read` and `pull-requests: write`. It uses only
`GITHUB_TOKEN`. It never checks out, downloads or runs code from the PR.

**Trust.** A fork can change its own copy of the `Changelog` workflow. Everything in the
artifact is therefore untrusted, including text that `changie-check` normally makes safe.
Only the event and the GitHub API identify the PR.

The fork also controls some event fields, such as the branch name. The workflow never puts an
event field in a `run:` line with `${{ }}`. The script reads the fields from the event file or the
environment, and URL-encodes each value that it puts in an API request. It does not print fork
text to the log or the job summary, where Actions could read it as a command.

**Find the PR.** The script reads every page of the open PRs for the managed base branch. It
keeps those with the same head repository ID, head branch and head commit as the run. It does not
use GitHub's `head` filter, which finds nothing for a fork in the same organization. A PR whose
head repository was deleted does not match. It needs exactly one match.

Immediately before it writes, it reads the PR and the run again. It posts nothing if the PR is
closed, its head commit has changed or the run has a newer attempt. A newer commit normally has
its own run. GitHub starts none for a commit with `[skip ci]` or a PR with a merge conflict. The
comment then stays as it is until the next run.

**Read the text.** The script accepts one artifact with the name for the run's attempt and a
compressed size of 64 KiB or less. GitHub redirects the download to another host. The script
follows the redirect without the `Authorization` header. The archive must contain only the
regular file `comment.md`, which must be valid UTF-8 and 1 to 60,000 bytes when extracted. The
script reads that file in memory, with the same size limit, and extracts nothing to disk. It then
neutralizes HTML, mentions and character references with the same rules as `changie-check`. The
final comment, with the marker, must be 65,536 characters or fewer. Longer text is oversized. The
script never passes the text to a shell or uses it as script source.

**Write the comment.** The comment has a hidden marker. The script reads every page of the PR's
comments. It updates the comment with that marker that `github-actions[bot]` wrote, or adds one.

If there is no usable text, the script posts a fixed message instead: the changelog result is not
available, and the `Changelog` check has the details. This replaces a result from an earlier
commit, which can now be wrong.

The job has a concurrency group for the fork repository ID, head branch and head commit, without
`cancel-in-progress`. Put the group on the job, not the workflow. GitHub can drop a waiting job
when a newer one arrives. That is safe here, because both are for the same commit. Do not use one
group for the whole branch: a late run for an old commit could then drop the newest commit's run.

| Case | Result |
| --- | --- |
| Valid text and one matching PR | Add or update the comment |
| No match, more than one match, a closed PR, a changed head or a newer attempt | Post nothing and pass, with the reason in the job summary |
| Cancelled or timed-out run with no artifact | Post the fixed message and pass |
| Any other missing artifact, or an oversized or invalid one | Post the fixed message and fail, with the reason in the job summary |
| GitHub API error | Fail. A rerun is safe |

The commenting run is not a PR check, so its failure does not block the PR. GitHub shows it on the
latest commit of the default branch. A fork that changes its `Changelog` workflow can therefore
put a failed check there. Do not make this check required, and do not let other automation need
it to pass. `docs/adoption.md` must say so.

**Same-repository PRs** keep the sticky comment step and do not upload an artifact. The
commenting job skips them, so each PR gets one comment.

GitHub uses the `workflow_run` workflow on the default branch. Fork comments therefore start
only after the project merges the synced files.

### Owned files

For Changie, the module owns exactly these files:

- `.github/workflows/changelog-check.yml`
- `.github/workflows/changelog-comment.yml`
- `.github/workflows/release-intent.yml`
- `.github/acme/link-changelog-prs.py`
- `.github/acme/post-changelog-comment.py`

Doctor compares the exact bytes of each file, and checks each action pin in the three workflows.

### Release PR

`.github/workflows/release-intent.yml` has these steps:

1. Check out `main` with full history and no persisted credentials. The
   history shows which PR added each fragment.
2. With cargo-dist enabled, run mise setup once for the project's pinned tools,
   then run `acme prepare-release --check`.
3. Create the App token.
4. Run `.github/acme/link-changelog-prs.py`. It records the PR that added each fragment as
   the `PR` custom value, which the project can use in its `changeFormat`.
5. Run `changie-release`. Its post-batch command refreshes `Cargo.lock` as it
   does today. With cargo-dist enabled, it then runs `acme prepare-release`.

### Runners

Remove `ubuntu-22.04` from the accepted `runs_on` values. The Changie actions
need Python 3.11 or later, and that image defaults to Python 3.10. Config
validation rejects the value. The default stays `ubuntu-24.04`.

### CI

The `Installed release compatibility` step runs `acme prepare-release --check`
after a pinned mise setup step. If Acme does not own the CI workflow, the
project adds these steps.

### Removed

- `.github/acme/prepare-release.py`. Sync deletes it only if it is unedited.
- The isolated Python setup, trusted-config copy and pin comparison steps.
- The separate cargo-dist install.

## Unchanged

The `Changelog` job name, triggers, permissions, App token scope, default
runner, PR title template and release label. The checks inside
`acme prepare-release` also stay the same.

## Approaches considered

| Approach | Result |
| --- | --- |
| Rendered versions and mise-installed binaries | Chosen. Least code, and it uses the existing version sources. |
| Build Acme from source through mise | Rejected. It keeps independence from release assets but adds about a minute to each run. |
| Move the inline Python into script files | Rejected. It is easier to read, but keeps redundant checks. |

## Rollout

The `comment` output is available in `tylerbutler/actions` at
`a083de136dd121b00464e64e0ae745ed87ae9289`
([#74](https://github.com/tylerbutler/actions/pull/74)).

1. Implement this spec in one PR, with the `changie-check` pin updated to that
   commit or later.
2. Release Acme.
3. Each project adopts the release with `acme sync`. The sync adds the Acme pin
   and updates the workflows together.

## Acceptance

1. Neither rendered workflow contains inline Python. Both pass actionlint.
2. A change to the Changie version in the module manifest changes the mise pin
   and both workflows, with no other version edit.
3. Sync adds, updates and releases the Acme mise pin, and keeps unrelated bytes.
   An unmanaged project with a different Acme pin fails before any write.
4. The changelog check posts its comment before it fails. It posts a fallback
   comment if `changie-check` fails.
5. With cargo-dist, a failed preparation check stops the job before it creates
   the App token, and a failed post-batch command stops it before the PR update.
   Without cargo-dist, no Acme or mise step is rendered.
6. Sync removes an unedited `prepare-release.py` and stops on an edited one.
7. Trellis outputs and disabled-module outputs do not change.
8. Config with `runs_on = "ubuntu-22.04"` fails validation.
9. The rendered changelog check passes `feat,fix,security` as the types that need an entry.
10. A fork PR gets the preview comment, or the missing-entry comment while `Changelog` still
    fails. A later push or a rerun updates the same comment, even if the PR has more than 100
    other comments. A failed upload does not fail `Changelog`.
11. A fork cannot make the commenting run post on another PR, mention a person or run PR code.
    Tests use fake API data for:
    - each row of the result table, and a failure before `changie-check`;
    - a fork in the same organization, and a second PR from the same branch to another base;
    - a run with two attempts, and runs for different commits that finish out of order;
    - a branch name with shell and URL characters;
    - an archive with an extra, linked or oversized file, and text that is too long only after it
      is neutralized;
    - a download that redirects to another host, which must not receive the token.
12. A same-repository PR gets exactly one changelog comment. Every PR has the result in the job
    summary.
13. Sync adds the commenting workflow and script for Changie, and removes unedited copies when
    the module is disabled or uses Trellis. Actionlint passes on the workflow. Doctor fails if
    either file is edited or missing, or an action pin in the workflow changed.

## Delivery of fork comments

Fork PR comments are one task. It updates `README.md` and `docs/adoption.md`, and adds a changelog
entry. Local tests cannot prove the full path, because GitHub needs the workflow on a project's
default branch. The implementation PR states that gap.

## Non-goals

Using `pull_request_target`, using the App token for comments, or controlling what a fork author
writes in the comment on their own PR.

Changes to `release.py`, release publication, Trellis, or other uses of Python.
Workflow activation and target adoption need separate approval.
