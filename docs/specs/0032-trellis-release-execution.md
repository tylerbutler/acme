# Trellis release execution for Gleam libraries

## Approved native-first amendment

The owner approved the native-first amendment and its bounded implementation
on 2026-12-28. The
[accepted proposal](../superpowers/plans/2026-12-28-trellis-native-workflow-integration.md#approved-native-first-boundary)
identifies default-branch spec base
`f6fc313e0deb0595bb4505cfb3bba742aef41bc2`, the previous local foundations at
`cee3beeaec47d8a2e847b3bf186293da91c394f8`, and the reviewed native interfaces.
The public decision record is commit
`dd38a32fdc73b4c641e62be3e265c6399e7da3e3`.
This replaces the earlier module-owned-orchestration amendment in
[#377](https://github.com/tylerbutler/acme/issues/377) /
[#381](https://github.com/tylerbutler/acme/pull/381) and the conflicting Trellis
requirements of specs [0026](0026-release-intent-module.md) and
[0029](0029-multi-target-release-execution.md). Rust behavior is unchanged.

The qualified source candidate is
[`tylerbutler/trellis@757ab40be083347835562e8ec28bab058f4a8b70`](https://github.com/tylerbutler/trellis/commit/757ab40be083347835562e8ec28bab058f4a8b70),
the human merge of native workflow generation. A source build or anticipated
version number is not a supporting production release.

### Staged availability

Task A / #381 implements local configuration, native input/output validation,
external snapshots and migration diagnostics. Canonical execution remains
unavailable through task A: enabled render, init, sync and doctor fail before
writes or GitHub requests. A disabled definition selects no execution outputs.
Legacy `trellis_hex` and standalone Trellis release intent keep working.

Task B connects the native pipeline only after its prerequisites pass.
Do not advertise a working publisher, replace a consumer's release automation
or mark [#375](https://github.com/tylerbutler/acme/issues/375) complete from
local foundations or a qualification plan.

## Goal and boundary

Provide a canonical `trellis` implementation of `[acme.modules.release]`
without a second release engine. Trellis owns native configuration,
workflow generation, member discovery, effective lifecycles, release planning,
publication, tags, native retries and completion state.

Acme validates the supported connection, tracks native inputs and generated
outputs as external files, records release-preparation snapshots, and supplies
thin integration checks and selected evidence adapters. Prefer native
`ci.prepare_command`, `ci.qualify` and `ci.finalize` connections. A thin
Acme-owned workflow driver is permitted for a demonstrated interface gap;
it must call native commands rather than copy a coordinator or publisher.

Preserve the baseline union of native git-only, Hex and mixed/workspace
release behavior, dependency ordering, partial recovery, required qualification
and lockfile follow-up. Selected SBOM signing remains a strict single-root
Hex pilot. Missing baseline primitives block availability; they do not
silently narrow the supported feature set.

Keep the existing supported root-Gleam/root-mise preset boundary. This does
not add subdirectory projects, manifest adapters, a mixed-language preset
or another publication provider. Preserve spec 0020's cargo-dist and
spec 0029's `rust_coordinated` configuration, fixtures and behavior.

## Ownership and configuration sources

| File class | Owner | Acme behavior |
| --- | --- | --- |
| Native config, manifests, lockfiles and mise pins | Project | Validate the supported inputs; never render, adopt, rewrite or delete them |
| `.github/workflows/trellis-pr.yml`, `trellis-release.yml` | Native Trellis generator | Check and record selected outputs; never patch them or add managed ownership |
| `.github/workflows/acme-release-check.yml` | `github-release-execution` | Render the read-only integration adapter in task B |
| Project qualification/finalization workflows | Project | Validate supported local connections and record their input bytes |
| `factory/external-files.json` | External validation metadata | Record or verify hashes, separately from managed ownership |

Projects run `trellis ci generate`, review its output, then run ordinary
Acme sync with the qualified tools installed. Acme never generates native
workflows on their behalf. Disabling Acme preserves native files and the
external snapshot. Remove only unedited files genuinely owned by the retired
Acme implementation.

## Configuration and validation

```toml
[acme.modules.release]
enabled = true
implementation = "trellis"

[acme.modules.release.trellis]
# Optional strict single-root Hex SBOM selection:
# sbom_package = "demo"
```

The canonical table accepts only optional `sbom_package`, a literal Gleam
package name matching `^[a-z][a-z0-9_]*$`. Selection requests the complete
generation, verification, attestation and attachment path. Omission skips
that complete path. A disabled selection validates its syntax without
requiring native files, credentials or runtime qualification.

Native `[tools.trellis]` owns lifecycles, members, tags, changelogs and retry
policy. Native `[tools.trellis.ci]` owns `workflows`, `base`, `prepare_command`,
`qualify` and `finalize`. Do not duplicate these as Acme settings.
The reviewed generator fixes `release/pending`, job runners and secret
names. Reject previous canonical branch, runner, credential, qualification,
legacy-tag and lockfile overrides with field-specific migration guidance.
Do not translate them by rewriting project-owned native files or claim that
the current native generator supports arbitrary replacements.

Reject canonical `release_mode`, `workspace` and
`require_sbom_attestation`; explain native lifecycle/member configuration
and explicit `sbom_package` selection. Keep schema version 2, strict unknown
fields, Rust/schema agreement and existing Rust definitions unchanged.

An enabled canonical provider selects the complete native pipeline.
Reject any enabled legacy `release_intent` alongside it before writes:
it would introduce another release-PR writer. Preserve the existing standalone
Trellis intent fields, mode and caller when canonical execution is not enabled.
Do not remove working legacy preparation prematurely.

## Native workflow and trust contract

Use the native combined release workflow. Preparation and publication remain
separate jobs/responsibilities, not separate Acme coordinators.
Native push/manual events prepare; the native merged, same-repository
`release/pending` PR event publishes its exact merge revision. A manual run
does not authorize publication. Carry the selected revision through
qualification, artifacts, snapshots, publication and finalization.

Use normal native workflow enablement, event checks and repository protections.
Do not require `ACME_TRELLIS_RELEASE_ENABLED`, an extra live-PR reread,
superseding-release refusal or a separate preparation bundle/submit protocol.
The withdrawn
[tylerbutler/trellis#250](https://github.com/tylerbutler/trellis/pull/250)
is not a prerequisite.

The native preparation hook executes trusted base-branch code in the
App-bearing preparation job with an authenticated checkout. This is the
accepted trust model, not a secretless sandbox. Environment cleanup does not
provide isolation. Configure credentials only for their documented native
jobs; no `secrets: inherit` or publication/App secrets in qualification or the
isolated signer. Grant signing permissions only for selected signing.

For canonical execution require a supported local `ci.qualify.workflow`
connection. It receives string input `ref` and must run Acme's read-only
integration check at that exact revision alongside required project CI.
Optional native artifact outputs are `artifact_id` and `artifact_digest`;
native `ci.pack/unpack` owns the bounded revision/digest/file overlay.
Static interface validation does not prove that hosted jobs enforce it.

The optional native `ci.finalize.workflow` receives string inputs `ref` and
`packages` and returns evidence artifact ID/digest outputs. Use native
`release finalize` and `release status --github-release --json` for completion,
not an Acme receipt store. Generic evidence does not establish a selected
SBOM policy. Native inventories bind revision/files/digests, not workflow-run
identity or complete target coverage by themselves.

## Tool pins and preflight

Use safe regular-file reads, including ancestor checks. Require regular
UTF-8/LF root `gleam.toml` containing native `[tools.trellis]`, and exactly one
root `mise.toml` or `.mise.toml`. Reject root `trellis.toml` and
`.tool-versions` in this initial supported boundary, binding their absence
in the input inventory. Do not silently let an alternate native config or
toolchain change the generator's interpretation.

Require native `ci.workflows` to select `release`, optionally with `pr`.
Derive generated output paths from these values and the fixed two-path
allowlist, never from snapshot records. Record supported local qualification
and finalization workflow inputs under `.github/workflows/`; reject unsafe
paths and native generated outputs used as extension inputs.

Accept exactly one of `trellis` or `github:tylerbutler/trellis` in `[tools]`.
Require an exact SemVer string or a table containing only literal `version`.
Reject moving/ranged versions, ambiguous identifiers, paths and expressions.
Validate supplied Gleam/Erlang pins. SBOM selection additionally requires
exact Gleam, Erlang and licence_audit pins plus root `manifest.toml`;
licence_audit accepts its short or `github:tylerbutler/licence_audit` name.
Native graph/lifecycle resolution, not absent pins or a secret, establishes
whether Hex tools and credentials are required at runtime.

Capture/render/init do not execute Trellis, mise, Gleam, hooks or project
commands. Static parsing is not native semantic validation. Qualification
must identify actual source revisions, executable versions, command
interfaces and supported tool combinations before availability.

## External configuration baseline

Reuse [spec 0020's external-output boundary](0020-github-release-execution.md#approved-external-output-snapshot-amendment)
without changing cargo-dist format 1 or its behavior.

For Trellis use format 2, exactly one strict tool entry:
`module = "github-release-execution"`, `tool = "trellis"`, the exact declared
`version`, `validation_kind = "trellis-ci-generate-v1"`, validated `inputs`
and selected generated `outputs`. Keep these fields fixed; no record-defined
command or arbitrary generation options.

Inputs include `.mise.toml`, `.tool-versions`, `gleam.toml`, `manifest.toml`,
`mise.toml`, `trellis.toml` and selected local extension workflows.
Record lowercase whole-file SHA-256, or `null` for absent optional inputs.
Outputs are nonempty selected native workflow files with whole-file hashes.
Use deterministic path order and a final newline. This footprint detects
integration drift; it does not describe every source file or prove a release.

Ordinary recording captures inputs/outputs, verifies the installed
`trellis --version` against the declared exact pin, and runs only
`trellis ci generate --check`. It independently requires matching workflow
`TRELLIS_VERSION` when present and full-SHA remote action references: native
checks allow some pin edits. At the reviewed source, a mise-owned Trellis pin
removes the duplicate workflow variable; its absence is valid, not drift.
Reread inputs/outputs before accepting a new snapshot.
Failure or observed change produces no accepted metadata.

Reject malformed records, unknown fields, incompatible providers, unsafe
inventories, bad hashes and the former input-only
`acme-trellis-integration-v1` identity with migration guidance. Do not silently
reinterpret or overwrite an incompatible baseline. Paths and commands come
from supported config and code, never from record data.

`sync --check`, doctor and CI verification are tool-free and never refresh
metadata. Missing/stale baselines fail. Render/init do not create an
unvalidated baseline. Ordinary sync never installs tools or regenerates
workflows. Keep native inputs/outputs and external metadata outside managed
ownership, with existing staged-replacement, record-last, partial-I/O and
concurrent-writer limits.

## Fixed external-snapshot preparation

Use native `ci.prepare_command` to run a fixed Acme recorder after native
version/changelog/lockfile preparation and before release-PR commit/update.
Carry the approved config path consistently. Provision the pinned Acme
binary before claiming this connection can run in a generated job.

Reuse trusted-HEAD/config and managed-file protection. Permit expected
native release changes without implementing native planning; protect native
CI/lifecycle config, tool pins, generated workflows and factory metadata.
Validate through the same provider as ordinary sync, then write only
`factory/external-files.json`, in the same commit as the native changes.
Do not full-sync, adopt unrelated drift or rewrite a workflow.

Failed recording prevents a successful release-PR update. Unchanged
preparation must be repeatable. Qualification proves ordering and observed
failure behavior against the actual native interface; it does not claim
rollback or credential isolation. Verification never refreshes a stale
snapshot after the release merges.

## Workspace and native qualification

Preserve dependency-order publication, package tags, partial native recovery
and retry of a failed lockfile follow-up without repeating package writes.
Native settings remain authoritative. Do not add a factory `workspace` mirror.

Require successful exact-revision qualification before Hex publication or
tagging. Preserve original archive/SBOM digests, same-run producer identity
and required target proofs through native artifacts. A same-SHA artifact from
another run or a wildcard path is not by itself complete qualification.
Use controlled native/action executions rather than another job-policy
interpreter or copied coordinator.

The reviewed native generator lacks a bounded App-authenticated post-release
lockfile-PR interface. Qualification must establish the actual missing
primitive before upstream work; do not put App credentials in the
permission-limited finalizer. Missing baseline support keeps task B incomplete.

## Hex SBOM evidence

Selecting `sbom_package` selects generation, verification, attestation and
attachment together. There is no independent attestation flag, separate public
SBOM workflow or Acme archive-verifier helper. With no selection, skip the
entire path; do not promise legacy unattested attachments remain.

Start with one approved root Hex package with a native `hex` lifecycle. Read
its literal name/version at the approved merge. Match the configured selection
and reject multiple eligible packages, mixed/workspace publication or
unsupported source-bundle/adapter inputs before publication.

Delegate reproducible CycloneDX generation and dependency/version/scope checks
to pinned native licence_audit. Keep the original JSON bytes, including the
copy embedded in `priv/<package>.cdx.json`. Require a fresh original-operation
`trellis.publish/1` report, successful command result, selected package/version
and outcome `matched`. Reject missing/stale/malformed evidence and all other
outcomes, including `skipped`, `staged`, `blocked`, `failed` and `unknown`.
A later registry match does not prove the original operation or uploader.

Use qualified native verification to independently download the public
tarball, bind its digest to original report/registry evidence and compare the
embedded SBOM with the original bytes. Different timestamps/member order do
not themselves fail; normalization does not invent provenance. Qualify actual
native archive/size boundaries, including malformed/truncated/duplicate/link
fixtures. Do not implement an Acme archive parser.

The isolated signer has no product checkout, scripts, Hex key or App
credentials. It verifies source/digest bindings, independently downloads the
tarball, and attests that tarball as subject with the original CycloneDX bytes
as predicate. Verify repository, source SHA, signer workflow/revision, subject
digest and predicate binding. SBOM-only attestation or provenance alone fails
the selected policy.

Missing/failed/cancelled/skipped required signing blocks tagging, asset
finalization, completion and successor preparation. Exact tags are immutable;
reject conflicting assets rather than overwrite them. Moving-series tags
are distinct. A published Hex package is not rolled back after later failure.

## Recovery and migration

Use the approved revision, qualified workflow revisions and committed snapshot.
Native event/recovery handling supplies release authorization; add no
Acme-specific live-PR gate. Completed releases are no-write results.

Retry signing/finalization only with retained successful original publisher
outputs and original SBOM bytes. Each signing attempt repeats verification;
duplicate valid attestations are acceptable. A registry-derived
`release handoff` does not replace original-operation evidence.
An already-public `skipped` result on a full publisher rerun is not `matched`.
Lost artifacts, missing outputs, conflicting revisions and uncertain writes
require human review; never republish, regenerate original evidence from
current main or backfill historical attestations as a workaround.

Only native Trellis retries confirmed non-writes within native retry bounds.
Do not wrap the whole publisher command in workflow retries.
[tylerbutler/trellis#241](https://github.com/tylerbutler/trellis/issues/241)
tracks a separate read-only verification primitive, not an already qualified
dependency.

Migration rejects legacy canonical overrides with concrete native guidance,
then performs a reviewed ownership/required-check handoff. Remove only
unedited owned legacy assets. Edited owned helpers block writes; authored
publishers are never silently removed. Resolve incomplete releases and retain
one release-PR writer and one publisher. Required contexts such as legacy
`Changelog` versus native `Trellis` need explicit handoff, not automatic
ruleset edits. Keep legacy functionality until the complete replacement ships.

## Doctor, retries and assurance

Doctor statically checks native inputs/pins, external baseline, owned adapter
bytes, supported native connections and required native secret names through
read-only APIs. It does not check an Acme activation variable. Denied/failed
secret-name queries are `UNVERIFIED`, not absence or success.
Without native graph execution, omitted Hex tools/credentials do not establish
git-only sufficiency; report the runtime obligation as `UNVERIFIED`.

Doctor never reads secret values, runs native tools, refreshes snapshots,
repairs state or activates workflows. `doctor --fix` rejects canonical Trellis
before GitHub access. Matching hashes/names do not prove authenticity,
scopes, permissions, hosted execution, artifact retention or exclusive writers.

## Bounded implementation and acceptance

The owner-approved amendment covers the revised bounded tasks below, not
operational consent or automatic dispatch under later-spec rules.
The owner approved dependent-branch development against the plan at
`ae8e0b6d8c912d0945de9590a9a8739931fe6dd6`. Recorder, B and C development
may proceed before prerequisite PRs merge. This permits removal of #379's
development-blocking label; it does not qualify missing native contracts
or authorize execution, human merge, release or activation.

| Task | Bounded deliverable | Prerequisite |
| --- | --- | --- |
| U / #378 | Exact native generator/hooks/artifact/finalization qualification, source-addressed offline evidence and explicit gaps | Revised approved native-first scope; separately scoped upstream primitives |
| A / #377, #381 | Minimal canonical config/schema, native input/output capture and checked external snapshots; canonical public execution unavailable | Approved amendment; preserve schema 2, legacy intent and Rust/cargo-dist behavior |
| Recorder | Fixed metadata-only preparation with native ordering/failure evidence | A provider and verified native preparation interface; a separate task if outside #379 |
| B / #379 | Native connection, thin Acme check/doctor adapters and safe legacy handoff, including baseline native/workspace/lockfile behavior | A/U contracts and evidence; dependent-branch development may precede their merges; verify required native contracts before availability |
| C | Strict root-Hex evidence/signing/finalization qualification and recovery | B contract and implementation; dependent-branch development may precede its merge; qualify actual producer/verifier interfaces and tool/action matrix before availability |
| Onboarding / #380 | Released complete git-only path with authored CI and native configuration | Human-merged implementation and supporting Acme/Trellis releases |

Acceptance requires Rust/schema agreement and explicit migration errors;
native-derived safe path inventories and alternate-file absence;
actual pinned generation checks with input/output rereads; tool-free
non-refreshing verification; unchanged Rust/legacy fixtures; safe ownership
and required-context handoff; pre-commit recording; and actual native
qualification/recovery evidence. Wrong-run/target proofs and missing original
evidence must fail the selected policies.

Run focused tests, applicable workflow lint and `just check`.
Offline evidence is not hosted artifact, permission, signing or publication
evidence. Report exact commands, results and unavailable checks.

## Non-goals and human gates

No second publisher/coordinator, native config rewrite, Acme archive parser,
generic configurable factory hook, new preset, historical evidence backfill,
installed-factory hotfix or consumer migration.
Human merge, credential provisioning, releases, target adoption,
workflow activation, hosted/paid qualification and live publication retain
their separate approvals. Hash tracking detects drift, not tool authenticity
or correctness of every native setting.
