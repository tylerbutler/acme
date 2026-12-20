# ADR 0002: modular factory composition

Status: proposed; pending owner review and merge. No implementation approval.

## Context

Repositories need different parts of a software factory. Bug intake, review
and release may use acme automation, an existing tool or a human process.
A preset should provide a useful starting point without requiring a complete
automated pipeline or overwriting approved choices.

[ADR 0001](0001-factory-boundaries.md) keeps the engine deterministic, agents
replaceable, approvals human-controlled and file ownership exact. Existing
[module manifests](../../modules/ci/module.toml) declare `needs`, `provides`
and `gate`; the [catalog](../../src/catalog.rs) binds built-in modules to
specific assets. Extend those concepts through bounded contracts rather than
creating a second module architecture.

The [Rust-library contract](../specs/0014-rust-library-preset.md), revised in
[#161](https://github.com/tylerbutler/acme/pull/161), separates existing CI
from ownership of generated CI. This proposal generalizes the design direction,
not the current schema or supported runtime combinations.

## Options considered

| Option | Benefit | Cost or limitation |
| --- | --- | --- |
| Optional automation-only modules | Small asset catalog with simple enable/disable choices | Cannot express a deliberate human or existing-tool responsibility without confusing absence with completion or adding dummy modules |
| Capabilities with selectable implementations | Separates desired outcomes from actors, assets and evidence; reuses existing manifests | Each supported combination still needs a precise implementation and evidence contract |
| Declarative versioned packs | Could distribute reviewed assets outside the binary | Needs distribution, pinning, trust, compatibility, ownership and upgrade contracts before use |
| Executable plugins | Could implement arbitrary tools and providers | Adds code execution, credentials, lifecycle and a broad public API; unjustified by current onboarding needs |

Propose built-in capability/implementation composition first. Do not implement
packs or executable plugins. Revisit external extensions only after concrete
approved projects need independently distributed implementations or assets
that built-in releases and existing/manual choices cannot serve. Document that
need and the trust/version/ownership boundary before choosing an extension API.

## Proposed decision

### Separate four concerns

| Concern | Question | Example |
| --- | --- | --- |
| Capability or outcome | What responsibility does the repository need? | Bug intake, code review, release publication |
| Implementation or actor | Who or what performs it? | A human, a supported acme module, existing cargo-dist |
| Asset ownership or management | Which exact files may acme create, update or remove? | Selected module paths; no ownership of an authored release workflow |
| Observable evidence | What can a consumer establish about a particular result? | A supported result bound to the relevant revision or artifact |

Existing external automation is not manual work. A cargo-dist workflow can
automate release while acme owns none of its files. A human review step needs
no dummy automation module or generated workflow. An installed module may own
assets without proving that it ran or met an assurance requirement.

Reuse `needs`/`provides`/`gate`, built-in module selection and exact inventories.
Keep one accountable owner per responsibility and reject ambiguous providers
within that scope. Multiple actors may have distinct responsibilities; their
presence does not authorize competing dispatch, CI-repair or release loops.
Selecting a provider may satisfy dependency planning without proving a result.

### Capability and boundary map

This map describes responsibilities, not an ordered pipeline or a module
registry. One conceptual capability need not match one current manifest.
The [asset catalog](../../src/catalog.rs),
[agent catalog](../../src/agent_catalog.rs) and
[readiness sequence](../specs/0001-bootstrap.md#project-readiness-sequence)
bound the current support column. Intended roles add no runtime support or
delivery prerequisites.

| Capability | Responsibility and scope boundary | Neighboring capabilities | Conceptual observable handoff | Current support or practice |
| --- | --- | --- | --- | --- |
| Factory configuration | Propose and apply approved factory config; report supported drift. Configuration does not activate stages or approve their work. | Selected capabilities below | Human-approved config, planned or managed assets, and scoped drift findings | Interview guidance and bounded init/render/sync/doctor; no generic composition resolver |
| Intake | Clarify and classify work; do not approve a build or assign a builder. | Specification and build authorization; Operations | Issue with goal, acceptance scenarios and non-goals, plus unresolved questions | M5 Intake with labels and issue-form assets |
| Specification and build authorization | Define scope and acceptance; the owner authorizes one build. Build approval is not merge approval. | Intake; Implementation; Review | Bounded spec and issue with owner build authorization | Human spec and owner ready label or direct assignment |
| Implementation | Produce scoped changes and acceptance evidence; do not approve the build or merge. Assignment hands work to a builder; it is not implementation evidence. | Specification and build authorization; CI; Review; Release intent | Draft code-change PR with claims, results and gaps | Build-cloud assignment and external Copilot builder; local workers deferred |
| CI | Run selected checks for a revision; do not infer untested acceptance or human approval from green status. | Implementation; Review; Code-change merge | Check results tied to the tested revision and scope | Generated CI and required checks; existing-CI support has a bounded library contract |
| Review | Assess changes and acceptance evidence; request rework or inform the human merge decision. Review does not merge. | Specification and build authorization; Implementation; CI; Holdout; Code-change merge; Release intent | Revision-specific findings, acceptance evidence and unresolved decisions | Human review and spec 0017 pilot; automated review deferred |
| Holdout | Assess selected scenarios with independent, isolated evidence; keep private cases outside builder access. Do not substitute ordinary CI for this assurance. | Implementation; Review | Scenario results tied to the tested revision, with isolation and evidence gaps explicit | M6 deferred proposal; not a core-onboarding gate |
| Code-change merge | A human accepts and merges the code-change PR under required checks and thread resolution. This merge does not itself publish a release. | CI; Review; Release intent | Merged code-change revision available for release selection | Human merge with ruleset assets |
| Release intent | Track intended changes and collect a release PR; do not publish. A human merges this release PR as the publication handoff, distinct from code-change merge. | Implementation; Code-change merge; Review; Release execution | Release changes collected in a release PR, followed by its human merge | Proposed module role; Changie or Trellis alternatives remain undecided |
| Release execution | Execute and publish the selected release after release-PR merge; do not choose release contents or merge the PR. | Release intent; Provenance; Operations | Publication result and released artifacts tied to the relevant revision | Owner-operated releases today; modular merge-triggered execution remains proposed |
| Provenance | Associate results and artifacts with their revision and production context; do not infer review independence or successful publication from identity alone. | Implementation; CI; Review; Release execution | Revision/artifact associations with their supporting records | Manual release records; automated provenance is an optional M7 track |
| Operations | Observe operational outcomes and report follow-up work; observation grants no implicit repair or deployment authority. | Release execution; Intake | Scoped observation or incident with release context, available to intake | Optional M7 direction; ops automation remains off |

Maintainers select the responsibilities they need and use supported human,
existing-tool or acme implementations. Optional unselected capabilities need
not form a complete automated chain. The owner retains config and build
approval; humans retain merge authority for code-change and release PRs.

The handoffs identify observations to define as integrations are implemented.
Selecting a provider proves neither completion nor sufficient evidence for a
consuming gate. Precise input/output and evidence contracts remain later bounded
implementation work.

### Separate release intent from execution

Design release-intent/change tracking and release execution/publication as
separate composable capabilities, with independent module implementations.
The intended workflow is:

1. Record release intent and changes with either Changie or Trellis. Tool
   selection remains undecided.
2. Open a release PR that collects the release changes.
3. A human merges that release PR to trigger release execution/publication.

Keep implementation choice, asset ownership and evidence separate for both
capabilities. Selecting an intent tool grants acme no ownership of its authored
files or the release workflow. A merged release PR establishes the handoff,
not successful publication; a consuming gate needs publication evidence tied
to the relevant revision or artifacts.

Tool-specific change formats, release-PR preparation and merge-trigger mechanics
remain undecided. Later bounded contracts must define supported combinations,
exact owned assets and evidence. Do not assume either tool implements the whole
flow or that acme supports these runtime combinations.

This design intent approves no release automation. It remains separate from
the [#117](https://github.com/tylerbutler/acme/issues/117) runtime and existing-CLI
compatibility work and adds no prerequisite for 0.7.0.

### Make deliberate selection distinct from absence

The following are conceptual distinctions, not new schema fields or enum values:

- An optional capability with no selected consumer may be omitted. Do not
  demand extra config just to record that unused capability.
- If a consumer requires a capability, absence or unmanaged/unknown state
  must not silently mean a successful human step. Resolve the missing provider
  or report the unsupported obligation.
- A deliberate human choice identifies a responsibility without installing
  automation. It does not assert that a person performed the work.
- A deliberate existing-tool choice identifies external automation without
  granting acme ownership or asserting that its latest result passed.
- Selecting an acme implementation chooses only its supported behavior and
  inventory. Generation, successful execution and sufficient evidence remain
  separate claims.

Presets supply defaults for supported project shapes and choices. Apply them
when proposing initial config, not as permission to rewrite approved config,
enable an entire pipeline or infer ownership. An explicit config change still
needs the normal compatibility, conflict and approval checks.

### Require evidence appropriate to each consuming gate

A declared human/external provider does not by itself satisfy a downstream
gate. The relevant implementation contract must define observable results or,
where the gate permits it, an explicit authorized human acknowledgment tied
to the relevant revision/artifact and scope. A generic checkbox, configured
model ID, file hash or provider name is not proof of an executed outcome.
Acknowledgment cannot substitute for stronger assurance that a gate requires.

Unsupported or unobservable assurance stays unknown. If a required gate needs
that assurance, it cannot pass from missing, stale or unauthenticated evidence.
Optional unselected capabilities do not create new failures or obligations.
Define actor authority, freshness, head/artifact binding, authentication and
allowed acknowledgment in the bounded contract before claiming enforcement.
This ADR introduces no acknowledgment command, ledger or general executor.

Doctor must distinguish selected/configured providers and supported settings
checks from observations of execution or assurance. In particular, spec 0014's
existing-CI doctor checks may pass for matching assets/settings while authored
workflow semantics, MSRV/feature coverage and run outcomes remain unverified.
This proposal does not add a new gate or broaden that doctor's claims.

### Preserve ownership and approval boundaries

Keep deterministic rendering, safe paths, regular-file checks, exact inventories,
recorded hashes, conflict preflight and no-write check mode. Do not automatically
adopt, delete or relinquish authored or recorded CI files when selecting an
implementation. Use an explicit owner-reviewed ownership handoff; preserve
spec 0014's generated-to-existing rejection and existing-to-generated conflicts.
Other supported module removals retain their existing safe ownership rules.

Selection, config approval and successful rendering authorize no implicit
workflow activation, remote writes, secret provisioning, paid runs or merge.
The CLI never calls an LLM. Keep existing human build/merge approvals and
separate operational consent.

## Delivery and compatibility

This design-only proposal changes no config schema, parser, module manifest
format, evidence adapter, runtime command or published support claim.
[#116](https://github.com/tylerbutler/acme/issues/116) is active against the
merged spec 0014; its approved scope stays unchanged.
[#117](https://github.com/tylerbutler/acme/issues/117) retains its existing
acceptance contract and separate sequential approval. Neither needs to become
a generic composition framework. Current CLI defaults and golden bytes stay
under their existing compatibility contract.

Use the [project-readiness sequence](../specs/0001-bootstrap.md#project-readiness-sequence)
to test utility: complete library support, onboard tiny-update-check preserving
CI, scope existing-CLI compatibility separately, then onboard trellis and collect
useful routine-change evidence. Selecting those goals grants no additional
build or target-operation approval.

M6 private holdout remains a
[deferred proposal](https://github.com/tylerbutler/acme/pull/36). The proposed
[comment-only review modules](../specs/0006-m5-agent-modules-contract.md#proposed-optional-comment-only-review-modules)
is separate from M6 and does not authorize implementation or activation; M7
remains
[independent optional tracks](https://github.com/tylerbutler/acme/pull/40).
The [M8 draft](https://github.com/tylerbutler/acme/pull/37) separates core
onboarding from advanced qualification. Their whole milestones do not block
core onboarding, and their draft status is not implementation approval.

## Consequences and later contract decisions

The factory can preserve a useful existing workflow or a human responsibility
without pretending that acme owns or verifies it. The cost is explicit limits:
some selected implementations will have unavailable assurance, and required
gates must retain that uncertainty instead of a green fallback.

Later bounded contracts must select concrete supported combinations, config
representation, compatibility rules, evidence interfaces and acknowledgment
policies, plus ownership-transition and failure checks. Do not infer universal
manual/external support from this ADR or choose those technical details during
the active library slice. A material conflict with that slice needs owner review
before its scope changes.
