# Factory architecture

**Design proposal, 16 December 2026.** Based on [this Acme revision][baseline].

Acme reads approved configuration and manages factory files. The Rust CLI
validates inputs, renders repeatable output and tracks the files it owns.
Humans, agents and existing tools do the development work. The CLI does not
call an LLM.

## How it works

```mermaid
flowchart TD
    proposal["Human or agent drafts configuration"]
    approval["Human approves configuration"]
    catalog["Built-in modules and presets"]
    cli["Rust CLI<br/>Validate inputs and plan file changes"]
    assets["init / compile / render / sync<br/>Files for review"]
    assetReview["Human reviews and merges file changes"]
    work["Humans, workflows and existing tools<br/>Build, check and review"]
    evidence["PRs, check results and run logs"]

    proposal --> approval --> cli
    catalog --> cli --> assets --> assetReview --> work --> evidence
    cli -. "doctor checks files and GitHub settings" .-> work
    evidence -. "human reviews results" .-> proposal
```

The owner merged [ADR 0002][adr] in [#162][adr-pr]. It separates four questions:
what the project needs, who does the work, which files Acme owns, and what
evidence shows the result.

Existing CI is a useful example. A Rust library can keep its authored CI
workflow while selecting the `ci` capability. Acme owns no CI files in that
mode. `doctor` reports the workflow's behavior and execution as `UNVERIFIED`.
Switching from generated CI to existing CI requires a manual ownership handoff.

The [asset catalog][catalog] and [agent catalog][agent-catalog] list the files
each built-in module owns. [Manifests][manifest] declare `name`, `needs`,
`provides` and `gate`. The [planner][planner] checks for missing or duplicate
providers and dependency cycles. A declared gate does not prove that someone
approved the work or that a check passed.

For agent modules, compile and review the workflows before render or sync.
The CLI validates those compiled inputs and uses the captured bytes.
`sync` checks ownership hashes before changing files; `sync --check` writes
nothing. An I/O error can leave partial changes, and sync does not protect
against concurrent checkout writers.

Acme supports generated CI for Rust CLIs and libraries, and existing CI for
Rust libraries. The [SDLC module proposal](sdlc-factory-module-proposal.md)
lists the supported combinations and proposed module details.

## Modules and the first validation

Start with an approved change in the current issue-to-merge flow. Use the
manual review pilot to record the issue, checks, review and human merge.
This first validation is a recommendation; the cited records do not include
an approved plan for it.

Blue nodes are implemented modules. Gray nodes are people or external tools.
Yellow nodes are unimplemented designs; purple nodes are new proposals.
Solid arrows show the current flow. Dotted arrows show optional future links.

```mermaid
flowchart TD
    subgraph initial["Recommended first validation: current issue-to-merge flow"]
        forms["issue-forms + labels<br/>Describe and classify work"]
        intake["intake<br/>Triage issues"]
        spec["spec<br/>Human approves build scope"]
        build["build_cloud<br/>Assign a builder"]
        builder["Human or external builder<br/>Code and draft PR"]
        ci["ci<br/>Supported Rust checks"]
        review["review<br/>Human reviews changes"]
        ruleset["ruleset<br/>Merge protections"]
        merge["merge<br/>Human merges code"]

        forms --> intake --> spec --> build --> builder
        builder --> ci --> review --> merge
        ruleset --> merge
    end

    subgraph future["Later options: outside the first validation"]
        intent["release_intent<br/>Proposed release preview"]
        releasePR["Human or existing tool prepares release PR<br/>Human merges the release PR"]
        publication["github-release-execution<br/>Proposed publisher"]
        deployment["deployment<br/>Proposed pipeline observer"]
        experiments["experiments<br/>Proposed exposure and metrics observer"]
        ops["ops<br/>Deferred incident observer"]
    end

    builder -. "change details" .-> intent
    intent -. "preview" .-> releasePR
    merge -. "choose release content" .-> releasePR
    releasePR -. "publish the merged revision" .-> publication
    publication -. "release artifact" .-> deployment
    merge -. "artifact from an existing pipeline" .-> deployment
    deployment -. "running version" .-> experiments
    deployment -. "deployment results" .-> ops
    experiments -. "exposure and metrics" .-> ops
    ops -. "follow-up issue" .-> intake

    classDef implemented fill:#ddf4ff,stroke:#0969da,color:#24292f
    classDef actor fill:#f6f8fa,stroke:#57606a,color:#24292f
    classDef deferred fill:#fff8c5,stroke:#9a6700,color:#24292f,stroke-dasharray:5 5
    classDef proposed fill:#fbefff,stroke:#8250df,color:#24292f,stroke-dasharray:5 5
    class forms,intake,build,ci,ruleset implemented
    class spec,builder,review,merge,releasePR actor
    class intent,publication,ops deferred
    class deployment,experiments proposed
```

Choose the modules the project needs. A CI-only installation needs no Intake
or Build-cloud. The owner can also assign approved work to a builder through
the direct-assignment route. Human `spec`, `review` and `merge` roles need no
extra generated workflows.

The first group covers **Spec & Research**, **Local Execution**, **Code** and
**PR & Review**. Later options address **Deployment**, **Experiment & Flight**
and **Livesite**. For **Maintenance**, reuse the issue-to-merge flow.

| Later option | Status |
| --- | --- |
| `release_intent` | Proposed in [#204][intent-pr]. Previews release intent; does not prepare or open a release PR. |
| `github-release-execution` | Designed in [spec 0020][release-spec], not implemented. Publishes after a human merges a separate release PR. The owner publishes releases today. |
| `deployment`, `experiments` | New proposals without config, manifests or integrations. Start by reading one existing pipeline or exposure system before considering write access. |
| `ops`, automated review, `holdout`, `build_local`, broader automated provenance | Deferred M6/M7/M8 proposals. None is required for the first validation. |
| Spec 0022 lifecycle bookkeeping; spec 0023 scheduled issue management | Separate work for Acme's own issues, not reusable modules. Their specs have merged; runtime remains unimplemented at this revision. |

Treat release publication, deployment and exposure control as separate jobs.
Record who owns each job and what happened. A project can deploy from an existing
pipeline without using Acme release automation. Keep one writer for each job
and reuse the project's tools.

## Evidence so far

The linked PRs and logs identify the tested revisions. These are past results;
we have not rerun the checks for this document.

| Result | Record |
| --- | --- |
| An approved issue went through assignment, a builder, passing CI and human merge. | [M0 live run][m0], issue #11 to [PR #13][m0-pr]. One successful path, not coverage of current event handling. |
| Rust libraries can use generated or existing CI. Tests covered file preservation, mode changes and no-write checks. | Merged [#163][library-a] and [#164][library-b]. Existing mode retains the `ci` capability with no Acme-owned CI files. |
| A library fixture passed its four CI commands and actionlint. Real compiler checks and library `compile`/`sync`/`sync --check` also passed with Intake and Build-cloud selected. | [#164 acceptance results][library-b]. This was a temporary fixture, not an external project's CI run. |
| Changes outside `[acme]` and formatting changes left six compiled review files identical. Changing Acme settings caused rejection of stale compiled inputs. | [#184 exact-revision checks][namespace-proof], followed by the human merge of [#184][namespace-pr]. |
| The installed `v0.6.0` binary reproduced 14 managed files. Repeat sync was clean; read-only doctor reported 92 PASS and 3 DEFERRED. | Merged [#160][adoption]. Checks ran in the adoption branch, before the namespaced-config change. |
| The owner kept the manual review practice after accepting three pilot changes. | [Pilot checkpoint][pilot]. Some verification needed assistant work; handoffs omitted required evidence links or commands. |

## Gaps

- **Build approval:** the [offline event proof][event-gap] records a failure.
  An issue with valid spec evidence but no goal, acceptance scenarios or
  non-goals reaches the fake assignment API. Agents must check scope; the
  current deterministic guards do not enforce it.
- **Live use:** the owner [waived dedicated M5 staged/live tests][m5-waiver].
  We still lack current install/upgrade evidence on an external target,
  external library CI results and a live library `doctor` run. The #160 record
  does not show adoption in the primary checkout.
- **Security and isolation:** doctor leaves path-author enforcement, model
  separation and token-scope verification deferred. The #184 local Rust
  CodeQL run found zero findings across 20 rules; it did not cover other
  languages or targets. File hashes detect edits, not compiler authenticity.
  The cited checks do not prove concurrent-run exclusion.
- **Time savings:** the review pilot has no comparable direct-assignment
  baseline. We cannot claim measured savings.

After observing the current flow, test an approved install or upgrade on one
target with a supporting release. Add release, deployment or experiment
modules when that project needs them.

This proposal does not authorize implementation. Humans retain code and
release-PR merge. Activation, credentials, publication, rollout, live adoption
and repairs need separate approval. Automatic dispatch under specs 0010/0011
is retired.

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
