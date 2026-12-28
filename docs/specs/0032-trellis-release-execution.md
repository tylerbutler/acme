# Trellis release execution for Gleam libraries

**Status: proposed unified workflow contract, with an owner-approved amendment
and bounded local-foundations update in
[#377](https://github.com/tylerbutler/acme/issues/377) /
[#381](https://github.com/tylerbutler/acme/pull/381).
Full workflow implementation and operational actions remain separately gated.**

## Module-owned workflow amendment

The owner approved the
[accepted proposal](https://github.com/tylerbutler/acme/issues/377#issuecomment-8140800186)
against default-branch `f6fc313e0deb0595bb4505cfb3bba742aef41bc2`
and #381 head `b57e0d58f316665062637ab848486f2ab21520c8`.
This amends specs 0026/0029/0032 and the bounded local foundations together.
It replaces the shared Trellis reusable-workflow requirement and removes
the new canonical execution `release_mode` field. It authorizes no later
implementation task, target operation or activation.

| Approach | Decision and tradeoff |
| --- | --- |
| Thin module-owned workflows using native Trellis commands and metadata | Selected: ship orchestration with Acme, avoid duplicate lifecycle configuration and design preparation/execution together |
| Retain the shared reusable workflow and derive its mode input | Removes one user setting but retains a second integration API, cross-repository version coordination and two-caller compatibility work |
| Copy the shared coordinator into Acme | Rejected: moves its complexity without reducing it and risks duplicating native publisher or verification mechanics |

Acme owns GitHub orchestration, not a second implementation of Trellis.
Native Trellis remains authoritative for member discovery, effective lifecycles,
publication, tags and native retries. Reuse qualified SHA-pinned actions for
small setup or signing steps where useful; do not retain the shared Trellis
workflow as the orchestration layer.

### Staged availability

Task A / #381 changes only local configuration, snapshots, diagnostics and
the matching contract. Canonical execution remains unavailable and fails
before writes or GitHub requests. Existing `trellis_hex` execution stays
available until the complete replacement and ownership handoff ship.

The existing release-intent implementation still requires `release_mode` and
uses the shared workflow during this stage. Retain its accepted configuration,
rendered bytes and behavior. Remove that transitional field and caller together
in task B; do not break working preparation to anticipate a future workflow.
Canonical execution no longer compares that temporary mode. The rest of this
spec describes the target workflow contract, not shipped task-A capability.

## Goal and boundary

Define one canonical `trellis` implementation of `[acme.modules.release]`.
It replaces the conflicting Trellis portions of
[spec 0029](0029-multi-target-release-execution.md), including the implemented
legacy `trellis_hex` interface, while preserving that spec's Rust contract.
[Release intent](0026-release-intent-module.md) prepares the release PR;
execution publishes only after a human merges that PR.

Use Acme module templates for release selection, job ordering, credential
boundaries, status and recovery orchestration. Call pinned native Trellis
commands for release preparation, publication and tagging. Acme tracks native
configuration hashes; it does not become a second package publisher, copy
Trellis's lifecycle logic or maintain an archive-verification runtime.

Support the full baseline union: `git_only`, `hex`, `mixed`, workspace
dependency ordering and partial recovery, lockfile-refresh follow-up, and
native qualification. These are completion requirements, not claims that the
current native/action pins qualify every path. Required SBOM attestation initially
remains a single-root Hex-package pilot.

Use only profile/language/CI combinations supported by the existing release
implementation and shared preset planner. This contract does not create an
adapter, new mixed-language preset or additional publication provider.
Preserve [spec 0020](0020-github-release-execution.md)'s cargo-dist and
spec 0029's `rust_coordinated` behavior and fixtures.

## Ownership and configuration sources

| File class | Owner | Acme behavior |
| --- | --- | --- |
| Native Trellis configuration and package manifests | Project | Read supported integration inputs; never render, adopt, rewrite or delete them |
| Native lockfiles and mise tool pins | Project | Validate the required inputs and record their declared snapshot footprint |
| `.github/workflows/acme-release.yml` | `github-release-execution` | Render native-command orchestration; do not implement another package uploader |
| `.github/workflows/release-intent.yml` and `changelog-check.yml` | `release_intent` | Preserve spec 0026's separate preparation/check ownership |
| `factory/external-files.json` | External validation metadata | Record or verify native-input hashes; never treat it as managed ownership |

There are no Trellis-generated workflow files in this design. Trellis will
not be expanded to provide a cargo-dist-style generator. Acme owns its workflow
YAML, but the project owns the native configuration it calls. Unlike the Rust
implementations, canonical Trellis owns no `.github/acme/release.py`.
Disabling Acme leaves native files and the external snapshot intact.

Native `[tools.trellis]` settings remain authoritative for member discovery,
per-package release lifecycles, tags, path dependencies, native retry policy
and changelogs. Do not mirror those tables or copy Trellis's complete schema
into factory config. The native Gleam backend uses root `gleam.toml`, which
may describe a root package or contain only workspace configuration.

Branches, module-job runners, secret names, native qualification connections,
lockfile-PR connections and SBOM selection are integration settings. There is
no Acme execution-mode setting. These fields do not redefine member lifecycles
or require new native Trellis keys. Exact installed-tool pins remain in the
project-owned root mise file, subject to separately selected pin management.

## Configuration and validation

Use a matching integration table, not a flat list of tool settings:

```toml
[acme.modules.release]
enabled = true
implementation = "trellis"

[acme.modules.release.trellis]
base_branch = "main"
release_branch = "release/pending"
runs_on = "ubuntu-24.04"
hex_api_key_secret = "HEXPM_API_KEY"
```

For this definition:

- Reject `release_mode`; explain that native
  `[tools.trellis.publish.lifecycle]` determines package lifecycles. A workspace
  may contain `workspace`, `git_only` and `hex` members without an Acme mode.
- `base_branch` defaults to `main`; `release_branch` defaults to
  `release/pending`. Require distinct valid Git branch names.
- `runs_on` defaults to `ubuntu-24.04` and accepts `ubuntu-26.04`,
  `ubuntu-24.04` or `ubuntu-22.04`. It controls Acme-owned resolver/follow-up
  jobs, including native-command jobs. Apply it separately to preparation
  through the release-intent module's runner setting.
- `hex_api_key_secret` is optional unless SBOM selection explicitly requires
  Hex publication. It names the key to use when native resolution finds Hex
  members; it is not an enablement switch. Before publication writes, require
  the name and available credential for a native Hex plan. A git-only plan
  uses no Hex credential even if a name is configured. Do not silently change
  a migrating project's secret name.
- `publication_token_secret` is optional and maps only to the callee's
  `publication_token`. Omission uses its workflow-token fallback.
- `adopt_legacy_tags` defaults to `false`. Accept it only with a qualified
  native version supporting the existing adoption contract.
- `sbom_package` is optional. Omission disables the complete SBOM path.
  Selection requires the complete verified-and-attested path below; it does
  not merely request an unattested attachment.
- `qualification_workflow` is an optional local reusable workflow under
  `./.github/workflows/<name>.yml`. Preserve the existing native qualification
  guarantees below. It is not a generic execution hook.
- `lockfile_refresh` defaults to `false`. When true, preserve the bounded
  post-workspace-publication lockfile PR, using the native refresh command
  rather than another publisher. The follow-up's `app_id_secret` and
  `app_private_key_secret` default to `RELEASE_APP_ID` and
  `RELEASE_APP_PRIVATE_KEY`. Reject those execution-table fields when the
  follow-up is disabled; publication itself must not require unused App
  credentials.

Secret fields contain names, never values. Require
`^[A-Z][A-Z0-9_]*$` without the reserved `GITHUB_` prefix. Reject control
characters, newlines and `${{` in configurable strings. Treat values as data,
not shell, YAML or expression source.

When both modules are enabled, require Trellis release intent and compare
their effective `base_branch` and `release_branch` after defaults. Reject
mismatches before writes. Do not inherit settings or secret values between
modules. Native package rules remain authoritative.

Keep schema version 2, strict unknown-field rejection and normalized config
behavior. Update Rust/schema together in the later implementation. A disabled
definition validates supplied fields but requires no enabled-only local
inputs and selects no outputs, checks or config binding. Do not modify the
Rust implementations' accepted fields.

### Explicit migration

The replacement rejects `implementation = "trellis_hex"`,
`release.trellis_hex`, the earlier flat Trellis execution fields, and
`require_sbom_attestation`, with the failed field and concrete migration
guidance. No alias, silent normalization or automatic config rewrite is
provided. This rejection becomes effective only in the replacement binary,
not by merging this document.

Remove a draft canonical execution `release_mode` rather than moving it to a
different Acme table. The transitional intent field remains accepted only
until its coordinated workflow replacement described above.

Move supported native settings to their native source; keep only the
integration settings above in the matching factory table. Remove the legacy
`workspace` switch rather than duplicating native member discovery. The
migration must disclose changed SBOM opt-in, caller permissions and recovery
limits; it must not claim unchanged legacy Trellis bytes or behavior.

Retain the `github-release-execution` ownership identity and hash-checked
handoff. Remove an old, unedited owned publishing helper only as part of the
approved migration; an edited helper blocks writes. Never delete or rewrite
an authored publisher automatically. before switching callers, resolve any
incomplete release and verify that exactly one publisher will remain active.

## Owned workflow and execution

Render only `.github/workflows/acme-release.yml` for execution, as deterministic
UTF-8/LF with a final newline. Use existing render/init/sync safety:
safe regular-file preflight, exact-byte adoption, owned-hash conflict checks,
staged replacement and ownership metadata last. Recreate missing owned
outputs; never adopt unowned lookalikes. No rollback or protection against
concurrent checkout writers is promised.

Keep orchestration in the bundled module templates, versioned with the Acme
binary. Pin external actions to reviewed full 40-character commit SHAs with
matching ratchet comments in `action-pins.toml`. Do not call the shared Trellis
reusable workflow, use moving refs or update installed workflow pins here.

The publication workflow has only:

```yaml
on:
  pull_request:
    types: [closed]
    branches: ['<configured base_branch>']
```

Do not add manual publication, push, tag-push, schedule, issue-comment,
`pull_request_target` or `workflow_run` triggers. Manual dispatch belongs to
spec 0026's preparation workflow. Neither an actor nor an arbitrary
`release_sha` is publication authorization.

Separate read-only release selection, required native qualification, native
publication, isolated signing when selected, and finalization into explicit
jobs. Carry the exact selected `release_sha` and original merge identity
throughout. Execution never calls release-PR preparation. Call native
`trellis publish --all-untagged` only when the resolved native plan contains
Hex members; native tagging excludes workspace-only members.

Resolve effective lifecycles using the pinned tool's
`trellis list --json` output from the trusted base for preparation and from
the exact approved merge for execution. Trellis v1.9.0 exposes
[`trellis.list/1` package lifecycles](https://github.com/tylerbutler/trellis/blob/v1.9.0/src/json.rs#L365-L419).
Validate the qualified metadata schema and fail on native errors or malformed
output. Do not infer the result from a missing root key, the default alone,
presence of a secret or a hand-written copy of native glob/member rules.
Runtime resolution must validate required Gleam/Erlang pins and Hex credentials
before publication writes. No Hex members means no Hex setup or credential use.

Re-fetch trusted GitHub PR state. Require the closed event, a merged
same-repository release PR with the configured head/base branches, a valid
merge SHA equal to the event's SHA, base ancestry and no superseding release.
An unrelated PR, fork, unmerged head, stale release or unknown API state
causes no publication. Before publication writes, verify the external
snapshot from tracked regular-file bytes at that exact approved merge,
not from current main or the runner's unrelated checkout.

### Native-tool and module-workflow qualification prerequisite

The previous shared-runtime candidate was
[`tylerbutler/actions@e00761127303f57a7d427f0a4a87b5a1618025ed`](https://github.com/tylerbutler/actions/blob/e00761127303f57a7d427f0a4a87b5a1618025ed/.github/workflows/trellis-release.yml),
merged in [tylerbutler/actions#68](https://github.com/tylerbutler/actions/pull/68).
It is historical behavior evidence, not the new executor or a prerequisite
that must be made compatible with two Acme callers. Do not copy its coordinator
wholesale or treat its merge as module-workflow qualification.

Acme retains separate preparation and execution workflows. Qualify their shared
repository-wide serialization and incomplete-release state handling, including
selection/qualification/publication interleavings, manual preparation, stale
runs and pending/failed releases. Moving orchestration does not remove these
obligations. No generic lock service or dispatch machinery is authorized.

Qualify exact native-tool versions, metadata schemas and command interfaces,
plus each reused setup/verification/signing primitive. Also qualify a fixed
preparation interface that validates and records the external snapshot after
native version changes but before the release-PR commit/update. The v1.9.0
`trellis release pr --prepare-command` interface is a candidate for a fixed
Acme recording command, not permission for a configurable factory hook.
Prove failure ordering, path restrictions and credential isolation before use.

Missing primitives or native behavior are explicit blockers, not permission
to implement another publisher or archive parser. Any required upstream change
needs its own bounded task and authorization. Task U's former shared-runtime
scope must be revised and approved; it does not become a completed prerequisite.

### Gate, permissions and conflicts

Require repository variable `ACME_TRELLIS_RELEASE_ENABLED` to equal the
literal string `true` before execution selection, release checkout or
credential use. Missing or any other value means inactive. Render and sync
never set the variable or provision credentials.

There is no shared-workflow permission ceiling. Set workflow permissions
read-only and grant each job only its required permissions. Only the isolated,
selected signer job requests `id-token: write` and `attestations: write`.
Preparation and non-SBOM execution must not request signing permissions.
Grant repository mutation/status permissions only to the jobs that need them;
the preparation App separately needs contents and pull-request write access.

Do not give write permissions to Acme's trusted input resolver. Pass the Hex
key and optional publication token only to publication, App secrets only to
preparation or the explicitly selected lockfile-PR follow-up, and no release
secrets to native qualification jobs. Never use `secrets: inherit`.
Keep credentials out of native lifecycle resolution and snapshot validation.
Hosted job permissions and isolation remain unverified until
separately exercised.

Reject overlapping managed owners or configured executors before writes.
Report detected authored publishers as conflicts without editing them.
A static scan cannot prove the absence of all competing publishers; retain
an explicit `UNVERIFIED` assurance limit.

## Tool pins and preflight

Use safe regular-file reads, including ancestor checks. Require regular
UTF-8 TOML root `gleam.toml` with `[tools.trellis]`, and exactly one root
`mise.toml` or `.mise.toml`. Reject missing/dual files, symlinks, non-regular
targets, unsafe ancestors, invalid TOML and ambiguous required tool pins.
Resolve paths against the repository root.

Accept exactly one of `trellis` or `github:tylerbutler/trellis`, and, for
SBOMs, `licence_audit` or `github:tylerbutler/licence_audit`. Exact pins may
be literal strings or tables with a literal `version`. Reject dual
identifiers, moving/ranged versions, paths and environment expressions.
Static preflight requires the Trellis pin and validates any supplied Gleam
and Erlang pins. Explicit SBOM selection also requires Gleam, Erlang,
licence_audit and a committed native root lockfile. With no SBOM selection,
only native runtime resolution establishes whether Gleam/Erlang and a Hex key
are required; missing optional pins do not prove a git-only workspace.

The historical SBOM candidate used Trellis exactly `1.9.0`, supported Gleam
`1.16.0`, `1.17.0`, `1.18.0`, `1.18.1`, `1.19.0`, `1.19.1` or `1.19.2`,
and its qualified exact licence_audit pin. This is candidate evidence, not an
automatically qualified matrix for the new module templates. Availability of
[Trellis v1.9.0](https://github.com/tylerbutler/trellis/releases/tag/v1.9.0)
does not qualify a consumer. Use an explicitly reviewed version matrix for
non-SBOM, workspace and native paths too; reject unsupported combinations.

Local render/init/sync/doctor integration validation parses only supported
native boundaries and exact pins. It does not execute Trellis, mise, Gleam,
licence_audit, hooks, build scripts or arbitrary project commands, and does
not claim full native semantic validation. Runtime checks use trusted
base/approved-merge files and pinned native tools, not an unmerged PR's
tool configuration. Native validation owns graph/lifecycle semantics.

## External configuration baseline

Reuse the ownership separation of
[spec 0020's external snapshot](0020-github-release-execution.md#approved-external-output-snapshot-amendment),
not its cargo-dist generation check. Acme renders the module workflow and
checks it through managed-file hashes; there is no external generated output
to validate for Trellis.

The initial fixed native-input map contains `.mise.toml`, `gleam.toml`,
`manifest.toml` and `mise.toml`. Record each whole regular file's lowercase
SHA-256, or `null` for an absent optional input. Root `gleam.toml` and exactly
one mise file are required; root `manifest.toml` is required for the SBOM
pilot. Binding absence detects a newly introduced alternate file. This is
the integration-config footprint, not every workspace manifest, source file,
dependency input or proof of a release's contents.

For the Trellis provider, use external record format 2 with exactly one
strict tool entry: `module = "github-release-execution"`, `tool = "trellis"`,
`version` equal to the exact declared pin, `validation_kind =
"acme-trellis-integration-v1"`, the fixed `inputs` map, and an empty `outputs`
map. Do not encode a nonexistent generator command. Preserve cargo-dist's
existing format-1 record, validation, serialization and behavior unchanged.
Do not reinterpret an incompatible provider/record as a valid stale baseline.

Ordinary `sync` runs the static integration validation above, captures the
native bytes, validates the selected module/pin connections, and rereads the
inputs before accepting a new snapshot. Reject observed changes, malformed
records, unknown fields, wrong inventories and unsafe paths before writes.
Use deterministic path ordering and a final newline; require LF text as in
the cargo-dist snapshot contract. Never derive paths or commands from record
contents. A recorded tool version is a declared pin, not a measured executable
version or proof that native tooling ran.

`sync --check`, doctor, CI verification and publication verify; they never
refresh hashes. Missing/stale records fail. Render and init do not create an
unvalidated baseline; init explains the required ordinary sync step. Neither
the inputs nor the external snapshot enters managed-file ownership, and
disable preserves them. Existing staged-replacement, record-last and
partial-I/O/concurrent-writer limits apply.

After a root-package version bump, spec 0026's fixed preparation integration
must run the same validated recording path before committing/updating the
release PR. Include the snapshot in that PR for review. Reject unrelated
managed drift; do not add a generic command hook or silently refresh during
verification to make a stale release pass. Qualify this interface before the
dependent preparation implementation.

## Workspace and native qualification

The unified baseline must preserve dependency-order workspace publication,
package tags, partial success recovery and retry of a failed lockfile PR
without repeating package writes. Native Trellis settings define membership
and lifecycle; do not introduce a factory `workspace` mirror.

Preserve qualification before Hex publication or tag creation. A configured
local qualification workflow receives only the approved `commit_sha`, with
no publication/App secrets. Require the existing `qualified_sha`,
`archive_artifact`, `archive_sha256`, `sbom_artifact` and `sbom_sha256`
guarantees: exact approved revision, qualified archive digest and unchanged
original SBOM digest/bytes. Wrong/stale values or unsuccessful required jobs
block publication.

Carry qualified data through same-run artifacts, required target/job proofs
and a bounded overlay inventory. Validate immutable run/revision and digests
before assembly; artifacts are data, not extension scripts to execute in a
publisher. Qualify the producer-to-module interface rather than assuming
the old shared-workflow input names remain an API. A separately reviewed
producer change may be needed. Do not discard existing proofs or regenerate
the original SBOM. Qualification and recovery stay at the approved revision.

Native and workspace feature parity, lockfile-follow-up credentials/order and
the producer-to-module-artifact mapping require explicit offline evidence.
Do not advertise the full baseline or migrate existing users before those
paths pass. General workspace, mixed-mode and native required-attestation
qualification remain outside the initial SBOM pilot; reject those SBOM
combinations rather than weakening their pre-publication requirements.

## Hex SBOM evidence

Selecting `sbom_package` selects generation, verification, attestation and
attachment together. There is no independent attestation flag, separate public
SBOM workflow or Acme archive-verifier helper. With no selection, skip the
entire path; do not promise legacy unattested attachments remain.

Start with one approved root Hex package with a native `hex` lifecycle. Read
its literal name/version at the approved merge. Match the configured selection
and reject multiple eligible packages, mixed/workspace publication or
unsupported source-bundle/adapter inputs before publication. Removing the Acme
mode field does not broaden the qualified attestation pilot.

Delegate reproducible CycloneDX generation and dependency/version/scope checks
to pinned native licence_audit. Keep the original JSON bytes, including the
copy embedded in `priv/<package>.cdx.json`. Trellis performs native publishing,
public/staged checks, bounded retries and package/docs correlation. Require a
fresh original-operation `trellis.publish/1` report, successful command result,
the selected package/version and outcome `matched`.

Reject missing, stale, malformed or incomplete evidence and every other
outcome, including `skipped`, `staged`, `blocked`, `failed`, `unknown` and
unrecognized outcomes. A later public match does not resolve an uncertain
write or prove exclusive uploader identity.

The module's qualified verification steps independently download the public
tarball, bind its whole-tarball digest to the native report/registry checks
and compare the embedded SBOM with the original bytes. Different CI/archive timestamps or
member order are not themselves a failure; do not normalize an archive to
invent build provenance. Use native, bounded parsing/streaming interfaces.
Qualification must map malformed/truncated/duplicate/link/archive and size
boundaries to actual native/runtime checks, with at-limit and over-limit
fixtures. Do not claim the removed custom parser's guarantees without evidence.

Transfer only the original SBOM and required digests through trusted
same-run evidence. The isolated signer has no product checkout, project
scripts, Hex key or App credentials. It verifies source/digest bindings,
downloads the package again and attests the downloaded tarball as subject
with the original CycloneDX SBOM as predicate. Qualify expected repository,
source SHA, signer workflow/revision, subject digest and predicate binding;
an attestation on the SBOM alone or provenance-only evidence is insufficient.

Missing, failed, cancelled or skipped required signing blocks tagging,
release-asset finalization, completion and successor preparation. Preserve
immutable exact tags and reject conflicting assets rather than overwriting
them. Native moving-series-tag behavior is distinct from exact release tags.
A published Hex package is not rolled back if signing or finalization fails.

## Recovery and migration

Use the original merged-PR run and approved workflow revisions. Revalidate
live PR identity/state and the committed snapshot. Completed releases are
no-write results; a rerun is not new publication authorization.

For non-SBOM workspace/native recovery, keep native partial-release
reconciliation and required original-revision qualification. Do not transfer
that general recovery claim to the narrower SBOM path.

For SBOMs, retry failed signing/finalization only while the successful
publisher's outputs and original SBOM artifact remain available and verified.
Each signing attempt repeats verification; duplicate valid attestations are
acceptable. There is no custom receipt chain, attestation lookup or exactly-once
signing/publication guarantee.

Trellis 1.9.0 reports an already-public version as `skipped`, not `matched`.
Rerunning the publisher after a successful upload therefore cannot produce
new signing evidence, including after "Re-run all jobs." Lost/expired
artifacts, missing outputs, conflicting revisions or uncertain writes stop
automatic recovery and require human review. Never republish, regenerate
the original from current main, weaken `matched`, or backfill historical
attestations to work around that limit. See
[tylerbutler/trellis#241](https://github.com/tylerbutler/trellis/issues/241)
for a separate upstream verification request, not an assumed dependency
already implemented.

Only Trellis retries confirmed non-writes within native `publish.retry`
bounds after public/staged checks. Explicit docs-only rejection may retry
docs alone after unchanged-package and docs-absence checks. A timeout,
lost response or missing public version alone permits investigation, not
another upload. Do not wrap the whole publisher command in workflow retries.

## Doctor, retries and assurance

Doctor safely checks native inputs/pins, the external baseline, owned workflow
bytes, action SHAs/ratchets, the execution gate and required secret names.
Use read-only variable and paginated repository-secret-name APIs. A missing
name fails its configured check; API denial/error is `UNVERIFIED`, not
absence or success. Execution checks App names only when the lockfile-PR
follow-up requires them; release intent checks its own preparation names.
Without native execution, static doctor does not establish whether omitted
Hex pins or credentials are sufficient for the effective package lifecycles.
Report that runtime obligation as `UNVERIFIED`, not a successful git-only
classification. Explicit SBOM selection still has its known static requirements.

Doctor never reads secret values, runs native tools, updates snapshots,
repairs remote state or activates workflows. `doctor --fix` rejects the
canonical Trellis invocation before any GitHub request. Present names and
matching hashes do not prove scopes, generation, authenticity, hosted
execution, cross-job permissions, artifact retention or absence of other
writers; report unavailable evidence explicitly.

## Bounded implementation and acceptance

The approved #377 / #381 amendment covers only task A and this contract delta.
Specs 0026/0029/0032 otherwise retain separate implementation authorization;
this amendment does not bring them under automatic merged-spec dispatch.
Obtain approved issue revisions for task U's new scope and later workflow work.
Do not assign, unblock or expand #273 or other tasks from this document alone.

| Task | Bounded deliverable | Prerequisite |
| --- | --- | --- |
| U: native/template qualification | Exact native metadata/command interfaces, two-workflow serialization/state contract and fixed pre-commit snapshot recording, with offline interleaving/failure evidence | Revise and approve #378's former shared-runtime scope; separate authorization for any upstream change |
| A: local integration and migration | Mode-free execution table/schema, explicit legacy errors and safe input-only snapshots; retain transitional intent behavior and fail-closed canonical commands | Owner-approved #377 amendment; preserve Rust fixtures, cargo-dist format 1 and current schema 2 |
| B: module workflows and preparation | Deterministic native-command workflows, remove transitional intent mode/shared caller, gate/secret isolation, snapshot preparation, workspace/native and lockfile parity, read-only doctor and actual ownership handoff | U and A human-merged; approved bounded scope and required native producer contract verified |
| C: SBOM offline qualification | Real native/action command fixtures for the module's root pilot, signing/finalization retries and evidence-loss refusal | B human-merged; reviewed exact tool/action matrix, verification primitives and native validation boundaries |

Each task needs its own bounded issue and authorization. A task may document a
blocker rather than implementing a bypass. No current native/action pin is
asserted to have passed these Acme-specific prerequisites.

Required acceptance evidence includes:

1. Rust/schema agreement on new integration fields, disabled definitions,
   obsolete-mode rejection, secret/branch/path/string validation, migration
   errors and branch-only intent connections. Retain existing intent mode/caller
   until B; then prove its coordinated removal. Keep native settings out of
   factory schema and consume qualified native metadata at runtime.
2. Deterministic selected inventory and safe ownership migration, including an
   edited legacy helper, unowned publishers, missing owned outputs and disable.
   Existing Rust fixture bytes and cargo-dist snapshots remain unchanged.
3. Static external validation, all four declared inputs and optional absence,
   malformed/incompatible records, CRLF/unsafe inputs, observed concurrent
   changes, clean repeat sync and strictly read-only verification.
4. A root version bump with its validated snapshot in the same release PR;
   failed validation or unrelated drift prevents the update. Verify exact
   approved-merge bytes before publication, not current-checkout evidence.
5. Actual module-job behavior for forks, unrelated/unmerged/stale release
   PRs, superseding merges, missing gates, two-workflow interleavings and
   incomplete releases. Test required job/target failures, original-revision
   workspace/native recovery and failed lockfile-PR recovery.
6. Native-tool/module-step SBOM evidence for identity, source/digest
   binding, exact embedded bytes, supported input limits and every report
   outcome. Wrong signer/subject/source/predicate or missing required signing
   must prevent completion. Exercise the actual shipped commands, actions and
   helper logic with controlled transports, not a second policy interpreter
   or copied coordinator.
7. Repeated failed-job signing/finalization recovery with retained original
   evidence, plus refusal after evidence expiry, publisher rerun, uncertain
   acceptance or conflicts. Exercise bounded confirmed-non-write/docs-only
   native retries without whole-operation replay.
8. Read-only doctor variable/secret pagination, inactive/missing checks,
   `UNVERIFIED` API failures and pre-request `--fix` rejection. Run focused
   tests, actionlint for affected callers and `just check`; report gaps.

Offline fixtures are not hosted signing or publication evidence. Separately
qualify OIDC/attestation issuance, per-job permissions, real
cross-job artifacts and each supported adoption path before rollout.

## Non-goals and human gates

The approved #377 / #381 exception changes the bounded local foundations,
tests, schema and related documentation only. It changes no approved factory
config, installed assets, workflow pins or upstream repository. It does not
add a Trellis generator, native config keys, arbitrary command/path hooks,
new preset, generic execution extension, historical attestation backfill
or second publisher.

Human code review/merge, credential provisioning, target migration, workflow
activation, paid/hosted qualification and live publication retain their
separate approvals. Hash tracking is drift detection, not a universal
publication gate or proof that tool-native configuration is correct.
