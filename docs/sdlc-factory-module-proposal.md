# SDLC factory module proposal

**Design proposal | 2026-12-16 | No implementation or operational authorization**

Start with the [architecture and validation overview](factory-architecture.md)
for diagrams, established proof points and the recommended initial boundary.

## Recommendation

Reuse Acme's current modules and human responsibilities across the eight
reference stages below. Propose two new optional module boundaries,
`deployment` and `experiments`, for responsibilities outside the existing
catalog. Retain `ops` for operational observation and incident-to-work feedback.
Keep release intent and publication separate through the existing release
designs.

This is a menu of composable responsibilities, not a proposal to install every
module or run eight stage agents. Start with the existing issue-to-human-merge
loop. Projects can retain human work and external automation, omit unused
capabilities, and select narrower scope. The taxonomy does not qualify a new
project shape or integration.

Preserve existing names: `build_cloud` is the module name despite its
`build-cloud` directory, while `issue-forms` is hyphenated. The two new names use
lowercase single words. Human and external responsibilities need no dummy
workflow or new Acme implementation when their native evidence suffices.

## Baseline and interpretation

The Acme baseline is
[`0895bb3df60537d7663af5940489ecedc1912c40`](https://github.com/tylerbutler/acme/tree/0895bb3df60537d7663af5940489ecedc1912c40).
The implementation-state statements describe that revision and the linked
proposal revisions, not a rolling status report. "Implemented" means code on
that main revision; it does not claim a supporting release, installed binary,
target adoption or live qualification.

The stage order is a taxonomy/display order, not an execution state machine.
Review is a stage; testing and security span stages. Readiness to do work is
distinct from observed quality of an attributable result. This mapping neither
requires every stage in every project nor rates automation maturity.

Follow [ADR 0002][A1] by separating these concerns:

| Concern | Meaning |
| --- | --- |
| Lifecycle stage | A reference category that can use several capabilities. |
| Capability/module | A bounded responsibility that can support several stages; some responsibilities remain human work. |
| Implementation/provider | A human, existing external tooling, or a supported Acme implementation. Existing automation is not manual work. Conceptual alternatives do not imply generic provider-selection support. |
| Owned assets | Exact paths that Acme may manage. Provider selection and matching filenames do not transfer ownership. |
| Observable evidence | A scoped result tied to a revision, artifact or operational interval. Installed assets establish neither execution nor sufficient assurance. |

ADR 0002's document still says "proposed" despite its human merge in
[#162](https://github.com/tylerbutler/acme/pull/162). Its capability/boundary map
supplies design grounding, not a composition runtime or implementation
authorization.

## Stage-to-module map

**State key:** **Implemented** means bounded runtime on the baseline;
**Partial** means a supported portion or human practice with gaps;
**Design-only/deferred** means documentation or disabled placeholders without
the proposed runtime; **New proposal** means a boundary recommended here.
State applies to the named scope, not the whole stage.

| Reference stage | Capabilities and module names | Implementation/provider | Readiness and observable handoff | Current state |
| --- | --- | --- | --- | --- |
| **Spec & Research** | `issue-forms`, `labels`, `intake`; human `spec` | Existing Acme intake; human research, specification and bounded authorization | Available requirements, prior decisions and prerequisites; triaged issue and accepted scope with acceptance and authorization evidence | **Implemented** intake; **Partial** human specification practice. No automated research/spec-authoring guarantee. |
| **Local Execution** | Shared `ci` checks and factory configuration commands; builder's environment | Human/local tools or the external builder's environment | Usable tools/access and known local/cloud differences; checkout-specific commands, results and unavailable checks | **Partial**. No general bootstrap/debug/auth-recovery/parity runtime. `build_local` remains deferred. |
| **Code** | `build_cloud` assignment; external implementation; shared `ci` | Copilot builder or a human under approved scope | Verified approval/prerequisites; draft code-change PR at an identified head with implementation, tests and acceptance evidence | **Implemented** assignment and bounded CI; **Partial** stage coverage. Assignment is not implementation success. |
| **PR & Review** | Shared `ci`; human `review`/`merge`; `ruleset`; builder handoff | Human review and merge, existing CI or retained reviewer tooling | Reviewable change and result access; head-specific findings/checks, resolved or escalated feedback, human code-change merge | **Implemented** supported CI/ruleset/merge wiring; **Partial** manual review pilot. Automated review/holdout remain **Design-only/deferred**. |
| **Deployment** | Optional `release_intent`/`github-release-execution`; proposed `deployment` | Human or existing publisher/pipeline; future bounded Acme implementations if selected | Identified artifact/revision, environment and rollout policy; separate release-PR handoff, publication if used, and deployment/health decision | Release modules are **Design-only/deferred**; `deployment` is a **New proposal**. Publication does not prove deployment. |
| **Experiment & Flight** | Proposed `experiments`; shared operational observations | Existing exposure/telemetry system and human decision owner | Named control, metrics and observation interval; observed exposure, recommendation, authorized action and outcome if applicable | **New proposal**. No current flag, experimentation or telemetry integration. |
| **Livesite** | `ops` observation/triage; `intake` follow-up | Human responders and existing incident tools; optional future observer | Permitted signals, change context and response ownership; time-scoped incident finding, uncertainty and follow-up | `ops` is **Design-only/deferred**. Current intake can receive findings; no incident response or repair runtime. |
| **Maintenance** | Reuse `intake`, human `spec`, `build_cloud`, `ci`, human `review`/`merge`; `ops` feedback | Existing approved change loop; human/external maintenance tooling | Current context and bounded approval; useful maintenance PR with evidence, or a separate bookkeeping report | **Partial** through the existing loop. Scheduled issue management remains **Design-only/deferred**, separate acme-local work. |

The mapping is many-to-many: `ci` supports Local Execution, Code and PR & Review;
`intake` connects Spec & Research with operational and maintenance feedback.
Testing, security and compatibility remain responsibilities of the relevant
builder, checks and reviewer rather than additional stage orchestrators.

## Module and responsibility contracts

### Existing issue and delivery foundation

**`issue-forms` - Implemented asset module.** [A2]

- **Responsibility/input:** collect goals, acceptance scenarios and exclusions when someone opens work.
- **Output/evidence:** structured issue content; a form's existence proves no approval or completion.
- **Ownership/non-goals:** the five cataloged `.github/ISSUE_TEMPLATE/` files: `idea.yml`, `bug.yml`, `spec-request.yml`, `tracking.yml`, `config.yml`; no ownership of submitted issue content.
- **Dependencies/gate:** `needs = []`, `provides = ["issue-forms"]`, `gate = "enabled-intake"`; supported intake binding and human-approved config.

**`labels` - Implemented asset module.** [A2]

- **Responsibility/input:** supply the supported label fixture used by intake.
- **Output/evidence:** `.github/labels.yml`; remote label observations remain separate from fixture generation.
- **Ownership/non-goals:** that file only; no build approval, role inference, assignment or live label mutation during render/sync.
- **Dependencies/gate:** `needs = []`, `provides = ["labels"]`, `gate = "enabled-intake"`; live provisioning needs separate consent.

**`intake` - Implemented agent module.** [A3] [A4]

- **Responsibility/input:** classify and clarify an eligible opened issue, including operational or maintenance findings.
- **Output/evidence:** bounded label/comment outputs and `triaged-issue`, plus unresolved questions; retain issue/run references for actual triage claims.
- **Ownership/non-goals:** `.github/workflows/intake.md` and `intake.lock.yml`; not research completion, build approval, assignment, role correction or recurring backlog reconciliation.
- **Dependencies/gate:** `needs = ["labels", "issue-forms"]`, `provides = ["triaged-issue"]`, `gate = "issue-form"`; preserve supported actor/event, staging and activation controls.

**`spec` - Partial; supported human stage, not a bundled asset module.** [A4] [A5]

- **Responsibility/input:** a human settles research/design questions and accepts bounded scope against a triaged issue and current prerequisites.
- **Output/evidence:** accepted specification, task identity, acceptance scenarios and authorization provenance; configured `approved-spec` does not prove those observations.
- **Ownership/non-goals:** no generated spec/research inventory. Humans own acceptance; agents may assist with authorized research/drafts.
- **Dependencies/gate:** config declares `triaged-issue` to `approved-spec`, human implementation and `owner-ready-for-agent`. That identifier does not replace standing authorization policy or enforce semantic scope checks.

**`build_cloud` - Implemented assignment; external implementation provider.** [A3] [A4] [A5]

- **Responsibility/input:** hand one authorized bounded issue to the configured builder after prerequisite checks.
- **Output/evidence:** assignment observation; the external builder produces the draft PR and scenario evidence. Assignment is not delivered code.
- **Ownership/non-goals:** `.github/workflows/build-cloud.md`, `build-cloud.lock.yml`, `scripts/check-build-approval.py`; not the builder's changed files, local execution infrastructure, a coordinator, CI-repair loop or merge authority.
- **Dependencies/gate:** `needs = ["approved-spec", "ci"]`, `provides = ["draft-pr"]`, `gate = "owner-ready-for-agent"`. Preserve installed owner/variable checks; direct assignment does not inherit workflow enforcement.

**`ci` - Implemented within supported Rust presets.** [A2] [A6]

- **Responsibility/input:** run selected revision-specific checks; local users/builders can run relevant commands before handoff.
- **Output/evidence:** native check runs, tested SHA, command scope/results and gaps; green status does not establish untested acceptance, review or deployment health.
- **Ownership/non-goals:** generated mode owns `.github/workflows/ci.yml` and `.github/actions/setup-rust/action.yml`; supported library existing-CI mode owns neither. No ownership of every test, external workflow or environment.
- **Dependencies/gate:** manifest provides `ci`, needs nothing and names `required-status-check`. Main supports generated Rust CLI/library CI and existing library CI, not existing-CLI CI.

**`ruleset` - Implemented merge-policy asset module.** [A2] [A6]

- **Responsibility/input:** render the supported protection fixture from approved CI/merge choices.
- **Output/evidence:** `.github/rulesets/main.json` and separate read-only observations of supported remote settings.
- **Ownership/non-goals:** that file only; no implicit adoption, blanket policy assurance, human identity proof or right to merge.
- **Dependencies/gate:** provides `ruleset`, needs nothing and names `human-merge`; supported human merge selects it. Remote setting changes/repair need separate consent.

**`merge` - Implemented human-stage wiring.** [A4] [A6]

- **Responsibility/input:** a human accepts a code-change PR after required checks and review/thread obligations.
- **Output/evidence:** authenticated merged-PR metadata and code-change revision, distinct from a later release-PR merge.
- **Ownership/non-goals:** no separate generated workflow; `ruleset` owns the policy asset. No agent merge, publication, deployment or release selection.
- **Dependencies/gate:** planner adds `ci`/`ruleset`; config provides `merged-pr`, requires human implementation, `required-ci-and-resolved-threads`, and `auto_merge = false`. Planning does not prove a merge occurred.

### Review

**`review` - Partial human practice; automated module Design-only/deferred.** [A7] [D3]

- **Responsibility/input:** assess the PR head, accepted scope, implementation and available evidence; return actionable findings and decisions.
- **Output/evidence:** head-specific findings, claim/evidence/gap handoff, resolved feedback or human escalation. Retain existing reviewer routing and bounded remediation ownership.
- **Ownership/non-goals:** the pilot uses existing guidance/template, not a `review`-owned inventory. The rejected enabled stub does not supply support or justify a dummy human-review workflow.
- **Dependencies/gates:** accepted scope, draft PR and check results; humans retain merge. Future independent automated review needs actual model/head evidence and an approved blocking policy, not configured model names alone.

### Release responsibilities

**`release_intent` - Design-only; proposed owner in unmerged #204.** [D1] [A8]

- **Responsibility/input:** preview change/version intent from project-owned native inputs with the selected Changie or Trellis definition.
- **Output/evidence:** tool output in the log at the checked revision; no proof of a nonempty release, release-PR preparation/creation, merge or publication.
- **Ownership/non-goals:** #204 proposes exactly `.github/workflows/release-intent.yml` and `docs/release-intent.md`, with the same owner for both definitions. Preserve authored tool config, fragments, changelogs and release workflows.
- **Dependencies/gates:** supported project/config and qualified tool definition; human config approval and separate workflow/target consent. Missing native inputs fail execution; rendering does not prove valid inputs or execution.

The broader release-intent capability includes collecting changes and preparing
a release PR. A human or existing tool covers that remaining responsibility when
using #204's preview-only implementation. Do not add a competing release-PR
orchestrator. ADR 0002 left tool selection open; later spec 0020 records
selectable intent defaults, while #204 proposes explicit selection without an
implicit default. The latter remains an unmerged contract choice.

**`github-release-execution` - Design-only spec 0020 owner; future `acme.modules.release` binding.** [A8]

- **Responsibility/input:** validate a dedicated human-merged release PR, build/package its identified merged revision, and publish selected GitHub assets.
- **Output/evidence:** tag/commit association, publication result, artifact identities/digests, smoke-check scope and downloaded-asset verification under spec 0020.
- **Ownership/non-goals:** proposed `.github/workflows/acme-release.yml` and `.github/acme/release.py`. Preserve project-owned Cargo, changelog, cargo-dist config and other publishers. No release-content selection, release-PR merge, crates.io prerequisite or environment rollout.
- **Dependencies/gates:** compatible cargo-dist inputs, validated release-PR merge, reviewed-head checks, explicit activation and publication consent. Human preparation can supply the release PR; #204 is not required. Resolve overlapping publishers before activation.

Do not introduce a second `release_execution` owner. Preserve the distinction
between `github-release-execution` and its `release` config binding. Main rejects
an enabled release stub.

### Two new optional boundaries

**`deployment` - New proposal; no manifest, schema, runtime or provider contract.**

- **Responsibility/input:** observe one selected environment pipeline and relate its artifact/revision to rollout, promotion and health. Start with an observation-only integration.
- **Output/evidence:** native deployment/run/environment references, observed artifact/revision, health window and human promote/hold/rollback decision. Distinguish an authorized action/result from a recommendation.
- **Ownership/non-goals:** an existing provider can require no Acme assets. Preserve authored pipelines/environment definitions. Future glue needs an exact inventory; no cloud provisioner, arbitrary runner, credential provisioning, universal deployment format or automatic rollback.
- **Dependencies/gates:** qualified pipeline/artifact source, environment identity, permitted observations, rollout owner, health criteria and recovery procedure. A GitHub release is optional; deployment/promotion/rollback needs approved operational authority.

**`experiments` - New proposal; no manifest, schema, runtime or provider contract.**

- **Responsibility/input:** observe exposure and success/guardrail signals; recommend a bounded exposure change using one selected existing system.
- **Output/evidence:** flag/experiment identity, exposure, metric interval/limits, recommendation and human decision; an authorized action/result and incident link when applicable.
- **Ownership/non-goals:** no assumed ownership of flags, telemetry definitions, service code or vendor config. No experimentation platform, generic metric adapter or independent repair loop.
- **Dependencies/gates:** exposure owner, deployment/version context, approved metrics/window, permitted reads and stop criteria. Creation, ramp or disabling needs separate authority, including during incidents; observation supplies no write right.

Keep these names stable if later work accepts the boundaries. Select the first
provider and contract through separate bounded design; this document does not
authorize adding the names to config or manifests.

### Operational feedback

**`ops` - Design-only/deferred placeholder; narrower observation boundary proposed here.** [A1] [D4]

- **Responsibility/input:** correlate permitted operational signals, deployment/exposure observations and incident context; route useful findings to responders/intake.
- **Output/evidence:** time-scoped finding, impact, supporting observations, competing explanations/unknowns and incident/follow-up reference; expose reporting failure.
- **Ownership/non-goals:** no shipped inventory. Reuse native monitoring/incident records; later glue needs exact ownership. Do not absorb deployment control, exposure writes, publication, recurring engineering work or automatic mitigation.
- **Dependencies/gates:** approved access/disclosure limits, observation owner, deduplicated reporting and bounded safe outputs. Collection/recurring inference needs separate consent; observation authorizes no repair, deployment or competing CI-fix loop.

## Cross-cutting capabilities without duplicate modules

| Capability | Placement and boundary |
| --- | --- |
| Configuration and readiness | Existing interview guidance, `init`, `compile`, `render`, `sync`, `doctor`; no new executor. Preserve deterministic work, pins, reviewed compilation and safe ownership. Prepared environments and matching assets establish readiness, not outcomes. |
| Authorization | Human config approval; bounded implementation authorization/prerequisites; human code-change/release-PR merge; separate activation, credential, publication and live-target consent. No approval service. |
| Evidence and provenance | Native PR/check/run/publication/incident records tied to relevant identities/scope. Keep claim, observation, inference and gap distinct. Extend only the consuming contract; no common result envelope, ledger or generic evidence runtime. Broader automated provenance remains optional M7 work. |
| Testing, security and compatibility | Builder test authoring, supported `ci`, human review and provider-specific checks. Optional isolated `holdout` remains deferred M6 assurance, not another stage or core-onboarding gate. |
| Spec-to-implementation bookkeeping | [Spec 0022][A11] describes a separate deterministic acme-local handoff; #182 tracks undelivered runtime. Humans cover it today. Its future mapping/recovery owner must not compete with another handoff writer. |
| Recurring issue/coverage management | [Spec 0023][A12] / #193 describes acme-local reasoning with bounded writes, not a reusable module. Preserve lifecycle ownership; do not extend Intake, substitute general ops, add a module identifier or infer schedule approval. |
| Local/hosted builders | Human/local tooling and external Copilot cover different environments. `build_cloud` handles assignment; `build_local` remains deferred. Worktrees/shared commands do not prove context isolation or parity. |
| Feedback into work | Incidents, experiment observations, dependency findings and review gaps feed the same approved change loop, with one accountable writer per responsibility. |

### Reuse `needs` / `provides` / `gate` without overclaiming

Current manifests contain `name`, `needs`, `provides`, and `gate`. The six source
paths are `modules/{ci,labels,ruleset,issue-forms,intake,build-cloud}/module.toml`
at the baseline revision. The built-in planner checks capability availability,
ambiguity and cycles; it neither executes a universal pipeline nor proves gate
results. [A4] [A9]

- `labels`/`issue-forms` support `intake`, which provides `triaged-issue`.
- Human `spec` declares `approved-spec`; `build_cloud` needs it and `ci`, and declares `draft-pr`.
- Human `merge` declares `merged-pr`, with `ci`/`ruleset` dependencies.

These are planning declarations, not observed approvals, test results or merges.
The new dependency descriptions are conceptual obligations, not invented
manifest tokens or an I/O schema. Later bounded contracts must settle authority,
identity, freshness and required evidence for one supported combination.
Required unsupported assurance stays unknown; unused optional capabilities
create no extra gates.

## Implementation-state reconciliation

| Area | Baseline evidence | Remaining distinction |
| --- | --- | --- |
| Namespaced config | Human-merged [#184](https://github.com/tylerbutler/acme/pull/184); [current parser][A10] | Implemented `[acme]` layout. Older root-only runtime descriptions are stale. |
| Rust library | Human-merged [#163](https://github.com/tylerbutler/acme/pull/163) and [#164](https://github.com/tylerbutler/acme/pull/164) | Implemented generated/existing library CI; no target or supporting-release claim. |
| Existing Rust CLI | [#180](https://github.com/tylerbutler/acme/issues/180), draft [#202](https://github.com/tylerbutler/acme/pull/202); baseline rejects CLI existing CI | Merged spec 0018 is not delivered compatibility. |
| Release execution | Spec 0020; [#167](https://github.com/tylerbutler/acme/issues/167); enabled stub rejected | Design-only publisher, not rollout support. |
| Configured approvers | Spec 0021; [#175](https://github.com/tylerbutler/acme/issues/175); baseline retains `solo` and owner guards | Design-only replacement; no multi-approver or organization qualification. |
| Lifecycle handoff | Spec 0022; [#182](https://github.com/tylerbutler/acme/issues/182) | Design-only; a merged spec/tracker does not supply issue creation/recovery. |
| Scheduled issue management | Spec 0023 merged through [#189](https://github.com/tylerbutler/acme/pull/189); implementation [#193](https://github.com/tylerbutler/acme/issues/193), draft [#194](https://github.com/tylerbutler/acme/pull/194), parent [#186](https://github.com/tylerbutler/acme/issues/186) | Implementation pending at inspection. Parent prose claiming no child/spec on main is stale; neither tracker status nor spec merge proves delivery. |
| Release intent/settings | Unmerged [#204](https://github.com/tylerbutler/acme/pull/204) / [D1], and [#203](https://github.com/tylerbutler/acme/pull/203) / [D2] | Preview-only intent and configurable settings are proposals, not runtime or relaxed guards. |
| M6/M7/M8 | Open draft [#36](https://github.com/tylerbutler/acme/pull/36), [#40](https://github.com/tylerbutler/acme/pull/40), [#37](https://github.com/tylerbutler/acme/pull/37) at revisions below | Deferred/draft review, holdout, workers, broader provenance, ops and qualification; no shipped support follows. |
| Existing-spec amendment route | Human-merged [#197](https://github.com/tylerbutler/acme/pull/197), the baseline revision | Standing documentation policy, not approval of these modules. |

Open/closed state and stale headings do not establish implementation,
authorization or qualification. This proposal adopts no independently owned
local design as accepted runtime.

## Important splits and merges

1. **Reuse the change loop for Maintenance.** Bugs, dependency updates and documentation fixes need bounded scope, a builder, checks and human review, not another orchestrator.
2. **Share local checks with CI.** Keep the environment with its operator instead of promising a debugger, bootstrap service or credential manager.
3. **Separate review from merge.** Findings inform the human decision without granting merge authority.
4. **Separate preview, release-PR preparation, publication and deployment.** They have different evidence, assets and permissions; ordinary code merge supplies none of the later handoffs.
5. **Separate deployment from exposure control.** The deployer changes the running artifact; the exposure owner changes who receives behavior.
6. **Keep ops observational.** Deployment, exposure, incident response and bookkeeping retain their own writers and recovery.

## Smallest first slice and follow-on choices

These are scope recommendations, not executable tasks, assignments, build
approval or rollout consent.

| Choice | Smallest useful scope | Follow-on boundary |
| --- | --- | --- |
| **First: existing loop** | On an already approved useful change, map issue/spec, local results, draft head, review gaps and human merge to the first four stages. Reuse the manual review pilot/native records; add no module, schema field or evidence system. | Assess acceptance-decision clarity. Do not claim time savings or maturity without attributable observations/comparison. |
| **Then: observed gap** | Evaluate 0022/0023 bookkeeping independently of catalog expansion, or #204 preview/spec 0020 publication as separate selections. Keep human/existing release-PR preparation. | Verify authorization/prerequisites; no universal lifecycle dependency, reusable extraction or recurring activation as a side effect. |
| **Environment rollout need** | Define one observation-only `deployment` integration around an existing pipeline/artifact identity, preserving authored assets and human action ownership. | Confirm target support, visibility, credentials and explicit rollout authority before write automation. Binary publication alone creates no deployment need. |
| **Exposure/operational need** | Select one `experiments` observer or `ops` reporter; reuse release/deployment context. These are independent choices, not a required chain. | Agree on metric/incident scope, identities, privacy, deduplication and authority. Defer M6 assurance/M7 workers/provenance without a concrete consuming need. |

## Authorization and uncertainty

Preserve [standing policy][A5]: human config approval; verified authorization
for one bounded implementation and its prerequisites; human code merge;
separate release-PR merge; separate publication, activation,
credentials/provisioning, live adoption/repair and target operations consent.
The amendment exception requires explicit owner acceptance of a concrete delta
to an existing default-branch spec plus bounded implementation, with approval
provenance and scope comparison. It authorizes neither these proposed modules
nor unspecified later work.

Installed label checks remain owner-only. Configured approvers, lifecycle
handoff and recurring issue management do not become available through this
mapping. Dispatch under specs 0010/0011 stays paused; preserve coordinator,
claim-store, protected-path and operational boundaries.

The first deployment/experiment/ops provider, native evidence, exact ownership
and action authority remain open design choices. They block implementation
claims, not this conceptual proposal. Existing-CI doctor observations leave
authored semantics/execution unverified; preview cannot prove release readiness,
publication cannot prove rollout, and telemetry alone cannot establish
causation.

No runtime, deployment or automation-maturity claim follows from this design.

## Revision-pinned references

- **Acme baseline:** `0895bb3df60537d7663af5940489ecedc1912c40`.
- **Unmerged release intent #204:** `f7b581e50be37ae20072ec31b5b7b91f73b7ed68`. [D1]
- **Unmerged settings #203:** `110a0b0e43b2625f77a874ceca0c0c62ac9cd7ff`. [D2]
- **Deferred M6 #36:** `62f6a8b7e978fb479f35fd98ebd23a9afdd64547`. [D3]
- **Deferred M7 #40:** `e10662e6d32e83d97dcc8a898a4053aa31fa7467`. [D4]
- **Draft M8 #37:** `4727c710567355d6bc802ee3097e874eb9ae48f3`. [D5]

[A1]: https://github.com/tylerbutler/acme/blob/0895bb3df60537d7663af5940489ecedc1912c40/docs/adr/0002-modular-factory-composition.md#L41-L178
[A2]: https://github.com/tylerbutler/acme/blob/0895bb3df60537d7663af5940489ecedc1912c40/src/catalog.rs#L44-L102
[A3]: https://github.com/tylerbutler/acme/blob/0895bb3df60537d7663af5940489ecedc1912c40/src/agent_catalog.rs#L52-L112
[A4]: https://github.com/tylerbutler/acme/blob/0895bb3df60537d7663af5940489ecedc1912c40/src/render.rs#L289-L400
[A5]: https://github.com/tylerbutler/acme/blob/0895bb3df60537d7663af5940489ecedc1912c40/AGENTS.md#L94-L257
[A6]: https://github.com/tylerbutler/acme/blob/0895bb3df60537d7663af5940489ecedc1912c40/src/presets.rs#L21-L127
[A7]: https://github.com/tylerbutler/acme/blob/0895bb3df60537d7663af5940489ecedc1912c40/docs/specs/0017-pr-review-handoff.md
[A8]: https://github.com/tylerbutler/acme/blob/0895bb3df60537d7663af5940489ecedc1912c40/docs/specs/0020-github-release-execution.md
[A9]: https://github.com/tylerbutler/acme/blob/0895bb3df60537d7663af5940489ecedc1912c40/src/manifest.rs#L8-L69
[A10]: https://github.com/tylerbutler/acme/blob/0895bb3df60537d7663af5940489ecedc1912c40/src/config.rs#L45-L130
[A11]: https://github.com/tylerbutler/acme/blob/0895bb3df60537d7663af5940489ecedc1912c40/docs/specs/0022-spec-implementation-issue-lifecycle.md
[A12]: https://github.com/tylerbutler/acme/blob/0895bb3df60537d7663af5940489ecedc1912c40/docs/specs/0023-scheduled-issue-management.md
[D1]: https://github.com/tylerbutler/acme/blob/f7b581e50be37ae20072ec31b5b7b91f73b7ed68/docs/specs/0026-release-intent-module.md
[D2]: https://github.com/tylerbutler/acme/blob/110a0b0e43b2625f77a874ceca0c0c62ac9cd7ff/docs/specs/0025-configurable-repo-and-ruleset-settings.md
[D3]: https://github.com/tylerbutler/acme/blob/62f6a8b7e978fb479f35fd98ebd23a9afdd64547/docs/specs/0007-m6-review-holdout-contract.md
[D4]: https://github.com/tylerbutler/acme/blob/e10662e6d32e83d97dcc8a898a4053aa31fa7467/docs/specs/0008-m7-local-release-ops-contract.md
[D5]: https://github.com/tylerbutler/acme/blob/4727c710567355d6bc802ee3097e874eb9ae48f3/docs/specs/0009-m8-second-project-contract.md
