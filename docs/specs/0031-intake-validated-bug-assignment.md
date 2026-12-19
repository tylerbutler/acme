# Opt-in assignment of Intake-validated bugs

**Status: proposed for human review.** This document does not authorize
implementation, assignment or rollout. The [installed build routes](../../AGENTS.md#build-routes)
still require the owner to authorize each build. Merging this spec would
settle the design only.

## Goal and authority

Let a project owner authorize one class of work in advance: a repository
admin opens a self-contained bug, Intake validates it, and a separate job
in that run assigns the configured Copilot builder. The owner need not add
`ready-for-agent` to each qualifying issue. A human still reviews and merges
each change.

The owner grants this standing authorization **only for a project that has
adopted and activated the module**. The author need not own the repository.
This includes admins of organization-owned repositories. It does not make
admins build approvers for other issues.

The [bug form](../../.github/ISSUE_TEMPLATE/bug.yml) already adds `bug` and
`task` before Intake reads the issue. [Intake](0012-intake-spec-classification.md)
can report unavailable evidence without adding `needs-spec`. Labels, comments,
a successful run and a merged spec cannot establish a positive assessment.
Intake classifies the report. Only the deterministic job may
apply the approved policy.

## Selection and activation

Add an optional built-in module to [schema version 0](0002-m1-config-contract.md)
under the [shared document](0019-namespaced-factory-config.md). This example
selects the module for review without permitting assignments:

```toml
[acme.modules.auto_assign_bugs]
enabled = true
assignment_enabled = false
```

- Require a boolean `enabled` when the table is present. Default
  `assignment_enabled` to `false`. Reject unknown fields and assignment
  enabled on a disabled module. Omission or disablement preserves the
  existing workflow bytes, ownership and variable requirements.
- To select the module, require Intake and Build-cloud with their existing
  dependencies (including human spec and CI). Intake must admit admins.
  Require L3 human merge and general dispatch off. Declare `triaged-issue` and `draft-pr`
  as capability dependencies. They describe installed providers, not
  eligibility evidence for a particular issue. Reject incompatible plans
  before writes. Keep agent modules off in `init`.
- To assign, require both workflows enabled and unstaged. Both Build-cloud
  and this module must permit assignment. Require all three
  repository variables to equal `true`: `ACME_AGENT_WORKFLOWS_ENABLED`,
  `ACME_CLOUD_ASSIGNMENT_ENABLED` and `ACME_AUTO_ASSIGN_BUGS_ENABLED`.
  A missing or unreadable gate blocks assignment. Turning off the new
  switch alone leaves ordinary triage and the manual routes available.

Follow [M5 compilation and ownership](0006-m5-agent-modules-contract.md).
Compose the verdict prompt and job into Intake only for selected projects.
Intake keeps its source and lock. The new module owns only
`scripts/auto-assign-bugs.py`. Build-cloud retains its workflow and
`scripts/check-build-approval.py`. Bind the selected manifest, fragments,
helper and outputs to the reviewed compilation record. Use the existing
validated bytes for render and sync. Removal restores ordinary Intake and
removes only the unchanged owned helper. Preserve local edits as conflicts.

Read-only `doctor` checks the selected assets, flags, workflow state, variable
values and configured secret names. It cannot establish token scopes or
assignment capability. Do not generate project `AGENTS.md`, provision secrets,
repair activation settings or start a workflow.

## Same-run evidence

Consider only the first attempt of `issues.opened` on the target repository.
Use the reviewed default-branch workflow and helpers from its exact revision.
Bind the assessment to the repository and issue IDs, issue number, author ID,
opening timestamp, title and body, default-branch revision and run ID from
the trusted event and Actions context. Record a SHA-256 digest of the title and
body with unambiguous field boundaries. Do not let model output choose the
snapshot, repository, ref, issue, builder or instructions.

Keep the Intake agent read-only. For a positive assessment require a
reproducible defect in existing behavior, a bounded fix, clear acceptance
checks and non-goals. Intake must verify any linked spec covers that scope
and check explicit spec PR evidence under spec 0012. A routine bug needs
no separate spec. Withhold the verdict for uncertainty, missing evidence,
unresolved design, prerequisites, human-only work or operations. Continue
ordinary advisory triage in those cases.

For a qualifying report, require exactly two items in the same run's
`GH_AW_AGENT_OUTPUT`: one new `add_comment` on the triggering issue and
one `validated_bug` with verdict `self_contained_bug_v1`. Declare
`safe-outputs.jobs.validated_bug` with `max: 1` and `needs: safe_outputs`.
Give the model no assignment tool. Validate the item types, fields and
cardinality as untrusted data. Reject overrides, duplicate or conflicting
items, label changes, no-ops and incomplete reports.

Require agent success, accepted threat detection and proof that the built-in
handler applied the new comment without cancellation, failure or warning.
The consolidated handler can skip the custom job because it runs separately.
Do not equate that skip with a skipped comment. Verify these distinctions
against the [gh-aw v1.4.8 job contract](https://github.com/github/gh-aw/blob/v1.4.8/docs/src/content/docs/reference/custom-safe-outputs.md)
and compiled runtime. No follow-up workflow, cross-run artifact or second
controller inference is needed.

## Live eligibility and stops

The job must establish **all** of the following before assignment. Report
the first failed or unverified check in the run summary and leave the issue
for manual review. Do not add a ready label or post a retry request.

| Check | Required evidence |
| --- | --- |
| Author | The opening sender and original actor match the human author. A fresh repository permission lookup for that same account ID confirms `admin`. A bot, app, association string, rerun actor or `maintain` permission does not qualify. |
| Revision | The same open, unlocked issue, never a PR, transfer or reopen. The title and body match the opening digest and history shows no intervening edits, even edits later reverted. `updated_at` alone cannot distinguish edits from triage writes. Default-branch and linked spec evidence must still match the assessment. |
| Scope | The bug form's Goal, Reproduction, Acceptance scenarios and Non-goals contain substantive answers. Reject empty, placeholder or ambiguous sections. Require `bug` and the sole role `task` at opening and now. Exclude `tracking`, `idea`, `needs-spec`, `blocked`, `in-progress`, `needs-human-review`, `ready-for-agent`, explicit stops and removed stop labels. |
| Eligibility | Run [Build-cloud's read-only check](../../scripts/check-build-approval.py) against the same checked issue snapshot. Require `task_type` of `implementation`, including its default-branch file and optional spec PR merge, base and changed-file checks. Exclude spec authoring and amendment waivers. A helper pass does not prove scope or approval. |
| Other work | No declared or native prerequisites, pending decisions, prior or current assignment (even if removed), linked implementation PR or other evidence of work underway. Do not resolve dependencies or infer readiness from a closed issue. |
| Conversation | Zero comments at opening. Verify one new comment write from this run and exactly one matching, unedited Actions bot response on this issue. Reject reused or updated comments, deletions, prior Intake runs and any other comment, even a benign one. A footer or matching prose cannot authenticate the response. |

Read complete evidence, including relevant history and all required pages.
Missing, filtered, truncated, inconsistent or denied evidence blocks the
write. Do not retry denied reads with another credential or endpoint. If the
runtime cannot prove which response belongs to the run, keep assignment off.

## One assignment attempt

Serialize opted-in Intake and Build-cloud in the same per-repository,
per-issue concurrency group without cancelling an active run. Preserve the
owner actor, rerun actor and ready-label checks in Build-cloud. Never
simulate the owner or use the manual route as a fallback.

Immediately before the write, recheck the gates, author permission, revision,
stops, conversation, prerequisites and existing work. A second delivery must
see the previous response or other attempt evidence and stop. Reruns cannot
assign. `max: 1` alone limits one run, not duplicate deliveries. If the job
cannot exclude a prior attempt, it must not send a request.

Only the trusted safe-output write step may use the configured Build-cloud
assignment credential. Send one Copilot assignment request for the event
issue in the same repository. Reuse the configured builder model, target
minutes, commit-type guidance and safety instructions. Supply the issue
identity, opening digest and run reference. Require the builder to follow
the project's authored instructions, compare the live scope with that
evidence, stop on drift or a human stop, and open at most one draft PR.
Keep `never-agent` restrictions and human merge.

Confirm the intended assignee in the response. Record the decision and
evidence identifiers without secrets or raw issue text. On a timeout,
failure, cancellation or unknown result, do not retry. The owner must check
actual assignment and PR state before deciding on any manual retry.

### Accepted limit: changes after the final check

The owner accepts this race for the opt-in design: someone can edit the
issue or assign it directly between the job's final check and its assignment
request. Keep the final check, prohibit automatic retries and require a
human to compare the PR with the opening scope before merge. Projects that
require atomic exclusion across routes must leave the module off.

The model can misclassify a bug, and the builder can see later edits and
comments. The digest does not isolate the builder or enforce scope.

## Offline acceptance for a future implementation

Use temporary projects, the pinned compiler and action runtime, fake GitHub
state and captured writes. Do not use credentials, inference or live issues.

1. A new complete bug from a verified admin of an organization-owned project
   yields one request for the triggering issue with the configured builder
   and scope evidence, without `ready-for-agent`. Cover both a spec-free bug
   and one with verified optional links.
2. Labels alone, forged comments, missing or conflicting verdicts, wrong
   targets, failed detection, missing scope, a bad spec PR or an unverifiable
   response yield zero assignments. Exercise the compiled job, not just
   prompt wording.
3. Revoke admin access, edit and revert the body, add a comment, stop,
   dependency, assignment or PR between checks, or truncate a history page.
   Each case yields zero assignments.
4. Deliver the event twice, rerun it and simulate a lost response after the
   first POST. Capture at most one request across attempts. Verify that an
   earlier assignment followed by removal still prevents a new attempt.
5. Verify omitted and disabled byte parity, inactive and staged gates,
   repeatable compilation, stale-input rejection, read-only doctor reports,
   idempotent sync and safe removal. Retain the existing owner-label and
   direct routes. Report unavailable runtime checks as unverified.

## Approval and non-goals

After human spec merge, implementation needs a separate bounded task and
[owner authorization](../../AGENTS.md#build-authorization). Project adoption
requires owner review of the standing policy, authored builder guidance,
config and generated changes. Publication, credential setup, paid staged
evaluation and live activation each need separate consent. Existing approval
for Intake and Build-cloud covers none of these. Disable the dedicated
switch before removing the module.

Preserve the existing per-run limits. The current cap of 5000 AI credits
applies to each main agent run, not total builder spend. Staged inference costs credits.
The 59-minute target is guidance, not an enforced deadline.

No backlog scans, edit triggers, issue reconciliation, automatic retries,
new approver list or automatic merge. [General dispatch](0010-spec-dispatch-coordinator.md)
and the [claim store](0011-github-claim-store.md) stay paused.
