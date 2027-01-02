# Module naming recommendation

**Recommendation for [#535](https://github.com/tylerbutler/acme/issues/535),
1 January 2027.** The inventory describes
[revision bdea85d](https://github.com/tylerbutler/acme/commit/bdea85d).
Proposed names are not accepted configuration keys. This document changes no
module, configuration contract, generated file or installed asset.

## Goal and selected approach

A maintainer should be able to read a module name and identify its subject,
its operation and whether its own execution uses an LLM. Use
**`<subject>_<operation>[_llm]`**, with established short names retained when
they already describe the responsibility clearly.

The owner selected this rule in the discussion of #535. The individual names
below apply that rule and are recommendations for review, not implemented
renames.

### What the LLM suffix means

Append `_llm` when the module's execution uses inference, including an
external AI service. This describes the configured automation, not the Rust
CLI: the CLI never calls an LLM.

Intake, issue management and Build-cloud run LLM-backed gh-aw workflows.
Copilot code review also counts, although the Review module owns a ruleset
instead of a gh-aw workflow. A service does not become deterministic merely
because Acme calls it through an API.

Do not append the suffix just because a module starts or observes another
LLM-backed worker. Next build selects eligible work deterministically and
starts Copilot; Agent failure reports completed workflow failures without
inference. Neither receives the suffix.

No suffix means no inference in the module's supported execution contract.
It does not mean no downstream paid work, no external automation, or no
LLM use in project-owned CI commands and workflows. A name is not execution
evidence or a spending control.

## Current inventory

The [README catalog](../README.md#modules-and-implementations) supplies the
user-facing responsibility names. Configuration sections below are relative
to `[acme.modules]`. Manifest names are literal values, not normalized names.

| User-facing responsibility | Configuration key | Manifest name | Bundled directory |
| --- | --- | --- | --- |
| CI | `ci` | `ci` | `modules/ci/` |
| Tool pins | `toolchain` | `toolchain` | `modules/toolchain/` |
| Issue intake | `intake` | `intake` | `modules/intake/` |
| Issue forms | `issue_forms` | `issue-forms` | `modules/issue-forms/` |
| Issue management | `issue_management` | `issue-management` | `modules/issue-management/` |
| Spec issues | `spec_issues` | `spec-issues` | `modules/spec-issues/` |
| Next build | `next_build` | `next_build` | `modules/next-build/` |
| Agent failure reports | `agent_failure` | `agent_failure` | `modules/agent-failure/` |
| Implementation | `build_cloud` | `build_cloud` | `modules/build-cloud/` |
| Advisory review | `review` | `review` | `modules/review/` |
| Merge | `merge` | `merge` | `modules/merge/` |
| Release intent | `release_intent` | `release_intent` | `modules/release-intent/` |
| Release execution | `release` | `github-release-execution` | `modules/github-release-execution/` |

These are the 13 selectable sections in
[`ModulesConfig`](../src/config.rs). Their manifests and assets are bound by
the [native catalog](../src/catalog.rs) and
[agent catalog](../src/agent_catalog.rs). Merge has its own
[manifest](../modules/merge/module.toml); its ruleset assets are bound
separately through `ConfigBinding::HumanMerge`.

| Internal asset | Configuration binding | Manifest name | Bundled directory |
| --- | --- | --- | --- |
| PR merge ruleset | Selected through `merge`; no `ruleset` module section | `ruleset` | `modules/ruleset/` |

The internal ruleset is not another selectable capability. Runtime helpers,
templates, compiled locks and combined labels are assets, not additional
modules. In particular, Copilot, gh-aw, Mise, Changie, cargo-dist and Trellis
are implementation tools, not extra module choices.

## Problems with the current names

**Build-cloud versus Next build.** Both hand work to Copilot, but their
execution and triggers differ. Build-cloud runs an LLM-backed assignment
workflow after the owner's ready-label event. Next build uses deterministic
queue selection for already eligible merged-spec work. `cloud` describes
where a builder runs, not the module's operation; `next` says little about
selection or dispatch. The README's "Implementation" responsibility can also
suggest that Build-cloud itself produces the code changes.

**Spec issues.** The module creates and links spec-authoring issues, checks
implementation-issue references, links prerequisites and updates applicable
`needs-spec` state. Its name sounds like a collection of issues rather than
lifecycle automation. It does not write specifications or authorize builds.
See [the lifecycle contract](specs/0022-spec-implementation-issue-lifecycle.md).

**Release intent versus Release versus GitHub release execution.** The first
prepares a release PR; the second coordinates publication after the
human-merged handoff. The configuration key `release` is broad, while its
manifest and directory describe a GitHub-specific implementation. Preparation
and publication should be visible without learning the selected release tool.

**Issue intake and management.** Neither name exposes inference. `intake` is
a broad stage; the current operation is issue triage. Issue management
maintains metadata and references on existing issues, rather than owning all
issue activity.

**Review and agent failure.** Review invokes an AI service but has no agent
workflow, while Agent failure mentions agents but uses no inference. Naming
by file type, engine settings or the word "agent" would misclassify them.

**Separators.** `issue-management` and `spec-issues` use hyphens in manifests,
but `build_cloud`, `next_build`, `agent_failure` and `release_intent` use
underscores. Configuration-to-directory conversion is often predictable;
configuration-to-manifest conversion is not.

## Alternatives and naming rules

| Approach | Example | Benefit | Limitation |
| --- | --- | --- | --- |
| Responsibility plus LLM suffix, selected | `issue_triage_llm` | Subject and operation lead; inference remains visible in configuration | Longer identifiers; existing names need compatibility work |
| LLM prefix | `llm_issue_triage` | Groups inference-backed modules together | Leads with execution type rather than the job; the owner preferred a suffix |
| Responsibility names plus metadata only | `issue_triage` with an LLM badge | Short names and a separate execution description | A configuration name alone cannot answer whether inference is used |

Use these rules together:

1. Put the subject before a concrete operation: `issue_triage`,
   `build_assignment`, `release_preparation`. Use the same subject word for
   related responsibilities.
2. Put `_llm` last and apply the module-local inference boundary above.
   Deterministic modules need no `_deterministic` suffix.
3. Name the responsibility, not a provider, location or event. Copilot,
   Changie, Trellis, `cargo_dist`, `rust_coordinated`, `mise` and
   `copilot_code_review` remain implementation names. Describe owner-label
   triggers and schedules in settings and documentation.
4. Use operation nouns consistently, such as triage, maintenance, assignment,
   dispatch, reporting, preparation and publication. Do not force all names
   into the same verb ending when it makes them less clear.
5. Keep familiar abbreviations `ci`, `pr` and `llm`; avoid new abbreviations
   and tool-specific shorthand. Retain clear, established artifact names
   such as `issue_forms` rather than adding an unhelpful operation word.
6. Use `snake_case` for configuration and Rust identifiers, and the matching
   `kebab-case` for manifest names and bundled directories. For example,
   `issue_triage_llm` corresponds to `issue-triage-llm`. Use readable
   sentence-case documentation labels such as "Issue triage (LLM)".

Use one semantic name across these surfaces; separators are a representation
choice, not different names. Generated workflow paths and check contexts
have separate compatibility obligations and need not change with that name.

## Recommendation for every module

The execution column describes current supported module behavior, not every
possible project-owned command. Proposed manifest and directory names follow
the kebab-case conversion above.

| Current configuration key | Recommendation | Execution | Rationale |
| --- | --- | --- | --- |
| `ci` | Retain `ci` | Deterministic checks or existing CI | Familiar responsibility; expanding it adds little clarity. |
| `toolchain` | Rename to `tool_pinning` | Deterministic | Manages selected native tool pins, not Rust's primary toolchain or the whole Mise file. |
| `intake` | Rename to `issue_triage_llm` | LLM-backed | Identifies the issue subject, triage operation and inference. |
| `issue_forms` | Retain `issue_forms` | Deterministic | Names the exact user-facing artifacts; no need for a longer synonym. |
| `issue_management` | Rename to `issue_maintenance_llm` | LLM-backed | Describes maintenance of existing issue metadata and references, distinct from new-issue triage. |
| `spec_issues` | Rename to `spec_issue_lifecycle` | Deterministic | Covers authoring-issue creation and implementation-issue linkage without implying spec authoring. |
| `next_build` | Rename to `build_queue_dispatch` | Deterministic; starts an AI builder | Describes queue-driven dispatch, not implementation or module-local inference. |
| `agent_failure` | Rename to `agent_failure_reporting` | Deterministic | Describes observation and reporting, not an agent that diagnoses or repairs failures. |
| `build_cloud` | Rename to `build_assignment_llm` | LLM-backed | Names assignment rather than builder location and separates it from deterministic dispatch. |
| `review` | Rename to `pr_review_llm` | External LLM-backed service | Identifies the PR subject and inference without implying human review, approval or merge. |
| `merge` | Rename to `pr_merge` | Human merge; deterministic configuration | Identifies the PR responsibility without suggesting automated merge authority. |
| `release_intent` | Rename to `release_preparation` | Deterministic supported tools | Describes preparation of the publication handoff, including a release PR, without claiming publication. |
| `release` | Rename to `release_publication` | Deterministic supported tools | Distinguishes publication coordination from release preparation; native publishers retain ownership. |

For the internal `ruleset` asset, recommend `pr-merge-ruleset` as its manifest
and directory name. Do not add a selectable `pr_merge_ruleset` section. Keep
the Merge module's own manifest distinct from this asset.

These recommendations do not combine or split modules. In particular,
`build_assignment_llm` and `build_queue_dispatch` retain their current
authority and dependency boundaries. Release publication coordinates a
publisher; its name is not a claim that Acme owns native release outputs.

## Compatibility and rollout

### Documentation-only improvements

This document and its README link can ship without an upgrade record.
Current examples, setup commands and the module catalog must continue to use
accepted keys. Documentation can explain operations and execution types
without presenting proposed keys as working configuration.

Later documentation may adopt clearer display labels before identifier
renames, provided it retains an explicit current-key mapping. Historical
specs and evidence should remain understandable at their recorded revision,
not be rewritten as though the new names always existed.

### Later contract and implementation work

Renaming a module section changes the config contract. A later bounded task
must update typed configuration, generated schema, bindings, presets, CLI
module filters, diagnostics, tests and current documentation together. It
needs a [config upgrade record](specs/0038-config-upgrades.md) for each renamed
table; paths are relative to `[acme]`. For example, a future record would move
`modules.intake` to `modules.issue_triage_llm`, preserving its settings.

Retain absent and disabled module behavior. If old and new tables both exist,
the upgrade must fail without silently picking or combining them. The
existing record-based upgrade path is preferable to an indefinite second set
of accepted keys. Do not add aliases or migration records in this review.

Manifest names, capability identifiers in `needs` and `provides`, and
ownership identifiers are distinct surfaces. Update affected references
deliberately; do not mechanically rename a capability such as `draft-pr`
just because its provider's module name changes. The current catalogs also
use explicit agent ownership identifiers, not only manifest names.

### Workflows, checks and compiled inputs

Prefer retaining generated paths, workflow names and required check contexts
in the first identifier transition unless a path or display-name change has
separate value. A module rename alone does not justify renaming the `CI`
check or changing a project's authored required checks.

If workflow names change, update every consumer together. For example,
Next build watches the literal "Acme spec issues" workflow name, and the
Agent failure module watches enabled agent workflows. Generated filenames,
runtime helper paths, concurrency groups and release handoff/check consumers
also need an explicit before/after inventory.

Agent source or ownership changes require fresh compiled inputs and review.
Old lock files and review-record hashes are not evidence for renamed sources.
Update bundled sources and test fixtures first; do not hotfix installed
workflows or edit compiled lock files by hand.

### Managed-file ownership and adoption

The [sync ownership catalog](../src/render/sync.rs) validates exact
path/module pairs. Changing a manifest or agent identifier can invalidate
existing `factory/managed-files.json` entries even when the path and bytes
stay the same. A config upgrade record does not migrate those entries.

A later implementation must specify a safe transition for existing owners,
retired paths and any replacement paths. It must reject edited owned files,
unknown owners, unsafe paths and target conflicts, and retain the existing
hash checks. Do not relabel an ownership record or change hashes by hand to
make a rename pass.

Keep combined labels under their factory owner, internal ruleset assets
distinct from module selection, and externally generated release files
outside Acme's managed inventory. Module removal must still remove only
that module's owned files.

Apply the change to this repository through a separate upgrade to a released
Acme version, following
[the factory upgrade procedure](bootstrap.md#upgrading-acmes-factory).
Preview output, refresh reviewed compiled inputs where needed, and verify
repeat sync and no-write check behavior. This recommendation performs no
release, remote repair, live adoption or workflow activation.

## Open choices for adoption

The subject/operation rule, suffix placement and module-local inference
boundary are settled for this recommendation. These choices remain for a
later contract and implementation task:

- Final approval of each proposed name, especially the breadth of
  `spec_issue_lifecycle` and `issue_maintenance_llm`.
- The release boundary, migration grouping and whether any temporary alias
  is necessary for integrations outside the config upgrade path.
- The exact safe ownership transition and whether workflow paths or display
  names should change at all.
- Future modules with both deterministic and LLM-backed implementations.
  Do not label a mixed module as unconditionally deterministic or LLM-backed;
  settle how selection exposes the execution type before adding that support.

No choice here authorizes changing module behavior, combining dispatch
routes, adding capabilities or enabling automation.
