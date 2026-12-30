# Separate specification and implementation issues

**Status: owner-selected design decisions for
[#177](https://github.com/tylerbutler/acme/issues/177); merged through
[#178](https://github.com/tylerbutler/acme/pull/178).
Amended for [#410](https://github.com/tylerbutler/acme/issues/410) to match the
[merged-spec rules](../../AGENTS.md#merged-specs), and for
[#335](https://github.com/tylerbutler/acme/issues/335) to remove the required
handoff section from specs. Merging the amendment authorizes the one task in
[Implementation task](#implementation-task).**

## Goal and basis

Finish a specification-authoring task when a human accepts its specification.
Track delivery in a separate implementation issue so an accepted spec does not
leave its authoring task open until code ships.

The requested lifecycle is: specification PR merge closes the authoring issue;
a handoff creates and links the implementation issue; implementation PR merge
closes that issue. Creation must survive retries without duplicate work and
preserve the accepted scope, prerequisites and authorization evidence.

Merging a spec already authorizes its bounded tasks, and an agent can open the
matching issue by hand. The handoff makes that step automatic when a spec PR
finishes a spec-authoring issue. It does not add an approval step or start a build.

Follow [build authorization](../../AGENTS.md#build-authorization), adopted through
the human merge of [#174](https://github.com/tylerbutler/acme/pull/174),
[issue roles](0016-issue-role-labels.md) and
[Intake classification](0012-intake-spec-classification.md).
The [brief](../../factory/brief.md) retains the human code-merge boundary and
separate operational approvals.

### Current behavior

The spec-request form applies `task` and `needs-spec` but does not separate
authoring completion from implementation completion. Intake can add limited
labels and comments; it cannot create the linked implementation issue.
Build-cloud requires an owner-applied ready label and does not run on spec merge.
Under the merged-spec route, any agent can open the implementation issue and start
it after the required checks. Nothing opens that issue if no agent does so.
The [installed-policy gaps](../bootstrap.md#enforcement-gaps-and-follow-up)
remain; neither labels nor the approval helper enforce the full standing policy.

The template's
[spec-writer](https://github.com/tylerbutler/acme-template/blob/main/.agents/skills/spec-writer/SKILL.md)
returns local proposals and backlog drafts. It does not publish issues or PRs,
and still describes owner-only build approval. This proposal does not grant
that skill remote-write authority or claim its guidance already matches #174.

## Selected approach

Use native GitHub closing links and one deterministic Actions handoff with a
small helper. The helper reads the merged spec and GitHub metadata; it creates
the issue and records links without an LLM. Keep existing Intake and Build-cloud
triggers and permissions unchanged. Deliver the handoff as an optional Acme module
that any project can adopt.

| Alternative | Decision and tradeoff |
| --- | --- |
| Native closing links plus a bounded handoff | Selected: reuses issues, comments and Actions; requires explicit recovery for uncertain API writes |
| Keep one issue open through implementation | Rejected: does not represent completion of the authoring task |
| Extend Intake or resume the dispatch coordinator | Rejected: adds inference or execution authority to a tracking operation; paused specs 0010/0011 are unnecessary |

The owner accepted the one-to-one mapping, post-merge task identity rule and
conservative recovery behavior on 2026-12-14. On 2026-12-29 the owner replaced the
initial `blocked` state for every issue with the
[conditional rule](#initial-blocked-state) below. The owner then removed the required
handoff section: the spec already states the scope, so the generated issue links to it.
These design decisions do not establish implemented behavior.

### Module contract

```toml
[acme.modules.spec_handoff]
enabled = true
```

- The module is optional and has no other settings. If it is omitted or disabled,
  existing configs and rendered output do not change.
- It owns `.github/workflows/acme-spec-handoff.yml` and
  `.github/acme/spec-handoff.py`. Render, sync, removal and read-only doctor follow
  the existing module rules in [spec 0027](0027-module-scoped-composition.md).
- Render the repository from `acme.repository`. The module declares the `task` and
  `blocked` labels. It does not need Intake, Build-cloud or issue management.
- It uses no model, stored secret or compiled agent input.
- The project's own instructions decide what a merged spec authorizes. The module
  opens and links the issue; it does not set that policy. References to `AGENTS.md`
  in this spec describe Acme's own policy.

**Adoption turns it on.** There is no separate activation switch. The workflow runs
after a project enables the module and merges the synced files. A release of Acme
does not enable it anywhere, including in Acme's own repository.

## Issue identity and completion

Both authoring and implementation are `task` issues under spec 0016. A
multi-task parent remains `tracking`; it does not become an authoring task
because it has `needs-spec`. Introduce no new role label or title requirement.

| Record | Scope | Completion |
| --- | --- | --- |
| Spec-authoring issue | Produce the named, reviewable specification | Human merges its specification PR to the default branch |
| Implementation issue | Deliver the bounded implementation in the accepted spec | Human merges its implementation PR to the default branch |
| Optional tracking issue | Coordinate multiple tasks | Its own stated completion checks, independent of either PR |

The spec PR uses `Closes #SOURCE` for the authoring task only. The implementation
PR uses `Closes #IMPLEMENTATION` and non-closing references to the source issue
and spec PR. Do not manually link the implementation issue as a closing target
of the spec PR or carry its closing keyword into the generated issue.
Use [GitHub's default-branch closing behavior](https://docs.github.com/en/issues/tracking-your-work-with-issues/using-issues/linking-a-pull-request-to-an-issue);
merging elsewhere does not complete this lifecycle.

Keep the closed source issue's history and labels. Do not reopen it or wait for
implementation prerequisites before considering its specification accepted.
An issue closure alone does not prove a spec merge or an implementation merge.

## Accepted-spec handoff

The handoff applies when a merged PR does both of these:

- It adds or changes a spec under `docs/specs/`.
- It closes one same-repository issue that has the exact line
  `Task type: spec-authoring`. The spec request form adds that line.

The spec needs no special section or format. A correction that closes no
spec-authoring issue creates nothing. Other closing targets do not matter. More than
one spec-authoring issue is a validation failure. A source issue maps to at most one
implementation issue; a later spec amendment does not start a second implementation
for that source.

If the PR adds specs, the handoff uses those. Otherwise, it uses each spec that the PR
changes. Split a larger proposal into bounded authoring tasks before acceptance. If a
merged spec still defines more than one task, split the generated issue before a build
starts. If a merged spec needs no implementation, close the generated issue as not
planned. Do not open the implementation issue before the merge. The helper does not
search for an issue that someone opened by hand; if one exists, close the generated
issue as a duplicate.

A spec can have a `Prerequisites` section. Each list item or paragraph is one
prerequisite. `None` or no section means that the helper found none. The helper checks
full GitHub issue and PR links. A person must check an entry that has no such link, or
that starts with `Manual evidence:` or `Paused:`.

Before creating an issue, the helper verifies through authenticated GitHub
responses that:

- The PR merged into this repository's current default branch, a human with
  merge authority performed the merge, and the PR changed the selected spec.
- The source issue has role `task`, without conflicting `tracking`. A label or title
  alone is not the signal.
- The spec still exists on the default branch. The issue links to the accepted
  version, so a later change does not alter the recorded scope.

The reviewer must not merge a spec whose design is not settled. The helper does not
check that.

Read the spec at the API-reported merge commit, not the PR branch, and capture
that commit. Treat PR, issue and spec text as untrusted data,
not commands or permission to expand scope. Unknown merger authority, missing
metadata or unreadable content stops creation with an unverified result.
Human review of the spec and the assigning agent's later coverage check
remain necessary.

Create an unassigned issue with `task`, and add `blocked` only under the
[conditional rule](#initial-blocked-state). Do not copy
`ready-for-agent`, `in-progress`, `needs-human-review`, `needs-spec`, assignees
or authoring acceptance checks from the source. Its body contains:

- A title from the first heading of the spec, and a goal, acceptance scenarios and
  non-goals that refer to the spec. It does not copy them.
- A non-closing source-issue link, a full default-branch `Spec:` file URL and
  `Spec PR: https://github.com/OWNER/REPO/pull/NUMBER`, compatible with the
  existing approval helper. Also link the merge-commit version of the spec.
- The human merger, merge commit, handoff run URL and a readiness note. The note
  lists each prerequisite with its state, and states that the
  merged-spec route's checks still apply before a build starts.
- A stable marker `<!-- acme-spec-implementation:OWNER/REPO#SOURCE -->`.
  The marker is a lookup key, not authorization evidence.

Add a return link on the source issue through the handoff-status comment
described below. Set GitHub's "blocked by" link for each prerequisite issue that
is open. Sub-issue links are optional. No native link is authorization evidence.
Do not overwrite human edits to either issue on a replay.

### Initial blocked state

`blocked` means that something known prevents the work. It does not mean that
nobody has checked the issue yet. Add it when the `Prerequisites` section:

- names an issue that is not closed as completed;
- names a PR that is not merged by a human; or
- has an entry that a person must check, such as manual evidence or a pause.

Also add `blocked` if the helper cannot read a prerequisite's state. Record the
reason for each case in the readiness note. If there are no entries, or all are
verified as complete, do not add `blocked`. State in the issue when the spec has no
such section, because the spec can name prerequisites elsewhere.

Decide this once, when the issue is created. A replay does not add or remove the
label. An issue without `blocked` is not proof of readiness: the agent that starts
the build still runs the merged-spec route's checks.

### Authorization without a preallocated issue number

Human merge of the spec authorizes the bounded task that it defines,
under [merged specs](../../AGENTS.md#merged-specs). The implementation issue has
no GitHub number until after merge, and needs none: the source issue and the merged
spec identify the accepted scope. The spec must state the goal, acceptance scenarios,
non-goals and prerequisites before merge; no preallocated implementation issue is
required.

The generated issue records that accepted work and links its evidence. Its
assigned number adds no scope or authority. An agent cannot add work to the
issue and inherit approval from the accepted spec. Scope expansion still
requires a human-reviewed spec update under the standing policy.

If a project has adopted the module, let the workflow open the issue for a finished
spec-authoring issue. Open it by hand for other spec changes that define a task, or
after a maintainer reconciles a failed handoff.

Creation does not prove readiness. An assigning agent must still verify the
human merge, exact task coverage, current prerequisites and duplicate-work
checks under `AGENTS.md`, including `just check-build-approval`. Required
implementation PRs need human merges; required manual acceptance needs recorded
evidence. The marker, closed source, helper pass or green CI cannot replace
those checks.

The maintainer or assigning agent can clear `blocked` after its recorded reasons
are resolved. That needs no second build approval. Unmet prerequisites or
explicit pauses keep implementation blocked. This helper does not watch
dependency completion or dispatch work. Existing direct-approval and ready-label
routes keep their own actor policy. The installed label route remains
owner-only; the human-merged [approver
contract](https://github.com/tylerbutler/acme/blob/main/docs/specs/0021-build-approvers.md)
defines its future replacement without changing merge authority. This handoff
neither implements nor overrides that independent contract. Code merge,
release/publication, credentials/provisioning, live adoption/repair and
automation activation keep their separate consent.

## Duplicate safety and recovery

Use the repository and source issue number as the stable key, independent of
run attempt, PR revision, title or spec amendment. All handoff and recovery runs
use one shared Actions concurrency group per key, with
`cancel-in-progress: false`. [Actions concurrency](https://docs.github.com/en/actions/how-tos/write-workflows/choose-when-workflows-run/control-workflow-concurrency)
serializes the writer; it is not an exactly-once API guarantee or a promise to
retain every pending run.

Under that serialization, read the source's handoff-status comment and paginate
repository issues in all states to find the exact marker. Do not rely on title
matching or search-index absence. Validate the candidate's author, source, spec PR
and accepted commit; the marker alone is insufficient. Reuse a single matching issue,
including a closed issue, and repair only missing workflow-owned links/status.
Multiple candidates or mismatched content require human reconciliation.
Read a recorded implementation issue URL before considering a new create.
A deleted issue, missing marker or inconsistent receipt requires reconciliation,
not a replacement issue. The guarantee covers this serialized writer; concurrent
manual creation or edits require reconciliation too.

Before the first create request, write and confirm a source-issue status comment
that records the key, accepted PR/commit and run URL with `creation pending`.
Reuse that workflow-authored comment for `created`, `links pending`,
`creation uncertain` or `blocked` results. A failed or uncertain status write
stops before issue creation. An interrupted `creation pending` attempt is
uncertain on the next run, not a fresh opportunity to create.

| Failure point | Required result and recovery |
| --- | --- |
| Validation or reads fail before any create attempt | Fail the run; report the missing evidence and retry after repair |
| GitHub rejects creation with a confirmed non-creation response | Record the error and allow a serialized retry after repair |
| Create times out, returns an ambiguous error, or loses its response | Mark uncertain; reconcile the attempted request before another create |
| Create succeeds but a return-link, "blocked by" link or status update fails | Report the known issue URL and fail; retry repairs links to that issue |
| Replay finds completed handoff | Reuse the same issue without changing its state, labels, assignment or human-authored body |

Absence of a candidate after an uncertain request does not prove non-creation.
If the helper cannot establish the outcome, a maintainer must reconcile it and
record the chosen issue or evidence that permits another attempt. Do not trade
duplicate prevention for silent loss or blind retries.

Expose failures in the Actions result and summary with the source, spec PR,
accepted commit, known issue URL, last confirmed write and recovery action.
Update the source status comment when permissions allow; if that fails too,
retain the failed run as evidence. Spec acceptance and issue creation are not
atomic: the source can remain closed with a failed handoff. Do not claim
implementation tracking succeeded or reopen the accepted authoring task.

## Trigger, rollout and compatibility

The future workflow handles merged-PR `closed` events and an explicit
maintainer recovery invocation selecting the accepted PR. Use trusted
default-branch workflow/helper code, minimal issue-write and PR/content-read
permissions, and SHA-pinned Actions. Do not execute PR-head code or content.
Use the repository `GITHUB_TOKEN`, not the inference/assignment `GH_PAT`.
No new service, claim store or dispatch module is required.
A token that cannot create issues or links fails the run. Do not weaken checks or
use another token.

Update the authoring form in the `issue_forms` module to distinguish authoring checks
from implementation checks. Align the handoff, issue-body conventions and the
merged-spec guidance in Acme's `AGENTS.md` in the same bounded implementation. Preserve
the template spec-writer's local proposal-only boundary; changes in
`acme-template` need a separate task and PR.
Do not silently retrofit Intake, Build-cloud, their bundled assets or compiler
outputs. Any managed-form change must follow the existing bundled-asset,
ownership and adoption contracts.

Until a project adopts the module, maintainers use the existing manual process.
Process only spec PRs whose merge commit already contains the module's
workflow file. Recovery cannot enroll older PRs. Closing an unmerged PR,
rejecting a spec or merging to another branch creates no implementation issue
and does not close its authoring task through this workflow. A maintainer can
close a rejected task as not planned without implying accepted scope.

No retrospective migration follows from this proposal. Leave #166/#167 and
other existing issues, labels and PR closing targets unchanged. Later conversion
requires explicit per-issue review; no bulk issue splitting or backfill is in
scope. Spec amendments retain the existing mapping and require review of scope
changes; they do not overwrite a child or manufacture new authorization.

## Acceptance scenarios for future implementation

1. **Accepted handoff:** Given a spec PR that closes one spec-authoring issue, with
   verified human merge metadata, a default-branch merge produces one unassigned
   `task` implementation issue with links to the accepted spec, the listed
   prerequisites and a return link. With no
   prerequisites, or only verified ones, the issue has no `blocked` label. A later
   implementation PR closes only that implementation issue.
2. **Readiness separation:** An open prerequisite, unreadable prerequisite state,
   prerequisite that a person must check or explicit pause creates the issue with `blocked` and
   the recorded reason. An open prerequisite issue also gets a "blocked by" link.
   A replay does not change the label. Creation performs no
   assignment or readiness-label write. Completing checks allows the existing
   authorized build routes without requiring a second approval or changing
   Intake/Build-cloud authority.
3. **Retry and partial failure:** Repeated and concurrent deliveries reuse one
   issue, including a closed one. Fixtures interrupt before/after creation and
   link writes, inject ambiguous responses, edited/forged markers and multiple
   matches, and show safe repair or visible reconciliation without blind creates.
4. **Ineligible inputs:** Unmerged/rejected or wrong-base PRs, PRs that change no spec
   or close no spec-authoring issue, more than one authoring issue,
   missing/conflicting roles, unavailable merge evidence and merges before adoption
   create no issue. No text in a spec makes the handoff fail. Distinguish invalid inputs from unverified evidence.
5. **Compatibility and review:** Existing issue history and independent policy
   work stay unchanged. Local fake-GitHub tests and `just check` pass. An owner
   reviews examples of both issues, PR closing targets and failure summaries.
6. **Module behavior:** Fixtures for two repositories render only the module's files
   with the correct repository. Omitted and disabled configs keep existing bytes.
   Repeat sync is clean, edited files block sync, disabling the module removes only
   unchanged owned files, and doctor reports drift without writes.

These are requirements for a later implementation, not evidence that the
automation exists. Use focused helper tests with fake API state, including
serialization and fault injection, without inference or live writes. Run
ordinary repository checks; do not duplicate unrelated CI policy in tests.
Offline evidence does not establish real event delivery or token capabilities.

## Implementation task

One task implements this spec: [#335](https://github.com/tylerbutler/acme/issues/335).
It delivers the module, schema, workflow, helper, offline tests, authoring form and
guidance in one PR, and meets the
[acceptance scenarios](#acceptance-scenarios-for-future-implementation). Acme's own
adoption is a later config change, after a release contains the module.

## Owner decisions and implementation tracking

The owner accepted these decisions on 2026-12-14, and changed decision 2 on
2026-12-29:

1. One spec-authoring task maps to one implementation task. Split larger work
   into bounded authoring tasks before acceptance.
2. Create the implementation issue unassigned. Add `blocked` only for an unmet or
   unverified prerequisite, or an explicit pause.
3. The accepted source issue and the merged spec identify approved work before GitHub assigns the implementation issue number. The new number
   does not grant authorization or permit scope expansion.
4. Reconcile uncertain creation requests before another create attempt. A failed
   handoff does not reopen the accepted spec-authoring issue.

Track the unimplemented capability in
[#182](https://github.com/tylerbutler/acme/issues/182). Maintainers created that
coverage tracker by hand; it is separate from authoring task #177 and is not
evidence that this automation exists. The specification PR closes #177 only;
keep #182 open until its implementation completion checks are satisfied.

On 2026-12-29 the owner also decided that the handoff ships as a module, and that
adoption replaces a separate activation step. Closing a spec-authoring issue is the
signal for the handoff. Specs need no handoff section. No product decision remains
unresolved.

Automatic assignment, LLM-based issue splitting, retroactive migration, new
approver policy, dispatch and enforcement-gap repair are out of scope.
