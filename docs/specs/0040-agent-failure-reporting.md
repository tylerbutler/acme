# Report agent workflow failures on the source item

**Status: draft for [#419](https://github.com/tylerbutler/acme/issues/419).**

Implementation issue: https://github.com/tylerbutler/acme/issues/390

## Goal

Give maintainers one fixed comment on the source issue or PR when an enabled
Acme agent workflow fails, including failures before the agent starts when
source metadata is available. The comment links to the failed run attempt;
it does not diagnose the failure.

## Prerequisites

- https://github.com/tylerbutler/acme/issues/383 moved shared agent pipelines
  to module definitions. Its implementation,
  [#392](https://github.com/tylerbutler/acme/pull/392), is human-merged.

## Selected approach

Use a plain Actions `workflow_run` reporter as a **replacement for native
failure reports on watched workflows**, not as a second reporting channel.

| Alternative | Decision and tradeoff |
| --- | --- |
| Native gh-aw reporting alone | Rejected: it can create a separate failure issue, but its reporting job must start. It cannot cover a startup failure with no jobs. |
| Supplement native reporting | Rejected: it needs cross-channel deduplication and can still leave both a failure issue and a source comment. |
| Replace native reporting while this module is enabled | Selected: one publisher, source-item comments and startup-failure coverage when source metadata was evaluated. Delivery still depends on GitHub starting the reporter. |

The pinned gh-aw v1.4.8 supports
[failure-reporting controls](https://github.com/github/gh-aw/blob/v1.4.8/docs/src/content/docs/reference/safe-outputs.md)
and [top-level `run-name`](https://github.com/github/gh-aw/blob/v1.4.8/docs/src/content/docs/reference/frontmatter.md).
Its [failure handler](https://github.com/github/gh-aw/blob/v1.4.8/actions/setup/js/handle_agent_failure.cjs)
can suppress reporting when no jobs exist. The
[separate custom-job reporter](https://github.com/github/gh-aw/blob/v1.4.8/actions/setup/js/report_failed_jobs.cjs)
also needs suppression.
[Shelf's reporter](https://github.com/tylerbutler/shelf/blob/6f7bdd8d2b6d6a2d0904108fe20ad72db77fe395/.github/workflows/shelf-agent-failure.yml)
and [native-output settings](https://github.com/tylerbutler/shelf/blob/6f7bdd8d2b6d6a2d0904108fe20ad72db77fe395/.github/workflows/shared/shelf-safe-outputs.md)
are prior art, not Acme assets.

## Module and inventory

```toml
[acme.modules.agent_failure]
enabled = true
```

- This is an optional schema-2 module with only `enabled`. It has no engine,
  secret, workflow-name override, target override or activation variable.
  Rust parsing and generated schema agree and reject unknown settings.
- It owns only `.github/workflows/acme-agent-failure.yml`, from the bundled
  source under `modules/agent-failure/assets/`. It is not a gh-aw workflow and
  has no `.md`, compiled lock, helper script or inference dependency.
- Its manifest declares `name = "agent_failure"`, `needs = []`,
  `provides = ["agent-failure-reporting"]` and `gate = "human-merge"`.
  It does not require Intake or Build-cloud.
- Derive the watch list from the same selected agent definitions and rendered
  workflow names used by source planning. Do not scan checkout files or keep
  another hard-coded list in the reporter. Record each workflow's source and
  lock path, display name and supported source-event mapping in that inventory.
- Today the candidates are `Intake`, `Build cloud` and `Issue management`.
  Include each exactly when its agent module is enabled, including workflows
  with no source-item mapping. Intake and Build-cloud can produce source
  comments. Issue management is watched for summary-only reporting; its manual
  and scheduled runs use the fallback. Its source and lock need no change,
  because native reports are already off and it needs no source prefix.
  Future implemented gh-aw reviewers participate through their definitions,
  not a branch in the shared reporter. GitHub's hosted Copilot code review has
  no workflow to watch.
- Sort watch names deterministically. Duplicate names or paths fail before
  writes. Exclude CI, release workflows, non-agent helpers, external workflows,
  the hosted Copilot builder and the reporter itself.
- An enabled module with no enabled agents is valid and emits no reporter.
  It makes no remote checks or reporting requests.

Omission or `enabled = false` leaves existing source bytes, locks, inventory
and doctor checks unchanged and emits no reporter. Enabling the module changes
only its workflow and the watched sources' reporting controls and run names.
Those sources and locks remain owned by their agent modules. Compile them
through the existing pinned compiler and reviewed-input pipeline; never patch
locks by hand. Render, sync, drift checks and removal follow
[spec 0027](0027-module-scoped-composition.md). Disabling the module restores
the native configuration and removes only its unchanged owned output.

### One reporting channel

For each watched source, set `safe-outputs.report-issues: false`. This suppresses
the conclusion job's failure, custom-job, incomplete and threat-detection issue
reports. Where the source exposes `report_incomplete`, also set
`safe-outputs.report-incomplete.create-issue: false`: the separate safe-output
job otherwise can create an incomplete tracking issue. Preserve an already
disabled tool rather than enabling it. Do not remove an exposed tool or its
failure signal.

The [compiler](https://github.com/github/gh-aw/blob/v1.4.8/pkg/workflow/notify_comment.go)
and [incomplete-output test](https://github.com/github/gh-aw/blob/v1.4.8/pkg/workflow/compiler_safe_outputs_config_pr_policy_test.go)
define those separate controls. Keep native status comments off; the current
issue triggers already do so. Preserve threat detection, failure conclusions,
agent permissions, assignment gates and ordinary successful advisory outputs.

These are conditional render changes, not changes to the off-state templates.
Use the compiler's reporting controls, not agent instructions. Verify in
compiled fixtures that no native failure publisher remains, including failures
in custom jobs. Suppression must not turn a failed attempt into success.

## Identify the source before jobs start

Job outputs, artifacts and logs cannot identify a startup failure reliably.
Add a structured prefix to source-mapped workflows' top-level `run-name` only
when the module is enabled:

```text
[acme-source:issue:419] Intake
[acme-source:pr:494] <configured workflow display name>
```

The prefix uses only GitHub's numeric event fields and a literal kind. It
contains no title, branch name, comment, agent output or user-supplied string.
The suffix comes from the definition's existing run-name expression. Keep
run names unchanged for workflows with no source mapping.

| Source event | Metadata |
| --- | --- |
| `issues` | `github.event.issue.number`, kind `issue`; this covers Intake and Build-cloud |
| `pull_request` or `pull_request_target` | `github.event.pull_request.number`, kind `pr` |
| `issue_comment` | `github.event.issue.number`; kind `pr` only when the event's issue has `pull_request` metadata |
| Dispatch, schedule or another event without one source item | No prefix |

Do not add triggers or dispatch inputs just for reporting. In particular,
Issue management's configured report issue is an aggregate destination, not
the source of a scheduled or manual run.

The reporter validates run ID, positive attempt number, repository identity,
workflow ID/path against the rendered inventory, and the definition's allowed
event before reading a target. Resolve workflow identity through the Actions
API; event `name` alone is not enough. Parse the entire expected run-name
format, not a loose `#NUMBER` search. Check the number and kind against the
same repository's issues API, which distinguishes PRs with `pull_request`
metadata. Closed source items remain valid destinations.

For a PR-triggered run without a prefix, exactly one same-repository entry in
the run's `pull_requests` metadata can identify the source PR. Do not use this
association for push runs. Conflicting candidates, a malformed prefix, a kind
mismatch or multiple PRs mean unknown; do not choose one. Never search by
title, inspect branch names or use agent comments as attribution evidence.

**Fallback:** if the source is unknown, add no comment and open no issue.
The reporter summary gives a fixed reason code and the attempt link. This
includes legacy runs and startup failures with incomplete metadata. An API
error is a failed attribution check, not proof that no source exists.

## Completion and attempt identity

Listen to `workflow_run: completed` for exactly the rendered watch list. The
reporter must exist on the default branch.
[GitHub's event contract](https://docs.github.com/en/actions/reference/workflows-and-actions/events-that-trigger-workflows#workflow_run)
delivers completion independently of the preceding conclusion; do not depend
on `requested`, which does not fire for reruns.

Report conclusions `failure`, `timed_out` and `startup_failure`. A failed setup,
approval or other custom job qualifies even when the agent never starts. A job
timeout that makes the overall run fail also qualifies. Do not require a jobs
list or agent job, and do not treat zero jobs as success. Success, cancellation,
skips, neutral, stale and action-required conclusions produce no comment.

The key is `(repository_id, source_run_id, source_run_attempt)`, not the
reporter's own run or the source's latest attempt. Preserve the completed
event's attempt; verify against
[attempt-specific run metadata](https://docs.github.com/en/rest/actions/workflow-runs#get-a-workflow-run-attempt)
before publication. A later rerun must not change the target, conclusion or
link for the captured attempt. If that attempt cannot be verified, fail closed.
Construct the link from validated repository coordinates and integers:
`https://github.com/OWNER/REPO/actions/runs/RUN_ID/attempts/ATTEMPT`.

## One comment per attempt

Use a fixed body containing only the configured workflow display name, the
allowlisted conclusion and the attempt link:

```text
Acme agent workflow **Intake** failed (attempt 1).

Run attempt: https://github.com/OWNER/REPO/actions/runs/RUN_ID/attempts/1
```

Add a hidden marker `<!-- acme-agent-failure:REPOSITORY_ID:RUN_ID:ATTEMPT -->`.
It carries no agent text. Before publishing, paginate all target comments;
accept this marker only on comments authored by `github-actions[bot]`.
User-forged markers do not suppress a report. Do not edit or delete comments.

Serialize reporter jobs by the key with `cancel-in-progress: false`. Repeated
delivery must not create another comment. Concurrency narrows visibility
races; it is not a queue. GitHub can cancel a pending run when another arrives.
The reservation election, not concurrency, selects the only publisher.
Marker lookup alone is insufficient if GitHub accepts a POST, loses its
response and does not yet expose the comment in a later listing.

Therefore put the key in the reporter's own fixed `run-name`, and use
[reporter workflow-run metadata](https://docs.github.com/en/rest/actions/workflow-runs#list-workflow-runs-for-a-workflow)
as a conservative reservation:

1. List this reporter workflow's runs with `event=workflow_run`, bounded by the
   verified source run's creation time and this reporter run's creation time.
   Match the exact key in `display_title`, including failed, skipped and
   cancelled runs. The earliest run ID is the only publisher. Paginate the
   complete interval; a reached API result cap, pagination gap or absent
   current run means no POST. GitHub caps filtered queries at 1,000 results.
2. Only that reporter run's first attempt may make one comment POST. Disable
   transport retries for the POST. An existing bot marker means no POST.
3. Later deliveries and reruns never take over that reservation, even if no
   comment is visible. An uncertain POST, failed attribution or interrupted
   publisher can therefore leave no comment. Report that gap, not success.
4. Incomplete enumeration, API denial or uncertain reservation state permits
   no POST. No automatic retry, fallback publisher or reservation reset exists.

**Delivery limit:** this at-most-once policy sacrifices recovery to avoid
duplicates. Loss after a transient read error before any POST is also accepted
deliberately; the reporter does not add a recovery protocol. It relies on
complete, consistent Actions metadata and retained
reporter runs or bot markers. GitHub documents no atomic comment-create key
or snapshot guarantee for run enumeration. Deletion/retention of reservation
evidence or inconsistent API visibility is outside that guarantee; do not
claim unconditional exactly-once delivery. Keep reservation evidence for the
normal Actions retention period. Missing evidence requires human inspection,
not automatic re-election. No durable external store is introduced.

## Reporter safety and doctor

- Use one SHA-pinned trusted Actions action with inline, fixed reporter logic.
  Run no model, checkout, repository script, PR code, imported code, package
  installation, downloaded artifact, cache or source-workflow log.
- The workflow comes from the default branch. Treat all event and API fields
  as untrusted data, never as shell commands, expressions or executable text.
  Serialize configured strings as data and escape them in Markdown.
- Use only `GITHUB_TOKEN` with `actions: read` and `issues: write`.
  All other permissions are absent.
  PR conversation comments use the issue-comment API. No PAT or engine secret
  reaches this workflow.
- Validate the watched workflow and same-repository destination even when a
  PR has a fork head. Do not grant that head any execution or token access.
  Only the fixed comment is a write: no labels, assignments, reviews, statuses,
  issue creation, retries, repairs or repository-setting changes.
- Publish no agent text, source-item text, logs, error response bodies or
  artifacts, including in the reporter's logs and summary. Summaries contain
  only validated identifiers, attempt links and fixed outcome/reason codes.
  A failed read or write fails the reporter instead of reporting success.
- Read-only doctor checks owned bytes, the derived watch list, native
  suppression and reporter workflow presence/enablement when it has targets.
  It reports event delivery, effective token access and successful publication
  as `UNVERIFIED`. It does not run the reporter, invoke a model or repair drift.

## Bounded implementation task

Implement [#390](https://github.com/tylerbutler/acme/issues/390) in one PR:
the typed optional module and schema, manifest and bundled plain workflow,
definition-driven watch inventory and source metadata/reporting controls,
render/compile/sync/doctor integration, focused offline fixtures and adoption
documentation. No new implementation issue or dependency on review phase 2,
factory health or other proposed modules is needed.

The implementation changes bundled sources, not this repository's installed
factory, version pin or ownership hashes. Publication, adoption and activation
remain separate operations. This spec PR closes #419; the implementation PR
closes #390.

### Acceptance and evidence

| Scenario from #419/#390 | Implementation check |
| --- | --- |
| Select one reporting channel | Pinned compiled fixtures suppress every native failure publisher while preserving failure conclusions, detection and successful outputs. Off-state fixtures retain native bytes. |
| Identify the source or use the fallback | Fake API/event cases cover issue, PR, PR comment, closed item, missing prefix, one/multiple PR associations, conflicting kinds, cross-repository targets and missing metadata. Unknown sources yield only the fixed summary. |
| Failure, timeout, startup and one comment per attempt | Cases include zero jobs, custom-job failure, source attempts 1 and 2, duplicate/concurrent delivery, forged markers, paginated comments/runs, API result caps, absent current run, cancelled pending reporters, lost POST response and delayed comment visibility. Only the elected first reporter attempt posts; later source attempts have distinct keys. Interrupted publishers, successful and excluded conclusions post nothing. |
| Exact optional inventory and safety | Config/schema parity, two-repository render fixtures, empty and partial enabled-agent sets, duplicate identity rejection, sync drift/removal and fake doctor checks cover composition. Review the workflow's permissions and absence of checkout, models, scripts, artifacts/log reads and agent text publication. |
| One bounded task | #390 implements only the contract above. Existing compiled-input and ownership checks remain in place; installed assets are unchanged. |

Run the focused existing test suites, pinned compiler checks for changed
sources, and `just check` in the implementation. Do not add tests that merely
duplicate trivial YAML policy. Offline fixtures do not prove live event
delivery, startup-failure metadata, token access or Actions-list consistency.
The first approved adoption must record those gaps and validate failed,
timed-out and startup-failed attempts where GitHub exposes them. A failure
that creates no run or no completion event, or a reporter that itself cannot
start, remains visible only in Actions; this module cannot report it.

## Non-goals

Diagnosis, automatic retries or recovery, repairs, health dashboards, CI
failure reporting, new agent triggers, hosted builder monitoring, external
state services and changes to build or merge authority.
