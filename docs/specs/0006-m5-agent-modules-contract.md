# M5: rendered Intake and Build-cloud

## Schema 2 amendment

The owner-approved [#374](https://github.com/tylerbutler/acme/issues/374)
amendment against `430ed943f22c5f8ca967cb2631aa2b99f15ec58f` is in
[spec 0035](0035-factory-config-v1.md#schema-2-amendment).
New bundled Intake/Build-cloud sources use the same engine schema with
independent explicit positive credit caps. Build-cloud's builder model is
module-local. Remove configurable staging, redundant workflow/assignment
switches and both Acme variable gates, while preserving role, owner,
triggering-owner, ready-label, eligibility, read-only permission and safe-output
restrictions. Fixed one-repository/one-draft-PR rules remain.
Fresh compiled reviews must bind the new typed configuration and bundled bytes.
Installed workflows/variables and historical operational evidence are unchanged.
No activation, credentials, inference test or dispatch route is authorized.

For current document paths, use [spec 0019](0019-namespaced-factory-config.md):
acme fields are under `[acme]`. Compiled hashes still bind normalized typed
acme settings, not the document wrapper or foreign content.

**Status: owner-selected design decisions; pending spec merge, not
implementation or rollout approval.**

## Goal and basis

Replace acme's hand-written Intake and Build-cloud files with reproducible
modules without changing their behavior or current live operation. Follow the
[roadmap](0001-bootstrap.md#next-milestones),
[factory boundaries](../adr/0001-factory-boundaries.md) and
[implemented M3 contract](0004-m3-render-sync-contract.md).
The M0 loop is a behavior fixture, not permission to broaden agent authority.

[Spec 0031](0031-intake-validated-bug-assignment.md) proposes an optional
module that would add a deterministic safe-output job to the Intake run.
It would reuse the configured builder without changing Build-cloud's
ready-label path. The contract below remains the installed default.

## Contract

- Add manifests, assets, config/schema support and doctor checks for both
  modules. Reuse M3 dependency validation, safe adoption and owned-file sync.
  Declare exact ownership of workflow Markdown, corresponding compiler output
  and required runtime helpers. Never hand-edit generated lock files.
- Intake handles approved issue-opened events, with read-only agent access
  and declared label/comment safe outputs. It cannot assign a builder, apply
  the ready label, approve its own work or merge.
- Build-cloud retains owner and triggering-owner checks, approved spec/scope
  checks, explicit variable gates, the owner-applied ready-label event and
  one triggering issue/one assignment/one draft PR. Existing labels do not
  replay events, and native dependency completion does not dispatch a build.
  Preserve runtime targets without claiming that an instructional 59-minute
  target is an enforced cloud-runtime or spending limit.
- Keep controller inference, cloud-builder assignment and threat detection
  model settings distinct, as defined below. Support Copilot for these stages;
  M5 does not broaden engine support or enable review.
- Preserve explicit credential-secret references, pinned compiler/action
  versions, read-only agents, safe-output permissions, staging and per-run
  limits. A main-agent cap is not a total cloud-builder or monthly spend cap.
  New config fields need matching schema and compatibility checks.
- Extend read-only doctor to inspect rendered workflow guards, permissions,
  staging, activation variables and credential-name metadata. Do not read
  secret values. Presence does not prove token scopes or assignment capability.
  Doctor must not run the compiler or inference.

## Compilation and ownership handoff

Use an explicit, separate acme compilation command. Normal `render`, `sync`
and `sync --check` never invoke gh-aw. The compilation command uses the same
approved config, module assets, dependency checks and version checks as
render planning.

1. Require an already-installed compiler matching `toolchain.gh_aw.version`,
   currently `v0.93.5`, and the required local validation tools. Do not install
   tools, check for updates, fetch imports or contact GitHub. Missing tools,
   version mismatches, unsupported inputs and compilation errors fail
   explicitly. Compilation must work without credentials or paid inference.
2. Render the expected workflow sources and compile them in an isolated local
   workspace with reviewed, fixed compiler options and action pins. Do not
   execute configured CI commands, repository scripts or workflow jobs.
   Ambient model/compiler settings must not change the result.
3. Write only to a caller-selected new or empty review directory. Include the
   agent-module source and compiled files and a deterministic input/output
   record. Do not update checkout files or `factory/managed-files.json`.
   Do not publish a completed record after failed compilation.
4. Bind the record to the approved config, acme version, bundled asset hashes,
   compiler version/options and sorted output paths and content hashes. Exclude
   timestamps, absolute host paths and credentials. This record detects
   mismatches; it is not a signature or proof of compiler trust.
5. When agent workflows are enabled, require an explicitly supplied compiled
   review directory for full render or sync. Recompute expected sources from
   approved inputs and validate the record, versions, exact inventory, paths
   and file hashes before writes. Reject missing, stale, edited, extra or
   incompatible compiled inputs; never recompile them implicitly.
6. Apply M3 ownership, conflict, symlink and non-regular-file checks to the
   complete source/lock/helper plan before checkout mutation. Record these
   outputs in the existing managed-file record, written last. Check mode
   writes nothing; a second sync is a no-op. Preserve M3's documented partial
   I/O failure and concurrent-writer limitations rather than promising rollback.

Configurations with no rendered agent workflows retain the existing M2
render/sync path without a compiler or compiled-input requirement. Module
removal deletes only recorded, unmodified paths owned by that module; it does
not require compilation of a disabled workflow.

The implementation issue will select command/flag names and the review-record
format. It must test repeatable compilation in different temporary locations
against the pinned compiler. Do not normalize reviewed fixtures or hand-edit
locks to hide compiler drift. Plain hashes do not authenticate an untrusted
review directory; the owner reviews generated changes before publication.

## Model configuration and compatibility

### Proposed Rust-library compatibility

Pending [spec 0014](0014-rust-library-preset.md) adds root-aware library
preflight and explicit CI ownership selection. Existing CI can satisfy the
declared CI capability without generated CI assets; it does not prove workflow
semantics or executed results. Keep M5 source/lock/helper inventory, authored
prerequisites, explicit compilation, captured review bytes and record validation
in both CI modes. No implicit compile, activation or repair follows. Changes
to approved CI mode or config must invalidate stale compiled review inputs under
the existing binding rules. Library runtime support awaits separate approvals.

### Existing model fields

Add these optional nonempty string fields to the Rust config types and
generated schema. Omission preserves current behavior; do not migrate or
rename the existing builder-model field.

| Config fields | Role and mapping |
| --- | --- |
| `engines.intake.controller_model`, `engines.build_cloud.controller_model` | Optional workflow-controller model, rendered to the corresponding workflow's `engine.model` |
| `engines.intake.detection_model`, `engines.build_cloud.detection_model` | Optional detection model, rendered to `safe-outputs.threat-detection.model` |
| `engines.build_cloud.model` | Existing issue-assigned builder model, rendered only to `safe-outputs.assign-to-agent.model` |

With both new fields omitted, preserve the current workflow source bytes and
gh-aw variable/default selection, including its `auto` and detection fallback
paths. A controller-only override must not silently change detection selection.
The pinned compiler can inherit the controller model into detection; preserve
the existing detection selection and fallback when no detection override is
requested. Verify controller-only, detection-only and combined overrides.

Use typed values and safe serialization, not user-supplied workflow fragments
or expressions. Reject empty, malformed or compiler-unsupported overrides
before publication; do not ignore or substitute them. The pinned compiler's
[schema](https://github.com/github/gh-aw/blob/v0.93.5/pkg/parser/schemas/main_workflow_schema.json)
and [model precedence tests](https://github.com/github/gh-aw/blob/v0.93.5/pkg/workflow/threat_detection_model_test.go)
provide the initial mapping evidence. Implementation still needs local
compiler-backed checks; this spec does not claim that they passed.

Keep schema version 0 with additive optional fields and test that existing
approved configs retain their behavior. A binary that predates the new fields
need not accept them; the concrete acme pin still selects the compatible
binary. Do not change the live pin or model choices in this spec PR.

Record configured model choices, runtime selection expressions and available
usage evidence separately. A configured ID, alias, `auto` or engine name does
not prove the serving model or builder/reviewer separation. Do not infer model
availability, token scopes or billing from successful compilation.

## Activation consent and live-state preservation

Owner approval remains a separate operational gate, not a new local approval
flag or ledger. Config review and successful compile/render/sync do not
authorize publication, activation, assignment or paid tests.

- New-project fixtures default to staged safe outputs, disabled workflow and
  assignment flags, and remote activation gates off. Generate guarded files;
  do not provision GitHub variables or enable workflows.
- Existing approved acme configs preserve their current live behavior, gates,
  staging and budgets. Do not disable or restage the live factory for adoption
  or a golden test. Use isolated fixtures for staged/inactive checks.
- Read-only doctor reports drift and permission/API failures. Ordinary
  `doctor --fix` plans must not change workflow activation, assignment gates,
  secrets or budgets, or launch verification runs.
- Publishing workflows, changing remote activation gates and staged/live
  acceptance runs each require separate owner approval. Record approved scope
  and evidence in the rollout issue; staged inference is still paid.
- Existing continuous-operation approval remains in force. It is not approval
  for new acceptance-test events, additional repositories or broader authority.

## Guidance and helper ownership

Keep `AGENTS.md` fully human-owned. Do not adopt marked sections, insert a
managed block or create a separate generated guidance file in M5. Workflow
prompts hold the generated safety instructions and continue to read the
project's authored agent map.

Build-cloud owns the portable approval helper at
`scripts/check-build-approval.py`, in addition to its workflow source and lock.
The helper is required because the current workflow executes it before
assignment. Preserve its read-only GitHub evidence checks and include it in
golden, conflict, ownership and removal tests. Do not claim the whole `scripts/`
directory or copy unrelated acme tooling into projects.

For owner-approved spec authoring, the exact standalone issue-body line
`Task type: spec-authoring` selects documentation-only eligibility. The helper
requires valid labels metadata with `task` and without `tracking`; it does not
infer authoring from titles or `needs-spec`. Ignore fenced and quoted examples
and indented code. Reject duplicate, conflicting or noncanonical task-type
fields. Authoring does not require the prospective spec or its PR to exist;
reject explicit `Spec PR:` evidence on that path rather than silently ignoring
it. Emit `task_type: spec-authoring` and `scope: documentation-only` evidence,
not merged-spec verification. Unmarked implementation checks stay unchanged.

Both the workflow prompt and safe-output builder instructions must restrict
authoring to spec documentation and directly related documentation, excluding
code, tests, configuration and workflows. Bind that restriction to the approval
evidence, not only the mutable issue body. A live task-type conflict blocks
assignment. Retain the owner approval, actor, ready-label, variable and other
existing gates. This marker grants no implementation authority.
The scope restriction is builder guidance, not a mechanical changed-path policy.

Preflight must check referenced authored prerequisites, including `AGENTS.md`
and `commit-types.json`, with clear guidance when they are missing or invalid.
Do not generate or overwrite these files. The helper also requires its
documented runtime tools; declare these requirements rather than assuming
they exist. The existence of a linked project spec is checked for each
implementation build event, not required for marked documentation-only authoring
or before generating a new project's workflows.

Removing either module preserves authored instructions, commit configuration,
briefs, specs and unrelated helpers. Prompts and CODEOWNERS do not implement
agent-author/path restrictions.

## Acceptance scenarios

1. The approved acme config reproduces reviewed workflow sources and their
   pinned-compiler lock output and approval helper. Repeated explicit
   compilation in different temporary locations produces identical output
   bytes and records without credentials or network access. Safe adoption
   followed by sync/check has no content diff; a second sync is idempotent.
2. Fixtures exercise valid and rejected events: non-owner labeler, missing
   spec/scope, missing ready label, disabled gates and repeated assignment.
   No rejected path can assign, merge or broaden permissions.
3. Missing/wrong compiler tools, stale or edited review directories, extra or
   unsafe output paths, missing authored prerequisites and file conflicts
   fail before checkout mutation. No implicit compilation, installation or
   activation occurs. Removal preserves `AGENTS.md` and unrelated files.
4. Existing configs and omitted model fields preserve behavior; controller-only,
   detection-only and combined overrides affect only the intended model roles.
   New-project fixtures remain staged/inactive; live fixtures preserve approved
   state. Deterministic tests need no credentials, remote mutations or paid
   runs. Doctor reports unavailable evidence without activating or repairing
   agent gates. Existing CI and human-merge boundaries remain intact.
5. After separate owner approval, record staged then live event-path evidence,
   including real assignment, draft PR, CI and human merge. Staged inference
   is still paid; planning or golden success does not authorize these tests.

## Factory-value evidence

Keep the zero-diff adoption and event-path acceptance above unchanged. These
checks prove reproducibility and operation, not reduced owner effort.
Acme itself is the primary value test; sample projects test portability.

Alongside the existing acceptance evidence, record normal approved acme work
using the [factory-value record](../bootstrap.md#factory-value-evidence).
Link issues, workflow runs and PRs; record owner interventions, repeated
explanations, manual edits, failed handoffs and whether the resulting PR met
its acceptance scenarios. Keep owner effort separate from elapsed time,
workflow waits and configured runtime targets.

Compare with direct owner assignment when comparable evidence is available.
Do not start extra builds to create a comparison. If evidence is unavailable,
state that limit and do not claim measured savings. Before preset expansion
implementation, the owner reviews benefits, unresolved friction and the next
improvement. Missing evidence keeps this value review incomplete, without
changing the technical acceptance results.

Use normal work only within existing approvals. Synthetic events, staged/live
acceptance runs, new repositories and activation changes still need separate
owner approval. Do not add telemetry, a score system or a new approval ledger.
Changes to Intake or Build-cloud behavior need their own bounded spec and
approved issue; this evidence requirement does not authorize such changes.

## Dependencies and implementation approval

M3 implementation and stage0 adoption are complete:
[version work #26](https://github.com/tylerbutler/acme/issues/26) and
[human-merged adoption #87](https://github.com/tylerbutler/acme/pull/87).
[M4 #35](https://github.com/tylerbutler/acme/issues/35) is also closed, with its
recorded sample-run exceptions. M4 was not a prerequisite for adoption on
acme; template integration can be a separately scoped child issue.

The owner selected the compilation, model, activation and guidance boundaries
above on 2026-10-29. These replace the draft's open design decisions, not the
requirement to merge this spec before implementation.

Split implementation into bounded child issues for config/module inventory,
explicit compilation and validated handoff, workflow rendering/safe sync,
read-only doctor, and separately approved staged/live acceptance. Combine
closely coupled work when a smaller split would leave an unusable interface.
Each child must name its actual prerequisites and require separate owner
approval. Do not assign the milestone tracker to a builder.

Live adoption of a new CLI version still needs a real owner-published release,
an explicitly installed matching binary, a reviewed config pin upgrade, golden
comparison, safe sync/check and read-only doctor. Do not use a fictitious pin
or bootstrap mode to bypass version enforcement.

## Non-goals and approval

No review/holdout, private scenarios, local workers, release/ops, automated
dependency dispatch, CI-repair loop or autonomy change. No workflow, token,
budget or activation changes are authorized by this spec PR.

Keep the milestone tracker unassigned and never ready for a builder. Until this
spec is merged it remains `needs-spec` and blocked on spec approval, not M3.
Each implementation child needs an approved spec and one draft PR. Only the
owner may approve it with the ready label or direct Copilot assignment.
Module/schema/renderer changes remain `human-merge`.

## Proposed optional comment-only review modules

**Status: spec-authoring proposal for [#274](https://github.com/tylerbutler/acme/issues/274);
not implementation, activation, credential provisioning or paid-run approval.**
This separate review contract does not change the M5 implementation above.
It replaces the review portion of the deferred M6 proposal; private holdout
remains in M6. It is not a required gate or a substitute for human review or
the [manual review pilot](0017-pr-review-handoff.md).

**Owner-approved amendment (2026-12-28,
[#384](https://github.com/tylerbutler/acme/issues/384)):** this section now uses
schema 2 configuration, reviews PRs that become ready, publishes with the job
token, and requires a custom publisher. The
[capability check](https://github.com/tylerbutler/acme/issues/384#issuecomment-8162420812)
against gh-aw v1.4.8 records the evidence and its limits. The amendment changes
the contract only; the status above still applies.

Implementation issue: https://github.com/tylerbutler/acme/issues/408

### Configuration and owned assets

These optional built-in modules are reusable across Acme projects,
independently of Intake, Build-cloud and CI ownership. Apply the capability
and ownership boundaries in [spec 0027](0027-module-scoped-composition.md),
the opt-in compatibility pattern in
[spec 0023](0023-scheduled-issue-management.md), and the explicit compile and
validated-input handoff above. A selected provider does not prove a review ran.

Extend the typed config and generated schema together, rejecting unknown
fields, invalid types, unsupported values and inconsistent settings:

```toml
[acme.modules.review]
enabled = true
triggers = ["pr_opened", "on_demand"]
max_findings = 10
timeout_minutes = 10

[acme.modules.review.engine]
provider = "copilot"
inference_token_secret = "REVIEW_ENGINE_TOKEN"
max_ai_credits_per_run = 5000

[acme.modules.skill_review]
enabled = true
skill = "ponytail-review"
triggers = ["pr_opened", "on_demand"]
max_findings = 10
timeout_minutes = 10

[acme.modules.skill_review.engine]
provider = "copilot"
inference_token_secret = "SKILL_REVIEW_ENGINE_TOKEN"
max_ai_credits_per_run = 5000
```

`triggers` is a nonempty, duplicate-free array containing `pr_opened`,
`on_demand`, or both. `max_findings` is an integer from 1 to 20;
`timeout_minutes` is a positive integer selected by the owner. `engine` is the
module-local engine type from
[spec 0035](0035-factory-config-v1.md#agents-and-module-graph), including its
optional models and its required `max_ai_credits_per_run`. The credit cap covers
the main agent, not necessarily detection or total spending.
`inference_token_secret` names a repository secret, never its value. Each
enabled module requires its own complete engine table and all module fields;
reject contradictory enabled settings. There is no separate engine switch,
comment-token setting or `model_policy` setting. Spec 0035 removed `review` from
the public config model; a later implementation adds it back in this form.
The general and skill-review
modules can be enabled independently. `skill` is required when `skill_review`
is enabled and must match a manifest ID containing only lowercase letters,
digits and hyphens, starting and ending with a letter or digit. The module
invokes only that selected skill. An omitted or disabled module needs no new
fields, installs nothing and preserves existing outputs byte-for-byte,
including the current disabled review fixture. Schema and Rust validation
must agree. Disabling a previously managed module removes only its unchanged
owned files under the existing sync ownership rules; edited or unsafe targets
fail before writes.

The general module owns exactly `.github/workflows/acme-review.md` and the
compiled `.github/workflows/acme-review.lock.yml`. The `skill_review` module
owns `.github/workflows/acme-skill-review.md`, its compiled
`.github/workflows/acme-skill-review.lock.yml`, and the configured skill's
listed files under `.github/skills/<skill-id>/`. `<skill-id>` is a validated
single path segment. The manifest and selected skill files remain
project-owned inputs; the rendered skill copies are module-owned outputs.
Generate compiled locks with the approved pinned gh-aw compiler, never by
hand. Compilation is explicit and offline; render and sync consume validated
captured source and lock bytes, and must not compile, fetch dependencies or
execute PR code. Missing, stale, extra or invalid compiled inputs fail before
checkout mutation. Use the existing managed record, path checks and
partial-I/O limitations. Other modules' files and existing-CI files are not
adopted or altered. Removing either module requires no compiled input for the
disabled module.

Read-only doctor checks each module's config, expected owned source and lock,
configured triggers, permissions, limits and secret-name metadata. For
`skill_review`, it also validates that the selected skill ID resolves to an
approved manifest entry and verifies the bundled files against their source
commit and content hashes. Where reviewed compiled inputs are available,
doctor checks their consistency with installed assets; otherwise it reports
that comparison as `UNVERIFIED`. It reports absent, unsafe or mismatched
assets and unsupported checks explicitly; it never compiles, runs inference,
reads secret values, writes or repairs. Secret-name presence does not verify
token scopes, workflow execution, model identity or safe-output enforcement.

### Eligibility and trusted execution

`pr_opened` uses `pull_request_target` with only the `opened` and
`ready_for_review` actions and accepts an open, non-draft PR whose head and
base are in the target repository. The event actor must currently have
repository write, maintain or admin permission. `on_demand` uses the
`issue_comment` `created` action and accepts a comment consisting solely of
`/acme-review` for the general module or `/acme-skill-review` for the
skill-review module, on an open, non-draft, same-repository PR, from an actor
with one of those permissions. Comments on issues, closed PRs, forks,
unauthorized requests, edited comments and other events do not start a review.
Compile `on_demand` from a plain `issue_comment` trigger, not gh-aw's
`slash_command`, which also accepts edited comments and text after the command.
PR authors and commenters do not gain authority from their text or association
alone. Recheck current permissions, PR state, repository and head immediately
before inference and publication. Unavailable or ambiguous authorization fails
closed without a comment. A skipped event is recorded in the workflow log, not
as a PR comment.

A PR opened as a draft is reviewed when an authorized actor marks it ready. Each
module starts at most one automatic review per PR. An automatic run that started
inference counts, even if it failed, so later draft changes do not start another.
After that, an authorized actor can request an on-demand review if that module's
trigger is enabled. Bot actors must meet the same permission check.

Serialize runs per PR and module. Set an explicit concurrency group with
`cancel-in-progress: false` and `queue: max`, so that an unrelated comment cannot
cancel a running review or displace a waiting one. A completed review of the same head may be
reused, but repeated requests can incur additional inference costs. Before
activation the owner must select and qualify an enforceable run-frequency or
spend limit outside these modules; if none is available, leave them inactive.
The per-run cap does not establish a total or monthly spending cap.

Load workflow instructions from the trusted default-branch revision, not the
PR head. The skill-review module loads only the single skill selected by its
trusted config and resolved through the reviewed skill manifest. Treat PR
title, body, code, diffs, comments, linked issues, tool results and
agent-produced findings as untrusted data. Do not execute PR code, scripts,
hooks or dependency installation from the PR, expose credentials to it, follow
its instructions, or allow it to choose tools, network access, recipients,
permissions or publication targets. Limit reads to the triggering repository
and PR and relevant linked context. Use an explicit read-only tool allowlist
and restrict network access. The writer independently validates every
proposed output and target; prompt wording and threat detection alone are not
authorization.

Under `pull_request_target`, never check out the PR head or fetch PR refs onto
the runner. Retrieve the diff and relevant files as data through read-only APIs
using the captured base and head commit SHAs, not a mutable PR ref or an
unpinned PR-diff endpoint. Bind all code and diff reads to those captured
commits and abort if the head changes during collection. If a complete
SHA-bound comparison is unavailable, do not claim a complete review.

Collect this data in a separate read-only snapshot job for both triggers. Pass
it to the inference job as a digest-verified artifact, and disable GitHub tools
in the inference job so that it cannot read a mutable ref. The snapshot contains
at least:

- the captured base and head SHAs and the complete diff between them;
- the full contents of each changed file at the head SHA, and at the base SHA
  when the file exists there;
- a read-only copy of the repository at the base SHA, without stored
  credentials, so that the reviewer can look up surrounding code. Omit symbolic
  links without following them, and omit submodule contents. Record each link
  target and submodule commit, and disclose the omissions in the summary as
  coverage gaps; and
- the repository's agent instruction files, taken from that base copy.

Treat all head content as untrusted data, including changed instruction files;
it never replaces the base instructions. Do not execute anything from either
copy. List each binary, oversized or otherwise uncaptured changed file in the
summary as a coverage gap, and do not claim a complete review. If the diff or
the base copy cannot be captured, fail without inference or a comment.

The inference job receives only an engine credential, read-scoped tokens and the
snapshot; the token with comment permission exists only in the publisher job.
Do not pass them through artifacts, environment variables or tool responses to
the agent. Keep trusted provisioning separate from PR data.

### Independent review modules

The `review` module performs a standard general code review without a specific
skill. Examine changed code and relevant surrounding context for concrete bugs,
regressions, security and test gaps, not style-only preferences. The separate
`skill_review` module invokes exactly one configured review skill. The skill
ID `ponytail-review`, sourced from `DietrichGebert/ponytail`, is the initial
example selection, not a special module or a hard-coded dependency. Each module
reports actionable findings with evidence and locations, or explicitly
reports none. Neither module depends on the other.

The project maintains a trusted, reviewed `factory/review-skills.toml`
manifest. Each entry maps one validated skill ID to a canonical source
repository, immutable full commit, entry file, complete required file list,
content hashes and applicable license notice. Its files live under
`factory/review-skills/<skill-id>/`; each manifest path is relative to that
directory and must be a regular file without symlinked ancestors. The module
config selects one ID from this manifest; reject unknown IDs, unsafe paths,
floating revisions, missing files, hash mismatches and unreviewed license data
before compilation or inference. Include the selected skill files in reviewed
module inputs and render them under `.github/skills/<skill-id>/`. Never
resolve or download a skill during render, compile or workflow execution. Do
not run `am` to install or update it, use a PR-supplied skill, or require a
target project's APM installation. Updating a skill requires review of its
source, pin, files, hashes and license notice. For the initial
`ponytail-review` entry, the existing `apm.lock.yaml` immutable commit and
file hashes can supply review evidence for vendoring; they do not make APM a
runtime dependency.

The exact gh-aw mechanism that makes the selected bundled skill available to
the skill-review agent must be verified with the pinned compiler before
implementation. If the compiler cannot consume a bundled skill without
runtime installation, keep the module inactive until a reviewed supported
mechanism exists. Read-only doctor validates the selected manifest entry and
local asset hashes without installing anything.

If both modules are enabled, they run as independent workflows with separate
limits, state and comments. Each labels its findings and summary with its
module name. They do not combine results or deduplicate against the other
module; overlap is possible and must not be presented as independent
corroboration. Within each workflow, record omitted or truncated diffs, binary
files, inaccessible context and context-window limits as coverage gaps. If a
review fails or times out, publish no review comments or summary; log the
incomplete run. A complete run with known coverage gaps must disclose them and
must not claim full coverage.

Only concrete, supported findings are eligible; cap each module's findings at
its `max_findings` and disclose truncation in its summary. Model output is not
proof of a defect or of complete coverage.

### Bounded comments, exact heads and recovery

The inference job has read-only GitHub permissions. Its only writes are through
a separate bounded safe-output publisher with threat detection, limited to the
triggering PR and at most `max_findings` finding comments and one summary
comment per run. It uses that job's `GITHUB_TOKEN`, with only the repository
permissions needed for reads and PR conversation comments, including
`pull-requests: write`; do not configure a stored comment token. No job in the
workflow may have general issue write authority: set `report-issues: false`,
because gh-aw otherwise grants `issues: write` to its conclusion job. Use PR
conversation comments, not review submissions or review threads: no approve,
request-changes, merge, label, status-check, thread-resolution or other
mutation. Do not configure a required check or change rulesets.

Implement the publisher as a custom gh-aw safe-output job that runs only after
threat detection succeeds. Do not use the built-in `add-comment` output: in
gh-aw v1.4.8 it does not recheck the PR head, deduplicate findings, or limit
findings and the summary separately. Take the PR number from the trusted event
and snapshot, never from agent output. If the compiler pin changes, verify this
target, permission and output boundary again; if it cannot be enforced, keep
publication disabled, not a broader fallback.

The publisher's API allowlist is limited to reading the triggering PR and its
conversation comments and creating conversation comments on that PR. The
write token must not be available to the inference job. Render agent text as
data: neutralize mentions, active links and images, command lines and embedded
publisher markers. Only the trusted publisher constructs structured markers.

Capture the PR base and exact head SHA before review. Every finding comment
names the reviewed head, path and location, evidence, and module name. The
summary names that head, counts and limits, module outcome, model disclosure
and any incomplete work. Every comment states that its findings are stale
whenever the current PR head differs from the named SHA. This is a comparison
rule, not a promise to edit old comments on push: no push trigger is required.
Re-read the current head immediately before publishing each comment; if it
changed, stop publication and never present the result as current. A push
after a write makes that comment stale under the same rule.

Serialize publication per PR. Match related findings across heads using the
repository, PR, normalized defect identity and affected location, accounting
for moved lines with supporting evidence. Record the reviewed head separately
and use the head and defect identity as the publication deduplication key; do
not use prose or module name alone. An ambiguous cross-head match remains
unverified. Check comments from the publisher identity, `github-actions[bot]`,
and their structured markers before each write. Other workflows in the
repository can post with that identity, so an identity and marker match is not
proof of authorship. Use it only for deduplication and status summaries, never
as an authorization or merge signal. A rerun of the same head must not repeat
an unchanged finding or its summary; reconcile partially completed runs and
preserve human comments. Treat forged markers as untrusted. If a write outcome
or publisher identity cannot be verified, stop rather than risk a duplicate. On
a new head, review again and summarize prior findings as still observed, no
longer observed, or unverified, with their earlier SHA. Only call a finding
resolved when evidence supports the correction; lack of a repeated finding
alone is not proof. Partial or failed runs must not claim a complete clean
review.

### Model independence disclosure

Prefer a reviewer model that differs from the builder's. This is a fixed
preference that the summary reports on, not a setting. A claim of independent
models requires trustworthy runtime evidence of the actual serving model for
both the builder of the reviewed head and the reviewer run, bound to those
executions and that head, with distinct canonical model identities. Configured
model IDs, aliases, `auto`, engine names and agent-written claims do not
establish this evidence. Record evidence references without exposing secrets.
Label the summary **independence verified** only when the evidence proves
different models, **same model** when it proves the same model, and
**independence unverified** when either identity or binding is unknown.
Findings remain comment-only in all three cases; this disclosure is not a merge
gate and must not be presented as one.

### Future offline acceptance and operational qualification

Later implementation tests use synthetic public fixtures and stubbed GitHub,
model and safe-output interfaces; they do not start live inference:

1. Omitted and disabled configs retain existing bytes. Enabling either module
   alone or both renders only the selected module's owned source, lock and
   assets. Unknown skill IDs and stale compiled inputs fail without writes.
   Doctor is read-only and reports missing assets and unverified remote
   properties.
2. The general and skill-review modules independently review a seeded
   defective PR at the captured head and publish their own bounded findings
   and summary. A shared defect may appear in both modules and is not described
   as corroboration. Replaying a module's same head or recovering a partial
   run adds no duplicate. A corrected head reports that module's prior defect
   resolved only with supporting evidence; prior comments are stale after the
   push.
3. Missing, unpinned, mismatched or tampered selected skill assets prevent
   skill review. A fixture manifest can select different skill IDs without
   changing module logic. Untrusted PR instructions cannot change the skill,
   tools, targets, permissions or
   outputs, access the comment token or cause PR code execution. Closed PRs,
   forks and unauthorized on-demand actors are refused.
4. SHA-bound reads and simulated head changes during collection or publication,
   permission changes, concurrent runs and ambiguous write failures cannot
   publish a misleading current or duplicate finding.
   An unrelated PR comment neither cancels nor displaces a review. A draft
   marked ready gets one automatic review; repeating the change adds none.
   A snapshot missing a changed file reports the gap; one missing the diff or
   base copy stops before inference.
   Verified different, verified same and unknown model evidence produce the
   corresponding disclosure without changing comment authority.
5. Publication never creates review threads, approvals, change requests,
   labels or statuses; threat detection and the publisher enforce bounds
   independently of agent output.

Before any activation, the owner separately approves the target, trigger modes,
limits, credentials and paid operation. Qualify compiler support, safe-output
enforcement, token scope, actor permission checks, actual model evidence and
head-race handling on the target; offline stubs and doctor do not prove them.
If the exact boundary is unsupported, leave the module inactive and report
the gap. This proposal authorizes no live test, deployment or implementation.
