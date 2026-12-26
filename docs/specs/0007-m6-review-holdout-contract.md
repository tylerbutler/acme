# M6: independent review and isolated holdout

**Status: deferred research/design proposal; no implementation or activation approval.**

## Goal and basis

Stop a seeded bad PR that passes normal CI through an independent review or
private holdout gate. Follow the
[merged roadmap](https://github.com/tylerbutler/acme/blob/main/docs/specs/0001-bootstrap.md#next-milestones)
and [factory boundaries](https://github.com/tylerbutler/acme/blob/main/docs/adr/0001-factory-boundaries.md).
This proposal preserves the intended trust boundaries while leaving integration
choices open. It does not enable modules or create a private repository.

M5 is [accepted](https://github.com/tylerbutler/acme/issues/33), including the
[owner's waiver](https://github.com/tylerbutler/acme/issues/95) of dedicated
staged/live acceptance. A waiver is not passing evidence for those tests.
M5 acceptance does not resolve M6's open questions or authorize implementation.
Basic project onboarding does not depend on M6 review or private holdout.

## Merged context and assurance limits

The human-merged [ADR 0002](../adr/0002-modular-factory-composition.md)
([#162](https://github.com/tylerbutler/acme/pull/162)) separates capability,
implementation, asset ownership and observable evidence. Apply that distinction
to M6: maintainers can retain human review without selecting automated review
or holdout. An optional unselected capability creates no new gate. Selecting a
provider or installing its files does not establish a result for a required
gate, and a human acknowledgment cannot replace model independence or private
isolation where that gate requires them. The ADR adds no generic provider schema
or evidence adapter.

The [manual review pilot](0017-pr-review-handoff.md) asks builders to link
acceptance claims to evidence and gaps for human review. It does not establish
independent automated review or activate M6. Rust-library support now includes
the internal and command-integration slices
[#163](https://github.com/tylerbutler/acme/pull/163) and
[#164](https://github.com/tylerbutler/acme/pull/164). Its existing-CI doctor path
reports authored workflow semantics and execution as `UNVERIFIED`; matching
assets/settings do not prove a CI run, review or holdout result.
The [existing-CLI contract](0018-existing-rust-cli-compatibility.md), merged in
[#168](https://github.com/tylerbutler/acme/pull/168), defines later compatibility
work, not implemented existing-CLI support or an M6 prerequisite.

Future M6 config work must coordinate with the merged
[namespace contract](0019-namespaced-factory-config.md)
([#169](https://github.com/tylerbutler/acme/pull/169), with owner decisions in
[#172](https://github.com/tylerbutler/acme/pull/172)) and
[build-approver contract](0021-build-approvers.md)
([#171](https://github.com/tylerbutler/acme/pull/171)). They define `[acme]`
and explicit build approvers/roles without implementing those changes.
The installed reader still uses root-level config, and Build-cloud still checks
the owner. Do not treat either installed limitation as a permanent M6 design
requirement or claim the replacement already works. These designs preserve
separate config, operational and human-merge authority.

The merged [release-execution design](0020-github-release-execution.md)
([#170](https://github.com/tylerbutler/acme/pull/170)) separates publication
evidence from independent review and isolated holdout assurance. Checksums bind
bytes; they do not authenticate an evaluator or prove either M6 property.
That design implements no release module. Neither it nor the optional M7
provenance track supplies the missing M6 evidence or requires M6 for core
onboarding.

## Required outcomes for any later implementation

- For a selected acme review/holdout implementation, render optional modules
  with typed config, doctor checks, declared capabilities, owned outputs and
  explicit required status names.
  Missing, failed, stale or unverified results must not count as a passing
  required gate. Disabling a module needs a reviewed config/ruleset change.
- Review uses Copilot with a model different from the builder's actual model.
  Define evidence for both identities; distinct aliases, engine names or
  `auto` are not proof. Unknown identity must block an independence claim.
  Tie findings and gate results to the exact PR head, invalidate stale results,
  and block unresolved findings classified as blocking by the approved policy.
- A human still merges. Agent review is not a substitute for human authority
  or a reason to change the single-maintainer default of zero required
  approvals. Preserve approved team review requirements; the build-approver
  design does not transfer merge authority to a reviewer or builder.
  Define how deterministic author/path restrictions become enforceable; do not
  claim prompts enforce `never-agent`.
- Keep real holdout scenarios in a separate private repository without builder
  access. Provisioning and credentials require a separate owner-approved plan.
  Fetch scenarios using a trusted path; execute untrusted PR artifacts without
  repository credentials or uncontrolled network access. Never run PR code in
  a privileged credential-bearing context.
- Publish only approved, bounded result metadata. No private cases, inputs,
  detailed outputs, tokens or scenario-bearing artifacts may leak through
  logs, reviews, caches or public artifacts. Define the trust boundary before
  selecting workflow events or dispatch APIs.
- Record the tested head/artifact identity, holdout version, approved threshold
  and verdict. Thresholds and retry limits must be set before evaluation;
  unknown provenance, unavailable scenarios or evaluation errors fail the
  required gate instead of becoming a green fallback.

## Unresolved research and design

Resolve these questions with supported interfaces and an owner-reviewed trust
model before proposing implementation slices:

| Question | Required evidence or decision |
| --- | --- |
| Actual builder/reviewer identity | Establish what runtime model evidence Copilot exposes for both actors; configured IDs, aliases and `auto` do not establish separation. If identity cannot be verified, keep the independence claim blocked. |
| API and status support | Verify review, dispatch and status interfaces for the selected account/platform, including exact-head binding, permissions and stale-result invalidation. Do not invent an API from a desired workflow. |
| Runner and credential isolation | Select trusted scenario retrieval and untrusted execution boundaries, credential scope, network/cache/artifact policy and private repository access. Do not run PR code alongside private-suite credentials. |
| Result authentication | Select who can publish a verdict and how the consumer authenticates head/artifact identity, holdout version and evaluator result. A hash or status name alone does not authenticate its producer. |

Also approve required status names, blocking-finding policy, thresholds, retry
limits and ownership of the author/path policy gate. Prompts and CODEOWNERS
alone do not enforce those restrictions. Record unsupported capabilities and
missing evidence; do not turn them into successful checks or promises of API
support. This proposal selects no provider, runner or private resource.

## Future acceptance scenarios

These are requirements for a later approved implementation and rollout,
not evidence that M6 works:

1. Synthetic public fixtures show a CI-green defective PR blocked by review
   and a controlled holdout failure. A corrected head passes the appropriate
   checks, while stale results cannot satisfy a newer head.
2. Same/unknown builder-reviewer models fail the independence check. A claimed
   different-model pass has verifiable evidence, not just different labels.
3. Missing credentials, private-repo access failure, evaluator failure,
   threshold failure and forged/stale results cannot produce a passing gate.
4. Isolation tests cover credential, log, artifact and network boundaries.
   Public automated tests use synthetic cases, never the real private suite.
5. Separately approved live evidence demonstrates the bad-PR stop and corrected
   pass without disclosing cases. Both gates remain off until that rollout is
   approved; this planning PR supplies no live-run permission.

## Dependencies and next scope

Retain the accepted
[M5 module and compiled-input contract](https://github.com/tylerbutler/acme/blob/main/docs/specs/0006-m5-agent-modules-contract.md),
including explicit compilation, reviewed source/lock ownership and separate
activation consent. M5 itself is no longer an unfinished prerequisite.

M6 remains deferred on unresolved research, trust decisions and owner priority.
A later bounded design must select an implementable integration and its
evidence before implementation can qualify under
[build authorization](../../AGENTS.md#build-authorization), adopted in
[#174](https://github.com/tylerbutler/acme/pull/174).
A human merge of an implementation-ready spec can authorize its linked bounded
tasks after prerequisite verification, without a second build or assignment
approval. The existing owner-ready-label and direct-approval routes remain.
Historical documentation merges gain no retroactive authorization.

This proposal remains design-only, identifies no executable implementation
tasks and leaves trust decisions unresolved. Its merge would not qualify as
implementation authorization, private provisioning, paid-test or activation
consent. The merged [spec/implementation issue lifecycle](0022-spec-implementation-issue-lifecycle.md)
([#178](https://github.com/tylerbutler/acme/pull/178)) is also design-only and
does not implement an issue handoff or turn this milestone tracker into a
builder task. This refresh adds no implementation handoff or issue automation.
Core onboarding remains independent, as described in the
[M8 draft proposal](https://github.com/tylerbutler/acme/pull/37).

## Non-goals and approval

No case publication, automatic merge, paid/live tests, repository or secret
creation, local workers or release/ops activation in this planning change.
Do not expand the existing continuous-operation approval to these stages.

The milestone tracker is not a builder task. Keep it blocked, unassigned and
without `ready-for-agent`; its block concerns M6 decisions, not unfinished M5.
Create bounded implementation issues only after decisions and prerequisites
are accepted. All operational rollout and private provisioning need separate
owner consent and all code changes need human merge.
