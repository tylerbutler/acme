# Contributing

Read `AGENTS.md` and the applicable spec before making a change. Keep each PR
small and limited to one goal. Run `just check` before opening the PR.

## Local development prerequisites

Install these tools before you start:

- Git.
- Rust via rustup. `rust-toolchain.toml` pins Rust `1.85` and the `rustfmt`,
  `clippy`, and `llvm-tools-preview` components. rustup uses this toolchain
  when you run Rust commands in the repository.
- Python 3.
- Node.js, for the offline Actions failure-reporter tests.
- just, to run the recipes in `justfile`.

Clone the repository and run the local checks:

```sh
git clone https://github.com/tylerbutler/acme.git
cd acme
just check
```

`just check` runs release-snapshot freshness, installed-release compatibility,
formatting, Clippy, config consistency, and Rust and Python tests. These
checks do not require a PAT, repository secrets, or Copilot access.

`just check-installed-factory` runs `prepare-release --check` with the exact
released Acme pinned in `factory/factory.toml`, not the binary built from this
checkout. It reads the unchanged checkout and does not run cargo-dist or update
records. The first run needs network access to install the pinned Rust channel
and Acme tag. Tools are cached outside the checkout under
`$XDG_CACHE_HOME/acme/release-preparation/` (or `~/.cache/acme/release-preparation/`).
A failed installation or incompatible config fails the check; there is no
source-build fallback. This checker accepts installed schema-0, schema-1
and schema-2 pins. Generated CI and Changie release-intent workflows instead
use a pinned mise setup and run the approved prebuilt Acme binary.
Installed workflows gain changes only through a later released-version factory
upgrade; never migrate installed config or ownership hashes in a source fix.

Release preparation sets `RUSTUP_TOOLCHAIN` to the validated Rust channel for
the preflight and exports it to later GitHub steps after the preflight succeeds.
This keeps Cargo, including child commands, on the provisioned toolchain without
implicitly installing development components from `rust-toolchain.toml`. Local
checks do not change the calling shell's toolchain selection.

The installed factory can pin an older cargo-dist than the bundled release
module. To run the optional real-generator checks with the bundled version:

```sh
mise exec cargo-dist@0.34.0 -- cargo test --locked --test release -- --ignored
mise exec cargo-dist@0.34.0 -- python3 -m unittest discover -s tests -p test_release_execution.py
```

`just check-release-snapshot` compares this checkout's cargo-dist inputs and
outputs with `factory/external-files.json`, using the installed release
helper's verifier. It needs no cargo-dist installation and never refreshes
the record. A matching snapshot does not prove generator consistency; the
separate release integration workflow checks generation and a non-publishing
plan. After a dependency or packaging change, follow the
[validated snapshot refresh](docs/adoption.md#publish-github-releases)
before committing the reviewed record.

The project uses Cargo's default build parallelism. Set `CARGO_BUILD_JOBS=-1`
locally to limit parallel builds. Acme v0.9.0 also accepts the
[supported Cargo settings](docs/specs/0014-rust-library-preset.md#bounded-cargo-config)
in a project-owned `.cargo/config.toml`.

GitHub CLI with the gh-aw extension pinned to `v1.4.8` and actionlint are
needed only to recompile agent workflows with `just workflows`, not for
`just check`. See [Recompile workflow fixtures](docs/bootstrap.md#recompile-workflow-fixtures)
for the existing setup commands.

CI also runs `just prove-compilation`, which needs both tools. If you change
`modules/issue-management/assets/issue-management.md`, refresh the stored lock and
review its diff:

```sh
ACME_UPDATE_SOURCE_FIXTURES=1 just prove-compilation
```

## Reviewing render snapshots

`cargo test --locked --test render` checks the sorted inventory and the exact
bytes of every default output. Configuration variants snapshot only the files
they change. The independent fixture and repeat-render checks still apply.

To review intentional changes, install the optional `cargo-insta` CLI and
run the render tests in review mode:

```sh
cargo install cargo-insta --locked
cargo insta test --test render --review
```

In `tests/snapshots/`, the inventory is a text snapshot. Each rendered file
has `.snap` metadata and a `.snap.txt` payload. Insta treats the payload as
binary to preserve line endings and trailing whitespace. Compare pending
`.snap.new.txt` files with their `.snap.txt` counterparts before accepting
them. Commit the reviewed changes, not pending files. For removed outputs,
also remove the obsolete snapshot pair. CI checks snapshots without updating
them. Never update installed assets to make a snapshot pass.

## Making changes

Config contract changes must include a TOML record in `migrations/`. This
includes removed, renamed or newly required settings, narrower accepted values,
and behavior changes for existing config. See [spec 0038](docs/specs/0038-config-upgrades.md)
for the operations and record order. Use `ask` only for a setting that validation
requires, and `notice` for behavior changes or optional settings.

Run `just check-migrations` before handoff. It reads stable tags from `origin`
and fetches the newest tag if needed; dev tags do not count. A record absent
from that release must name it in `last_version`. The three named historical
records seed the initial 0.14–0.16 upgrade history before records first ship.
Do not reuse removed or renamed settings, or replaced values, within a release
cycle. Change released records only to fix a defect.

Use Conventional Commits. `commit-types.json` defines the supported types.
After changing it, run `just generate-configs`. Do not edit
`.commitlintrc.json` directly.

Fix this repository's factory in two steps:

1. Change and test the bundled module sources. Leave installed managed assets,
   the factory pin and ownership record unchanged.
2. After publication, apply the fix through a separate upgrade to that released
   Acme version. Follow [Upgrading Acme's factory](docs/bootstrap.md#upgrading-acmes-factory)
   and review rendered output before adoption.

Do not copy bundled fixes into installed assets or edit ownership hashes to
accept them. `just check` runs a read-only ownership check in the Rust suite;
missing or modified installed assets fail before merge.
Do not enable an agent workflow or create a secret as part of an unrelated PR.

The repository owner approves a build by adding `ready-for-agent`, which runs
the gated Build-cloud workflow, or by assigning Copilot to the issue directly.
Direct assignment skips the workflow's spec check. Human
merge of a spec or spec amendment also authorizes the bounded tasks that it
defines, as [merged specs](AGENTS.md#merged-specs) describes; any agent may then start a covered `task` issue through the
merged-spec route. Each route approves a build, not a merge. See
[Build routes](AGENTS.md#build-routes).

Keep issues short: a brief goal, three to five acceptance scenarios and
issue-specific non-goals. Do not repeat the standing rules in `AGENTS.md`.
See [Writing issues](AGENTS.md#writing-issues).

## Action pins

`action-pins.toml` defines the GitHub Actions pins for the bundled modules.
Run `just update-action-pins` to resolve new SHAs with ratchet and sync the
module assets. The command needs `ratchet` on `PATH`.

- `--check` lists the available updates and writes nothing. It exits with 1 when
  updates are available.
- `--upgrade-releases` also moves to newer release tags, including new major
  versions. It needs an authenticated `gh` CLI.

The command does not change this repository's installed workflows. They change
through a separate Acme upgrade. It reports gh-aw pins that differ but does not
change them; those pins move with the gh-aw compiler version. After an update,
review the test files that it lists and any changed render snapshots.

## Trial unreleased changes

The owner can test merged but unreleased Acme changes in this repository:

```sh
just trial
```

The command needs Linux x86_64, Rust with `cargo`, `gh`, `mise`, gh-aw v1.4.8
and actionlint. It builds `origin/main` in a temporary worktree as a version
such as `0.18.0-dev.42.g328f669`. The number counts commits on `main` since the
newest stable release tag. It publishes that build as a GitHub prerelease
and opens a draft PR that upgrades the factory to it. Nothing is published if
the build, compile, sync or release preparation check fails.

To try a new module, check out the PR branch, enable the module in
`factory/factory.toml`, then compile and sync with the dev build:

```sh
mise install
review=$(mktemp -d)
mise exec -- acme compile --output "$review"
mise exec -- acme sync --compiled-inputs "$review"
```

To end a trial, revert its PR or adopt the next release. Each trial deletes
older dev prereleases and unused dev tags, except the one that `main` pins.
After that, CI fails on old commits and on open PRs that pin a deleted build.

## Changelog fragments

For a user-facing change, use [mise](https://mise.jdx.dev/) to run the
Changie version in `mise.toml` from the repository root:

```sh
mise install changie
mise exec -- changie new
```

Describe the change from the user's perspective and commit the new YAML file
in `.changes/unreleased/`. Skip fragments for documentation-only changes,
tests, refactors and internal tooling. Do not edit `CHANGELOG.md` by hand.

Use `Fixed` or `Security` for a patch release, `Added`, `Changed` or
`Deprecated` for a minor release. Before 1.0, `Breaking` and `Removed` also
produce minor releases. When preparing the explicit 1.0 release, restore
their `auto` values to `major` in `.changie.yaml`; they produce major releases
after that change.

### Write the entry

- Use complete sentences in the present tense. Lead with what users can do
  or what behaves differently, not how the code works.
- Describe one logical change per entry. If you fix a feature before its
  first release, update its existing fragment instead of adding a `Fixed`
  entry for behavior users never received.
- Put commands, configuration keys and values, filenames and other code
  identifiers in backticks.
- For `Breaking` changes, say who is affected and what they must do to
  upgrade. Include the exact commands or settings when possible.

| Avoid | Prefer |
| --- | --- |
| Refactor mise pin resolution. | `acme sync` preserves later stable `actionlint` versions in `mise.toml`. |
| Migrate issue management to gh-aw. | If `issue_management` is enabled, run `acme compile --output DIR`, review the output, then run `acme sync --compiled-inputs DIR`. |

Changie adds the Markdown bullet. Do not start the body with `- `. To wrap
a long entry in YAML, use `>-` and indent the lines equally without blank
lines. This renders as one paragraph. For example:

```yaml
body: >-
  With `macos_builder = "zigbuild"`, pull requests now build every
  release target, not only macOS.
```

Preview with `mise exec -- changie batch auto --dry-run`. Check that each
entry renders as one list item and that no paragraph falls outside it.

### Check and publish entries

The `Changelog` check previews new fragments on PRs to `main`. The pinned
action looks at commit subjects, not just the PR title. It expects a fragment
for `feat`, `fix`, `security` and breaking changes, including `refactor!`. The
installed check also expects one for `refactor` until this repository adopts an
Acme release that contains the change. The required ruleset check remains `CI`.

Leave batching to `Release intent`. On `main`, it runs `changie batch auto`
and `changie merge` for pending changes and updates the `release/next` PR.
Keep the version files in `.changes/` to preserve earlier releases. Review
the new changelog section, `Cargo.toml` version and `Cargo.lock` diff before
following the [release handoff](docs/bootstrap.md#releasing-acme). Do not
bump the factory pin in a release PR.

## Issue roles

Use **Tracking issue** to coordinate several tasks or prerequisites. Use
**Bug**, **Idea** or **Spec request** for one bounded task. The forms select
`tracking` or `task` without changing build approval. Existing `[bug]`, `[idea]`
and `[spec]` title prefixes describe categories, not roles; do not add a role
prefix to titles.

For example, a preset rollout that links validation and integration tasks is
`tracking`. Each bounded validation or integration issue is `task`, even while
`blocked`. A human-only planning or provisioning step can also be a `task`;
the label does not authorize an agent to do it.

When using the API, `gh` or a blank editor, select one role explicitly:

```sh
gh issue create --repo OWNER/REPO --label tracking --title "Presets: Rust library onboarding roadmap" --body-file tracker.txt
gh issue create --repo OWNER/REPO --label task --title "Factory: document the upgrade" --body-file task.txt
```

The body files must contain the applicable goal, checks, links and non-goals.
Use these issue-list filters:

- Trackers: `is:issue is:open label:tracking`
- Tasks: `is:issue is:open label:task`

An issue without either label is unclassified. Both labels indicate a conflict
for an author or maintainer to resolve, not permission to choose automatically.
For explicit role changes, preserve links and history, remove the old role and
add the new one without changing status labels or assignment. See the
[role contract](AGENTS.md#issue-roles) for the approval boundaries.

The opt-in [issue reconciler](docs/specs/0023-scheduled-issue-management.md)
has a separate bounded correction contract. Installing the workflow does
not authorize scheduled runs, inference or live repairs.

### Issue titles

Follow the [issue-title convention](AGENTS.md#issue-titles):
`Area: specific outcome`, with `[spec]`, `[idea]` or `[bug]` where applicable.
For example:

```text
[spec] Build approval: define the hard needs-spec gate
Build approval: reject every needs-spec assignment
[bug] Sync: reject symlink targets
Presets: Rust library onboarding roadmap
```

Use a short, consistent area and a concrete outcome. Keep roles, status and
readiness in labels, and put spec/phase references in the body unless needed
to distinguish the work. Do not add `[task]`, `[tracking]` or `[build]` prefixes.
Prepare an owner-reviewed rename list before changing existing open issues;
do not automatically retitle issues or change closed history.

The bundled issue forms provide title examples. This repository's installed
forms gain the guidance only through a separate released-version factory
upgrade; do not edit the managed copies to match bundled sources.

### Role-asset rollout

Publishing these fixtures does not provision GitHub labels or backfill issues.
Both operations need separate owner approval under
[spec 0016](docs/specs/0016-issue-role-labels.md). Review the finite backfill plan
in #122 or its implementation PR against current open issue bodies before
execution. Recheck state, body, labels and assignments; stop on changed inputs
or conflicting roles. Skip issues that have closed or already have the approved
role. Change only role labels, and verify all other fields remain unchanged.

The changed fixtures also leave `factory/managed-files.json` unchanged. The
old hashes deliberately cause sync to reject the changed owned files until
the owner reviews adoption. Do not edit hashes to bypass that conflict.
For an approved rollout, preserve the reviewed diff and verify the previous
bytes against the record in an isolated checkout. Restore only those verified
previous bytes, then let the matching new binary update the owned files and
adopt the exact tracking-form bytes through normal sync. Review every output
and the generated record; require a clean second sync and `sync --check`.
Stop on any unexpected difference. Follow the
[owner-only adoption guidance](docs/bootstrap.md#owner-only-stage0-adoption)
for release pins and read-only doctor evidence. Do not change live files or
metadata merely to make an implementation check pass.
