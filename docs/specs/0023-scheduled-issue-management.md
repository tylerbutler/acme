# Scheduled reasoning-based issue management

**Status: reusable module amendment for
[#193](https://github.com/tylerbutler/acme/issues/193) in
[#263](https://github.com/tylerbutler/acme/pull/263).
Track acme qualification in
[#186](https://github.com/tylerbutler/acme/issues/186).
Amended for [#414](https://github.com/tylerbutler/acme/issues/414): merging the
[inference secret](#inference-secret) section authorizes the one task that it
defines.**

## Amendment: issues only

*Amendment for [#413](https://github.com/tylerbutler/acme/issues/413). Merging it
authorizes that one task.*

This module assesses open issues. It does not look for untracked specs and does not
create issues. The [spec issue check](0022-spec-implementation-issue-lifecycle.md) makes
sure that each new or edited spec names its implementation issue.

Implementation issue: https://github.com/tylerbutler/acme/issues/413

The task for #413 delivers this amendment in one PR:

- Add the [evidence files and lookup](#evidence-files-and-lookup) design.
- Remove the spec assessment, the tracker creation, the `coverage` setting and the
  code, tests and guidance that only they use. Update `AGENTS.md` and `README.md`.
- A config that still has `[acme.modules.issue_management.coverage]` fails validation
  with an instruction to delete that table.
- Keep the label, reference and report rules, freshness checks and journal format. A
  journal that has a tracker-creation record stays readable. Report an unresolved one
  for human reconciliation.

This replaces the #413 non-goal about write rules only for tracker creation.

## Amendment: adoption activates the module

*The owner approved this amendment and its implementation on 2026-12-30, for one PR.*

A project activates this module when it adopts the config. No repository variable
controls it.

| Run | Behavior |
| --- | --- |
| Manual, `apply` not selected | Preview. No issue writes. |
| Manual, `apply` selected | Assess and write bounded repairs. |
| Scheduled | Assess and write bounded repairs. Runs only if the config has `schedule`. |

- Remove `ACME_ISSUE_INFERENCE`, `ACME_ISSUE_SCHEDULE` and `ACME_ISSUE_WRITES` from the
  workflow and the runtime. An existing variable has no effect.
- Keep the signing key requirement for writes, the maintainer check on manual runs, the
  default-branch restriction and all run limits.
- There is no scheduled preview. Omit `schedule` and use manual runs to review results
  first.
- To stop the module, disable its workflow in GitHub, or set `enabled = false` and sync.

This replaces the separate approvals for inference, schedule and writes in earlier
versions of this spec.

## Amendment: run the assessment with gh-aw

*Merging this amendment authorizes the one task below.*

Implementation issue: https://github.com/tylerbutler/acme/issues/455

This module calls the Copilot CLI directly. No version of this spec gave a reason for
that. The owner decided on 2026-12-30 that Acme workflows that use Copilot should in
general be gh-aw workflows, as Intake and Build-cloud are.

The first [hosted preview](https://github.com/tylerbutler/acme/actions/runs/52853060792)
also failed. The model assessed 26 open issues, and one quote that did not match its
source discarded the complete result. The run did not keep the rejected output, so
nobody can tell which quote was wrong.

This amendment makes two changes. It moves the assessment to gh-aw, and it limits a bad
quote to its own issue. The bounded write set, freshness checks, journal, model and run
limits do not change.

### Workflow

Acme keeps the parts that decide what the model sees and what gets written. gh-aw runs
the model between them.

| Job | Owner | Work | GitHub access |
| --- | --- | --- | --- |
| Capture | Acme | Capture the evidence, write the files and record their digest as a job output | Read |
| Agent | gh-aw | Read the files and submit one assessment | Contents read, not given to the agent |
| Detection | gh-aw | Check the agent's output for threats | Contents read |
| Check | Acme | Save and validate the assessment. In a preview run, also preview the repairs | Read |
| Apply | Acme | Reread the evidence and write bounded repairs, only if `apply` is selected or the run is scheduled | Issues write |

- Build the workflow from a bundled gh-aw source, like the other agent modules. Declare
  `gh-aw = "=1.4.8"` in the module manifest. A project then needs `acme compile` before
  `acme sync`, even if this is its only agent module.
- Install `.github/workflows/issue-management.md` and `issue-management.lock.yml`. Remove
  an unmodified `issue-management.yml` through the normal ownership rules.
- Keep the module's settings, their defaults and the default secret name. Existing
  configs stay valid. The engine and model stay fixed.
- Use `gpt-6-luna` for the agent and for detection. Turn model fallback off for the
  agent. gh-aw v1.4.8 has no such option for detection, so its proxy can still replace an
  unavailable detection model. Keep the 5,000-credit limit for the agent. Limit detection
  to 400 credits.
- Detection must pass before Check or Apply starts. A detection failure ends the run.
- Turn off every gh-aw feature that creates issues or comments, including failure
  reports. The journal and the report issue stay the only written output.
- Give the signing key only to Apply. Apply downloads the evidence that Capture uploaded,
  not a copy from the agent job, and compares it with Capture's recorded digest.
- Keep the maintainer check, the default-branch restriction, the same-attempt check and
  the one-run-at-a-time group. The group covers the whole run.
- Acme adds no repository variables. The compiled file reads gh-aw's own optional
  `GH_AW_*` variables, as the other agent workflows do.

### Agent limits

The agent can use only `view`, `grep` and `glob`, plus one tool that submits the
assessment. It gets no shell, file writes, GitHub tools, web access or allowed network
domains. gh-aw's proxy holds the inference token outside the agent's container. Today the
Copilot process has that token in its own environment.

**Tradeoff:** the CLI currently can read only the evidence directory. Under gh-aw it can
also read the workspace and gh-aw's working directory, and the container can see other
runner files. Accept this because the container has no credentials and no open network
access. Do not put a credential or the signing key in a file that the agent job can read.

Before the rest of the work, prove these limits with the compiled command, the pinned CLI
and a local fake model server. If the CLI offers any other tool, or a shell or write call
succeeds, stop and report it. Do not relax the limits.

### Evidence and submission

gh-aw builds the prompt before Capture runs. Put the task and the trusted rules for the
agent in the prompt. Put the instructions, the index and each open issue in evidence
files, and name the file that lists the issues to assess. Apply the current 360,000-byte
selection limit to the instructions, the index and the selected issue files together.

The agent submits the assessment once, as one JSON string of at most 1,000,000 characters.
gh-aw rewrites mentions, links and HTML in the output file that detection scans. Exact
quotes cannot survive that. Check therefore reads the raw record of the same submission,
`safeoutputs.jsonl`, and requires one submission in both files. **Tradeoff:** detection
scans the rewritten text, not the exact bytes. Accept this because Check permits only the
bounded write set, whatever the text says.

### Rejected issue results

Check saves the raw submission as a run artifact before it validates anything. It then
decides as follows:

| Problem | Result |
| --- | --- |
| No submission, more than one submission, or invalid JSON | The run fails |
| Wrong repository, inventory digest or policy revision, or changed evidence | The run fails |
| An operation kind, target or label that is not allowed | The run fails |
| A wrong quote, an uncaptured source, a missing or invalid field, or a repeated result for one issue | Reject that issue |
| An operation that its issue's assessment does not support | Reject that issue |
| No result for an issue that was in scope | Report that issue as unassessed |

- To reject an issue, drop its assessment and every operation and finding about it. Do
  not repair the result or ask the model again. When you compare a quote with its source,
  treat each run of whitespace as one space. Make no other allowance.
- List each rejected issue in the summary and `report.json`, with the reason and, for a
  quote, its text and source URL.
- A rejected issue does not change or resolve a finding that an earlier run published.
- A run with a rejected or unassessed issue is `incomplete`. Repairs for the other issues
  can still be applied. If every issue is rejected, the run is `failed`.

### Existing journals

The workflow file name is part of each journal record. New records use the new file.
Accept a correctly signed record from the previous `issue-management.yml` file as history,
after the same run checks. Do not accept a new run from that file.

### Task

One PR for the implementation issue delivers this amendment:

- Update the workflow source, the Python stages, the module manifest, rendering, doctor
  and their tests, and the affected guidance in `README.md` and `AGENTS.md`.
- Update the sentence in [spec 0035](0035-factory-config-v1.md) that says this module does
  not use the gh-aw compiler, and the
  [installation notes](#workflow-installation-and-qualification-193) in this spec.
- Add a **Breaking** changelog entry. It tells users to run `acme compile`, and to start
  the workflow by its new file name.

Checks:

1. The compiled workflow gives issue write access only to Apply and to gh-aw's activation
   job. That job runs before the model and has no step that writes issues. A preview skips
   Apply.
2. Runtime tests cover each row of the table above, with the raw submission kept.
3. A two-issue fixture with one wrong quote applies the repair for the other issue only.
4. Journal tests accept old signed records and reject a forged one and a new run from the
   old file.
5. The fake-model check in [Agent limits](#agent-limits) passes.

**Evidence so far:** a throwaway workflow with this job order compiled with gh-aw v1.4.8.
Its output had an empty network allowlist, kept `COPILOT_GITHUB_TOKEN` out of the agent's
container, and passed the tool list to the CLI. The pinned CLI v1.0.115 then passed the
fake-model check with the compiled arguments. It offered only `view`, `rg`, `glob` and the
submit tool, and it refused shell, write, web and sub-agent calls. Without
`--available-tools` it offered a shell, so the workflow needs that argument. Reproduce this
with `just prove-agent-limits /path/to/copilot`. No hosted run of this workflow exists.
gh-aw's container, detection's behavior on this evidence and the submission size are not
proven.

This amendment does not check quotes while the agent runs. Consider that only if previews
reject many issues.

## Goal and basis

Use a scheduled reasoning agent to find open issues with wrong labels, wrong
references or outdated status. Let it correct clear bookkeeping errors. Report
ambiguous classification or readiness judgments for human review.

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
additive label/comment outputs. It cannot remove labels or correct
roles. Build-cloud handles owner-ready events, not scheduled
maintenance. This spec changes neither installed workflow nor its authority.

Lifecycle 0022 defines a deterministic, opt-in authoring-to-implementation
handoff. Its runtime has separate coverage in
[#182](https://github.com/tylerbutler/acme/issues/182); a merged contract does not
prove runtime availability. The scheduled agent must not become another
implementation-handoff writer. Automatic dispatch under specs 0010/0011 is
retired.

## Selected approach and unresolved settings

| Approach | Decision and tradeoff |
| --- | --- |
| Scheduled reasoning agent with bounded write tools | Owner-selected: assesses meaning while deterministic tools limit mutations |
| Deterministic-only link/label reconciler | Superseded: explicit references cannot establish what an issue means |
| Extend Intake or a general ops/dispatch agent | Out of scope: would change independent workflow authority or restore retired work |

Use **GPT-6 Luna** for the future reasoning task. Record the supported engine
and model identifier before qualification. Verify access for the workflow
integration separately. If support is unavailable or unclear, report the blocker; do not
substitute another model, use an automatic fallback or claim compliance.
The selection does not choose this specification-authoring session's model.

The following settings are author proposals, not owner decisions:

| Setting | Proposed first delivery |
| --- | --- |
| Placement | One managed workflow per opted-in repository with a read-only reasoning job and a bounded write executor |
| Cadence | Weekly; the project selects the day/time in its config. Manual checks use the same scope and limits. |
| Reporting | Actions summary and retained run artifact, plus changed findings in one owner-designated open `tracking` issue |
| Bounds | Thirty minutes, 500 read requests, 8 MB of stored evidence, 2,000 open issues, 200 specs, 5,000 all-state issue records and 20 mutation requests per run |
| Credential separation | Repository `GITHUB_TOKEN` for the write executor; the owner-selected [inference secret](#inference-secret) for the reasoning job, subject to runtime capability checks |

The standing 5000-AI-credit cap applies to the main agent run. Count failed
requests, retries and recovery/report writes within the finite bounds. Do not
use monthly/daily budgets as a substitute for these run limits.

A project accepts these settings, and selects its reporting issue, when it adopts
the module.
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
settings. Use `acme.repository` and the repository's own `report_issue`. Reject
cross-repository evidence and operations. Do not copy acme-specific policy
assumptions to another project.

Adoption [activates the module](#amendment-adoption-activates-the-module). Manual
preview, manual apply and scheduled runs use the same authenticated inventory, GPT-6 Luna assessment,
freshness checks, run limits and reporting. Retain the existing finite write
set, duplicate-comment prevention, durable receipts and recovery requirements.
Qualify the integration with fake dependencies in two repositories before
separate live qualification. No other repository installation is part of #193.

### Inference secret

The owner decided on 2026-12-29 that Acme uses the same inference token for this
module as for its other agent workflows. Add one optional setting:

```toml
[acme.modules.issue_management]
enabled = true
report_issue = 42
inference_token_secret = "GH_PAT"
```

- The value names a repository secret, never its value. Apply the same name rules
  as the other agent modules' `inference_token_secret`.
- If the setting is omitted, use `ACME_ISSUE_COPILOT_TOKEN`. Existing configs then
  render the same bytes.
- Reject `ACME_ISSUE_JOURNAL_KEY`. The signing key must never reach the model step.
- The setting has no `engine` table, because this module fixes its engine and model.

The rendered workflow gives the selected secret only to gh-aw, as
`COPILOT_GITHUB_TOKEN`. The capture, check and apply jobs use the repository
`GITHUB_TOKEN`. The agent has only the tools in [Agent limits](#agent-limits).

Read-only doctor checks that the selected secret name exists. It reports
`UNVERIFIED` when it cannot read the secret names. It cannot check the token's
access or whether the token permits inference.

**Tradeoff:** a dedicated Copilot-only token limits the damage if the pinned CLI or
its tool limits fail while it reads untrusted issue text. A shared token can have
wider access. For example, Acme's `GH_PAT` can also assign builders. The README must
state this tradeoff and recommend a dedicated token for projects that can use one.

**Implementation task:** [#414](https://github.com/tylerbutler/acme/issues/414)
delivers the setting, schema, rendering, doctor check, README text and offline tests
in one PR. The tests cover the default, a shared secret, invalid names, the rejected
signing key, and the steps that receive the secret. Acme's own config selects
`GH_PAT` in a later adoption change, after a release contains the setting.

## Inventory, reasoning and evidence

Verify the API repository identity and capture the default branch, policy/spec
commit and observation time. Read trusted agent instructions and tool policy
from that revision, not a PR head. Inventory issues in all states and
default-branch `docs/specs/` files. Exclude PR records from issue classification.
Use comments, closed issues, specs and linked PRs as evidence about open issues.

Record pagination boundaries and observed issue revisions. GitHub provides no
atomic repository snapshot. Follow same-repository references only; report an
external prerequisite without fetching or changing its repository.

### Evidence files and lookup

A capture of Acme's evidence is too large for one prompt. Capture it once, save it
to local files, and let the model open the files that it needs.

**Capture**

- Read all issue comments through the repository-wide comments endpoint, not with
  one request for each issue.
- Keep only the fields that the assessment, executor and reports use. Count the
  stored evidence against the byte limit, not the raw API responses. Keep a separate
  size limit for each response.
- Capture the full text and comments of open and closed issues, and every
  default-branch spec.
- Capture the files and diffs of PRs that an open issue references. For other PRs,
  keep the metadata that the issue list already returns.
- A reference to a number that is not an issue or PR in this repository is a finding,
  not a capture failure.
- If a limit is reached, report `incomplete` and do not run the model.

**Context limit**

Use the CLI's `default` context tier, and pass it explicitly. Never use the
`long_context` tier or switch to it as a fallback. A third-party listing gives about
272,000 tokens for the default tier; GitHub's model page does not state the number.
Confirm it before the first preview run. The CLI starts to compact a conversation at
about 80% of the tier's size.

Limit the prompt and the files that the agent must read to 360,000 bytes together. At
three bytes for each token, that is about 120,000 tokens, and leaves the rest for
lookups and the response.

**Prompt and required files**

The prompt contains the task. The files that the agent must read contain the trusted
instructions, the full text and comments of the open issues, and an index of all other
evidence. See [Evidence and submission](#evidence-and-submission). The index gives each closed
issue's title, state and labels, each spec's path and title, each PR's title and
state, and the evidence file for each item. It contains no spec text. Leave the
executor's signed journal records in the report issue out of these files. They are
executor data, not discussion, and they grow with each run.

If the total is too large, first tell the agent to search the index instead of reading
all of it. If it is still too large, select the most recently updated issues that fit.
The report lists every open issue that this run did not assess, and such a run is
`incomplete`.

A manual run can select a label. It then assesses only open issues with that label,
under the same limit.

**Lookup**

- Write the evidence as plain files in a new directory that contains nothing else.
  Use generated file names, not names from issue or PR text.
- Give the agent only the tools in [Agent limits](#agent-limits), and no live GitHub
  access.
- Make the files read-only. Later jobs use the evidence that Capture uploaded and check
  it against Capture's digest. A difference fails the run.
- Lookups can still fill the context, and compaction can lose exact wording. Check
  every quote against the captured bytes.

Evidence text stays untrusted when the model opens it. A lookup adds no authority and
cannot change which files, tools or targets are available.

**Assessment**

- Assess every selected open issue, and nothing else. Use closed issues, specs
  and PRs only as evidence about those issues.
- A quote must match the captured file, apart from whitespace, or that issue's result is
  [rejected](#rejected-issue-results). Removing `needs-spec` because a spec covers the
  issue needs a quote from that default-branch spec.
- If the model did not open the evidence for a claim, or the capture does not contain
  it, the result is `unverified`, never absence.

**Offline checks**

1. A fixture at least as large as Acme's repository completes the capture within the
   limits. Fixtures at each limit, and one above it, show the stop before inference.
2. A fixture with too many open issues for one prompt keeps to the limit and reports
   each issue that it did not assess. A label run assesses only matching issues.
3. The compiled workflow has the exact tool arguments and the `default` tier.
4. Changed evidence files fail the run. A wrong quote rejects its issue. Hostile issue
   text or file names have no effect on the arguments and evidence paths.
5. A proposal to create an issue fails validation. The other write rules, freshness
   checks and journal behavior do not change.

The checks above do not prove that the CLI enforces its tool limits; the fake-model
check in [Agent limits](#agent-limits) does. Before the gh-aw amendment, the real
v1.0.115 binary was run once with the direct workflow's exact command, a local fake
model server and a fake token. It offered the model only `view`, `rg` (its name for
`grep`) and `glob`, read the evidence files, and refused the usage file, its home
directory, `/etc/passwd` and a shell call. That run did not use GitHub authentication or
GPT-6 Luna. Confirm the limits again in the first reviewed preview run, before writes
are turned on.

### Decision evidence

For each decision, retain source URLs/revisions, the relevant requirement or
issue text, the reasoning, counterevidence and the proposed action. Distinguish
verified facts, semantic inference and missing evidence. Model confidence alone
cannot justify a write. Use these rules:

| Question | Required assessment |
| --- | --- |
| Classification | Compare goal, checks, non-goals and discussion with role/category meanings. A tracker coordinates work; a task defines one bounded item. Titles, child links and current labels alone do not decide. Preserve explicit current author/maintainer decisions; report contradictions. |
| Spec evidence for an issue | Read captured default-branch bytes. For an explicit spec PR, verify default-branch merge metadata and changed-spec match. A stale `proposed` heading does not prove an unmerged PR; file presence alone does not grant build authority. |
| Readiness | Identify missing authorization, prerequisites, pauses and manual evidence separately from missing specification. Report uncertain readiness; do not change approval or execution state. |

Failed reads mean `unverified`, not absence or completion.

Each counterevidence entry names the judgment that it contradicts: `role`,
`category`, `specification` or `none`. Reject an operation if an entry
contradicts the judgment that the operation relies on. Role labels rely on
`role`, `bug` and `idea` on `category`, and `needs-spec` and spec references
on `specification`. Other counterevidence stays in the report and does not
block the operation.

### Clear decisions and human review

A clear decision has enough current evidence to explain the correction and
exclude plausible conflicting interpretations. The agent may infer a missing
role or category from unambiguous scope, or establish that a merged spec covers
an issue despite a stale `needs-spec` label. An explicit human decision is
useful evidence, not a prerequisite for each correction.

An ambiguous report names the exact conflicting evidence, affected requirement,
reason no correction is safe and decision or check needed from a human.
Do not demand confirmation for other independent, clear corrections in the same run.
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
targets. Do not create issues. Do not create/rename/delete repository labels,
change files or settings, assign work, close/reopen issues, expand scope, merge or activate anything.

## Identity, lifecycle ownership and recovery

Lifecycle 0022 owns the link between a spec and its implementation issue. This module
does not create, replace or recover that issue, write its receipts or enroll older
specs. If an open issue shows a pending, failed or uncertain handoff, report it.

Serialize scheduled and manual reconciler writers in one repository-wide group
with `cancel-in-progress: false`. A permitted link repair touching a lifecycle
mapping must also participate in 0022's per-source writer serialization.
If that coordination is unavailable, skip the repair and report it. Do not
implement another claim store or dispatch coordinator. Shared serialization
does not exclude human/API/Intake edits or guarantee delivery of queued runs.

Before a label or comment write, durably write and confirm an executor-owned pending
record in the designated report issue. Bind the target, evidence digest, planned
content digest and trusted run. Verify the run's workflow ID/path, trusted revision
and event through GitHub. The shared bot username, a copied marker or a textual run
URL alone is insufficient. Preserve pending records beyond artifact expiry. Missing
or inconsistent provenance stops writes and requires reconciliation.

Reserve capacity for terminal receipts and reporting before starting a write.
An interrupted pending record, timeout or lost response is uncertain. Reread the
actual state before deciding what remains necessary, and never retry blindly. If the
result remains unknown, require a recorded maintainer resolution.

## Freshness, limits and reports

Before each mutation, reread the target's state, relevant labels/body/comments,
spec/policy revision and decision evidence. If relevant inputs changed, discard the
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
Do not claim absence from an incomplete scan. Independent repairs with complete
evidence may proceed within limits; they do not make the overall inventory complete. Write failures stop subsequent
repairs and retain known partial outcomes.

Each run reports `complete/no changes`, `complete/changes`, `incomplete` or
`failed`. Put human decisions and uncertain writes first. Include repository,
run/model identity, captured revisions/time boundaries, issues not assessed,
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

Provide a no-write preview through the same assessment logic. Record sample findings, actual model support, token
capability and recovery evidence before claiming operation. Code delivery,
offline checks and existing workflow approval prove none of those live claims.

## Acceptance scenarios

1. **Reasoning and classification:** Mixed linked/unlinked issue prose lets the
   selected model explain clear roles, categories and spec evidence and propose
   only allowed repairs. Conflicting human decisions, unclear scope and
   unavailable evidence produce review findings. Preserve foreign/readiness
   labels and human text. Unsupported model configuration blocks the run
   without substitution.
2. **Issues only:** A spec that no issue names produces no operation and no finding.
   A proposal to create an issue is rejected. A config with the removed `coverage`
   table fails with an instruction to delete it.
3. **Identity and uncertain writes:** Repeated/concurrent runs, forged records, pending
   0022 handoffs and lost comment responses preserve known state or report
   reconciliation. No path writes a second handoff or retries blindly.
4. **Freshness and bounds:** Fake-GitHub checks inject human edits before/during
   writes, Intake additions, changed policy/spec revisions, denied/truncated
   pages, rate limits and exhausted budgets. Observe stale-operation rejection,
   preserved unrelated state and explicit incomplete/failed outcomes.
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
The gh-aw source in `modules/issue-management/assets/` renders to
`.github/workflows/issue-management.md` only in selected projects. `acme compile` makes
`issue-management.lock.yml` from it.
The source fixture in `scripts/issue_management/settings.json` has no live
report target. Rendered settings use the destination repository. Do not transfer an existing journal to another report issue.

Manual runs require a maintainer or administrator on the default branch. Without a
configured schedule, Actions has no cron trigger. See
[how adoption activates the module](#amendment-adoption-activates-the-module).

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
issue discussions, specs and PRs. The agent job receives a copy of the evidence files.
gh-aw's proxy holds the selected inference secret outside the agent's container. The agent
job never receives the write executor's token or the signing key. A shared inference secret can itself have
GitHub write access; see the [tradeoff](#inference-secret). The executor checks the same
run attempt, validates the proposal and rereads evidence before writing.
Actions serializes manual and scheduled runs. The proposed bounds above
are hard ceilings for this implementation.
Apply reports unresolved creation records from earlier versions. Preview has no
signing key and cannot verify the journal.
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
The workflow selects `gpt-6-luna` explicitly. Check fails the run if gh-aw's usage record
names another model, and reports the model as unknown if the record names none. That
record does not attest to the serving model. The offline model command cannot start inference.

A read-only capture of Acme on 2026-12-29 completed in 125 requests, 49 seconds and
3.1 MB of stored evidence. It had 30 open and 152 closed issues, 245 PRs, 33 specs and
the files of 25 referenced PRs. The prompt of that version was 277,754 bytes and included every open
issue. The capture used an owner's `gh` login on a local computer, not the workflow
token, and no model read it.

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
| 1: reasoning/authority | `python3 -m unittest discover -s tests -p test_issue_management_reasoning.py -v` checks captured evidence bindings, the spec quote for `needs-spec` removal, proposal/assessment consistency, rejection of one issue or of the run, hostile operation rejection and the model gate. Executor tests independently check the write allowlist. | Workflow access and serving-model examples still require separate qualification. |
| 2: issues only | The reasoning and executor tests accept an uncited spec without a finding, and reject spec findings and issue creation. `cargo test --test module_portability` checks the instruction to delete the `coverage` table. `python3 -m unittest discover -s tests -p test_issue_management_evidence.py -v` checks the evidence limit, assessed scope, index and evidence files with a repository larger than Acme. | These are contract examples, not evidence that a live model will assess scope or open the correct files. |
| 3: identity/recovery | `python3 -m unittest discover -s tests -p test_issue_management_executor.py -v` exercises fake-GitHub identity, receipts, serialization and interrupted-write outcomes. | Real retained provenance, token capabilities and Actions serialization are unqualified. Lifecycle #182 has no shared runtime helper here; affected mapping writes must stop. |
| 4: freshness/bounds | Executor cases cover human reversals after confirmed repairs and insufficient capacity for a full role change. `python3 -m unittest discover -s tests -p test_issue_management_inventory.py -v` covers denied/truncated inventories, each limit and one above it, unknown references, and head or base changes during PR file pagination. | GitHub does not provide an atomic snapshot. Qualify rate limits and workload size before use. |
| 5: reporting/installation | `python3 -m unittest discover -s tests -p test_issue_management_runtime.py -v` runs the bundled stages with a fake GitHub transport and a fake agent in two repositories. It covers manual preview, apply, replay, label selection, each row of [rejected issue results](#rejected-issue-results), and records from the previous workflow file. `cargo test --test module_portability` checks the permissions, limits and job order in the reviewed lock. `just prove-compilation` compares that lock with real compiler output. | The owner has not qualified live events, artifact delivery, inference, credentials or issue writes. |

The reasoning task is the body of `modules/issue-management/assets/issue-management.md`.
`python3 scripts/issue-management.py model --engine copilot --model gpt-6-luna`
must report that inference is disabled and exit with status 2.
`python3 scripts/issue-management.py validate --inventory
INVENTORY.json --assessment ASSESSMENT.json` validates captured offline
artifacts without remote access or writes; it does not claim that executor
freshness/provenance checks or model qualification passed.
The executor's no-write path uses its normal fresh-read validation but sends
no mutations, including receipts or report comments.

To qualify the module in a project, start with a manual preview. Check model access,
usage evidence, detection's result, journal retention and workload size in that project.
Missing or uncertain lifecycle coordination blocks mapping writes, not unrelated
findings. Verify manual caller authority, trusted workflow revision/event and token
permissions before the first manual apply run or schedule.
