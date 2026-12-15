# M7: local workers, provenance and operations

**Status: deferred optional tracks; no umbrella implementation or activation approval.**

## Goal and basis

Keep local workers, release provenance and operations as independent optional
tracks. Each addresses a different need and requires bounded track-specific
scope and review before implementation. Follow the
[merged roadmap](https://github.com/tylerbutler/acme/blob/main/docs/specs/0001-bootstrap.md#next-milestones)
and [factory boundaries](../adr/0001-factory-boundaries.md), with
[ADR 0002](../adr/0002-modular-factory-composition.md), merged in
[#162](https://github.com/tylerbutler/acme/pull/162), governing composition.
This umbrella records direction; it selects no track, vendor or rollout.
Optional workers and ops must not delay basic project onboarding.

## Current baseline and neighboring contracts

Use the merged evidence below to distinguish delivered runtime from accepted
design. This umbrella grants no implementation or operational approval for
the deferred tracks.

| Area | Merged evidence and remaining boundary |
| --- | --- |
| Rust-library support | [#163](https://github.com/tylerbutler/acme/pull/163) and [#164](https://github.com/tylerbutler/acme/pull/164) implement [spec 0014](0014-rust-library-preset.md), including root-aware commands and generated/existing CI. A supporting release and target adoption remain separate; existing-CI doctor checks do not certify authored workflow execution. |
| Existing Rust CLI | [Spec 0018](0018-existing-rust-cli-compatibility.md) merged in [#168](https://github.com/tylerbutler/acme/pull/168). Current runtime still rejects existing CI for the CLI preset; the contract does not prove trellis compatibility or onboarding. |
| Shared configuration | [Spec 0019](0019-namespaced-factory-config.md), merged in [#169](https://github.com/tylerbutler/acme/pull/169), and the decisions in [#172](https://github.com/tylerbutler/acme/pull/172) require namespaced acme settings, strict acme validation and foreign-text preservation. Main still reads root-level config at this refresh; the accepted layout adds no generic provider schema or enabled M7 module. |
| GitHub release execution | [Spec 0020](0020-github-release-execution.md) merged in [#170](https://github.com/tylerbutler/acme/pull/170). [#167](https://github.com/tylerbutler/acme/issues/167) tracks its bounded implementation; the merged spec explicitly withholds build and operational approval. Current config rejects enabled release stubs, and the catalog ships no release implementation or owned outputs. |

### Composition, ownership and evidence

Keep ADR 0002's capability, implementation, exact asset ownership and observable
evidence distinct. A human responsibility needs no dummy automation module.
Existing external automation remains distinct from manual work and grants acme
no ownership of its authored files. Reuse built-in manifests and supported
selection; this proposal creates no provider framework or universal module API.

One accountable system owns each dispatch, repair or publication responsibility.
Selecting or rendering a provider does not prove it ran, met a consuming gate
or published an artifact. Required assurance stays unknown when evidence is
missing, stale or unauthenticated; a provider name, hash or generic acknowledgment
cannot replace stronger required proof. Unselected optional capabilities create
no additional onboarding gates.

### Bounded release execution is separate

Spec 0020 owns the GitHub binary-release contract; do not duplicate it here.
Release intent collects changes, version and notes in a dedicated release PR.
Its human merge supplies the execution handoff, distinct from an ordinary
code-change merge. The selected cargo-dist implementation must validate and
build that exact merged revision, then verify the published GitHub assets.
It requires neither `cargo publish` nor crates.io credentials.

Keep project-owned cargo-dist configuration, intent tooling and existing
publishers under their own ownership. Selection does not activate publication
or transfer that responsibility. Follow spec 0020 for its supported targets,
captured bytes, permissions, retry rules, evidence and acme-first qualification.
Its optional attestations must pass when selected; they do not establish the
broader M7 provenance assurance below. Optional Homebrew publication has a
separate owner and result.

The bounded execution design does not select local workers, broader provenance
or ops. Those tracks do not gate #167, and this umbrella cannot authorize its
implementation, activation or publication. Existing manual releases do not
prove that reusable execution exists.

## Outcomes for later selected tracks

| Track | Input and output | Required boundary |
| --- | --- | --- |
| Local workers (`build_local`) | Authorized bounded tasks and dependencies to separate worker PRs | Only independent, build-authorized tasks; bounded worktrees, workers and explicit isolation |
| Broader release provenance | Captured release artifacts and production records to scoped verification evidence | Verify artifact/source identity and selected assurance before consumption or deployment; do not replace spec 0020 |
| `ops` | Errors, flakes, drift and cost evidence to actionable issues | Read-only agents, bounded safe outputs, deduplicated ownership |

Use typed config, manifests, doctor checks, pinned tools and
[M3 ownership](https://github.com/tylerbutler/acme/blob/main/docs/specs/0004-m3-render-sync-contract.md)
where a later track needs managed assets. Do not add a generic worker/provider
framework to satisfy the umbrella. Research, implementation and rollout are
separate decisions for each track.

### Optional local-worker track

- Issues and native dependencies remain shared state, not a private scheduler
  queue. Verify each worker task's build authorization and prerequisites under
  the [standing policy](../../AGENTS.md#build-authorization); an epic, bot comment
  or completed agent run cannot authorize children. Agents cannot apply the
  owner-only ready label. Give independent workers separate worktrees, branches
  and PRs. Required implementation dependencies need human merges; required
  manual acceptance needs recorded evidence.
- Worktrees separate checkout files, not worker context, credentials or trust.
  Define and verify those isolation boundaries before claiming them. Keep
  private holdout cases outside builder access and preserve any selected M6
  exact-head, independence and runner-isolation requirements.
- Require explicit concurrency, retry, time and spend policies. Stop on
  conflicts, failed gates, unsupported dependencies or exhausted limits.
  One system owns dispatch, CI repair and each other responsibility; resolve
  overlap with Copilot/ops before enabling another loop. Never auto-merge.
- Orchestrator.inc is an unverified historical candidate, not a selected or
  supported integration. It is not an onboarding prerequisite. If the owner
  later selects an external worker, verify its interface, headless operation,
  authentication, license and stop/resume behavior before designing against it.
  Do not invent an API or silently substitute another service.

This track does not resume the paused dispatch coordinator or claim store.
A later local-worker scope must resolve overlap and obtain explicit owner
reprioritization before changing those systems.

### Optional release-provenance track

- Define the consuming assurance gate before choosing additional provenance.
  Release only reviewed code through a pinned build path. Bind captured
  artifacts, source/tag, digest and required production evidence; reject
  tampering, wrong identity and missing required proof. Use `gh attestation verify`
  where supported. Verify current platform/plan support first; a signed-tag
  fallback needs explicit approval and cannot satisfy an attestation requirement
  or carry an equivalent assurance claim.
- Spec 0020 already requires revision-bound publication records and
  downloaded-byte checks. Reuse that evidence where it meets the selected
  consumer's contract. Checksums and GitHub attestations alone do not prove
  independent review, reproducible builds, isolated holdout or application
  signing. Do not make this broader track a prerequisite for its GitHub-only
  path or turn its optional attestations into a universal requirement.
- Acme's manually built, tagged and hashed releases remain separate evidence.
  The [v0.6.0 tag](https://github.com/tylerbutler/acme/tree/v0.6.0) exists and
  [its reviewed adoption](https://github.com/tylerbutler/acme/pull/160) merged.
  Do not describe those releases as products of a future automated provenance
  module or claim they meet its full attestation contract. Define signing
  identity, release approval, target platforms and installation/verification
  policy before implementing. A matching manual release remains sufficient
  for basic onboarding; automated provenance is an optional additional claim.

### Optional ops track

- Ops creates or updates bounded, deduplicated issues from documented
  schedules/events. Propose a regression test, lint, instruction or scenario
  for each failure; do not edit protected guidance or private scenarios
  automatically. Spend reports must distinguish main-agent limits from other
  bills. Reports may propose changes, not silently disable or enable modules.
- Keep observation separate from repair, deployment and publication authority.
  Missing access, stale observations and collection failures remain visible;
  they cannot establish a healthy result or authorize a competing repair loop.

## Future track-specific acceptance

Apply only the scenarios for an explicitly selected, approved track. No scenario
below has been run by this planning PR, and no combined live epic is required
to start another track's design or core onboarding.

1. Local-worker fixtures have two independent tasks and one dependent task. Only the
   first pair run concurrently; the dependent task waits for merged inputs.
   A conflict or exhausted retry/concurrency limit stops dispatch explicitly.
2. A separately approved local-worker live epic produces separate small PRs
   that pass the selected required gates and human merge policy. Each task
   has verified build authorization; no worker or scheduler can authorize
   its own new scope, apply the owner-only ready label or merge.
3. Provenance fixtures accept the correct source/artifact identity and reject
   tampered artifacts, mismatched tags and absent/invalid evidence.
4. Repeated ops signals do not create an issue flood or duplicate a repair
   owner. Missing access, stale data and collection failures are visible.
5. Automated tests use fake services and synthetic data. Live workers, release
   publication and scheduled paid runs each need separate owner approval.

## Independent dependencies and decisions

| Track | Decisions before a bounded implementation |
| --- | --- |
| Local workers | Select the observed need and supported worker interface; define shared state, context/credential isolation, concurrency/time/spend limits, cancellation/recovery and merge policy. If the scope selects M6 gates, wait for their accepted implementation and rollout. |
| Broader release provenance | Define the consumer's unmet assurance need beyond spec 0020, build/signing identity, artifact/source binding, verification and installation policy, and any explicit lower-assurance fallback. Keep the existing manual release route distinct. |
| Ops | Select evidence sources, permitted read access, schedule/event scope, deduplication and repair ownership, safe outputs and cost limits. |

M5 is [accepted](https://github.com/tylerbutler/acme/issues/33); preserve its
recorded test waivers. The [M6 draft](https://github.com/tylerbutler/acme/pull/36)
remains deferred, not a universal prerequisite for M7 tracks or onboarding.
Do not serialize these tracks through one whole-M7 exit gate.

After the owner selects a concrete need, settle bounded track-specific scope,
acceptance scenarios, non-goals and prerequisites. Follow
[build authorization](../../AGENTS.md#build-authorization), adopted in
[#174](https://github.com/tylerbutler/acme/pull/174): a qualifying human merge
of an implementation-ready spec authorizes its linked bounded tasks once
prerequisites are satisfied, without a second build or assignment approval.
Verify human merge metadata, task coverage, current dependencies, required
manual evidence and existing work before assignment or implementation.
The owner's ready-label and direct-approval routes remain available.

[Spec 0021](0021-build-approvers.md), merged in
[#171](https://github.com/tylerbutler/acme/pull/171), defines future explicit
build-approver lists and roles. It does not implement that guard or qualify
organization repositories; installed Build-cloud still uses the owner-only
ready-label route. Neither contract changes human merge authority or who
approves config, operations, paid runs and publication.

This design-only umbrella is not implementation-ready and authorizes no build.
Historical documentation merges do not gain retroactive authorization;
unresolved decisions and explicit pauses still block affected work. Do not
create implementation issues or split PRs merely to populate this roadmap.
[Spec 0022](0022-spec-implementation-issue-lifecycle.md) merged in
[#178](https://github.com/tylerbutler/acme/pull/178) defines a future opt-in
handoff for bounded authoring tasks, not automatic children for this tracker.
This proposal adds no implementation handoff or retrospective issue migration.
An unsupported selected track stays blocked; an unselected track supplies no
completion or qualification claim.

## Non-goals and approval

No L4, automatic merge, unbounded retries, silent provider fallback, real
workers, publication, scheduled automation, new secrets or runtime changes
in this planning PR. Profile expansion requires its own accepted scope.

Keep the [milestone tracker](https://github.com/tylerbutler/acme/issues/34)
unassigned, blocked and never `ready-for-agent`. Scope only owner-selected tracks
into bounded work later. Build authorization does not authorize code merge,
release publication, credential or repository provisioning, live adoption or
repairs, automation activation or new paid acceptance runs. Existing
Intake/Build-cloud operational approval does not authorize these new loops.
