# Factory architecture and modular validation

**Design overview | 2026-12-16 | No implementation or operational authorization**

Acme configures a software factory through a deterministic Rust CLI. Humans,
agents and existing tools perform the selected engineering work. The CLI
does not call an LLM or execute a universal lifecycle pipeline.

This overview distinguishes implemented support, recorded proof, a recommended
initial validation boundary, and future proposals. The baseline is Acme main
at [`0895bb3df60537d7663af5940489ecedc1912c40`][baseline]. Historical checks
below concern their recorded revisions; this document does not refresh them.
See the [SDLC module proposal](sdlc-factory-module-proposal.md) for the full
stage map, ownership inventories and responsibility contracts.

## Architecture

[ADR 0002][adr] separates responsibility, implementation, ownership and
evidence. Its human merge in [#162][adr-pr] establishes the design direction,
not implementation approval for a composition framework or future modules.
Its old "pending" heading does not describe that merge.

```mermaid
flowchart TD
    proposal["Human or agent proposes configuration"]
    approval["Human approves acme configuration"]
    catalog["Built-in presets and exact asset catalogs<br/>needs / provides / gate"]
    cli["Deterministic Rust CLI<br/>typed validation and bounded planning"]
    assets["Local init / compile / render / sync<br/>reviewed bytes and owned paths"]
    assetReview["Human reviews and merges configuration and assets"]
    work["Selected workflows, humans and external tools<br/>perform the engineering work"]
    evidence["Native PR, check and run evidence"]

    proposal --> approval --> cli
    catalog --> cli --> assets --> assetReview --> work --> evidence
    cli -. "read-only doctor observes supported assets and settings" .-> work
    evidence -. "human assessment and scoped follow-up" .-> proposal
```

The arrows show responsibilities and observations, not a new executor or
manifest I/O protocol. Configuration approval, code-change merge and
operational consent remain separate.

| Design concern | Current mechanism | Boundary |
| --- | --- | --- |
| Select a supported factory | Namespaced `[acme]` config, typed validation, bounded Rust presets | Config selection does not qualify an unsupported project or integration. |
| Resolve declared capabilities | Built-in manifests with `name`, `needs`, `provides`, `gate`; dependency checks | The planner rejects missing/ambiguous providers and cycles. It does not observe approval, run work or verify a gate result. |
| Manage exact assets | Cataloged paths, deterministic output, reviewed compiled inputs, ownership hashes, no-write `sync --check` | Acme does not adopt arbitrary authored files. Sync has no rollback or concurrent-writer guarantee. |
| Use human or existing implementations | Supported human stages; generated or existing CI for Rust libraries | A human needs no dummy workflow. Existing CI can provide the selected capability while Acme owns no CI files. Generic provider selection remains design direction. |
| Establish results | Revision-specific commands, PRs, checks, human decisions and provider-native records | Selected assets and hashes prove neither execution nor sufficient assurance. No generic evidence ledger exists. |

The [planner][planner], [asset catalog][catalog], [agent catalog][agent-catalog]
and [manifest type][manifest] bound the current runtime. Agent modules require
explicit compilation and review before full render/sync. Consumers use
validated, captured output bytes. Read-only `doctor` checks supported local
assets and remote settings; in existing-library-CI mode it reports authored
workflow semantics and execution as `UNVERIFIED`.

## Module map and validation boundary

**The cited evidence does not establish an approved initial modular-validation
scope.** The first boundary below is this proposal's recommendation: observe
the existing approved delivery loop before adding modules. It is not a claim
that new validation ran or that the owner approved future work.

Solid arrows show existing responsibility handoffs. Dotted arrows show optional
future relationships, not mandatory dependencies or installed integrations.
Node labels distinguish implemented modules, human/external actors,
design-only work and new proposals; placement does not change those states.

```mermaid
flowchart TD
    subgraph initial["Recommended initial validation: existing loop, no new module"]
        forms["issue-forms + labels<br/>Implemented assets"]
        intake["intake<br/>Implemented triage"]
        spec["spec<br/>Human scope and build authorization"]
        build["build_cloud<br/>Implemented assignment"]
        builder["External builder or human<br/>Implementation and draft PR"]
        ci["ci<br/>Implemented, supported Rust modes"]
        review["review<br/>Human practice"]
        ruleset["ruleset<br/>Implemented protection fixture"]
        merge["merge<br/>Human code-change merge"]

        forms --> intake --> spec --> build --> builder
        builder --> ci --> review --> merge
        ruleset --> merge
    end

    subgraph future["Outside initial validation: optional downstream responsibilities"]
        intent["release_intent<br/>Design-only preview proposal"]
        releasePR["Human or existing tool prepares release PR<br/>Human merges the release PR"]
        publication["github-release-execution<br/>Design only; human publication today"]
        deployment["deployment<br/>New proposal: observe an existing pipeline"]
        experiments["experiments<br/>New proposal: observe exposure and metrics"]
        ops["ops<br/>Deferred; narrow observer proposed"]
    end

    builder -. "native change intent" .-> intent
    intent -. "preview can inform preparation" .-> releasePR
    merge -. "optional release selection" .-> releasePR
    releasePR -. "distinct publication handoff" .-> publication
    publication -. "if the pipeline consumes these assets" .-> deployment
    merge -. "an existing pipeline can supply the artifact" .-> deployment
    deployment -. "running revision context" .-> experiments
    deployment -. "operational observations" .-> ops
    experiments -. "exposure observations" .-> ops
    ops -. "finding for the approved change loop" .-> intake

    classDef implemented fill:#ddf4ff,stroke:#0969da,color:#24292f
    classDef actor fill:#f6f8fa,stroke:#57606a,color:#24292f
    classDef deferred fill:#fff8c5,stroke:#9a6700,color:#24292f,stroke-dasharray:5 5
    classDef proposed fill:#fbefff,stroke:#8250df,color:#24292f,stroke-dasharray:5 5
    class forms,intake,build,ci,ruleset implemented
    class spec,builder,review,merge,releasePR actor
    class intent,publication,ops deferred
    class deployment,experiments proposed
```

This is a menu, not a requirement to install all six existing asset/agent
modules. Retain the project's approved selection; human or existing-tool work
does not imply a new Acme module. In particular, do not enable Intake or
Build-cloud just to validate a CI-only installation. The direct-assignment
build route also remains available under standing authorization policy.

| Boundary | Included responsibilities | Status and purpose |
| --- | --- | --- |
| **Recommended initial observation** | Selected `issue-forms`, `labels`, `intake`, `build_cloud`, `ci`, `ruleset`; human `spec`, `review`, `merge`; external implementation | Reuse already approved useful work and the manual review pilot. Observe the first four SDLC stages without changing modules, schema, activation or dispatch. |
| **Existing implementation qualification** | Rust CLI generated CI; Rust library generated/existing CI; namespace, ownership and compiled-input handling | Runtime and recorded fixture/compiler evidence exist. These supply a foundation, not a completed current-release installation/upgrade demonstration on an external target. |
| **Optional release work, excluded** | `release_intent`; human/existing release-PR preparation; `github-release-execution` | The intent module in [#204][intent-pr] is preview-only. Publication in [spec 0020][release-spec] is design-only. Preserve the separate human release-PR merge. |
| **New optional boundaries, excluded** | `deployment`, `experiments` | No schema, manifest or integration contract. Start with one observation-only provider if an approved project needs it. |
| **Deferred work, excluded** | `ops`, automated review, `holdout`, `build_local`, broader automated provenance | M6/M7/M8 remain deferred proposals, not initial-validation dependencies. The `review` node above means human practice. |
| **Separate acme-local work, excluded** | Spec 0022 lifecycle bookkeeping; spec 0023 scheduled issue management | Neither is a reusable module or a new catalog identifier. Merged specs do not establish implemented or activated runtime. |

The detailed proposal maps these responsibilities many-to-many across
**Spec & Research**, **Local Execution**, **Code**, **PR & Review**,
**Deployment**, **Experiment & Flight**, **Livesite**, and **Maintenance**.
Maintenance reuses the change loop. Local Execution shares checks with `ci`.
Testing, security, authorization and evidence span the modules.

## Established proof points and their limits

These are recorded results, not tests run for this documentation change.
Human merge metadata confirms delivery; it does not extend the recorded check
to later code or supply missing operational evidence.

| Design claim | Recorded proof | What remains unproved |
| --- | --- | --- |
| The approved issue-to-human-merge loop can operate | [M0 record][m0]: issue #11, successful assignment/builder/CI runs, draft [#13][m0-pr], owner merge `05ac0f08291e3f00f717c8e825e2eb7904e90df3` | This is one historical live path, not current event-path coverage or an independent review/holdout proof. |
| Capability selection can differ from asset ownership | Human-merged [#163][library-a] and [#164][library-b]: library generated/existing CI support; existing mode keeps the `ci` provider with no CI inventory. Recorded command, preservation, transition and no-write tests passed. | Existing-CI semantics and run outcomes remain unverified. Generated-to-existing ownership transfer requires manual handoff; generic provider swapping is not implemented. |
| Root-aware library composition works with real tools on a fixture | [#164 acceptance evidence][library-b]: four library commands and actionlint passed; real pinned compiler proofs passed at `4082dfc6bfb74d8de6d9935dac93d93e2fee8c3e`; existing-CI library `compile`, `sync` and `sync --check` passed on a temporary fixture with Intake/Build-cloud selected. | No external library target onboarding, target Actions execution or live API doctor proof. Fixture composition is not release/install/upgrade qualification. |
| Shared configuration can preserve unrelated document content and bind compiled output to Acme settings | [Exact-head #184 verification][namespace-proof], `59fe4d51e3e0a0171f2c3e5effd3c774146de15a`: real compiler proofs, normalized-binding tests and three real compile probes passed. Foreign/format-only changes preserved all six review files; changed Acme settings rejected stale review input. [#184][namespace-pr] then human-merged. | No live-target adoption or end-to-end modular deploy/upgrade proof. Hashes detect matching input/output, not compiler authenticity. |
| Released binaries can reproduce and manage a reviewed self-hosted inventory | Human-merged [#160][adoption]: preserved/installed `v0.6.0` binary from `e9cef3e4b323f36b68659d97277ba48790b311a1`; all 14 output paths matched checkout bytes; repeat sync and final check were clean; read-only doctor recorded 92 PASS and 3 DEFERRED. | The record concerns its isolated adoption branch, not observed primary-checkout adoption or today's namespaced target compatibility. Path-author policy, model separation and token-scope verification remained deferred. |
| Human review can retain explicit decision/evidence boundaries | [Manual pilot checkpoint][pilot]: three owner-reviewed changes accepted; owner retained the practice. The record includes failed handoff/verification observations. | No comparable direct-assignment baseline or measured time savings. Some verification came from an assistant, and handoffs omitted required exact evidence links/commands. |

**Known counterevidence matters.** The baseline [offline event-gate proof
documentation][event-gap] records a failing missing-issue-scope case: valid spec
evidence without a goal, acceptance scenarios or non-goals reaches the fake
assignment API. Controller instructions supply those scope checks; deterministic
guards do not. This overview did not rerun that proof. Do not claim complete
mechanical build-authorization enforcement.

The owner also [waived dedicated M5 staged/live acceptance][m5-waiver].
Waived checks did not pass. Local compiler or namespace proofs do not replace
those checks or establish real token scope, actor compliance or concurrent-run
exclusion. The #184 record includes successful local Rust CodeQL analysis with
zero findings across 20 rules; it is not proof of no vulnerabilities or a
GitHub-hosted security check.

## Smallest useful validation and follow-on choices

The recommendation is to **validate the existing loop before expanding it**:
use native records from already authorized work to connect accepted scope,
local/check results, draft head, review gaps and human merge. Record the gaps
above, not an aggregate claim that the factory passed.

A separate target-qualification decision can then select a supporting release,
an approved target and a concrete install/upgrade/ownership-handoff boundary.
The library fixture and namespace proofs reduce uncertainty for that work;
they do not authorize or complete it.

Only a demonstrated downstream need should select release preview/publication,
one environment observer, or one exposure/incident observer. The diagram does
not require these choices as a chain. A pipeline can deploy artifacts from an
existing source without Acme release execution. Keep one accountable writer per
responsibility and preserve native evidence rather than adding an orchestrator
for each lifecycle stage.

Future work still requires bounded implementation authorization and its
prerequisites. Humans retain code-change and release-PR merge. Publication,
rollout, activation, credentials, live adoption and repairs retain their separate
consents. Automatic dispatch stays paused. This document supplies no executable
tasks, schedules, runtime contracts or operational permission.

[baseline]: https://github.com/tylerbutler/acme/tree/0895bb3df60537d7663af5940489ecedc1912c40
[adr]: https://github.com/tylerbutler/acme/blob/0895bb3df60537d7663af5940489ecedc1912c40/docs/adr/0002-modular-factory-composition.md#L41-L178
[adr-pr]: https://github.com/tylerbutler/acme/pull/162
[planner]: https://github.com/tylerbutler/acme/blob/0895bb3df60537d7663af5940489ecedc1912c40/src/render.rs
[catalog]: https://github.com/tylerbutler/acme/blob/0895bb3df60537d7663af5940489ecedc1912c40/src/catalog.rs#L44-L102
[agent-catalog]: https://github.com/tylerbutler/acme/blob/0895bb3df60537d7663af5940489ecedc1912c40/src/agent_catalog.rs#L52-L112
[manifest]: https://github.com/tylerbutler/acme/blob/0895bb3df60537d7663af5940489ecedc1912c40/src/manifest.rs#L8-L23
[intent-pr]: https://github.com/tylerbutler/acme/pull/204
[release-spec]: https://github.com/tylerbutler/acme/blob/0895bb3df60537d7663af5940489ecedc1912c40/docs/specs/0020-github-release-execution.md
[m0]: https://github.com/tylerbutler/acme/blob/0895bb3df60537d7663af5940489ecedc1912c40/docs/bootstrap.md#verified-m0-loop
[m0-pr]: https://github.com/tylerbutler/acme/pull/13
[library-a]: https://github.com/tylerbutler/acme/pull/163
[library-b]: https://github.com/tylerbutler/acme/pull/164
[namespace-proof]: https://github.com/tylerbutler/acme/pull/184#issuecomment-7724925582
[namespace-pr]: https://github.com/tylerbutler/acme/pull/184
[adoption]: https://github.com/tylerbutler/acme/pull/160
[pilot]: https://github.com/tylerbutler/acme/blob/0895bb3df60537d7663af5940489ecedc1912c40/docs/bootstrap.md#pr-review-pilot-first-checkpoint
[event-gap]: https://github.com/tylerbutler/acme/blob/0895bb3df60537d7663af5940489ecedc1912c40/README.md#offline-event-gate-proof
[m5-waiver]: https://github.com/tylerbutler/acme/issues/95
