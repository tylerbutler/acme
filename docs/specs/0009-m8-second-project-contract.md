# M8: second-project acceptance

**Status: revised draft acceptance plan; no implementation or target execution
approval. Readiness snapshot: 2026-12-15 UTC.**

## Goal and basis

Qualify core factory onboarding and portability on
[tylerbutler/tiny-update-check](https://github.com/tylerbutler/tiny-update-check),
an existing Rust library whose authored CI and toolchain must stay intact.
Keep fresh-template onboarding as a distinct route. Follow the
[merged roadmap](https://github.com/tylerbutler/acme/blob/main/docs/specs/0001-bootstrap.md#factory-value-and-portability)
and [factory boundaries](https://github.com/tylerbutler/acme/blob/main/docs/adr/0001-factory-boundaries.md).
Portability evidence does not establish reduced owner effort on acme itself.
The value/portability clarification merged in
[#112](https://github.com/tylerbutler/acme/pull/112); it is not pending.

The owner merged [ADR 0002](../adr/0002-modular-factory-composition.md) in
[#162](https://github.com/tylerbutler/acme/pull/162). Apply its distinction
between capability, implementation, exact asset ownership and observable
evidence. That design merge supplies no generic composition runtime or
permission to adopt an existing tool's files.

Separate core onboarding from optional full review/holdout/provenance
qualification. Completing all of M6 or M7 is not a prerequisite for the core
journey. Deferred workers and ops must not delay it.

## Selected target and core prerequisites

The owner selected the existing-library route and preservation of authored CI,
with acme managing only the selected factory assets. Use the merged
[Rust-library contract](https://github.com/tylerbutler/acme/blob/main/docs/specs/0014-rust-library-preset.md)
and its [design revision #161](https://github.com/tylerbutler/acme/pull/161).
The owner merged library selection/preflight
[#116](https://github.com/tylerbutler/acme/issues/116) through
[#163](https://github.com/tylerbutler/acme/pull/163) and public command
integration [#117](https://github.com/tylerbutler/acme/issues/117) through
[#164](https://github.com/tylerbutler/acme/pull/164). Current main supports
root-aware render, init, sync/check, compile and read-only doctor for Rust
libraries in generated and existing CI modes. Those implementation results
are not target onboarding evidence.

Core execution still needs a matching supporting released/installed binary
and owner-approved bounded target scope. At this snapshot, v0.6.0 is the latest
version tag and precedes #163/#164; GitHub lists no Releases. Neither that tag
nor [acme adoption #160](https://github.com/tylerbutler/acme/pull/160) supplies
the new library support. Track release/readiness gaps under
[#113](https://github.com/tylerbutler/acme/issues/113). Use a concrete acme pin
matching the installed binary and reviewed source revision, not HEAD, an
unreleased checkout, a hidden patch or bootstrap mode. This plan selects no
release number and authorizes no publication or installation.

Preserve the target's edition 2024 package, Rust 1.89 authored toolchain,
package MSRV 1.87, `src/lib.rs`, committed lockfile, examples/benches and
bounded Cargo config. The library contract defines validation limits; this
plan does not authorize edits to make unsupported inputs fit.

The [M4 installation contract](https://github.com/tylerbutler/acme/blob/main/docs/specs/0005-m4-init-template-contract.md)
and [M5 module contract](https://github.com/tylerbutler/acme/blob/main/docs/specs/0006-m5-agent-modules-contract.md)
remain the shared baseline. M4 is closed with recorded sample exceptions.
The [M4 record](https://github.com/tylerbutler/acme/issues/35) reports
3h 44m 30s, missing the under-30-minute target; the owner also waived direct
human CLI invocation and asked the agent to invoke init after config review.
[M5 is accepted](https://github.com/tylerbutler/acme/issues/33), including the
[waived staged/live tests](https://github.com/tylerbutler/acme/issues/95);
do not describe that waiver as passing evidence on this target.

## Readiness sequence and config compatibility

Follow the merged roadmap without treating design merges as runtime delivery:

| Step | Current evidence | Remaining qualification |
| --- | --- | --- |
| Existing-library support, then tiny-update-check | #163/#164 delivered library runtime on main | Supporting release/install, reviewed config and separate target consent; then the core journey below |
| Existing-CLI compatibility, then trellis | The owner merged [spec 0018](0018-existing-rust-cli-compatibility.md) in [#168](https://github.com/tylerbutler/acme/pull/168); [#180](https://github.com/tylerbutler/acme/issues/180) tracks runtime work | Current main rejects Rust CLI with existing CI; require implemented command/ownership/doctor checks and a supporting release before later target onboarding |
| Shared config document | The owner merged [spec 0019](0019-namespaced-factory-config.md) in [#169](https://github.com/tylerbutler/acme/pull/169) and policy decisions in [#172](https://github.com/tylerbutler/acme/pull/172) | [#179](https://github.com/tylerbutler/acme/issues/179), with open [#184](https://github.com/tylerbutler/acme/pull/184), has not delivered namespace support on main |
| Configured build approvers | The owner merged [spec 0021](0021-build-approvers.md) in [#171](https://github.com/tylerbutler/acme/pull/171) | [#175](https://github.com/tylerbutler/acme/issues/175) tracks runtime/config/workflow alignment; main still uses `solo`, no approver fields and owner-only Build-cloud guards |

Review the release, schema and config as one compatible set before onboarding.
Current main still reads root-level config. Spec 0019 instead requires `[acme]`
with schema version 0, no legacy fallback, strict acme validation and preserved
foreign content. After its implementation, init must copy the complete approved
document bytes; other commands must not rewrite them. Foreign-only changes must
not alter normalized-acme compiled binding. Spec 0021 then requires approver
logins/roles, removes `solo` and renames the gate to
`approver-ready-for-agent`; those typed-field changes require fresh compiled
review inputs. Do not mix future syntax with an older binary or infer support
from a merged spec or an open implementation PR.

If the selected onboarding config uses either new contract, its runtime,
supporting release and reviewed migration are prerequisites. Do not impose
unselected config changes or existing-CLI work on library qualification.
No release version, target migration or rollout choice follows from this plan.

Trellis remains the later existing-CLI readiness case, not an additional target
for this revision to execute. Preserve its authored CI, optional toolchain
arrangement, build script, examples/test fixtures and release tooling under
spec 0018. It is a Rust CLI for Gleam workspaces, not a Cargo workspace or a
Gleam implementation. Recheck its revision, inputs and exact contexts during
separate target review; a target-shaped fixture does not qualify trellis.
After onboarding, record useful routine changes on each project and acme.
Keep portability results separate from owner-effort or factory-value claims.

## Two starting routes

| Route | Starting point | Required distinction |
| --- | --- | --- |
| Existing repository: selected next target | Read the library's existing brief, project inputs, workflows and settings; author only missing approved factory inputs | Do not create a repository, copy a template over it, replace its CI/toolchain or claim CI ownership from matching file names |
| Fresh template: separate supported route | Use the published pinned template and authored inputs for a supported preset, initially Rust CLI | Record template version and any separately approved repository creation; do not describe the existing library as this route |

Both routes require approved config and reviewed generated output. Selecting
one does not prove the other. Keep the M4 under-30-minute init target attached
to its template/sample scope; do not invent that timing result for this target.

The current acme-template stub still uses root-level config, `solo`, the
owner-named gate and acme v0.2.0. Spec 0019 requires a separate coordinated
template update of the stub, bundled schema and interview guidance after
namespace runtime and a supporting release. Include spec 0021's required
fields/removals when selecting a binary that implements that contract. Keep
the template inactive by default and verify its binary/schema/compiler pins
together. An old template copy proves neither namespace nor approver support.
Template edits need their own authorized task/PR; this plan makes no
cross-repository change.

## Core acceptance journey

1. **Inspect and approve:** record the target revision, installed supporting
   binary path/version/hash and release revision/tag, matching schema, source
   prerequisites, current workflows and relevant repository settings. Interview
   only unresolved choices. A human approves the brief, complete config,
   path risks, selected modules, required-check names and cost limits.
   Record credentials by name only. No secret values enter public evidence.
2. **Select existing CI:** set `modules.ci.management = "existing"` with empty
   commands/step-name lists and exact approved status contexts. Confirm names
   from repository evidence, not concatenated workflow/job display names.
   Verify their GitHub Actions application identity against the supported
   ruleset; do not map unrelated status providers into that contract.
   Review the exact factory inventory. Do not generate or adopt CI workflows
   or setup actions, even if authored files use generated-mode paths.
3. **Generate and review:** use root-aware preflight and init to prepare one
   local change set; use sync for an already configured project. Review config
   bytes, inventory and ownership records. Preserve source, tests, workflows,
   toolchain, Cargo config and other authored files. Required checks for the
   onboarding PR must pass before human merge; record actual run/head evidence.
   Do not hand-fix rendered output or infer success from a test's existence.
4. **Verify settings and evidence limits:** run read-only doctor against the
   selected assets and supported repository settings, including exact required
   contexts. Authored CI semantics, feature/MSRV coverage and executed results
   need owner-reviewed workflow/run evidence; doctor does not certify them.
   Record any drift or unavailable evidence. Provisioning or repairs need
   separate approval and cannot follow implicitly from init or a clean report.
   Current `doctor --fix` rejects library and existing-CI configs before GitHub
   access. Spec 0018's possible repair extension remains a deferred optional
   follow-up under #113, not a core-onboarding dependency.
5. **Prove lifecycle:** repeat sync and `sync --check`; both must be clean with
   no metadata drift or authored-file changes. Exercise an approved supported
   config change and an explicit version-pin upgrade with matching binaries.
   Use controlled versioned fixtures if a second supporting release is not
   available; do not invent a published release or claim a real target upgrade.
   Review exact changed inventory and repeat-check results. Controlled fixtures
   may also demonstrate modified-owned-file and conflicting-unowned-file
   rejection without risking the target. Label fixture evidence separately
   from real target evidence, and preserve CI ownership-handoff rules.
6. **Record the boundary:** show which core claims passed and which remain
   unknown. If an engine fix is needed, fix it upstream, publish an approved
   supporting release and repeat the affected checks; do not add hidden local
   patches or undocumented setup commands. Incomplete upgrade/conflict evidence
   limits lifecycle qualification, not permission to skip it.

This journey qualifies configuration, ownership and portability. It does not
claim an activated agent loop, independent review, private holdout or automated
release attestation.

## Optional operational and full qualification

Only a separate owner-approved scope may select additional qualifications:

- **M5 agent loop:** if selected, preserve explicit compilation and reviewed
  source/lock/helper inputs. Record separately approved staged/live evidence
  for Intake, authorized assignment, a draft build PR, required gates and
  human merge. Verify build authorization under the policy below. The installed
  Build-cloud route still requires the owner actor/rerun and ready label;
  no spec-merge trigger or configured-approver enforcement exists yet.
  Selecting factory assets or merging config does not activate workflows
  or authorize paid tests.
- **Independent review/private holdout:** wait for accepted implementation and
  rollout of the [deferred M6 proposal](https://github.com/tylerbutler/acme/pull/36).
  Bind authenticated results to exact heads, prove model independence and
  preserve scenario/credential isolation. Unknown evidence blocks this claim.
- **Automated release provenance:** first select and accept bounded scope under
  the [deferred M7 proposal](https://github.com/tylerbutler/acme/pull/40), then
  verify the implemented artifact/source/attestation contract. Existing manual
  build/tag/hash evidence does not prove that future full contract.

The owner merged the narrower
[GitHub binary-release contract](0020-github-release-execution.md) in
[#170](https://github.com/tylerbutler/acme/pull/170). It defines release intent
separately from execution and requires qualification on acme before trellis.
It supplies no release runtime: main still rejects enabled `modules.release`.
An approved manual release can supply the supporting onboarding binary without
waiting for that module or the M7 umbrella. If automated release execution
later enters selected scope, require its own revision-bound publication and
artifact evidence; do not infer full provenance from optional attestations.
Preserve trellis's existing release tooling unless a separate adoption
explicitly changes ownership.

Full review/holdout/provenance qualification needs evidence for all three
capabilities. A narrower selection qualifies only its named capabilities.
Do not label core success as full qualification, or an unselected/unavailable
gate as passed. Local workers and ops are independent optional tracks, not
prerequisites for core or for the other advanced claims.

## Evidence and closure

Keep a versioned, non-sensitive record of target/config/CLI versions, template
version only where used, reviewed inventory and hashes, PR/run links, actual
check names, settings observations, timings and unresolved gaps. Use exact-head
evidence; distinguish static validation, fixture results and actual target
execution. Separate owner effort from elapsed time and external waits.
Public evidence excludes secrets, private cases and scenario-bearing artifacts.

Close a bounded core acceptance task only for the scope its evidence proves.
Keep missing lifecycle or optional qualification explicit. This tracker does
not require completing the whole M6/M7 umbrella, and core completion does not
close those deferred tracks. No new implementation issues or split PRs are
created just to populate this plan.

## Non-goals and approval

No target changes or execution in this documentation revision. No repository
or secret creation, paid tests, module/workflow activation, dispatch changes,
publication, product features, automatic merge or generated-file hand patches.
Keep the milestone tracker blocked, unassigned and without `ready-for-agent`.
This design-only plan and tracker authorize no bounded implementation task.
Follow [build authorization](../../AGENTS.md#build-authorization), adopted in
[#174](https://github.com/tylerbutler/acme/pull/174): a qualifying human merge
of an implementation-ready spec can authorize its linked bounded tasks once
prerequisites are satisfied, without another build or assignment approval.
Verify human merge metadata, task coverage, required implementation/manual
evidence and absence of duplicate work; preserve existing owner approval routes.
Do not reinterpret historical design merges or this proposal as authorization,
or resume paused M6/M7 work. Release publication, credentials/provisioning,
live target adoption/repairs, activation and paid acceptance retain separate
owner consent. A human still reviews and merges code.
