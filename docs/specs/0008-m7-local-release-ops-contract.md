# M7: local workers, provenance and operations

**Status: deferred optional tracks; no umbrella implementation or activation approval.**

## Goal and basis

Keep local workers, release provenance and operations as independent optional
tracks. Each addresses a different need and requires bounded track-specific
scope and review before implementation. Follow the
[merged roadmap](https://github.com/tylerbutler/acme/blob/main/docs/specs/0001-bootstrap.md#next-milestones)
and [factory boundaries](https://github.com/tylerbutler/acme/blob/main/docs/adr/0001-factory-boundaries.md).
This umbrella records direction; it selects no track, vendor or rollout.
Optional workers and ops must not delay basic project onboarding.

## Required outcomes

| Track | Input and output | Required boundary |
| --- | --- | --- |
| `build-local` | Approved dependency graph to separate worker PRs | Only independent, owner-approved tasks; bounded worktrees and workers |
| `release` | Approved main/tag to versioned artifacts and provenance | Verify artifact identity before consumption or deployment |
| `ops` | Errors, flakes, drift and cost evidence to actionable issues | Read-only agents, bounded safe outputs, deduplicated ownership |

Use typed config, manifests, doctor checks, pinned tools and
[M3 ownership](https://github.com/tylerbutler/acme/blob/main/docs/specs/0004-m3-render-sync-contract.md)
where a later track needs managed assets. Do not add a generic worker/provider
framework to satisfy the umbrella. Research, implementation and rollout are
separate decisions for each track.

### Optional local-worker track

- Issues and native dependencies remain shared state, not a private scheduler
  queue. Each worker issue needs owner build approval; an epic or bot comment
  cannot apply ready labels. Give independent workers separate worktrees,
  branches and PRs. Dependency completion means accepted merged work, not
  merely a finished agent run.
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

- Release only reviewed code through a pinned build path. Bind artifacts,
  source/tag, digest and attestation; reject tampering, wrong identity and
  missing proof. Use `gh attestation verify` where supported. Verify current
  platform/plan support first; a signed-tag fallback needs explicit approval
  and must not be described as equivalent attestation evidence.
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

## Future track-specific acceptance

Apply only the scenarios for an explicitly selected, approved track. No scenario
below has been run by this planning PR, and no combined live epic is required
to start another track's design or core onboarding.

1. Local-worker fixtures have two independent tasks and one dependent task. Only the
   first pair run concurrently; the dependent task waits for merged inputs.
   A conflict or exhausted retry/concurrency limit stops dispatch explicitly.
2. A separately approved local-worker live epic produces separate small PRs
   that pass the selected required gates and owner-approved merge policy.
   No worker or scheduler can promote its own issue or merge.
3. Provenance fixtures accept the correct source/artifact identity and reject
   tampered artifacts, mismatched tags and absent/invalid evidence.
4. Repeated ops signals do not create an issue flood or duplicate a repair
   owner. Missing access, stale data and collection failures are visible.
5. Automated tests use fake services and synthetic data. Live workers, release
   publication and scheduled paid runs each need separate owner approval.

## Independent dependencies and decisions

| Track | Decisions before a bounded implementation |
| --- | --- |
| Local workers | Select the observed need and supported worker interface; define shared state, isolation, concurrency/time/spend limits, cancellation/recovery and merge policy. If the scope selects M6 gates, wait for their accepted implementation and rollout. |
| Release provenance | Select build/signing identity, artifact/source binding, supported attestation verification, approval and installation policy, and any explicit lower-assurance fallback. Keep the existing manual release route distinct. |
| Ops | Select evidence sources, permitted read access, schedule/event scope, deduplication and repair ownership, safe outputs and cost limits. |

M5 is [accepted](https://github.com/tylerbutler/acme/issues/33); preserve its
recorded test waivers. The [M6 draft](https://github.com/tylerbutler/acme/pull/36)
remains deferred, not a universal prerequisite for M7 tracks or onboarding.
Do not serialize these tracks through one whole-M7 exit gate.

After the owner selects a concrete need, review and merge bounded track-specific
scope and obtain separate implementation approval. Do not create implementation
issues or split PRs merely to populate this roadmap. An unsupported selected
track stays blocked; an unselected track supplies no completion or qualification
claim. The umbrella tracker coordinates these choices and is not executable.

## Non-goals and approval

No L4, automatic merge, unbounded retries, silent provider fallback, real
workers, publication, scheduled automation, new secrets or runtime changes
in this planning PR. Profile expansion requires its own accepted scope.

Keep the milestone tracker unassigned, blocked and never `ready-for-agent`.
Scope only owner-selected tracks into bounded work later. Existing
Intake/Build-cloud approval does not authorize these new loops or paid runs.
