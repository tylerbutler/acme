# Choose modules and adopt Acme

Use the [module catalog](../README.md#modules-and-implementations) to choose
what Acme manages. Keep useful existing CI and publishing tools alongside
human review.

This guide covers local preparation. Obtain owner approval before target
adoption, remote setup or activation. Config selection does not authorize
paid inference, assignment, publication or merge.

Read the [onboarding evidence and release boundaries](onboarding-research.md)
for the December 2026 rehearsal's conclusions and limits. Track follow-up work
in [#233](https://github.com/tylerbutler/acme/issues/233).

## Start with a supported binary and project

These examples describe current `main`. The `v0.6.0` source tag predates the
namespaced config and newer presets/modules described here. Do not use that
binary with these examples. Normal adoption needs an owner-published supporting
version and an installed matching binary.

For local evaluation from a reviewed current-source checkout, build with its
pinned Rust toolchain:

```sh
cargo build --locked --bin acme
ACME="$(pwd)/target/debug/acme"
cd /absolute/path/to/target-checkout
APPROVED=/absolute/path/to/approved-factory.toml
```

Run the later commands in the target checkout root, not in the Acme source
checkout. `--config` selects a document; it does not select a project root.
Set `acme.toolchain.acme.target_version` to the built checkout's `Cargo.toml`
package version, without `v` (`0.6.0` in the current source). Matching version
strings do not prove that an older tag contains these features. Do not use
bootstrap mode to bypass a missing supporting release.

| Project | `acme.profile` / `acme.languages` | Supported `ci.management` |
| --- | --- | --- |
| Single-package Rust CLI | `"cli"` / `["rust"]` | `"generated"` or `"existing"` |
| Single-package Rust library | `"library"` / `["rust"]` | `"generated"` or `"existing"` |
| Gleam library | `"library"` / `["gleam"]` | `"existing"` only |

Existing-CI Rust CLI projects need Rust 2024, MSRV at least 1.85, a version-4
`Cargo.lock` and a supported binary target; companion libraries and unexecuted
build scripts are allowed. Rust libraries need an ordinary `src/lib.rs`, a
supported pinned toolchain and lockfile, without binaries or root build scripts.
Cargo workspaces and path dependencies are unsupported. Check the
[Rust preset limits](../README.md#rust-cli-and-library-presets) before adoption.

Gleam preflight requires readable regular `gleam.toml` and
`.github/workflows/ci.yml`; it does not parse their semantics or need Rust
inputs. Generated Gleam CI, Gleam CLI and other combinations are unsupported.
See [Gleam support](../README.md#gleam-library-with-existing-ci).

## Preserve existing CI

Use a complete, reviewed config based on the
[canonical document](../factory/factory.toml), not a bare snippet. That document
describes Acme's live factory; do not copy its activation flags or repository
identity unchanged.

These blocks are **key changes within the matching tables of that complete
document**, not a standalone config. Retain other required keys; do not append
duplicate tables. Keep `review`, `holdout`, `build_local` and `ops` disabled,
and leave `release` disabled in the initial baseline until you adopt
[GitHub Release execution](#publish-github-releases).

```toml
[acme]
repository = "YOUR_OWNER/YOUR_REPO"
profile = "cli"
languages = ["rust"]
autonomy = "L3"

[acme.toolchain.acme]
bootstrap = false
target_version = "0.6.0"

[acme.engines.review]
enabled = false

[acme.modules.intake]
enabled = false
staged = true
workflow_enabled = false

[acme.modules.spec]
enabled = false

[acme.modules.build_cloud]
enabled = false
staged = true
workflow_enabled = false
assignment_enabled = false
token_configured = false
token_verified = false

[acme.modules.ci]
enabled = true
management = "existing"
gate = "required-status-check"
required_checks = ["CI"]
commands = []
step_names = []
provides = ["ci"]
```

Use the profile/language pair from the support table. Replace `["CI"]` with the
distinct literal required status-check contexts your existing CI reports.
Keep `merge` enabled with the canonical human implementation, required-CI gate
and `auto_merge = false`. Leave automatic dispatch off; omission of the optional
coordinator table uses that default. If you have that table, keep
`acme.coordinator.automatic_dispatch = false`.

Omit `[acme.bootstrap]` if your project has no bootstrap history to record.
Do not copy Acme's milestone or live-loop claims. This optional metadata table
does not control bootstrap mode or managed asset contents. If you include it,
all four fields are required: `milestone` and `golden_source` are strings,
`live_loop_verified` is a boolean, and `deferred` is an array of strings.
Unknown fields are rejected. `init` preserves your config bytes, including
omitted metadata and any existing metadata.

The separate `acme.toolchain.acme.bootstrap` flag controls bootstrap mode.
Keep it `false` for adoption; a concrete `target_version` matching the binary
is still required, and `init` still rejects bootstrap mode. Removing metadata
alone does not change managed assets or cause ownership drift. If agent modules
are enabled, it does change the normalized `config_sha256` binding, so recompile
and review compiled inputs before render or sync.

This baseline manages the ruleset fixture but no CI workflow or setup action.
Doctor reports authored CI structure and execution as `UNVERIFIED`; matching
required contexts do not prove a successful run.

For generated Rust CI, use the [preset-specific inputs](../README.md#rust-cli-and-library-presets)
instead of the existing-CI table. Do not switch a synced project from generated
to existing CI by dropping ownership entries: both sync modes reject recorded
generated CI files until a reviewed manual ownership handoff.

### Preview, check and apply locally

Use a fresh preview destination. Render validates selected inputs and writes
only that directory:

```sh
"$ACME" render --config "$APPROVED" --output /tmp/acme-preview
"$ACME" sync --check --config "$APPROVED"
```

Compare the preview, including hidden `.github` paths, with your checkout.
Check mode writes nothing and exits unsuccessfully on output or ownership-record
drift. Missing initial outputs are expected drift; resolve conflicts and
prerequisite failures before applying changes.

For a project without `factory/managed-files.json`, after reviewing the plan:

```sh
"$ACME" init --config "$APPROVED"
git status --short
git diff
git ls-files --others --exclude-standard
"$ACME" sync --check
```

Init requires agent modules and workflow/assignment flags off. It copies the
approved document to `factory/factory.toml` without changing its bytes.
A different destination config or an existing record blocks init.

For an already managed checkout, use sync after review instead. Sync does not
copy an external config file: update the checkout's approved
`factory/factory.toml` through the same reviewed change, then run:

```sh
"$ACME" sync
"$ACME" sync --check
git status --short
git diff
```

Sync adopts unowned files only with exact rendered bytes and rejects modified
owned files.
Disabling a module removes only its recorded, unmodified outputs. Resolve
conflicts by hand; do not delete records to force adoption. Init/sync offer no
rollback or concurrent-writer protection. Review tracked and untracked changes,
run your project checks and submit for human review. See
[sync safety](../README.md#local-sync) for failure recovery.

For remote checks, run `"$ACME" doctor` with authenticated `gh` after local
adoption. Doctor does not apply settings or repair local drift. Optional
`[acme.github]` tables describe [settings expectations](specs/0025-configurable-repo-and-ruleset-settings.md),
not remote setup; for example, `[acme.github.ruleset]` can match existing
rulesets with `name`, `target_ref = "~DEFAULT_BRANCH"`,
`dismiss_stale_reviews_on_push = false`, `required_linear_history`,
`required_review_thread_resolution`, `required_status_checks` or
`bypass_actors`. Read [doctor's limits](../README.md#development); this guide
does not invoke `doctor --fix`.

## Add an issue-to-PR loop

Start after the disabled-agent baseline passes local sync checks. Keep your
existing CI. For a human-operated flow, authors write issues/specs and the
owner assigns Copilot under the [build routes](../AGENTS.md#build-routes);
no Acme assignment workflow is required.

For Acme's bundled intake and assignment workflows, edit these keys in your
complete config, retaining their canonical gates, dependencies and limits:

```toml
[acme.modules.intake]
enabled = true
staged = true
workflow_enabled = false

[acme.modules.spec]
enabled = true
implementation = "human"

[acme.modules.build_cloud]
enabled = true
staged = true
workflow_enabled = false
assignment_enabled = false
token_configured = false
token_verified = false
```

Intake supplies `triaged-issue` using labels and forms; human Spec supplies
`approved-spec`. Build-cloud needs `approved-spec` and `ci` to hand one issue
to Copilot for one draft PR. Intake cannot authorize or assign builds.
Automatic dispatch remains paused.

Author nonempty `AGENTS.md` and valid `commit-types.json` before planning.
Keep `version = "v1.4.8"` under `[acme.toolchain.gh_aw]`, Copilot engines
and their secret **names** under `[acme.engines]`, L3 autonomy, review disabled
and the approved per-run AI-credit limit. `acme.engines.build_cloud.model`
selects the assigned builder, not the workflow controller.

Install gh-aw `v1.4.8`, native actionlint `1.7.12` or later and Git `2.28` or
later before compilation. Compile into a fresh directory, review the source,
locks, helper and record, then preview and check:

```sh
"$ACME" compile --config "$APPROVED" --output /tmp/acme-agent-review
"$ACME" render --config "$APPROVED" --compiled-inputs /tmp/acme-agent-review --output /tmp/acme-agent-preview
"$ACME" sync --check --config "$APPROVED" --compiled-inputs /tmp/acme-agent-review
```

After review, save the same approved config as `factory/factory.toml`, then:

```sh
"$ACME" sync --compiled-inputs /tmp/acme-agent-review
"$ACME" sync --check --compiled-inputs /tmp/acme-agent-review
```

Agent outputs add `.github/workflows/intake.md`, `intake.lock.yml`,
`build-cloud.md`, `build-cloud.lock.yml`, `scripts/check-build-approval.py`,
`.github/labels.yml` and the five files in
[the bundled issue-form inventory](../modules/issue-forms/assets).
Review collisions at those paths before adoption. Acme leaves authored
instructions, specs and commit configuration outside its ownership.

Compilation runs local tools, not workflow jobs. Recompile into a fresh directory
after config, asset or binary changes; consumers reject stale inputs. See the
[compilation contract](../README.md#agent-workflow-compilation).

Activation needs a later approved config change to staging/workflow flags and
fresh compilation/sync review. The owner must also configure credentials,
apply labels/settings, enable workflows and set the
`ACME_AGENT_WORKFLOWS_ENABLED` / `ACME_CLOUD_ASSIGNMENT_ENABLED` variables through the
[owner setup route](bootstrap.md#credentials-and-explicit-owner-actions).
That procedure records Acme's repository-specific setup; adapt it only within
an approved target operation. Staging does not make inference free. Doctor checks
secret-name presence, not token scope or serving-model identity.

## Prepare release PRs

Add release intent without replacing an existing publisher. First check that
no other automation writes the same release branch or the two owned workflow
paths. Acme uses `release/next` for Changie and defaults to `release/pending`
for Trellis. Keep one release-PR writer.

In the complete baseline config, add **one** of these alternatives:

```toml
[acme.modules.release_intent]
enabled = true
implementation = "changie"

[acme.modules.release_intent.changie]
version_files = ["Cargo.toml:package.version"]
update_cargo_lock = true
```

Use this for a supported Rust project with a project-owned `.changie.yaml`,
changelog, change fragments, version file and pinned `rust-toolchain.toml`.
Pin Changie to an exact version in the single root `mise.toml` or `.mise.toml`.
For example, an existing tools table can contain `changie = "1.27.0"`.

If `.changie.yaml` is missing, **back up any existing `CHANGELOG.md` first**.
Changie can overwrite it even without `--force`. Run `changie init` at the
project root, review the files it creates and retry the Acme command.
If `.changie.yaml` exists but fails preflight, fix it in place instead.

With `update_cargo_lock = true`, the release workflow runs the fixed
`cargo update --workspace` command; review its proposed dependency changes.
Set it false if lock refresh belongs to another reviewed step.

For a supported Gleam library that already uses Trellis:

```toml
[acme.modules.release_intent]
enabled = true
implementation = "trellis"

[acme.modules.release_intent.trellis]
release_mode = "git_only"
```

Author `[tools.trellis]` and the native changelog settings in `gleam.toml`.
Pin an exact Trellis version in the single root mise config under either
`tools.trellis` or `tools."github:tylerbutler/trellis"`, not both.
Other supported modes are `hex` and `mixed`. These select the intent tool's
release mode; preparation does not publish.

Both alternatives own only `.github/workflows/changelog-check.yml` and
`.github/workflows/release-intent.yml`. They leave tool configs, fragments,
version files and release-execution workflows project-owned. Local preflight
checks files and pins without running release tools, validating all changelog
semantics or migrating one implementation's inputs.

Use the same render/check/review/sync flow as above. If agent modules are also
enabled, compile fresh inputs and include `--compiled-inputs` in consumers.
The release-intent workflows are ordinary Actions YAML and need no gh-aw
compilation by themselves.

Live release preparation needs an installed GitHub App with Contents and Pull
requests write permissions. The default secret names are `RELEASE_APP_ID` and
`RELEASE_APP_PRIVATE_KEY`; configure names, never values, in the optional module
fields. Selection does not provision the App or credentials. These workflows
include push/manual triggers and have no Acme staging flag: agree on activation
**before merging them to the default branch**.
The owner must approve live runs and check coexistence with the publisher.
See the [release-intent contract](specs/0026-release-intent-module.md)
for configuration and workflow permission details.

## Publish GitHub Releases

For a single-package Rust CLI (`profile = "cli"`, `languages = ["rust"]`), the
optional `[acme.modules.release]` module publishes a GitHub Release with binary
assets from a human squash-merged, labeled release PR using cargo-dist `0.32.0`.
It requires empty `acme.github.ruleset.bypass_actors` and does not run
`cargo publish` or require crates.io credentials.

Add **one** of these `dist_config` modes to your complete config:

```toml
# Project-owned cargo-dist configuration
[acme.modules.release]
enabled = true
implementation = "cargo-dist"
release_label = "release"
dist_config = "existing"
publication_enabled = false
```

```toml
# Acme-managed dist-workspace.toml
[acme.modules.release]
enabled = true
implementation = "cargo-dist"
release_label = "release"
dist_config = "generated"
publication_enabled = false
binary = "YOUR_BINARY"
include = ["LICENSE"]
targets = ["x86_64-unknown-linux-gnu", "aarch64-apple-darwin", "x86_64-pc-windows-msvc"]
```

In `existing` mode, Acme owns `.github/workflows/acme-release.yml` and
`.github/acme/release.py`, leaving cargo-dist configuration project-owned.
In `generated` mode, Acme also renders and owns `dist-workspace.toml`; switching
from `generated` to `existing` requires a manual ownership handoff. Use the same
render/check/review/sync flow as above.

Both cargo-dist modes accept an absent `.cargo/config.toml` or the
[supported Cargo settings](specs/0014-rust-library-preset.md#bounded-cargo-config):
standard `b`, `c`, `t`, `r` and `d` aliases, nonzero `build.jobs` (including
`-1`), nonnegative `net.retry` and an empty Linux x86-64 target table. The file
stays project-owned and unchanged, including during release-enabled init.
Legacy `.cargo/config` and execution overrides such as linkers, runners,
rustflags, wrappers, environment entries and source replacement remain
unsupported. Release execution validates the committed config and records its
hash before building; this does not validate ambient Cargo configuration.

`enabled` selects assets, while `publication_enabled` controls execution.
Omitted or false means off. After reviewing adoption, enable future eligible
releases with `publication_enabled = true`; no GitHub activation variable is
required. The previous `ACME_GITHUB_RELEASE_ENABLED` variable is ignored.
Both current default-branch config and the approved release merge must enable
publication, so enabling it later cannot authorize an older merge.

`targets` accepts nonempty, unique subsets of Linux x64/ARM64 GNU, macOS
Intel/ARM64 and Windows x64 MSVC. Omission retains all five. Rendering uses a
fixed canonical order. Generated dist configuration uses this selection;
existing dist configuration must match without being rewritten. All selected
native builds and smoke checks must succeed before any release is published.

When Changie intent and cargo-dist execution are both selected, preparation
applies `release_label`. If the labels module is selected, its rendered fixture
includes that label without duplicating an existing name. Apply the fixture
through an approved provisioning operation, or have the owner create the label;
sync never provisions remote labels. Existing release PRs may still need the
label applied manually.
The Changie handoff rejects commas in the label because its action accepts a
comma-separated list. Existing label casing is preserved and accepted at release
validation.

These settings require a supporting Acme binary and reviewed adoption of its
generated workflow and helper. Do not mix the new config contract with older
installed assets that still use the repository variable. Selecting or syncing
assets neither provisions credentials nor publishes releases. Live publication
still requires squash-only repository merge settings and
verified empty `bypass_actors` on active default-branch rulesets (checked via
read-only `acme doctor` with repository-administration `gh` access; `doctor --fix`
is rejected when release execution is enabled). Keep project-owned publishers
or manual releases for libraries and Gleam projects. See
[Spec 0020](specs/0020-github-release-execution.md) for full inputs,
permissions, activation handoff and assurance limits.
