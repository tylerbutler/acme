# Simpler Changie release intent

**Status: proposed for owner review.** On merge, this spec replaces the
conflicting Changie requirements in [spec 0026](0026-release-intent-module.md),
[spec 0034](0034-exact-tool-dependencies.md) and the tool-provisioning rules in
[spec 0020](0020-github-release-execution.md). Trellis does not change.

**Amendment (2026-12-30):** the owner approved [#450](https://github.com/tylerbutler/acme/issues/450),
which stops requiring a changelog entry for refactors, together with its implementation.

**Amendment (2026-12-31):** the owner approved recording PR numbers in changelog entries
with a small script owned by the module, together with its implementation.

Implementation issue: https://github.com/tylerbutler/acme/issues/450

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
   a failure too, with a fixed fallback message. Skip it for fork PRs.
4. Fail if `needs-entry` is true.

A PR needs an entry if it has a `feat`, `fix` or `security` commit, or a breaking change of
any type, such as `refactor!`. Other types, including `refactor`, do not need one, because
they do not change what a user sees. A PR can still add an entry. The module sets this list
and does not use the action's default. It is not configurable.

The workflow does not install mise or load project tools. This removes the need
to read a trusted copy of the mise config from the PR base.

`changie-check` neutralizes HTML and mentions in the preview. Other Markdown
renders. This replaces the rule in spec 0026 that escapes all Markdown.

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
runner, PR title template, release label and fork behavior. The checks inside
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
   comment if `changie-check` fails. It does not comment on fork PRs.
5. With cargo-dist, a failed preparation check stops the job before it creates
   the App token, and a failed post-batch command stops it before the PR update.
   Without cargo-dist, no Acme or mise step is rendered.
6. Sync removes an unedited `prepare-release.py` and stops on an edited one.
7. Trellis outputs and disabled-module outputs do not change.
8. Config with `runs_on = "ubuntu-22.04"` fails validation.
9. The rendered changelog check passes `feat,fix,security` as the types that need an entry.

## Non-goals

Changes to `release.py`, release publication, Trellis, or other uses of Python.
Workflow activation and target adoption need separate approval.
