# Built-in release intent: Changie and Trellis

## Schema 2 amendment

For the owner-approved [#374](https://github.com/tylerbutler/acme/issues/374)
amendment at `430ed943f22c5f8ca967cb2631aa2b99f15ec58f`, follow
[spec 0035](0035-factory-config-v1.md#schema-2-amendment).
Remove the Changie settings table and duplicate version-file/lock-refresh/hook
options. Native project-owned `.changie.yaml` replacements drive batching
and merging; Acme retains protected version-only preparation and fixed applicable
Cargo.lock consistency. Changie's PR title is a module-level literal template.
Trellis titles remain solely in native `tools.trellis.release.title_format`,
not another Acme field or a post-preparation editing job.
Optional toolchain management owns native tool pins; requirements and trusted-base
checks still apply without it. Other Trellis options, external snapshots,
App credentials and native publisher boundaries remain unchanged.

## Trellis native-workflow amendment

The owner-approved
[#377 proposal](https://github.com/tylerbutler/acme/issues/377#issuecomment-8140800186),
against default-branch `f6fc313e0deb0595bb4505cfb3bba742aef41bc2`
and #381 head `b57e0d58f316665062637ab848486f2ab21520c8`, amends
this spec and specs 0029/0032 with the bounded local foundations in #381.
The owner subsequently approved the
[native-first replacement](0032-trellis-release-execution.md#approved-native-first-amendment).
Trellis generates and owns the native pipeline; Acme supplies thin adapters,
not another coordinator or mode setting.

During task A, retain the existing Trellis intent `release_mode`, shared caller
and rendered behavior when canonical execution is not enabled.
Canonical execution rejects enabled legacy intent because it selects the
complete native preparation/publication pipeline. Task B performs the
coordinated legacy handoff; the legacy contract below does not add another
caller to that pipeline. No operational activation is approved. Follow
[spec 0032's staged boundary](0032-trellis-release-execution.md#staged-availability).

Except for the external-snapshot preparation section, Trellis caller details
below describe standalone legacy intent. They do not prescribe another
preparation workflow for canonical native execution.

**Status: proposed for human review. Specification only; no implementation,
workflow activation, target adoption or publication approval.**

The Trellis reconciliation in
[#292](https://github.com/tylerbutler/acme/issues/292) adds the external-snapshot
preparation contract below and aligns this spec with
[spec 0032](0032-trellis-release-execution.md). It does not change the Changie
or Rust release contract, implement the new Trellis integration, or establish
upstream compatibility.

The separately approved Changie/cargo-dist amendment below covers the bounded
implementation in [#296](https://github.com/tylerbutler/acme/issues/296).
It does not authorize the deferred Trellis integration or operational actions.

## Goal and boundary

Define one optional built-in `release_intent` owner with two interchangeable
implementations. It owns a PR changelog check and release-PR preparation
workflow, but it does not own the files those workflows update in a proposed
release PR. A human reviews and merges that PR; a separate repo-owned workflow
performs release execution and publication. Follow [ADR 0002](../adr/0002-modular-factory-composition.md)
and keep release execution separate from [spec 0020](0020-github-release-execution.md).

This contract addresses [#199](https://github.com/tylerbutler/acme/issues/199).
The bounded implementation is tracked in
[#208](https://github.com/tylerbutler/acme/issues/208).
Spec 0019's namespaced configuration is implemented in
[#184](https://github.com/tylerbutler/acme/pull/184), human-merged into `main`.
The existing-CLI work [#180](https://github.com/tylerbutler/acme/issues/180)
and prospective specs 0024 and 0025 are coordination points, not prerequisites
for this module. Trellis here means the Gleam workspace tool, not the Rust CLI
project that happens to be named trellis. This spec does not authorize changes
to the Trellis repository.

## Configuration

The optional table is omitted by default. Omission or `enabled = false` adds
no outputs, requirements or checks, preserves existing golden bytes, and does
not change normalized configuration or compiled-input binding. When the table
is present, require `enabled`, `implementation` and exactly one matching
definition table, even when disabled. Disabled settings are validated but
excluded from rendering and normalized compiled-input binding. Require all
non-optional fields of the matching definition table when disabled as well;
optional fields use their documented defaults. Preserve the
schema version, strict unknown-field rejection under `acme`, and foreign root
content under [spec 0019](0019-namespaced-factory-config.md).

```toml
[acme.modules.release_intent]
enabled = true
implementation = "changie"
app_id_secret = "RELEASE_APP_ID"
app_private_key_secret = "RELEASE_APP_PRIVATE_KEY"
runs_on = "ubuntu-24.04"

[acme.modules.release_intent.changie]
version_files = ["Cargo.toml:package.version"]
update_cargo_lock = true
version_source = "mise"
```

`enabled` is a boolean. `implementation` is exactly `changie` or `trellis`.
`app_id_secret` and `app_private_key_secret` are optional secret *names*;
their defaults are `RELEASE_APP_ID` and `RELEASE_APP_PRIVATE_KEY`. Validate
each against `^[A-Z][A-Z0-9_]*$` and reject the reserved `GITHUB_` prefix;
never read, render or log secret values.
All configured strings must be valid UTF-8 without control characters or
newlines. Reject the GitHub Actions expression opener `${{` in every
configurable string; YAML quoting does not prevent Actions expression
evaluation. Serialize them as YAML-safe scalar values, never as workflow source,
shell source or expression fragments.

The matching `[acme.modules.release_intent.changie]` table requires a
nonempty `version_files` array of `<relative TOML file>:<dotted key path>`
strings. Reject absolute paths, `..`, empty components, control characters
and unsupported syntax. Optional `pr_title_template` allows only the
`{version}` placeholder and defaults to `Release {version}`.
`update_cargo_lock` is a boolean and defaults to `true`; it selects only the
fixed lock-refresh command defined below. Optional `prepare_command` is a
nonempty single-line project-owned command (for example `just record-size` for
release metrics) without control characters or `${{`. Optional
`missing_entry_hint` is plain comment text used in the sticky missing-entry
comment, not executable input. Optional `runs_on` defaults to
`ubuntu-24.04` and may select only `ubuntu-26.04`, `ubuntu-24.04` or
`ubuntu-22.04`. This setting applies to the changelog workflow for both
implementations and their module-owned preparation jobs. During task A, retain
the existing Trellis caller's fixed runner behavior until its replacement.
Optional Changie `version_source` defaults to `mise` and accepts no other
value. The exact Changie version comes from the root mise config's
`[tools].changie` entry.

The matching `[acme.modules.release_intent.trellis]` table contains integration
settings, not package lifecycles. `base_branch` defaults to `main`;
`release_branch` defaults to `release/pending`. Both must be
valid distinct Git branch names. `version_source` defaults to `mise` and
accepts no other value. It reads the exact Trellis version from either
`[tools].trellis` or `[tools]."github:tylerbutler/trellis"` in the root mise
config; reject both identifiers being present, moving versions and unsupported
formats.

Standalone legacy intent retains its existing `release_mode` field with
`hex`, `git_only` and `mixed` values. Canonical native execution has no mode
field and does not enable this legacy caller.
Native member discovery, package lifecycles, tags,
retry policy and changelog settings remain in project-owned `[tools.trellis]`
configuration. Do not copy those settings into factory config or override
native package lifecycles. When the canonical `release` implementation is
enabled as `trellis`, disable legacy intent and apply spec 0032's native
qualification and external-snapshot rules.

Reject unknown definitions, unknown fields, missing or mismatched definition
tables, wrong types, invalid enum values, unsafe paths and every control
character/newline. When disabled, still reject malformed input. No arbitrary
commands, templates, URLs or action references are configurable. `runs_on` is
the only runner setting and accepts only its three listed values. Changie and
Trellis versions may be plain strings or tables with a literal string `version`
field. The root must contain exactly one regular `mise.toml` or `.mise.toml`;
reject missing, ambiguous, symlink, non-regular, invalid UTF-8/TOML or moving
version inputs.

The module is selectable with existing supported Rust CLI and library presets
and their supported CI modes; it does not make an otherwise unsupported
project valid. The selected tools require separately maintained authored
inputs: `.changie.yaml` and change fragments for Changie; `gleam.toml` with
`[tools.trellis]`, a root mise config with one supported Trellis identifier,
and native changelog configuration for Trellis. A Rust project can separately
contain the Gleam workspace required by Trellis. Acme never creates, migrates
or owns these inputs. Definition swaps do not convert configuration or
fragments.

## Owned outputs and workflow contract

One stable ownership identity, `release_intent`, owns exactly:

1. `.github/workflows/changelog-check.yml`
2. `.github/workflows/release-intent.yml`

Both implementations use the same owner and paths; the ownership record must
not use the selected implementation as owner. No other module may own either
path. Existing status checks and rulesets remain unchanged. The changelog
workflow has exactly one job with `name: Changelog`; do not rename, replace or
remove existing jobs such as `tiny-update-check` or `shelf`.

Acme owns only the two workflow files. It never owns, edits or migrates
`.changie.yaml`, `.changes/`, `CHANGELOG.md`, `gleam.toml`, `.mise.toml`,
`Cargo.toml`, `Cargo.lock`, or release-execution/bespoke workflows such as
`release.yml`, `auto-tag.yml`, `publish.yml`, `release-plz.yml` or `metrics/`.
Release preparation deliberately proposes changes to the selected tool's
release files (including version files and, when configured, the lockfile) in
the release PR. Those workflow changes do not make those files factory-owned.
Acme does not alter them during render, init or sync.

Render both workflows as deterministic UTF-8, LF, final-newline bytes with no
timestamps, environment-dependent values or network access. All `uses:`
references in generated workflows must pin one of the permitted actions or
reusable workflows (`actions/checkout`, `actions/create-github-app-token`,
`jdx/mise-action`, `marocchino/sticky-pull-request-comment`, and
`tylerbutler/actions/` `changie-check` and `changie-release`) to a full 40-hex commit SHA with a
matching `# ratchet:` comment. Keep current SHAs and ratchet refs in
`action-pins.toml` as the single source of truth injected at render time, and
update them only through reviewed manifest changes.

During task A, retain the existing pinned Trellis reusable caller unchanged.
Its replacement uses bundled orchestration and qualified pinned actions, not
another Trellis reusable workflow. Any additional action needs an explicit
reviewed pin and qualification; this amendment changes no installed pin.

Pass fixed tool versions explicitly; never use `latest`. Verify both rendered
workflows with actionlint.

### Pull-request changelog check

Both implementations generate `.github/workflows/changelog-check.yml`:

- Trigger only on `pull_request` and use the exact job name `Changelog`.
  Filter Changie PRs to `main` and Trellis PRs to its configured base branch.
  Do not add a `paths` filter. Use `fetch-depth: 0` for the PR base/head
  comparison. Use
  `permissions: contents: read` and `pull-requests: write` for sticky comments;
  declare no secrets, environments, App token or other write permissions.
  Use the configured `runs_on` runner and `actions/checkout` with
  `persist-credentials: false`.
- **Changie:** read the exact Changie pin from the trusted PR base's root mise
  config and pass it to the pinned `tylerbutler/actions/changie-check` composite
  action with the PR base/head SHAs and repository root. Post or update
  the sticky comment before a final step fails the job when `needs-entry` is
  true. The comment step must run with `if: always()` so it can report failure.
  Its `preview` output may be included in the sticky comment; use
  `missing_entry_hint` when the action reports that an entry is required but
  none was added. The version is read from the trusted base mise config rather
  than hardcoded in the generated workflow.
- **Trellis:** check out the PR base SHA and select its one regular root mise
  config (`mise.toml` or `.mise.toml`), rejecting a missing, ambiguous or
  symlinked choice. Parse the complete TOML with a real parser and validate one
  exact Trellis pin before setting up project tools. Copy the file to a
  runner-temporary trusted path. Set `MISE_CONFIG_FILE` in the mise setup
  environment to that copy, install mise tools from it, verify the installed
  request matches the parsed pin, and resolve the
  absolute Trellis binary path before checking out the PR head SHA. Use
  `fetch-depth: 0`. Keep the copied config and `MISE_CONFIG_FILE` setting in
  job or step environment after checkout. Run the absolute binary path, not a
  mise shim, against the PR tree; never load the PR's `.mise.toml`. Run
  `<absolute Trellis binary> doctor --no-update-check` and
  `<absolute Trellis binary> changelog check --base <base SHA> --head <head SHA> --format json --no-update-check`
  against the PR tree. A nonzero doctor/check result fails the required check;
  preserve the result while posting its report before the final failure step.
  If either command runs project-defined hooks or tasks, stop implementation
  until the workflow can prevent that execution.
- Post or update one stable sticky comment using the pinned
  `marocchino/sticky-pull-request-comment` action. Build the comment from
  step outputs via environment variables or a file; never interpolate
  untrusted PR text into shell or JavaScript source. Skip the comment step for
  fork PRs, where the token has no write permission, but still run the check.
  Do not execute project-defined hooks, scripts or tasks in this workflow.
  Treat fragment and preview text as untrusted Markdown. Escape Markdown and
  HTML in comments and neutralize `@` mentions in configured hint text.

### Release-PR preparation

Both implementations generate `.github/workflows/release-intent.yml` with
`push` on `main` and `workflow_dispatch`. Do not make the push branch
configurable or trigger on pull requests. For Changie dispatch, reject or skip
any ref other than `main`; for Trellis, require its configured `base_branch`.
For Trellis, skip the `push` run when `base_branch` is not `main`; manual
dispatch on its configured base remains available. Check the ref before
obtaining or using an App token. Use least privilege for each job. Set
workflow-level `permissions: contents: read` and
`persist-credentials: false` on checkouts.

- **Changie:** mint a repository-scoped GitHub App token with the configured
  ID and private-key secret names using the pinned
  `actions/create-github-app-token` action, requesting only
  `contents: write` and `pull-requests: write`. The installed App must have
  those permissions. The job's `GITHUB_TOKEN` has only `contents: read`.
  Call the pinned
  `tylerbutler/actions/changie-release` action with the exact Changie version
  from the checked-out root mise config, `version: auto`, configured `version_files`,
  `pr_title_template` (or its default),
  `base: main`, `branch-template: release/next`, the validated
  `runs_on` runner for this job only, and the App token as `token:`. Grant the
  job only `contents: read`; the App token supplies the requested write
  permissions. Render `version_files` as a literal YAML block containing raw
  validated entries, one per line; do not quote entries inside the block
  scalar. Pass `labels: ''` when no cargo-dist publisher is selected. When
  cargo-dist execution is selected, pass its literal `release_label`, as
  specified by the factory-settings amendment in [spec 0020](0020-github-release-execution.md).
  This prepares the handoff even when publication is off; it does not activate
  execution or provision remote labels. Reject commas in the selected label
  when both modules are enabled, because the action splits its labels input.
  The action may batch
  fragments, update `CHANGELOG.md` and
  the configured version files, then create or update the release PR. If
  `update_cargo_lock` is true and cargo-dist is not selected, set
  `post-batch-command` only to the fixed `cargo update --workspace` command;
  if false, omit it unless `prepare_command` is configured. When optional
  `prepare_command` is configured, append it after the fixed lock refresh (or
  pass it alone when `update_cargo_lock` is false) so project-owned release
  preparation such as metrics generation runs in the unprivileged preparation
  job before the release PR is updated; a nonzero exit fails the job without
  pushing partial changes. Without the selected cargo-dist composition, omitted
  `prepare_command` preserves existing rendered bytes. With cargo-dist selected,
  append the fixed snapshot preparation operation below after both commands.
  The checked-out repository's `Cargo.toml` and pinned
  `rust-toolchain.toml` are required when lock updates are enabled. Do not
  assume a `Cargo.lock` already exists; the fixed command may create one.
- **Trellis:** resolve and verify the exact native Trellis pin from the
  trusted base's single root mise file. Use module-owned jobs to validate
  trusted inputs and native metadata, then call `trellis release pr` with
  the configured base/release branches. Trellis owns native planning,
  changelogs, versions and PR mechanics; Acme must not copy them into a
  preparation helper. Pass no Hex key, publication token or signing secrets.
  Obtain the configured App credentials only after read-only validation;
  confine the resulting token to the release-PR writer. The App needs contents
  and pull-request write access. Keep workflow permissions read-only, scope
  status permissions to jobs that need them, and request no OIDC/attestation
  write permissions for preparation. Apply the module's `runs_on` to its
  preparation jobs. Qualify the fixed pre-commit snapshot interface below and
  serialization with execution before replacement. Preparation never publishes.

### Approved Changie/cargo-dist snapshot preparation

The owner approved this amendment and matching bounded implementation for
[#296](https://github.com/tylerbutler/acme/issues/296), using base
`3076d0c44a6a3254ab76ff3c528e9f6f63c73575`.
The [accepted proposal](https://github.com/tylerbutler/acme/issues/296#issuecomment-7932101994)
and [spec 0020](0020-github-release-execution.md#approved-changie-snapshot-preparation-amendment)
define the recorder, safety boundaries and acceptance scenarios.

When both Changie release intent and cargo-dist execution are enabled, require
a concrete non-bootstrap Acme pin. Add these fixed preparation steps without
changing module ownership or introducing a user-configurable hook:

1. Use the trusted main checkout and rendered approved Acme version to provision
   Acme from `https://github.com/tylerbutler/acme` at its exact `vVERSION` tag.
   Build with locked dependencies and the project's pinned stable Rust
   toolchain, in isolated runner-temporary Cargo/install paths. This must not
   depend on crates.io publication or GitHub release assets. Provision exact
   cargo-dist `0.32.0` and verify both installed tool versions.
2. Run `acme prepare-release --check` before obtaining the release App token.
Pass the selected checkout-relative config path to both preparation
invocations when it differs from `factory/factory.toml`.
   A missing, stale or unsafe baseline fails preparation. Tools are selected
   from the trusted base, not from release-PR edits.
3. Let the existing pinned Changie action batch versions and changelog files.
   Run the fixed lock refresh when enabled, then any project `prepare_command`,
   then the fixed `acme prepare-release` writer as the final post-batch command.
   Run the project command in a separate Bash process with failure and pipeline
   checks, so shell operators or exits cannot bypass recording. Propagate lock,
   project and recording failures, including intermediate command failures.
4. Require the complete recording operation to succeed before the action
   commits or updates the release PR. Include `factory/external-files.json`
   with the native release changes. Keep the job's `contents: read` permission
   and do not pass its App token to the installation or recording commands.

This path needs no compiled agent inputs or full sync. It does not regenerate
the publisher, adopt unrelated factory drift, publish anything, or change
Trellis behavior. The App token remains confined to the existing release-PR
action interface. The action's pinned post-batch hook runs before its
create-pull-request step; no upstream action amendment is required.

A supporting Acme version tag must exist before a project adopts this generated
workflow. The v0.9.0 tag stays unchanged; its binary does not implement this
operation. Qualification and a later supporting release are separate from
adoption #294 / #295 and do not inherit publication or activation approval.

### Trellis external-snapshot preparation

When canonical `release.implementation = "trellis"` is enabled, use the native
pipeline instead of enabling this legacy intent module. Include the snapshot from
[spec 0032](0032-trellis-release-execution.md#external-configuration-baseline)
in release preparation. Whole-file hashes include the version in a root
package's `gleam.toml`; a normal release bump can therefore invalidate them.

Use this order in the preparation workspace:

1. Validate the trusted base's approved factory config, exact Acme/Trellis
   pins and qualified native interfaces. Provision only the
   approved pinned tools; do not install a tool selected by an untrusted PR.
2. Let Trellis prepare its normal version, changelog and lockfile changes.
3. Before Trellis commits or updates the release PR, run the fixed Acme
   validated-sync recording path against that prepared tree. Use the same
   provider validation as ordinary `acme sync`, with the configured repository
   root and approved config path. This is not a new hash-refresh command or a
   user-configurable hook.
4. Require the complete recording operation to succeed. Include
   `factory/external-files.json` in the same release PR as the native changes.
   Reject unexpected managed-workflow changes or unrelated paths; do not
   silently synchronize other factory drift as part of release preparation.
5. If preparation or validation fails, do not report or push a successful
   release-PR update. Leave local failure evidence for diagnosis; do not
   promise rollback.

Qualify the pinned native workflow interfaces and fixed recording operation
before dependent implementation. Native `ci.prepare_command` connects the fixed
Acme recorder before commit/update; its configuration alone does not prove
ordering or failure behavior. The owner accepts the native trusted-base hook
inside the App-bearing job, not secretless isolation or a bundle/submit protocol.
Do not expose a configurable factory command. Do not refresh the snapshot in
an after-the-fact verification job to turn a stale PR green, or after the
approved release merges. With no canonical Trellis executor selected,
release intent does not create an external baseline.

Acme owns only its thin integration adapters, not native generated workflows.
The external snapshot records checked native inputs and generated outputs;
it is validation metadata, not managed ownership. The recorder runs the
qualified native generation check but does not generate or patch workflows. The
Changie/cargo-dist path follows spec 0020's separate contract and the approved
preparation amendment above.

These workflows may write the fixed `release/next` or configured
`release_branch` using the App identity and create/update a release PR. They do
not merge it, publish crates/Hex/Homebrew/GitHub Releases, tag, or change
release-execution workflows. A created PR is the human review handoff, not
proof that its contents are correct or that a release happened. Before
enabling either definition, the owner must verify that no other automation
writes the same release branch. Doctor reports that broader coexistence check
as `UNVERIFIED`.

## Read-only prerequisite preflight

When enabled, use the existing safe `render::read_regular` mechanism for
authored-file preflight. Before planning writes in render, init or sync,
validate the selected implementation's prerequisites without executing a
project tool:

- **Changie:** `.changie.yaml` exists as a regular, nonempty UTF-8 file. Each
  configured `version_files` path must also be a regular UTF-8 file.
  `Cargo.toml` and a pinned `rust-toolchain.toml` must be regular UTF-8 files
  when lock updates are enabled.
- **Trellis:** `gleam.toml` is a regular UTF-8 TOML file containing
  `[tools.trellis]`; the single root mise config is regular UTF-8 TOML
  containing `[tools]` with exactly one supported Trellis identifier and an
  exact version. Changie also requires `[tools].changie` with an exact version.

Reject symlinks, non-regular files, invalid UTF-8/TOML, missing tables and
missing or moving tool versions before any write. Do not attempt to validate
all tool-specific changelog semantics or execute mise, Changie, Trellis, Gleam
or project hooks during local preflight. In workflows, use a real TOML parser
available on all supported runners to parse the trusted config before
installing project-declared tools, then verify the installed mise request
matches that exact parsed pin. Provision any parser runtime in an isolated
directory with project config loading disabled.

## Command lifecycle

Apply the existing [M3 safety and version contract](0004-m3-render-sync-contract.md)
and [init contract](0005-m4-init-template-contract.md), including exact-byte
adoption, finite shipped-inventory validation, safe ancestors and targets,
preflight before mutation, staged replacements and record-last behavior.
No rollback or protection against concurrent checkout writers is promised.

- **Render:** validate the complete plan before writing to a new or empty
  destination. Enabled selects exactly the two workflow outputs and runs
  read-only prerequisite preflight. Absent or disabled selects neither and
  adds no config binding.
- **Init:** use the approved config and the same plan and ownership checks;
  include the two workflow files and record when enabled. Preserve approved
  config bytes and project files, reject configured projects as before, and do
  not install tools, contact GitHub, read secret values or activate workflows.
- **Sync:** retain record format 1 and stable owner `release_intent`. A swap
  verifies the recorded hash of each present owned file, updates the same two
  paths in place and updates their hashes. A missing owned output is recreated.
  An edited owned output, conflicting unowned destination, invalid record,
  unsafe target or overlap blocks the entire preflight before writes. An
  unowned existing file is adopted only if it matches the desired bytes.
  Disabling or omitting the module removes only its recorded, unedited files;
  an edited owned file blocks removal before writes, and an absent obsolete
  file needs no deletion. Never delete unowned lookalikes.
  `sync --check` reports creates, updates, removals and metadata drift without
  writing; a repeat sync is clean.
  When canonical Trellis execution is also selected, ordinary sync additionally
  validates and records spec 0032's external baseline; check mode only verifies
  it. This metadata never expands `release_intent` file ownership.
- **Doctor:** read-only doctor verifies selected authored prerequisites, both
  owned workflow bytes, and every `uses` SHA plus its ratchet comment using
  safe file reads. When enabled, use the existing read-only
  `GET /repos/{owner}/{repo}/actions/secrets?per_page=100` endpoint and follow
  pagination with repository `Secrets: read` permission to check configured
  repository-level `app_id_secret` and `app_private_key_secret` names. The
  module does not support organization-level secrets for these two values. A
  missing name is a failed check; a 403 or API failure is
  `UNVERIFIED`, not evidence that a name is absent. Never read secret values
  or claim that presence proves App scope or permission. Report tool-specific
  authored configuration semantics, comment delivery, release-PR execution
  and absence of other release-PR writers as explicit `UNVERIFIED`; matching
  files and secret names do not prove execution. If
  absent or disabled, add no release-intent checks. `doctor --fix` must reject
  the entire invocation when `release_intent` is enabled, before making any
  GitHub request; it never repairs or activates this module.

For a Release N to N+1 upgrade, a human approves the new config pin and
explicitly installs the matching acme binary before sync. Starting with an N
checkout that uses the spec 0019 namespace and has never enabled the module,
N+1 must preserve every prior rendered byte;
enabling this module adds only its two outputs and corresponding ownership
entries. A later definition swap follows the same hash-checked path. Test this
with controlled versioned fixture pins, without requiring an actual published
binary or live stage0 adoption. Pre-0019 root-only configs remain rejected,
not preserved. Do not imply that either fixture release exists or perform a
live adoption.

## Bounded implementation and acceptance

The intended implementation is **one bounded task**: extend typed config and
schema, the built-in inventory and deterministic templates, planning, init,
sync, read-only doctor, focused tests and directly related user guidance for
this contract. Its acceptance scenarios are:

1. Parse and schema-check omission, both enabled definitions and the invalid
   combinations above, including bad secret names and reserved `GITHUB_`
   prefixes, required definition-table fields when disabled, Git refs,
   version-file paths, templates, runner labels, types, control characters
   and newlines.
   Compare omitted and disabled namespaced configs with existing golden bytes
   and compiled-input bindings.
2. Render each definition twice and compare exact workflow bytes. Check the
   exact owned two-path inventory, triggers, job name `Changelog`, sticky
   comment header, permissions, configured secret-name expressions, fixed
   action SHAs and ratchet comments. Run actionlint on both workflows.
3. Use fake PR events to verify Changie uses `changie-check` with base/head
   SHAs and the trusted base's exact tool version, posts or updates its sticky comment before
   failing when a changelog entry is required, and posts comments only for
   same-repository PRs. Verify fork PRs still check without a comment or
   secret access. Test untrusted preview text cannot execute shell or
   JavaScript and cannot inject a workflow command.
4. Verify Trellis PR checks set `MISE_CONFIG_FILE` to the trusted base root
   mise config, resolve the absolute Trellis and Gleam binaries before checkout, then run
   it on the PR head tree. Preserve failure status while posting the report and
   skip comment writes on forks. Exercise hostile PR `.mise.toml`, mise shims,
   Gleam hooks and project tasks; assert none runs during untrusted checks.
5. With fake Actions events and API state, verify release jobs run only for
   `push` on `main`, Changie dispatch on `main` and Trellis dispatch on its
   configured base; test no-change handling, App token
   secret-name mapping, and that absent secrets fail without logging values.
   Verify Changie creates/updates only its release PR, passes only the fixed
   lock refresh command when enabled, and never executes a config-provided
   command. During task A, preserve the existing Trellis shared caller and its
   exact bytes. For the replacement, verify native `trellis release pr` uses
   trusted mise pins and resolved metadata, confines App credentials to the
   writer, applies scoped permissions and never receives Hex/signing secrets
   or runs publication. Prove removal of the transitional mode field does
   not change native package lifecycles.
6. Exercise read-only prerequisite checks and init/sync for both definitions,
   both swap directions, disable, re-enable, missing owned outputs, exact
   adoption, edited files, unowned conflicts, unsafe records and symlinks.
   Assert authored tool files and repo-owned workflows are unchanged by these
   commands; only the separate release-PR workflow may propose their updates.
   Verify preflight-before-write, no-write check mode and clean repeat sync.
7. With fake GitHub state, test paginated
   `GET /repos/{owner}/{repo}/actions/secrets?per_page=100` secret-name
   presence and absence. Report 403 and API failures as `UNVERIFIED`, not as
   absence. Test owned-workflow byte and pin drift, explicit `UNVERIFIED`
   results, and that the entire `doctor --fix` invocation rejects before
   any GitHub request when the module is enabled. Test the controlled
   namespaced Release N to N+1 upgrade and definition swap with matching
   fixture pins; reject mismatched pins before writes. Run focused tests and
   `just check`. Record unavailable actionlint, Actions or API checks as gaps.
8. For the reconciled Trellis integration, prepare a root-package version bump
   and verify that the same release PR contains a validated updated external
   snapshot. Exercise valid stale baselines, malformed records, unsafe files,
   failed validation and unrelated managed drift. Fail before a release-PR
   write on invalid inputs. Prove check mode, CI verification and publication
   never refresh the record; publication verifies the snapshot at the approved
   merge. Test that preparation-only use without the canonical executor has
   no snapshot requirement. Qualify two-workflow serialization, scoped job
   permissions and fixed recording failure ordering rather than inferring
   them from rendered YAML.

The bounded implementation issue is [#208](https://github.com/tylerbutler/acme/issues/208),
authorized under the owner-approved amendment to this spec. Human review and
merge of any code remain required; target onboarding, workflow activation,
remote writes and paid or live tests retain separate owner approval.

That historical task does not cover the new snapshot integration. Its
separately bounded follow-up and prerequisites are defined in spec 0032.
The #377 amendment authorizes only the local foundations, not those workflows.

## Non-goals

No crate or Hex publication, Homebrew, tags, GitHub Releases, release-PR
merge, changes to repo-owned release-execution/bespoke workflows, migrations of
tool configuration or fragments, external module registry, arbitrary
templates or user-provided executable commands, new preset, dispatch changes
or automatic activation. The release workflow may propose changes to authored
tool files only in the release PR; render/init/sync never own or alter them.
This spec does not implement [spec 0020](0020-github-release-execution.md) or
claim that a changelog check or prepared PR verifies publication.
