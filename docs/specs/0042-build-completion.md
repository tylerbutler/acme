# Bounded completion checks for cloud builders

**Status: draft for [#537](https://github.com/tylerbutler/acme/issues/537).**

Implementation issue: https://github.com/tylerbutler/acme/issues/536

## Goal and basis

An opt-in `build_completion` module checks a cloud builder's proposed stop.
When approved, independent work remains actionable, it requests another turn
in the same session. It permits a truthful incomplete handoff for genuine
blockers, owner stops, unknown evidence and exhausted limits.

[The incident tracker](https://github.com/tylerbutler/acme/issues/513) includes
justified stops as well as recovery gaps.
[PR #516](https://github.com/tylerbutler/acme/pull/516#issuecomment-8290071026)
also records a handoff with outstanding findings, followed by
[an owner request to continue](https://github.com/tylerbutler/acme/pull/516#issuecomment-8290615266).
These are design inputs, not proof of a common cause or of prevention.

Follow [spec 0017](0017-pr-review-handoff.md) for acceptance claims and current
evidence, [spec 0027](0027-module-scoped-composition.md#ownership-and-safe-transitions)
for ownership, and [spec 0035](0035-factory-config-v1.md) for schema 2.
This module is neither dispatch nor independent review. It does not extend
[spec 0040's reporter](0040-agent-failure-reporting.md) to hosted builders.

## Selected approach

Use deterministic repository hooks and one helper, with no model call.
The helper reconciles per-finding evidence and makes a bounded stop decision.
Builder instructions require a retained-work handoff; the hook cannot rewrite
the main agent's final response or guarantee that the builder publishes it.

| Alternative | Decision and limit |
| --- | --- |
| Builder instructions alone | Insufficient: a builder can acknowledge unfinished work and still stop. Keep instructions for preparation and handoff. |
| Treat any open item as a reason to continue | Rejected: legitimate blockers and missing evidence would cause repeated, ineffective turns. |
| Trust edited checkboxes or a green PR | Rejected: neither establishes each finding's completion at the current revision. |
| Bounded `agentStop` guard | Selected: requests continuation within the assigned session, subject to runtime delivery and a cooperative builder. |
| Independent evaluator or automatic redispatch | Outside this slice: different trust, authorization and cost boundaries. |

## Configuration and exact inventory

```toml
[acme.modules.build_completion]
enabled = true
max_continuations = 3
max_elapsed_seconds = 900
max_no_progress = 2
checks_file = "factory/build-completion-checks.json"
```

- The table is optional. If present, `enabled` is required. Omission or
  `enabled = false` selects no assets, hook checks or runtime behavior.
- The three limits are optional integers with the defaults above.
  `max_continuations` accepts 1–6; `max_elapsed_seconds` accepts 60–1800;
  `max_no_progress` accepts 1–3 and cannot exceed `max_continuations`.
  Reject wrong types, unknown fields and invalid combinations, even in a
  disabled table. Validate effective values after defaults: setting only
  `max_continuations = 1` fails with guidance to also set `max_no_progress = 1`.
  Do not silently clamp limits. Rust parsing and generated schema must agree.
- `checks_file` is optional and has no default. It names a project-owned
  catalogue of existing local checks, not a generated asset. Without it,
  only independently retrievable CI results or explicit owner observations
  can establish completion evidence. Missing local coverage remains unknown.
- A configured path must be normalized, repository-relative and outside
  `.git`, with no traversal, symlinks or non-regular components. Validate the
  catalogue before writes when enabled. Preserve foreign config namespaces.
- There is no engine, model, secret, activation variable, workflow name,
  assignment target or approver setting. The manifest declares
  `name = "build_completion"`, `needs = []`,
  `provides = ["cloud-build-completion"]`, and `gate = "human-merge"`.
  It adds no labels and requires neither `build_cloud`, `next_build`,
  `agent_failure` nor `review`.
- Existing valid configs and disabled-module outputs stay unchanged. This
  additive opt-in contract does not require an upgrade record that changes
  existing settings under [spec 0038](0038-config-upgrades.md).

The first slice has exactly these bundled assets and owned destinations:

| Bundled source | Owned destination |
| --- | --- |
| `modules/build-completion/assets/build-completion.json` | `.github/hooks/acme-build-completion.json` |
| `modules/build-completion/assets/build-completion.py` | `scripts/acme-build-completion.py` |
| `modules/build-completion/assets/build-completion.instructions.md` | `.github/instructions/acme-build-completion.instructions.md` |

`modules/build-completion/module.toml` is bundled metadata, not an installed
output. The owner identifier for all three outputs is `build_completion`.
The instructions use `applyTo: "**"` and explicitly limit the procedure to
the supported hosted builder. There is no custom agent definition, setup
workflow, gh-aw source or lock, CI workflow, issue reporter, committed task
ledger or external service. The catalogue is never owned, generated or removed.

### Enablement, conflicts and removal

Render and sync select this inventory independently of CI management,
language and cloud-dispatch modules. Use the existing deterministic planning,
version-pin, exact-byte adoption and record-last sync contracts.
Init may include the selected assets in its local change set; it activates
no remote session. Compile needs no new gh-aw input.

Before writes, inspect repository `.github/hooks/*.json` without executing
them. Reject another `agentStop` or `Stop` entry, an invalid hook file that
prevents a reliable conflict check, or a disabled Acme hook. A valid hook for
an unrelated event is preserved. Do not merge stop entries, depend on their
order, replace a user hook, or edit inline settings or user-level hook files.
An unowned collision at any of the three destinations follows ordinary
exact-byte adoption rules; different bytes are a conflict.

The owner must relocate or remove a conflicting user-owned stop hook before
opting in. Discovery of a different effective hook set at runtime means
`unverified`, not an assumption that Acme wins the decision. Compare the
checkout's hook inventory with authenticated default-branch bytes when available;
an unavailable comparison is an explicit verification gap. A disabled unrelated
hook file is preserved: `disableAllHooks` disables only entries in that file.
Cloud ignores CLI user/policy/settings sources; this contract makes no CLI
composition claim.

Disablement or removal deletes only outputs whose bytes match their recorded
ownership hashes. An edited owned file blocks sync before writes. Preserve
other hooks, instructions, project checks and dispatch assets. Removal takes
effect for future cloud jobs after the default-branch change; it cannot
unload an already running session.

Acme's installed factory is not changed by #536. Adoption here requires a
separate upgrade to a released Acme version and owner-approved enablement.

## Cloud runtime contract and assignment routes

The following external contract was checked against GitHub documentation on
2027-01-01:

- [Hooks reference](https://docs.github.com/en/copilot/reference/hooks-reference#hook-events):
  cloud `agentStop` fires when the main agent finishes a turn;
  `decision: "block"` forces another turn within the job's timeout.
- [Cloud hook installation](https://docs.github.com/en/copilot/how-tos/copilot-on-github/customize-copilot/customize-cloud-agent/use-hooks#creating-a-hook-in-a-repository-on-github):
  the hook configuration must be on the repository's **default branch**.
  A hook added only in the builder's PR does not protect that build.
- [Execution environment](https://docs.github.com/en/copilot/reference/hooks-reference#cloud-agent-execution-environment):
  hooks run in an ephemeral, non-interactive Linux sandbox. Use `bash`
  command entries and `cwd = "."`, relative to the repository root.
  Do not hard-code a runner checkout path or require user interaction.

The generated hook file uses version 1 and only `sessionStart` and
`agentStop`, each with one `type: "command"` entry. Their fixed commands are
`python3 scripts/acme-build-completion.py session-start` and
`python3 scripts/acme-build-completion.py agent-stop`. Both use
`timeoutSec = 30`. Render limits and the optional catalogue path as literal,
non-secret environment values; do not read mutable PR config to reset limits.
Python 3 and the helper must be available. Missing tools are hook failures,
not an instruction to provision tools or modify setup workflows.

The first slice consumes the native camelCase payload:

```json
{
  "sessionId": "opaque-session-id",
  "timestamp": 1798848000000,
  "cwd": "/workspace",
  "transcriptPath": "/workspace/example-transcript",
  "stopReason": "end_turn",
  "stop_hook_active": false
}
```

Validate field types, session association and repository root. The timestamp
is epoch milliseconds; it is informational, not the elapsed-limit clock.
`stop_hook_active` indicates a turn already forced to continue. It is not
an attempt counter or permission to reset state. Unsupported payload
formats, missing fields or a different stop reason produce `unverified`.
The transcript path is not completion evidence and need not be opened.
Reject subagent invocations; this module does not guard `subagentStop`.

For continuation, exit zero with exactly one compact stdout object:

```json
{"decision":"block","reason":"Continue the approved actionable findings listed in the completion report. Preserve blocked findings and retained work. Do not expand scope."}
```

For any permitted stop, exit zero with `{"decision":"allow"}`. Store the
distinct outcome in the local report; **allow does not mean complete**.
An allow-side `reason` cannot be used to inject a final response.
[GitHub's decision contract](https://docs.github.com/en/copilot/reference/hooks-reference#agentstop--subagentstop-decision-control)
requires a nonempty reason with `block`; `modifiedResponse` is supported
only for subagent stops. Do not use exit 2 as a continuation signal.

Supported assignments are the existing owner direct assignment, verified
owner-directed agent assignment, and merged-spec assignment routes. The
owner ready-label route through Build-cloud and qualifying Next-build
assignment use the same guard when they produce the same supported hosted
builder. These routes retain their existing authorization checks. The
guard neither approves assignment nor requires any dispatcher to be installed.

Prompt-only tasks without one bounded approved issue, Copilot CLI sessions,
gh-aw agent jobs, third-party agents, independent review, and unverified
Actions/remote execution environments are outside the first slice.
Do not infer a hosted assignment from a branch name, prompt text or an
environment variable alone. If session-to-task association cannot be
established from the actual assignment context, report it as unverified.
Documentation of an assignment route is not proof that its runtime honors
the hook; the hosted pilot must qualify each claimed runtime.

## Task records, scope and trust

`sessionStart` creates a session-local journal and report under Git's
resolved metadata directory, `acme/build-completion/<session-key>/`.
Derive the key from a digest of the opaque session ID, not a path supplied
by the prompt. Keep `task.json`, `evidence.json`, `progress.json` and
`handoff.json` there. They are ephemeral, unowned runtime records, not
committed factory outputs or a new approval store.

The builder invokes the helper's `prepare` operation with candidate issue
and PR identifiers, then proposes the finding/check mapping. The helper
captures source bytes and identifiers through read-only authenticated
GitHub access and the available assignment context. The minimum corroboration
is one same-repository PR whose head repository, branch and SHA match the
checkout, whose closing-issue association names exactly the candidate issue,
and whose issue is assigned to Copilot. Bind that association to the native
session ID. If a supported runtime supplies an authenticated task-to-issue
association, it may replace the PR association before a PR exists.
Candidate IDs or prompt text alone are insufficient; do not invent a
task-metadata API. Missing or ambiguous corroboration leaves the task unverified.
This establishes a cooperative task association, not attestation of hosted
session identity against an adversarial builder.

Use only authenticated read access already provided to the hook environment.
An agent's MCP tools are not automatically available to a command hook.
If no runtime-provided read mechanism or required network access exists,
GitHub producers, owner observations and default-branch comparisons are
unavailable. Record unknown evidence or an unverified task as appropriate;
do not substitute developer credentials, provision a token or infer a pass.

The task snapshot records repository identity, issue URL, assignment
reference, approved issue/spec revision or digest, PR identity when present,
and the complete acceptance-scenario list. Preserve the accepted amendment
reference when the assignment uses the existing-spec amendment exception.
Each acceptance scenario becomes a required finding; each in-scope review
finding adds its source comment ID, source revision and scenario reference.
Stable IDs derive from source identity, not titles or checkbox position
alone. Capture new findings without deleting unresolved earlier ones.

Only the existing human approval or merged-spec route establishes scope.
The builder may propose a decomposition, commands and dependencies, but
cannot approve more work, omit a criterion or waive a prerequisite.
An ambiguous mapping, conflicting source snapshot, unapproved scope change
or finding unrelated to approved work needs an owner decision. It is not
permission for the hook to expand the task.

The journal is a cache of observations, not authority. At stop, reconcile
it against current source and evidence; do not trust its stored `resolved`,
`blocked`, `approved`, counters or hashes merely because they parse.
Source digests detect change, not authenticity. Agent-edited statuses,
resolved review threads, issue closure, PR summaries and green aggregate CI
cannot establish completion. An agent's comment cannot waive an owner's stop.

Read owner stops from the source issue/PR through the authenticated API;
verify the author's identity against the standing owner policy, not text
that claims to quote the owner or author association alone. An applicable
stop remains active until that owner withdraws it. Task-level authorization
stops follow the standing builder-time rules, including active blocking labels
or a missing required approved contract. A scoped owner stop or never-agent
constraint prevents only the affected actions; unaffected approved work remains
eligible. Unapproved scope expansion stays unknown pending an owner decision.
Dependency blockers are classified separately below.

**Trust limit:** this is a cooperative guard inside the builder's own
sandbox. The builder can edit the helper and local journal, bypass the
procedure or misdescribe semantic coverage. There is no privileged storage,
independent evaluator or tamper-proof provenance for local receipts.
Revalidate retrievable facts and flag detected edits or provenance gaps.
Never promote a saved local receipt to verified evidence without a fresh
observation. Human review still assesses whether tests cover the claim.
This slice does not claim protection against a malicious builder.

### Per-finding state and dependencies

Each finding records its ID, source, required claim, approved-scope mapping,
dependency IDs, proposed next action, state, evidence references and gaps.
A blocker has an ID, the exact affected findings, supporting observation,
cause confidence (`confirmed`, `hypothesis`, `unknown`) and retry condition.

| Derived state | Meaning |
| --- | --- |
| `actionable` | Approved unfinished work has a specific safe next action and no unmet dependency for that action. This includes an available decisive recheck. |
| `blocked` | Corroborated scope, dependency, access or tool conditions prevent this finding's next action. Record the condition, not merely the builder's assertion. |
| `unknown` | Scope, dependency, evidence or the next action cannot be established. Do not invent work to fill the gap. |
| `resolved` | Every required claim for this finding has current, admissible evidence and no remaining gap within the declared check's coverage. |

Validate dependency IDs and reject missing references, cycles and conflicting
classifications as unknown. A prerequisite is satisfied only by its required
evidence: for example, human merge of an earlier implementation or a recorded
manual acceptance, not issue closure or a completed agent run.
Already verified assignment authorization is not re-litigated because remote
dispatch metadata is unavailable; retain the standing builder-time checks.

Apply blockers only to the affected findings and dependent actions. A shared
blocker permits a blocked handoff only when it actually prevents all remaining
approved actions. Do not extend it to independent work. A denied credential
can block a hosted test while local implementation or another finding remains
actionable. Never provision credentials, run paid acceptance, bypass a
never-agent path or implement an unmet prerequisite to clear a blocker.

## Revision-bound evidence

Each evidence item names the finding and assertion, repository, exact head
SHA, check definition/input digest, tool pin when relevant, producer,
command or run/job/attempt identity, result, executed assertion/test counts,
artifact reference and observation time. A check used for multiple findings
must identify the distinct assertions it demonstrates for each.

Require a clean relevant checkout at observation and stop. Uncommitted or
untracked task inputs mean the head SHA does not identify the tested code;
retain the work but mark that evidence unverified. A changed head, source
criterion, test, catalogue, tool pin or relevant input invalidates the
affected evidence. The first slice conservatively refreshes evidence after
any head change. Never reuse a pass from before a relevant revision.

Admissible producers are:

- **The deterministic helper**, observing an approved local check directly
  at stop, including its actual exit and assertion/test counts. A saved
  builder-written result or a previous helper receipt is only a candidate
  until freshly observed. Long checks that cannot fit the hook budget need
  retrievable CI evidence or an explicit unverified gap.
- **GitHub's check/artifact service**, read through an authenticated,
  read-only adapter: verify repository, PR head, exact job/check and attempt,
  conclusion, required assertions and counts. A success conclusion alone,
  a skipped job or a missing artifact is insufficient.
- **The owner**, through an authenticated observation that explicitly names
  the finding, assertion and exact revision. This can establish manual
  acceptance or a scope decision. Record provenance without publishing
  private transcripts; an agent-authored copy is not owner evidence.

The optional project-owned catalogue uses version 1 and a list of unique
check IDs, each with fixed `argv`, repository-relative `cwd`, timeout,
assertion IDs and a result kind (`cargo-test`, `python-unittest`, or
`command`). Test kinds require positive executed-test counts; `command`
is only for an approved non-test assertion. The catalogue references
existing project checks, not a second copy of CI policy.

Load the catalogue from the approved default-branch revision, not arbitrary
PR bytes. Treat a proposed catalogue change as unverified until approved.
The builder maps findings to existing IDs; the hook never executes commands
from issue text, findings, transcripts, artifacts or arbitrary receipt fields.
Use argument arrays without shell interpolation. Local checks run only in
the existing unprivileged builder sandbox, with no extra credentials.
Approval of a check command does not prove its semantic coverage.

Failed, stale, skipped, missing, malformed or zero-test evidence cannot
resolve a tested claim. A successfully executed non-test check proves only
its named assertion. An external-tool claim requires the pin and behavioral
evidence under [spec 0034](0034-exact-tool-dependencies.md); a live-only gap
does not become verified because ordinary tests pass.

## Stop decisions and bounded continuation

Evaluate all required findings before selecting an outcome:

| Condition, in priority order | Decision and outcome |
| --- | --- |
| An authenticated current owner stop applies to the task | Allow `owner-stopped`; preserve work and list unfinished findings. Never continue against the stop. |
| A standing task-level authorization stop applies | Allow `authorization-stopped`; cite the applicable rule and preserve unfinished work. |
| Task identity, source reconciliation, runtime association or journal integrity is unavailable | Allow `unverified`; explain what is unknown. Do not reconstruct approval or reset missing counters. |
| Every required finding is resolved with current admissible evidence | Allow `complete`, limited to the declared evidence coverage. This is not merge approval. |
| Unfinished findings remain and any continuation, elapsed or no-progress limit is exhausted | Allow `incomplete-limit`; record the exhausted limit and remaining findings. |
| At least one independent approved finding is actionable | Block and request only those actions. Keep blocked and unknown findings visible. |
| No action is established and at least one finding is unknown | Allow `unverified`; identify the evidence or owner decision needed. |
| All unfinished findings are corroborably blocked | Allow `blocked`; give each blocker, affected findings and retry condition. |

A claimed blocker without corroboration is unknown, not verified blocked.
When a safe, approved observation can settle it, that observation is actionable;
otherwise allow an unverified handoff. A finding count of zero, deleted criteria
or a missing task record never yields complete.

Count every emitted block, including evidence-refresh turns, against
`max_continuations`. Measure elapsed time from the first stop evaluation,
including subsequent work and waits; the initial build does not consume this
continuation allowance. `sessionStart` records an explicit not-started state.
The first stop starts the clock once. Use Linux's process-independent monotonic
clock within the same sandbox; a clock decrease or lost session association
means unverified, not a wall-clock reset. Persist counters before emitting
the block. Duplicate startup events, a new head, `stop_hook_active = false`,
or edited task state cannot
restart the allowance. Missing or corrupt progress state permits only an
unverified stop. Serialize updates; concurrent or interrupted journal writes
that cannot be reconciled also mean unverified, not a fresh allowance.

The first stop establishes a progress baseline. After each forced turn,
compare the unresolved finding set and freshly observed evidence with that
baseline. Resolving a finding or obtaining new admissible decisive evidence
is progress. Repeated failures, new prose, edited statuses, resolved threads,
new commits without decisive evidence and repeated identical checks are not.
Reset only the consecutive no-progress count on real progress; never reset
the continuation count or elapsed time. Two consecutive no-progress turns
stop by default. New findings cannot increase the allowance.

Keep the helper's entire stop evaluation within 20 seconds, below the
30-second hook timeout. Bound subprocesses and remote reads within that total;
do not poll for CI or wait for owner replies. If a decisive check cannot fit,
mark the gap unknown instead of overrunning the hook. Acme's limits add no
AI-credit accounting and cannot extend the hosted job's own limits.

Run short decisive rechecks inline during stop evaluation, without another
builder turn. Request an evidence-refresh turn only for a specific approved
builder action that can produce admissible evidence, such as committing task
inputs or obtaining a retrievable check result. A long local check whose
receipt cannot be freshly verified is an evidence gap, not a reason to
repeat that check indefinitely.

GitHub documents an eight-consecutive-block runaway guard for **Copilot CLI**
in its [decision reference](https://docs.github.com/en/copilot/reference/hooks-reference#agentstop--subagentstop-decision-control).
Do not rely on that as a cloud cap. Acme self-limits below it, and a hosted
pilot must observe continuation and `stop_hook_active` rather than infer them.

### Hook failure and retained-work handoff

[GitHub's exit-code contract](https://docs.github.com/en/copilot/reference/hooks-reference#exit-codes-for-command-hooks)
is fail-open for `agentStop`: nonzero exits, timeouts and ignored invalid
output do not enforce continuation. Invalid configuration can prevent the
hook from loading; `disableAllHooks` in its file is honored in cloud.
The helper catches expected validation/I/O failures, stores a fixed unverified
reason when possible and emits a valid allow response. An unexpected crash
or killed process may store nothing. **No report means enforcement unverified,
not completion.** Do not add a fail-closed tool hook or retry loop as a workaround.

The builder instructions require preparation and reading the helper's current
`status` report before the proposed final handoff. For every outcome, include
the source task and PR/session link when available, exact revision, retained
commits or artifacts, each finding's state and evidence/gap, blocker confidence,
attempted recovery and observed result, and the concrete condition for retry.
Say explicitly when no work or public session link remains. Put owner decisions
first. Exhaustion is incomplete, not a claim that the task is impossible.

The hook writes only its bounded local journal/report and invokes approved
read-only checks. It makes no comments, assignments, reviews, statuses,
issues, retries, repairs or repository-setting changes. The builder publishes
the ordinary PR handoff through its existing authorized tools. Preserve the
[incomplete-builder incident format](../../AGENTS.md#incomplete-builder-handoff);
prepare a tracker note when required, but do not post it automatically.
There is no new metrics store or monitoring extension to `agent_failure`.

Keep payloads bounded, reject duplicate JSON keys and unsafe paths, use
atomic regular-file updates, and avoid executing or logging arbitrary input.
Do not print prompts, transcripts, tool output, credentials or API error
bodies. Reports contain validated references, counts and fixed reason codes;
sanitize builder-proposed text before it can enter a continuation prompt.
No external telemetry endpoint or new token is permitted.

## Bounded implementation task and prerequisites

Implement [#536](https://github.com/tylerbutler/acme/issues/536) in one PR:
typed opt-in config/schema, manifest and the three bundled assets; independent
render/init/sync inventory and conflict/removal checks; session-local helper
operations (`prepare`, `status`, `session-start`, `agent-stop`); evidence
reconciliation, decision/limit rules, focused offline tests and adoption docs.
Read-only doctor checks selected bytes, catalogue validity, conflicting hook
entries and default-branch asset availability and hook conflicts when access
permits. It must report actual hook delivery, effective runtime permissions,
evidence coverage
and hosted continuation as `UNVERIFIED`; it invokes no hook and repairs nothing.

### Prerequisites

- This spec must be human-merged and #536 must link its default-branch file
  and merged spec PR before implementation through the merged-spec route.
  [#537](https://github.com/tylerbutler/acme/issues/537) is the authoring
  prerequisite; use its blocked-by relationship until the spec is merged.
- Existing ownership and strict schema-2 contracts must remain available.
  No implementation of review, failure reporting or dispatch is required.
- Before a hosted pilot, the implementation must be human-merged, a released
  version must be available, and the owner must separately approve adoption,
  enablement and the bounded paid pilot on the default branch. A PR-local
  hook or offline fixture does not meet this prerequisite.

Human merge of this spec authorizes the bounded #536 implementation under
the standing build routes. It does not authorize release publication,
live adoption, a hosted pilot, automatic redispatch or automation activation.

## Acceptance and decisive evidence

These are checks for #536, not claims that this documentation PR ran a guard.
Use the existing Rust/Python test infrastructure and bundled assets or test
fixtures, not installed managed files. Run focused checks first, then
`just check`; add no new test framework or CI-policy duplicate.

| Authoring scenario | Offline implementation evidence | Later hosted observation |
| --- | --- | --- |
| 1. Independent opt-in inventory and lifecycle | Config/schema fixtures for omission, disablement, effective default/limit combinations and unknown fields; exact three-file inventory without `build_cloud`; deterministic render/init/sync/check/removal; user hook, edited-owned-file, symlink and catalogue conflicts fail before writes. | Released assets on the default branch load in an owner-direct assignment with no `build_cloud`; removal affects a later session and preserves user hooks. |
| 2. Per-finding scope and current evidence | A required criterion cannot disappear; unapproved scope/dependency cycles remain unknown; edited status, resolved thread and aggregate CI do not resolve it; fresh exact-head assertions do, while stale/skipped/zero-test results do not. Exercise every admitted producer and provenance failure. | Capture a real job/check and its assertions at the task head; revise relevant code and observe invalidation. Compare the helper report with the owner's assessment of coverage. |
| 3. Actionable work versus legitimate stops | One blocked finding plus an independent actionable finding emits block; shared blockers, authenticated owner stops and unknown evidence emit the distinct allow outcome. Verify retained commits and remaining findings in the report. | Observe another turn doing the independent work; separately observe a truthful blocked/owner-stopped handoff without an unsolicited retry or lost work. |
| 4. Runtime and bounded failure behavior | Pipe sanitized native payloads to the real helper; assert exact stdout/exit behavior, `stop_hook_active`, duplicate startup, a long initial build followed by continuation, completion on the last allowed turn, total-time bounds, no-progress and continuation exhaustion, malformed/missing state, crash/timeout and concurrent-update handling. | Record actual payload shape, invocation, forced turn, elapsed/attempt counts and limit stop. Deliberately test a bounded hook failure and confirm it cannot be represented as verified enforcement. |
| 5. Bounded task and evidence handoff | Test assignment-context adapters for owner-direct, owner-directed, merged-spec and dispatcher-produced assignments without coupling to dispatcher config; unsupported or ambiguous contexts remain unverified. Map all findings and gaps to a revision-specific handoff fixture. | Qualify each runtime/route actually claimed, with task/PR/session links and current revisions; leave all untested routes explicitly unverified. |

The later pilot uses normal bounded approved work and the
[existing factory-value record](../bootstrap.md#factory-value-evidence).
Record the installed version/default-branch revision, source issue, PR head,
public session or run when available, hook invocation and decision, actual
next-turn action, terminal outcome, retained work and owner interventions.
Keep active effort separate from waits. No transcript or sensitive log upload
is required. A block JSON object alone proves only the helper's request;
the observed extra turn and action prove runtime continuation.

**Current evidence gap:** no hosted pilot has run for this module.
Payload availability, session association, hook-environment authenticated read
access, default-branch discovery, helper availability, multi-hook conflicts,
continuation delivery, journal persistence and final-handoff compliance remain
unverified in each hosted runtime.
If the runtime ignores `agentStop`, lacks required context or fails open,
ship no enforcement claim for it. Record the limitation for owner review;
support expansion needs a bounded amendment, not automatic retries.

## Non-goals

No product code, tests, config or workflow changes in the authoring PR.
#536 does not add dispatch, new sessions, independent semantic evaluation,
automatic failure reports, review or merge authority, spending controls,
credential provisioning, local CLI enforcement, installed-factory adoption,
or tamper-proof enforcement. The guard cannot ensure the builder follows
its prompt, discover every semantic defect, prevent earlier premature PR
updates, survive a killed job, or guarantee a published retained-work handoff.
