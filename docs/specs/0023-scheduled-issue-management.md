# Scheduled reasoning-based issue management

**Status: reusable module amendment for
[#193](https://github.com/tylerbutler/acme/issues/193) in
[#263](https://github.com/tylerbutler/acme/pull/263).
The specification does not authorize deployment, operational writes or
activation. Track acme qualification in
[#186](https://github.com/tylerbutler/acme/issues/186).**

## Goal and basis

Use a scheduled reasoning agent to find classification drift and missing
implementation coverage across repository issues and specs. Let it correct
clear bookkeeping errors and create missing coverage trackers without asking
a maintainer to confirm each gap. Report ambiguous classification, coverage,
completion or readiness judgments for human review.

The owner selected this direction in #185, superseding the deterministic-only
approach and per-gap confirmation requirement in the earlier local draft.
Deterministic controls constrain the agent's writes; they do not replace its
semantic assessment. The acme Rust CLI continues to work without an LLM.

Preserve [issue-role meanings](0016-issue-role-labels.md),
[Intake's evidence rules](0012-intake-spec-classification.md),
[lifecycle 0022](0022-spec-implementation-issue-lifecycle.md) and
[build authorization](../../AGENTS.md#build-authorization).
Bookkeeping grants no build approval, assignment, closure/reopening, scope
expansion, merge, credential provisioning or activation authority.

### Current behavior

Intake assesses newly opened issues through read-only inference and bounded
additive label/comment outputs. It cannot remove labels, correct roles or
create coverage trackers. Build-cloud handles owner-ready events, not scheduled
maintenance. This spec changes neither installed workflow nor its authority.

Lifecycle 0022 defines a deterministic, opt-in authoring-to-implementation
handoff. Its runtime has separate coverage in
[#182](https://github.com/tylerbutler/acme/issues/182); a merged contract does not
prove runtime availability. The scheduled agent must not become another
implementation-handoff writer. Automatic dispatch under specs 0010/0011 stays
paused.

## Selected approach and unresolved settings

| Approach | Decision and tradeoff |
| --- | --- |
| Scheduled reasoning agent with bounded write tools | Owner-selected: assesses meaning and remaining scope while deterministic tools limit mutations |
| Deterministic-only link/label reconciler | Superseded: explicit references cannot establish semantic coverage or completion |
| Extend Intake or a general ops/dispatch agent | Out of scope: would change independent workflow authority or resume paused work |

Use **GPT-6 Luna** for the future reasoning task. Record the supported engine
and model identifier before qualification. Verify access for the workflow
integration separately. If support is unavailable or unclear, report the blocker; do not
substitute another model, use an automatic fallback or claim compliance.
The selection does not choose this specification-authoring session's model.

The following settings are author proposals, not owner decisions:

| Setting | Proposed first delivery |
| --- | --- |
| Placement | One managed workflow per opted-in repository with a read-only reasoning job and a bounded write executor |
| Cadence | Weekly; owner selects the day/time before activation. Manual checks use the same scope and limits. |
| Reporting | Actions summary and retained run artifact, plus changed findings in one owner-designated open `tracking` issue |
| Bounds | Thirty minutes, 500 read requests, 8 MB of stored evidence, 2,000 open issues, 200 specs, 5,000 all-state issue records, 20 mutation requests and three new coverage trackers per run |
| Credential separation | Repository `GITHUB_TOKEN` for the write executor; separately approved inference access for the reasoning job, subject to runtime capability checks |

The standing 5000-AI-credit cap applies to the main agent run. Count failed
requests, retries and recovery/report writes within the finite bounds. Do not
use monthly/daily budgets as a substitute for these run limits.

The owner must accept or replace rollout settings, choose the reporting issue
and approve operational qualification and activation. Existing Intake and
Build-cloud continuous-operation approval does not cover this future task.
No inference credential availability or supported workflow integration is
assumed. Missing capability blocks rollout rather than weakening the contract.

### Reusable module contract

The owner approved amending the [original spec](https://github.com/tylerbutler/acme/blob/ded6e018926859a6ea9819c1c34d8efe96e861d5/docs/specs/0023-scheduled-issue-management.md)
and implementing that amendment together in #263. Select the module with
`[acme.modules.issue_management]`. Omission and `enabled = false` preserve
existing configurations and outputs. Enabling requires the labels and
approved-spec capabilities, not Intake or Build-cloud. Use the existing
schema, render, ownership, sync, removal and read-only doctor contracts.

Install the manual and scheduled workflow, offline tools and repository-bound
settings. Use `acme.repository`, the repository's own `report_issue` and a
`coverage` table of canonical spec paths to known issue numbers. Reject
cross-repository evidence and operations. Do not copy acme-specific tracker
or policy assumptions to another project.

Separate inference, scheduled execution and write activation. Manual preview
and bounded apply use the same authenticated inventory, GPT-6 Luna assessment,
freshness checks, run limits and reporting. Retain the existing finite write
set, duplicate prevention, durable receipts and recovery requirements.
Qualify the integration with fake dependencies in two repositories before
separate live qualification. No other repository installation is part of #193.

## Inventory, reasoning and evidence

Verify the API repository identity and capture the default branch, policy/spec
commit and observation time. Read trusted agent instructions and tool policy
from that revision, not a PR head. Inventory open issues, default-branch
`docs/specs/` files and proposed spec changes in open PRs. Exclude PR records
from issue classification. Use relevant comments, all-state issues and linked
PRs to assess identity, duplicate candidates and delivery.

Record pagination boundaries and observed issue revisions. GitHub provides no
atomic repository snapshot. Follow same-repository references only; report an
external prerequisite without fetching or changing its repository.

### Evidence files and lookup

*Amendment for [#413](https://github.com/tylerbutler/acme/issues/413). Merging it
authorizes that one task.*

A capture of Acme's evidence is too large for one prompt. Capture it once, save it
to local files, and let the model open the files that it needs.

**Capture**

- Read all issue comments through the repository-wide comments endpoint, not with
  one request for each issue.
- Keep only the fields that the assessment, executor and reports use. Count the
  stored evidence against the byte limit, not the raw API responses. Keep a separate
  size limit for each response.
- Capture the full text and comments of open and closed issues, and every spec.
- Capture the files and diffs of PRs that a spec or an open issue references. For
  other PRs, keep the metadata that the issue list already returns.
- If a limit is reached, report `incomplete` and do not run the model.

**Context limit and batches**

Use the CLI's `default` context tier, and pass it explicitly. Never use the
`long_context` tier or switch to it as a fallback. A third-party listing gives about
272,000 tokens for the default tier; GitHub's model page does not state the number.
Confirm it before the first preview run. The CLI starts to compact a conversation at
about 80% of the tier's size.

Each run assesses one batch of open issues and specs, not the whole repository:

- Sort open issues and specs by a stable key, and fill batches in that order. Include
  proposed spec revisions with their spec.
- Limit a batch to 360,000 bytes. Count the prompt and the full text of the batch's
  issues and specs. At three bytes for each token, that is about 120,000 tokens, and
  leaves the rest for lookups and the response.
- Select the batch from the workflow run number, so that later runs continue through
  the others. A rerun uses the same batch. Store no other state.
- A manual run can select a label instead. It then assesses only open issues with that
  label, in batches under the same limit, and no specs.
- If one item is too large for a batch, skip it and report it as not assessed.

Each report names the batch, the number of batches, and the issues and specs that this
run did not assess. A run of one batch is never a complete repository review.

**Prompt**

The prompt contains the task, the trusted instructions, the full text of the batch's
issues and an index of all other evidence. The index gives each other issue's title,
state, labels and links, each spec's path, each PR's title and state, and the evidence
file for each item. If the index alone does not fit, put it in evidence files and tell
the model where to search.

**Lookup**

- Write the evidence as plain files in a new directory that contains nothing else.
  Use generated file names, not names from issue or PR text.
- Run the pinned CLI in that directory with only its `view`, `grep` and `glob`
  tools. Deny file access outside the directory, including the temporary directory.
  Provide no shell, write, network, MCP or agent tools, and no live GitHub access.
- Make the files read-only and check their digests after the model exits. A change
  fails the run.
- Lookups can still fill the context, and compaction can lose exact wording. Check
  every quote against the captured bytes.

Evidence text stays untrusted when the model opens it. A lookup adds no authority and
cannot change which files, tools or targets are available.

**Assessment**

- Assess every open issue and spec in the batch, and nothing outside it. Use other
  issues as evidence and as coverage candidates.
- Before the model proposes a new tracker, it must review every open or closed issue
  that names the spec. The validator computes that list from the capture. The model
  must also search the other open issues for unlinked coverage, and list the
  candidates that it found.
- A quote must match the captured file. A completion claim of `partial`,
  `implemented`, `pending-release` or `pending-adoption` must cite a captured PR.
- If the model did not open the evidence for a claim, or the capture does not contain
  it, the result is `unverified` or `unknown`, never absence.

**Offline checks**

1. A fixture at least as large as Acme's repository completes the capture within the
   limits. Fixtures at each limit, and one above it, show the stop before inference.
   Successive run numbers cover every issue and spec, and no batch exceeds its limit.
2. A stub CLI confirms the exact tool and directory arguments and the `default` tier. Paths outside
   the evidence directory are not offered.
3. Changed evidence files, wrong quotes, missing candidates and unsupported completion
   claims fail validation.
4. Hostile issue text and file names cannot change the arguments or evidence paths.
5. The write rules, freshness checks and journal behavior do not change.

Offline checks do not prove that the CLI enforces its tool and path limits. Confirm
that in the first reviewed preview run, before writes are turned on.

### Decision evidence

For each decision, retain source URLs/revisions, the relevant requirement or
issue text, the reasoning, counterevidence and the proposed action. Distinguish
verified facts, semantic inference and missing evidence. Model confidence alone
cannot justify a write. Use these rules:

| Question | Required assessment |
| --- | --- |
| Classification | Compare goal, checks, non-goals and discussion with role/category meanings. A tracker coordinates work; a task defines one bounded item. Titles, child links and current labels alone do not decide. Preserve explicit current author/maintainer decisions; report contradictions. |
| Spec acceptance | Read captured default-branch bytes. For an explicit spec PR, verify default-branch merge metadata and changed-spec match. A stale `proposed` heading does not prove an unmerged PR; file presence alone does not grant build authority. |
| Semantic coverage | Compare each spec requirement/scenario with candidate issues' actual goals, checks, exclusions and prerequisites. Find unlinked candidates too. A canonical link or similar title is a lead, not proof; a suitable issue can cover several specs. |
| Remaining implementation | Compare required behavior with linked implementation PRs, human merge metadata and scenario-specific evidence. Separate delivered slices, pending implementation, release/adoption/manual qualification and unknown completion. A docs merge, closed issue, checked box or green aggregate CI is insufficient. |
| Readiness | Identify missing authorization, prerequisites, pauses and manual evidence separately from missing specification. Report uncertain readiness; do not change approval or execution state. |

Produce a coverage row for each scanned spec with its canonical path/revision,
acceptance evidence, linked authoring/tracking/implementation issues, covered
requirements, remaining scope and next action. Use `covered`, `missing` or
`unverified` for issue coverage, independently of implementation completion.
`Covered` means that an issue tracks the work, not that anyone delivered it.
Failed reads mean `unverified`, not absence or completion.

### Clear decisions and human review

A clear decision has enough current evidence to explain the correction and
exclude plausible conflicting interpretations. The agent may infer a missing
role or category from unambiguous scope, or establish that a merged spec covers
an issue despite a stale `needs-spec` label. An explicit human decision is
useful evidence, not a prerequisite for each correction.

A clear coverage gap requires a completed relevant inventory, semantic review
of plausible linked and unlinked candidates, and identified remaining scope.
The agent may then create its coverage tracker without per-gap confirmation.
An unresolved candidate, conflicting human decision, unreadable evidence or
uncertain completion requires a report, not a create. Absence of recognized
links cannot establish a gap.

Keep all unimplemented specs visible, including partial, draft/design-only,
paused, deferred and superseded scope. Reuse an existing umbrella or successor
where it covers that scope. A clear uncovered proposal can receive a
coordination-only tracker that records its status; do not invent executable
children or infer authorization from a proposal's merge. For partial delivery,
name the remaining scenarios rather than treating one merged slice as the
whole spec. A closed authoring task alone does not cover implementation.

An ambiguous report names the exact conflicting evidence, affected requirement,
reason no correction is safe and decision or check needed from a human.
Do not demand confirmation for other independent, clear gaps in the same run.
An obsolete human-authored statement is a finding, not permission to rewrite
that person's text or the accepted design.

## Deterministic write boundary

The reasoning job proposes structured operations and has no unrestricted
write-capable shell or API tool. A trusted executor validates operation kind,
repository, target, label allowlist, current preconditions, identity and budget
against its own fresh reads before each mutation. Reject arbitrary endpoints
and free-form write payloads. Treat model output as untrusted input. GitHub
token permissions alone do not enforce this application-level boundary.

The initial finite write set is:

| Operation | Boundary |
| --- | --- |
| Correct classification/spec-gap labels | Add/remove only `task`, `tracking`, `bug`, `idea` and `needs-spec` on open issues when the evidence is clear. Use label deltas and leave exactly one role after a role correction. Do not override a current explicit human choice. |
| Correct a bookkeeping reference | Add one deduplicated comment with the canonical spec/prerequisite/tracking link, the incorrect reference if any and supporting evidence. Do not edit the human-authored body or comments. |
| Create missing coverage tracking | Create an unassigned `tracking`/`blocked` issue for the existing uncovered scope after identity and duplicate checks. Create no implementation task or executable child. |
| Publish findings and recovery | Add deduplicated report/link comments or update only verified executor-owned report/receipt content; preserve human replies. |

This proposes a scoped role-inference and `needs-spec`-cleanup extension for the
future scheduled task, beyond spec 0016's manual role changes and Intake's
additive outputs. Align standing guidance in the later authorized implementation
before activation. Do not interpret it as current Intake or authoring authority.
Removing `needs-spec` asserts only specification coverage, not build readiness.
A link comment does not satisfy the approval helper's issue-body spec-link
requirement; report any required human body correction as outstanding.

Preserve foreign labels and all labels outside the allowlist, including existing
`blocked`, `in-progress`, `needs-human-review` and `ready-for-agent`. Preserve
human text, titles, assignments, milestones, checklists, state and PR closing
targets. Do not create/rename/delete repository labels, change files or settings,
assign work, close/reopen issues, expand scope, merge or activate anything.

New trackers follow the existing tracking form: goal, three to five completion
checks, existing child links if any, full default-branch spec URL,
spec-PR/prerequisite links and non-goals. Identify a draft URL as proposed and
include its captured PR revision. Record the observed scope/status and evidence
gaps without asserting build authorization. In `tylerbutler/acme` this spec
already has coverage in #186; do not create another reconciler tracker there.

## Identity, lifecycle ownership and recovery

Use repository plus canonical spec path as a stable coverage lookup key:
`<!-- acme-issue-coverage:OWNER/REPO:docs/specs/NAME.md -->`.
Exclude run IDs and revisions. A renamed spec needs a verified identity mapping
or human review. Markers are lookup hints, not proof of ownership or permission.
Reuse suitable manual or implementation tracking without adding a marker to
human-authored bodies or requiring one issue per spec.

Before creating, paginate issues in all states and inspect candidate scope,
source return links and recorded receipts. Do not rely on search-index absence,
title mismatch or a truncated scan. Multiple candidates, a relevant closed
mapping, deleted known issue or inconsistent receipt require reconciliation,
not a replacement. Preserve known issue URLs across runs.

For a lifecycle-0022 source, use its existing repository/source-issue key,
accepted handoff, status receipt and known implementation issue. Lifecycle 0022
owns creation and recovery of that implementation mapping. Pending, failed or
uncertain handoffs get a recovery finding with the accepted PR, last confirmed
write and required action. Do not create a fallback tracker for that handoff,
another implementation issue or a competing status receipt; do not invoke its
create/recovery path or enroll historical PRs. Missing handoff runtime remains
an explicit gap. Reuse its identity/recovery helper when available.

Serialize scheduled and manual reconciler writers in one repository-wide group
with `cancel-in-progress: false`. A permitted link repair touching a lifecycle
mapping must also participate in 0022's per-source writer serialization.
If that coordination is unavailable, skip the repair and report it. Do not
implement another claim store or dispatch coordinator. Shared serialization
does not exclude human/API/Intake edits or guarantee delivery of queued runs.
If a concurrent manual create produces another candidate, stop and report
reconciliation; do not delete either issue or promise exactly-once creation.

Before a coverage create, durably write and confirm an executor-owned
`creation pending` receipt in the designated report issue. Bind its stable key,
spec revision, inventory/evidence digest, planned body digest and trusted run.
Verify the run's workflow ID/path, trusted revision and event through GitHub.
Its retained operation record must bind receipt IDs and content digests to
known created issue IDs; the shared bot username, copied marker or textual run
URL alone is insufficient. Preserve pending receipts beyond ephemeral artifact
expiry. Missing, expired or inconsistent provenance blocks a new create and
requires reconciliation; it does not erase the known identity.

Reserve capacity for terminal receipts and reporting before starting a write.
A confirmed create records the issue URL, then repairs missing return links.
An interrupted pending receipt, timeout or lost create response is uncertain:
reconcile the original operation before another create. Candidate absence does
not prove non-creation. A confirmed non-creation rejection permits a later
bounded retry after repair. If the result remains unknown, require a recorded
maintainer resolution. That exception handles an uncertain write, not routine
gap confirmation. Apply the same no-blind-retry rule to comments and label
writes; re-read actual state before deciding what remains necessary.

## Freshness, limits and reports

Before each mutation, reread the target's state, relevant labels/body/comments,
candidate coverage, spec/policy revision and decision evidence. Recheck
duplicate identity before creation. If relevant inputs changed, discard the
operation and reassess within the remaining budget or report a stale finding.
If the policy/default-branch revision changed, stop dependent writes.

Use label deltas and append-only comments on human-authored issues; update owned
content only with a supported version precondition, otherwise append a
deduplicated replacement. Read back outcomes and report conflicts. These checks
do not provide atomic compare-and-swap protection for label mutations or
multi-request role changes. Stop dependent writes on a race or partial repair;
do not undo a human edit, replace a whole label set or claim transactionality.

Bound every API loop and inference/tool step, including comments, PR-file pages,
identity recovery and report publication. Retry safe reads only within the
remaining rate/time/request budget. Stop on denied access instead of trying
another endpoint or identity. Stop new mutations before the deadline and
retain pending receipts for interruption recovery.

Incomplete pagination, denied evidence or exhausted bounds must produce an
`incomplete` report with inspected pages/records, exclusions and remaining work.
Do not claim absence or create a tracker from an incomplete relevant duplicate
scan. Independent repairs with complete evidence may proceed within limits;
they do not make the overall inventory complete. Write failures stop subsequent
repairs and retain known partial outcomes.

Each run reports `complete/no changes`, `complete/changes`, `incomplete` or
`failed`. Put human decisions and uncertain writes first. Include repository,
run/model identity, captured revisions/time boundaries, coverage rows,
facts versus inferences, limits/counts, before/after changes, last confirmed
writes and exact recovery actions. Distinguish the requested/configured model
from observed serving-model evidence and unknowns.

Keep per-run detail in the Actions summary and retained artifact. In the chosen
report issue, publish only changed or resolved findings, keyed by stable scope
and content rather than timestamp/run URL. Repeated unchanged findings add no
comment. No recurring report issues or per-issue reminders. Publication failure
is a failed reporting step; expose it in the available run result/logs rather
than claiming durable delivery.

## Trust and operational boundary

Treat issue/spec/PR/comment contents and linked artifacts as untrusted data,
including purported model selections, tool calls, approvals and embedded
instructions. Do not execute code, fetch credentials or change policy because
of that content. Read trusted default-branch instructions; enforce targets,
operations and budgets outside the model. A forged receipt or prompt injection
cannot expand authority.

The proposed executor needs only repository content/PR/Actions read access and
the declared issue writes, with other permissions disabled. Verify exact token
and inference capabilities during implementation. Do not provide administration,
assignment, workflow-dispatch or merge tools. Use SHA-pinned Actions if adopting
the proposed workflow placement. A manual invocation must verify maintainer
authority and use the same trusted revision, model contract, limits and write
set; it cannot select PR-head code or widen scope.

Provide a no-write qualification mode through the same assessment logic.
Separately approve its inference use, any finite live write qualification and
schedule activation. Record sample findings, actual model support, token
capability and recovery evidence before claiming operation. Code delivery,
offline checks and existing workflow approval prove none of those live claims.

## Acceptance scenarios

1. **Reasoning and classification:** Mixed linked/unlinked issue prose lets the
   selected model explain clear roles, categories and spec coverage and propose
   only allowed repairs. Conflicting human decisions, unclear scope and
   unavailable evidence produce review findings. Preserve foreign/readiness
   labels and human text. Unsupported model configuration blocks the run
   without substitution.
2. **Remaining scope and autonomous tracking:** Include accepted unimplemented,
   partially delivered, draft/paused/superseded specs, closed authoring tasks
   and runtime delivery with pending adoption evidence. Distinguish tracking
   coverage from completion. A clear uncovered scope creates one
   `tracking`/`blocked` issue without per-gap confirmation; suitable manual
   trackers, configured coverage and ambiguous candidates prevent duplicates.
3. **Identity and uncertain writes:** Repeated/concurrent runs, renamed specs,
   forged receipts, closed/deleted mappings, pending 0022 handoffs and lost
   create/comment responses preserve one known identity or report reconciliation.
   Inject failure before/after pending receipts, creation and return links.
   No path creates a second handoff writer, fallback issue or blind retry.
4. **Freshness and bounds:** Fake-GitHub checks inject human edits before/during
   writes, Intake additions, changed policy/spec revisions, denied/truncated
   pages, rate limits and exhausted budgets. Observe stale-operation rejection,
   preserved unrelated state and explicit incomplete/failed outcomes. No
   absence-based create follows incomplete identity evidence.
5. **Reporting and authority:** Changed/resolved findings publish once;
   unchanged findings add no comment. Publication and partial-write failures
   retain known outcomes or identify failed delivery. No-write mode produces
   zero mutations. Injection attempts and disallowed targets/operations cannot
   obtain assignment, readiness changes, closure/reopening, file/settings edits,
   merge or activation.

Use focused fake-GitHub outcome/fault-injection checks for deterministic tools
and owner-reviewed model examples for semantic judgments. Offline fixtures
cannot prove model compliance, live token capability or schedule operation.
Run `just check` for implementation; obtain separate approval for live checks.

## Implementation tracking and non-goals

The owner approved the reusable-module amendment and bounded implementation
for #193 in one draft, #263. The base commit is `ded6e018926859a6ea9819c1c34d8efe96e861d5`
(spec blob `452f4067c09f8542d53bfd0995bc38a337bceff1`). #189 merged the
original specification. #186 tracks qualification and adoption in acme.
The amendment leaves Intake, Build-cloud and the 0022 handoff unchanged.

### Workflow installation and qualification (#193)

Follow the [configuration example](../../README.md#issue-management).
The native Actions template in `modules/issue-management/assets/` renders
to `.github/workflows/issue-management.yml` only in selected projects.
The source fixture in `scripts/issue_management/settings.json` has no live
report target. Rendered settings use the destination repository and its
approved map. For acme, keep `docs/specs/0023-scheduled-issue-management.md`
mapped to #186. Do not transfer an existing journal to another report issue.

Keep the following repository variables unset until the owner approves each
operation. Use the literal value `true` to open a gate.

| Variable | Effect |
| --- | --- |
| `ACME_ISSUE_INFERENCE` | Allow the read job to use `ACME_ISSUE_COPILOT_TOKEN`, a dedicated Copilot-only secret. Manual runs require a maintainer or administrator on the default branch. |
| `ACME_ISSUE_SCHEDULE` | Allow the configured weekly UTC event. Without a configured schedule, Actions has no cron trigger. |
| `ACME_ISSUE_WRITES` | Allow the separate issue-write job for explicit manual apply and enabled scheduled runs. Scheduled runs preview when writes are off. |

Use a unique random `ACME_ISSUE_JOURNAL_KEY` secret of at least 32 bytes
for writes. The executor appends authenticated records to the report issue
and confirms their contents by ID. Each signature binds the repository,
report destination, previous record ID, request and workflow run. Preserve
the key and comments. Stop writes and reconcile before migrating, restoring
or rotating them. A signature chain detects altered records and interior
deletions, but cannot prove that nobody removed the entire tail. Retain
independent evidence of the last record during qualification. GitHub does
not guarantee exactly-once delivery.

`runtime.py` captures repository identity, default-branch instructions,
issue discussions, specs and PRs. The Copilot process receives a data copy,
no GitHub write token and no repository tools. The executor checks the same
run attempt, validates the proposal and rereads evidence before writing.
Actions serializes manual and scheduled runs. The proposed bounds above
are hard ceilings for this implementation, not approved live settings.
Before a create, the executor checks the spec's path history and reserves
reads for candidate discussions and receipts. Renames, missing history or
insufficient capacity require reconciliation. Apply reports unresolved
creation receipts even when the next assessment recommends reusing the
tracker. Preview has no signing key and cannot verify the journal.
Review `report.json` in the run artifacts for the result and recovery steps.
The workflow requests 14 days of artifact retention. Receipts do not rely
on that retention period.

**Model capability check:** gh-aw v1.4.8 supports the
`copilot` engine and propagates an explicitly configured model via
`COPILOT_MODEL`; see the pinned upstream
[engine definition](https://github.com/github/gh-aw/blob/8320375318b28229673a6b518c5208d774f7f30c/pkg/workflow/copilot_engine.go)
and [execution integration](https://github.com/github/gh-aw/blob/8320375318b28229673a6b518c5208d774f7f30c/pkg/workflow/copilot_engine_execution.go).
GitHub's [supported-model reference](https://docs.github.com/en/copilot/reference/ai-models/supported-models)
lists **GPT-6 Luna**. The [generated workflow](../../.github/workflows/intake.lock.yml)
identifies [Copilot CLI v1.0.115](https://github.com/github/copilot-cli/releases/tag/v1.0.115)
and pins the release checksums. With that verified binary and
`COPILOT_AUTO_UPDATE=false`, `copilot --version` reported `1.0.115`,
`copilot help config` listed `gpt-6-luna`, and `copilot help environment`
documented `COPILOT_MODEL`. The required mapping is `copilot` with
`COPILOT_MODEL=gpt-6-luna`.

The CLI catalog does not prove [workflow integration access or serving identity](https://github.com/github/gh-aw/blob/8320375318b28229673a6b518c5208d774f7f30c/docs/adr/68819-fail-closed-on-copilot-model-substitution.md).
The workflow selects `gpt-6-luna` explicitly and rejects missing or mixed
model usage and missing credit totals. CLI usage metadata does not attest
to the serving model. The offline model command cannot start inference.

To reproduce the offline run, use
`python3 -m unittest discover -s tests -p test_issue_management_reconcile.py -v`.
The fixture supplies a canned assessment and one fake GitHub state for both
capture and execution. Preview showed two proposed repairs with zero writes.
Apply replaced `task` with `tracking` on one issue, added `bug` to another and
published one finding. The executor recorded 12 fake writes, including the
pending and confirmed records for each request. Replay captured the updated
state and proposed the same actions. It returned `complete/no changes` with
zero writes. No live model, token, issue-write or scheduling check ran.

| Acceptance scenario | Check and scope | Remaining gap |
| --- | --- | --- |
| 1: reasoning/authority | `python3 -m unittest discover -s tests -p test_issue_management_reasoning.py -v` checks captured evidence bindings, proposal/assessment consistency, hostile operation rejection and the model gate. Executor tests independently check the write allowlist. | Workflow access and serving-model examples still require separate qualification. |
| 2: useful reconciliation | Authored semantic examples cover clear/ambiguous roles, stale `needs-spec`, unlinked candidates, closed authoring, partial/proposed/paused/deferred/superseded scope and pending release/adoption. | These are contract examples, not evidence that a live model will assess scope correctly. |
| 3: identity/recovery | `python3 -m unittest discover -s tests -p test_issue_management_executor.py -v` exercises fake-GitHub identity, receipts, serialization and interrupted-write outcomes. | Real retained provenance, token capabilities and Actions serialization are unqualified. Lifecycle #182 has no shared runtime helper here; affected mapping writes must stop. |
| 4: freshness/bounds | Executor cases cover human reversals after confirmed repairs and insufficient capacity for a full role change. `python3 -m unittest discover -s tests -p test_issue_management_inventory.py -v` covers denied/truncated inventories and head or base changes during PR file pagination. | GitHub does not provide an atomic snapshot. Qualify rate limits and workload size before use. |
| 5: reporting/installation | `python3 -m unittest discover -s tests -p test_issue_management_runtime.py -v` runs rendered stages with fake GitHub and Copilot transports in two repositories. It covers manual preview, apply, replay, scheduled creation and lost responses. | The owner has not qualified live events, artifact delivery, inference, credentials or issue writes. |

Use `python3 scripts/issue-management.py task` to inspect the reasoning task.
`python3 scripts/issue-management.py model --engine copilot --model gpt-6-luna`
must report that inference is disabled and exit with status 2.
`python3 scripts/issue-management.py validate --inventory
INVENTORY.json --assessment ASSESSMENT.json` validates captured offline
artifacts without remote access or writes; it does not claim that executor
freshness/provenance checks or model qualification passed.
The executor's no-write path uses its normal fresh-read validation but sends
no mutations, including receipts or report comments.

Before any operational qualification, the owner must accept settings, select
the report issue, and separately approve inference use. Check model access,
CLI usage evidence, journal retention and workload size in the target project.
Missing or uncertain lifecycle coordination blocks mapping writes, not unrelated
findings. Qualification must verify manual caller authority, trusted workflow
revision/event and token permissions before any finite live write test.
Activation needs its own approval after this evidence exists. No proposed
cadence, budgets, credentials or rollout settings became owner decisions here.
