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

## Required outcomes for any later implementation

- Render optional review/holdout modules with typed config, doctor checks,
  declared capabilities, owned outputs and explicit required status names.
  Missing, failed, stale or unverified results must not count as a passing
  required gate. Disabling a module needs a reviewed config/ruleset change.
- Review uses Copilot with a model different from the builder's actual model.
  Define evidence for both identities; distinct aliases, engine names or
  `auto` are not proof. Unknown identity must block an independence claim.
  Tie findings and gate results to the exact PR head, invalidate stale results,
  and block unresolved findings classified as blocking by the approved policy.
- A human still merges. Agent review is not a substitute for human authority
  or a reason to change solo approvals from zero. Define how deterministic
  author/path restrictions become enforceable; do not claim prompts enforce
  `never-agent`.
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
evidence before separate build approval. Merge of this proposal would preserve
direction only. It would not approve implementation, private provisioning,
paid tests or activation, and it would not block the core onboarding journey
described in the [M8 draft proposal](https://github.com/tylerbutler/acme/pull/37).

## Non-goals and approval

No case publication, automatic merge, paid/live tests, repository or secret
creation, local workers or release/ops activation in this planning change.
Do not expand the existing continuous-operation approval to these stages.

The milestone tracker is not a builder task. Keep it blocked, unassigned and
without `ready-for-agent`; its block concerns M6 decisions, not unfinished M5.
Create bounded implementation issues only after decisions and prerequisites
are accepted. All operational rollout and private provisioning need separate
owner consent and all code changes need human merge.
