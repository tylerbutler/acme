# Intake: classify specification gaps from evidence

**Status: implemented in [#121](https://github.com/tylerbutler/acme/pull/121). [#196](https://github.com/tylerbutler/acme/pull/196) added the evidence
recovery rules.**

## Goal and basis

Stop Intake from adding `needs-spec` to every issue. Distinguish missing
specification from unfinished dependencies without granting build approval.
This is a scoped behavior change to the
[M5 contract](0006-m5-agent-modules-contract.md), not a change to Build-cloud.

[Spec 0031](0031-intake-validated-bug-assignment.md) proposes an explicit
positive bug verdict for opted-in projects. A separate job would check
eligibility under the project's standing authorization. Intake remains
advisory. An unverified finding without `needs-spec` is not a positive verdict.

## Approaches

- **Selected:** update the Intake prompt to inspect linked specification
  evidence through bounded, read-only GitHub tools. Reuse its existing
  label/comment outputs and leave existing-label cleanup to humans.
- **Not selected:** add a deterministic specification-check job. This adds
  workflow machinery and still cannot establish semantic scope coverage.

## Contract

- Check the issue's goal, acceptance scenarios and non-goals. Read linked
  specifications in this repository on its default branch. For explicit
  spec PR links, verify merge metadata and that the PR changes a linked spec.
  Issue prose, comments and a closed issue state are not merge evidence.
- Propose `needs-spec` only for an established specification gap: missing
  required issue detail, a verified missing spec, a spec available only as an
  unmerged proposal, a verified mismatched spec reference, or demonstrably
  uncovered scope. A link alone does not establish coverage. A proposed-status
  heading on content read from the default branch alone does not establish
  that the spec is unmerged.
- Do not propose `needs-spec` solely because evidence is unavailable,
  incomplete, failed, filtered or exhausted its recovery limit. Report each
  affected check as explicitly unverified and state the reason. Do not turn
  an unverified check into a claim of missing specification, verified coverage,
  verified PR provenance or build approval. Independently established gaps
  may still justify `needs-spec`; distinguish them from unavailable evidence.
- Assess specification coverage, explicit spec-PR provenance, build
  authorization, implementation prerequisites and operational choices
  separately. Pending approval, dependencies or rollout decisions alone are
  not specification gaps. Keep Intake's assessment advisory.
- For each explicit spec PR, verify merge metadata with the existing
  `pull_request_read` tool before requesting changed files. If metadata proves
  that the PR is unmerged or targets another branch, report the known reference
  gap and skip changed-file reads. Unavailable metadata remains unverified.
- For a verified default-branch merge, use `method: get_files` with
  `perPage: 100`. Permit at most three changed-files calls per explicit spec
  PR, including any retry. Start at page 1 and advance consecutively only
  after a usable page without the linked path. Stop when a permitted response
  establishes an exact linked-path match or trustworthy enumeration is complete.
  An otherwise retryable transient failure or unusable response permits at
  most one retry of the same method and page, within the same three-call
  budget. If that retry remains unusable, stop as unverified.
- Stop recovery immediately on integrity filtering, permission denial or
  explicit access denial. Do not retry denied evidence through another tool,
  method, endpoint or credential. Do not add tool access or weaken integrity
  requirements. A path mismatch requires a trustworthy complete enumeration,
  not an empty or short reply accompanied by filtering, failure, truncation
  or a contradictory file count. If the budget ends without a match or
  trustworthy completion, report the path check as unverified.
- Reuse a suitable existing merged spec; do not require a new spec for every
  implementation issue. Intake's coverage assessment is advisory, not owner
  approval or a replacement for Build-cloud's approval checks.
- Keep the existing output limits and allowed labels. Intake may report
  pending prerequisites in its comment, but it does not apply `blocked`,
  remove labels, assign work, or apply `ready-for-agent`.
- Add only the read-only tool access and permissions needed for linked
  repository contents and PR evidence. Preserve event filters, activation,
  staging, models, budgets and safe-output authority.
- Update the authored workflow and recompile with the pinned gh-aw compiler.
  Keep affected M5 source assets and golden fixtures consistent when present.
  Coordinate with #91 rather than silently accepting changed golden bytes.

## Acceptance scenarios

1. A complete issue linked to a covering default-branch spec receives no
   proposed `needs-spec`, including when an implementation prerequisite is
   unfinished. An explicit matching merged spec PR is accepted as evidence.
2. Missing issue detail, a verified missing or unmerged spec, a verified
   mismatched spec reference, and demonstrably incomplete scope coverage
   produce `needs-spec` with a concrete reason. A spec link or a stale
   proposed-status heading alone is not decisive evidence.
3. Failed, incomplete, filtered or budget-exhausted evidence reads produce an
   explicit unverified finding. Use bounded permitted recovery where possible;
   stop on integrity or permission denial. An evidence-only failure proposes
   no `needs-spec`, does not invent a successful coverage or provenance check,
   and grants no build approval. An independent established specification gap
   remains reportable.
4. An issue that already has `needs-spec` keeps its labels unchanged unless
   an allowed additive output is needed. No fixture grants Intake label
   removal, `blocked`, readiness, assignment or merge authority.
5. The pinned compiler and required repository checks pass. Offline fixtures
   check prompt requirements and compiled permissions/output bounds without
   credentials or inference. These checks do not prove model compliance;
   any live behavioral evaluation needs separate owner approval.

## Non-goals and approval

No retrospective label cleanup, new event triggers, automatic dispatch,
Build-cloud changes, activation changes or paid tests. Do not edit generated
lock files by hand.

Follow [build authorization](../../AGENTS.md#build-authorization). For
[#195](https://github.com/tylerbutler/acme/issues/195), explicit owner
acceptance of the concrete amendment to this existing default-branch spec
and its bounded implementation permits both in
[#196](https://github.com/tylerbutler/acme/pull/196) under the direct-owner
amendment exception. Preserve the accepted proposal and approval reference
in the handoff. This spec alone grants no implementation or rollout approval.
Review the intentional Intake behavior change separately from M5's existing
zero-diff adoption requirement. Publishing changed workflows or running live
acceptance requires separate owner approval.
