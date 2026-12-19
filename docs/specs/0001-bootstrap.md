# M0: the first factory

## Goal

Create `tylerbutler/acme` as a public Rust repository with the minimum hand-built
factory. Use the Rust template as a basis. These files define the first
renderer fixtures, not a claim that the CLI exists.

## Inputs and outputs

| Stage | Input | Output | Gate |
| --- | --- | --- | --- |
| Intake | Admin-opened issue | Labels and clarification comment | Goal, acceptance scenarios, non-goals |
| Spec | Triaged issue and brief | Human-written spec | Owner adds `ready-for-agent` or assigns Copilot |
| Build-cloud | Approved issue and spec | Live assignment; one draft PR | Owner actor, ready label, explicit enablement |
| CI | PR | `CI` status | fmt, Clippy, tests, config consistency |
| Merge | Green PR | Main commit | Human merge, required CI, resolved threads |

The assignment workflow itself has read-only agent permissions. Any eventual
write must go through its declared safe output. The builder is a separate
Copilot cloud agent and must follow `AGENTS.md`.

## Repository acceptance

1. An independent public repository exists with the adapted Cargo scaffold.
2. `just check` passes; the CI workflow reports a `CI` check.
3. GitHub has the issue-state labels and the active main ruleset from the fixtures.
4. The ruleset requires a PR and CI, uses zero approvals, and has no bypass.
5. Both compiled agent workflows are live and enabled, and both enablement
   variables are true under the owner's continuous-operation approval.
   Intake cannot approve a build or merge.
6. Only an owner-applied `ready-for-agent` event can reach the assignment job.
7. Missing credentials and all bootstrap exceptions are documented.
8. The draft config matches the installed modules. It marks later modules off.

## M0 exit check, verified

An issue goes from opened, through human-approved spec and cloud assignment,
to a draft agent PR, green checks and a gated human merge.

Verified on 2026-10-26: [tylerbutler/acme#11](https://github.com/tylerbutler/acme/issues/11)
produced the Copilot draft [tylerbutler/acme#13](https://github.com/tylerbutler/acme/pull/13),
which passed required CI and was merged by the owner. The
[live-loop record](../bootstrap.md#verified-m0-loop) links the assignment,
builder, CI and human-merge evidence. Live Intake writes were not part of this
build test; Intake has separate staged coverage.

## Non-goals

Do not implement CLI commands, the schema generator, renderer, doctor, init
skills, holdout, build-local, release, ops or a second template in M0.
Do not create a release tag for a non-working binary.
Do not claim that CODEOWNERS enforces `never-agent`.

## Next milestones

The table preserves the M1–M5 deliverables and their original exit checks.
See the [bootstrap record](../bootstrap.md) for results and exceptions:
the owner [accepted M5 without dedicated staged/live runs](https://github.com/tylerbutler/acme/issues/95).
Current delivery follows the project-readiness sequence below. The
[manual PR review pilot](0017-pr-review-handoff.md) continues on ordinary approved
work; it is not the sole next job or activation of automated review.
[Proposed ADR 0002](../adr/0002-modular-factory-composition.md) records modular
composition direction without implementing a new schema or approving builds.
Automatic dispatch stays paused.

| Milestone | Deliverable | Exit check |
| --- | --- | --- |
| M1 | Rust config types, generated schema, module manifests | Schema validates this config |
| M2 | Deterministic modules and doctor | Detect and repair deliberate setting drift |
| M3 | Render, sync and version pinning | Zero golden diff, idempotent sync and clean version bump |
| M4 | Thin template, interview skill and deterministic init | Brief to merged init PR on a sample project |
| M5 | Rendered intake and build-cloud | No manual workflow drift; staged then live |
| Ongoing PR review pilot | Builder links each acceptance claim to evidence or identifies the gap | Owner compares review effort and missed criteria, then keeps, revises or stops the practice |
| Bounded Rust-library delivery | Merged contract #161; bounded #116 then #117 with recorded authorization and dependencies | Library support is available only after integrated command checks and a supporting release |
| Optional automated review (proposed) | Comment-only review for human consideration | [Review contracts](0006-m5-agent-modules-contract.md#proposed-optional-comment-only-review-modules); separate implementation and activation approval |
| M6 (deferred proposal) | Isolated private holdout | Future exact-head and isolated evidence; no core-onboarding dependency |
| M7 (optional independent tracks) | Local workers, automated provenance and ops | Select and verify each bounded track; no whole-milestone onboarding gate |
| M8 (draft acceptance direction) | Core existing-project onboarding, with a separate fresh-template route | No rendered-file hand fixes; distinguish core portability from optional advanced qualification |

## Project-readiness sequence

This roadmap does not authorize implementation or rollout. Preserve the
existing M1–M5 results and exceptions above. For future bounded tasks, follow
[build authorization](../../AGENTS.md#build-authorization): human merge of an
implementation-ready spec authorizes its linked scope once prerequisites are
satisfied, without a second build approval. This rule does not retroactively
authorize the pending work listed here.
The [direct-owner amendment exception](../../AGENTS.md#approved-amendments-to-existing-specs)
also permits an explicitly accepted amendment to an existing spec and its
bounded implementation in one PR, without first merging a separate spec PR.
Full PR merge-metadata and prerequisite verification runs at
[dispatch time](../../AGENTS.md#dispatch-time-verification); for an assigned
issue dispatched through Build-cloud or owner direct assignment, the builder
runs only local [builder-time checks](../../AGENTS.md#builder-time-checks).
It changes no installed workflow gate or prerequisite.

| Step | Scope | Readiness evidence |
| --- | --- | --- |
| 1. Existing-library support | Bounded #116/#117 work under merged [spec 0014](0014-rust-library-preset.md), preserving recorded approvals and prerequisites | Supported root-aware commands, deterministic selected inventory and unchanged CLI defaults; publish/install a matching release before adoption |
| 2. tiny-update-check onboarding | Existing Rust library; preserve authored CI/toolchain and manage only selected factory assets | Reviewed config and exact contexts/settings, no implicit CI ownership adoption, clean repeat sync/check and explicit upgrade/conflict evidence |
| 3. Existing-CLI compatibility | Separately scope gaps shown by trellis under proposed [spec 0018](0018-existing-rust-cli-compatibility.md), without broadening #116/#117 | Bounded contract and verified build authorization building on merged #117 (#164); preserve the historical design-only merge boundary; no validation bypass or target-source workaround |
| 4. trellis onboarding | Existing Rust CLI for Gleam workspaces, not a Gleam implementation or Cargo workspace | Preserve its existing tooling and release automation; qualify only supported choices with a matching binary and approved target change |
| 5. Useful routine changes | Normal approved work on onboarded projects and acme | Link outcomes, owner interventions and missed criteria; separate portability from measured factory value |

[tiny-update-check](https://github.com/tylerbutler/tiny-update-check) uses edition
2024, Rust 1.89, MSRV 1.87, examples/benches and bounded Cargo config.
[trellis](https://github.com/tylerbutler/trellis) is the `trellis-gleam` crate
1.8.2 with MSRV 1.88, no root toolchain file, examples and a `build.rs` that
invokes Git for development-version information. It uses tiny-update-check and
has release-plz/cargo-dist/Homebrew workflows. Legacy init accepts an existing
regular, nonempty Rust build script without inspecting or executing its commands.
Preserving authored toolchain/CI integration still needs a compatibility
contract. That future work does not permit source changes or relaxed validation
here.

The [M6](https://github.com/tylerbutler/acme/pull/36),
[M7](https://github.com/tylerbutler/acme/pull/40) and
[M8](https://github.com/tylerbutler/acme/pull/37) documents remain draft proposals.
Keep M6 research deferred and M7 tracks optional. Basic onboarding does not
wait for those whole milestones. Other presets stay paused; target operations,
activation, releases and paid acceptance each retain their separate approvals.

## Factory value and portability

Acme itself is the primary factory-value test. Keep three claims separate:
M3/M5 byte and adoption checks prove reproducible configuration; approved live
paths prove operation; self-use evidence tests whether the factory makes
development easier and more reliable. M4 samples, preset fixtures and M8
second-project qualification test portability.

Use the [existing acceptance record](../bootstrap.md#factory-value-evidence)
to link normal approved issues and PRs. Record owner interventions, repeated
explanations, manual edits, failed handoffs and whether each PR met its
acceptance scenarios. Compare with direct owner assignment when comparable
evidence exists. Without a comparison, describe observed benefits and limits;
do not claim measured savings.

The [owner's self-use review](https://github.com/tylerbutler/acme/issues/113#issuecomment-6538120618)
found useful deliveries and rework, but no comparable owner-time baseline.
The pilot addresses that gap alongside project-readiness work. Its outcome
does not grant new implementation approval or reopen completed milestone checks.
The bounded library work and proposed composition direction do not resume
other presets, dispatch or deferred automation.

For future implementation issues, name the observed manual step or failure
the work removes in the goal, then verify that improvement in an acceptance
scenario. Infrastructure work may instead name the downstream behavior it
enables. Keep the existing short issue format and verify each task's spec
authorization and prerequisites before assignment or implementation.
