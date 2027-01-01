# Bootstrap operations

This source revision requires acme settings under `[acme]`, as specified in
[spec 0019](specs/0019-namespaced-factory-config.md). Historical acceptance
records below retain their original config paths and release evidence.
Use the [current config guidance](../README.md#shared-factory-configuration)
for reviewed migration; release and target adoption remain separate approvals.

## What is installed

Acme uses its own [factory config](../factory/factory.toml). The
[ownership record](../factory/managed-files.json) lists the files managed by
`sync`. Keep project inputs such as `AGENTS.md`, `mise.toml`, `.changie.yaml`
and `.changes/` under project control. Use read-only `doctor` for this config:
`doctor --fix` does not support the release modules.

The `main` ruleset requires a PR, the GitHub Actions `CI` check and resolved
review threads. Branches do not have to be up to date before merging.
It has zero required approvals and no
bypass actors. Auto-merge is off. A human reviews and merges.
The extra-approval rule for unattributed Copilot changes is explicitly off:
GitHub enables it by default, which can require an approval even in solo mode.

Intake accepts admin-triggered issue opens during bootstrap. Its only writes
are label and comment outputs. It cannot apply `ready-for-agent`.
It checks issue detail and linked default-branch specs before proposing
`needs-spec`. Explicit spec PR links need verified merge and changed-file
evidence. Pending implementation dependencies alone are not specification gaps.
Unavailable evidence is reported as unverified. Existing labels remain unchanged.
Offline fixtures check prompt requirements and authority bounds, not model compliance.

### Releasing Acme

**Before merging the workflows**, the owner must approve release preparation.
`Release intent` runs on pushes to `main` and manual runs on `main`, even
when automatic handoff is off. Install a GitHub App for this repository with write
access to Contents and Pull requests. Provide `RELEASE_APP_ID` and
`RELEASE_APP_PRIVATE_KEY` as repository Actions secrets. Doctor checks the
names, not the installation or permissions. Keep `release/next` reserved for
this App.

The factory pins Acme v0.17.0 and delegates
packaging and publication to project-owned `dist-workspace.toml` and
cargo-dist-generated `.github/workflows/release.yml`. The approved ownership
handoff removes only `dist-workspace.toml` from Acme's managed inventory;
`factory/external-files.json` records cargo-dist inputs and generated output.
The factory sets `macos_builder = "zigbuild"`, so Linux runners cross-build the macOS
archives. A PR runs only those builds and publishes nothing.
Selecting the `cargo_dist` release module enables Acme dispatch. It does not
control direct manual cargo-dist releases. Publication targets GitHub only:
`Cargo.toml` retains `publish = false`, and no crates.io or tap publisher is
selected. Acme manages the handoff, integration-check and status workflows
and their helper. These changes take effect after human merge. See
[setup and migration](adoption.md#publish-github-releases).

**Before publishing**, the owner must provide the `release` label in GitHub.
The selected cargo-dist integration contributes it to the combined label fixture, but sync
does not provision remote labels. Verify squash-only merges, required `CI`, no
ruleset bypasses and no competing publisher. Both current config and the
approved release merge must select the release module. Disabling it blocks new
Acme dispatch, not direct cargo-dist releases or runs already dispatched.

1. Review the App's `release/next` PR into `main`. Check that the new
   `CHANGELOG.md` section matches the increased root `package.version`
   without the `v` prefix and review the `cargo update --workspace` changes
   in `Cargo.lock`. The generated workflow uses the pinned Acme
   `prepare-release` command to validate and record `factory/external-files.json`
   before it updates the release PR. Normal version and root-package lockfile
   bumps need no manual sync. Other packaging or dependency changes still
   require reviewed ordinary sync. Keep `publish = false`.
2. Confirm `release` and successful `CI` on the final PR head. The new generated
   Changie workflow applies the selected publisher's label; PRs prepared by
   older assets may still need it applied by hand. Have a human squash-merge it.
3. On PR close, Acme checks eligibility and dispatches cargo-dist at the exact
   approved merge via a unique candidate branch. Cargo-dist owns builds, tag,
   downloads and optional tap publication. Do not pre-create the version tag,
   retarget candidate branches or backfill `v0.8.0`.
4. Inspect the linked cargo-dist run and Acme status/download results.
   Post-release checks are not publication gates. GitHub success and tap
   failure can coexist. Re-observe with Acme status without republishing;
   inspect partial or ambiguous publication before any publishing rerun.

### Upgrading Acme's factory

Adopt a release in a separate change. Install the published binary with mise's
GitHub backend:

```sh
mise install github:tylerbutler/acme@0.12.0
ACME="$(mise which acme --tool github:tylerbutler/acme@0.12.0)"
"$ACME" --version
```

If building from source instead, use a clean checkout of the verified release
tag, not a later `main` at the same package version. For `v0.12.0`, check that
`git rev-parse 'v0.12.0^{commit}'` and `git rev-parse HEAD` both print
`8b7641857a4f42713bf954ab53d86d403698f179`. Run
`cargo build --locked --release --bin acme` and set `ACME` to that binary's
absolute path. Update `acme.version` in the adoption checkout.

From the adoption checkout, use the [compiler prerequisites](../README.md#agent-workflow-compilation)
and fresh directories outside the repository:

```sh
review=$(cd "$(mktemp -d)" && pwd -P)
preview=$(cd "$(mktemp -d)" && pwd -P)
"$ACME" compile --output "$review"
"$ACME" render --compiled-inputs "$review" --output "$preview"
"$ACME" sync --check --compiled-inputs "$review"
```

Compare the preview with the checkout, including hidden paths. The first
check exits nonzero for planned changes. Stop on unexpected drift or a
preflight error. After approval, run:

```sh
"$ACME" sync --compiled-inputs "$review"
"$ACME" sync --compiled-inputs "$review"
"$ACME" sync --check --compiled-inputs "$review"
"$ACME" doctor --compiled-inputs "$review"
just check
```

Expect a no-op second sync and a clean check. Resolve doctor failures before
activation. Never edit generated workflows, the helper or ownership hashes
by hand. Change project-owned cargo-dist inputs when needed, then regenerate
and refresh the external snapshot through sync.

### v0.12.0 factory upgrade

The owner approved the separate [adoption task](https://github.com/tylerbutler/acme/issues/350)
after [#349](https://github.com/tylerbutler/acme/pull/349) merged and
[v0.12.0](https://github.com/tylerbutler/acme/releases/tag/v0.12.0) was published.
The upgrade was prepared from the release commit above with the published
Linux binary installed through mise's GitHub backend. Its SHA-256 was
`e60693c85c832cf932575b6fcdf60fd65bf0ac042355300b33ee2366810d389d`;
it matched the binary in the checksum-verified release archive.

The approved config explicitly preserves issue forms and disabled blank issues
under the released resource contract. Compilation used gh-aw v1.4.8 and
actionlint 1.7.12. Agent sources, compiled workflows, forms and chooser bytes
were unchanged. The preview added `.github/acme/prepare-release.py`, updated CI
and release intent to use it, and reordered labels without changing definitions.
Normal sync updated ownership, including the `factory` owner for labels and the
chooser. The second sync was a no-op and `sync --check` was clean. Cargo-dist
inputs, outputs and the external snapshot were unchanged.

Read-only doctor reported 112 passing checks, seven `UNVERIFIED` checks and
three deferred checks, with no failures. It did not prove hosted release-intent
execution, authored Changie behavior, token scopes or publication assurance.
No workflow rerun, remote repair or activation change was performed. Human
merge is required to install this prepared upgrade on the default branch.

### v0.10.3 factory upgrade

The [handoff](https://github.com/tylerbutler/acme/actions/runs/51266914935)
still used the v0.10.2 helper and failed the squash-only check. The owner
authorized an annotated source tag at the [#328](https://github.com/tylerbutler/acme/pull/328)
merge. This recovery did not dispatch cargo-dist or publish downloads.

The [adoption](https://github.com/tylerbutler/acme/issues/329) used the
locked build above with Rust 1.88.0. The local binary's SHA-256 was
`1fcf8c15a3a7e7b2dcfeca340bd055ea21cc7f328a5e25e673e5493f394174c1`.
Only two managed outputs changed: the release helper and the Acme version
in `release-intent.yml`. Cargo-dist remains at 0.34.0.

The public REST response omitted all three merge settings. The installed
[helper](https://github.com/tylerbutler/acme/pull/327) used GraphQL with
local `gh` authentication to verify the same repository and its squash-only
policy. This does not prove that the hosted `GITHUB_TOKEN` can read those
settings.

### v0.10.2 factory upgrade

After the [handoff failed](https://github.com/tylerbutler/acme/actions/runs/51259251460)
at the repository merge-policy check, the owner authorized a source tag at
the [#323](https://github.com/tylerbutler/acme/pull/323) merge,
`45be6b90a98f022743030328fc8b2525d7540b79`. The annotated tag does not
establish publication of GitHub release downloads.

The [adoption](https://github.com/tylerbutler/acme/issues/324) used Rust 1.88.0
and the locked build above. The local binary's SHA-256 was
`24f2a979b43d69fe519106d26a637640eb04e38767cfbb70cb049630c47b99cb`.
The gh-aw v1.4.8 and actionlint 1.7.12 review retained the installed agent
sources and locks. The new CI workflow checks release snapshot freshness.

Cargo-dist 0.34.0 regenerated the publisher with only the installer URL
changed. Its non-publishing plan selects `macos-15` for Apple Silicon and
keeps the other four runners. Sync updated both native pins and the external
snapshot. The [handoff policy fix](https://github.com/tylerbutler/acme/issues/325)
is separate from this adoption.

### v0.10.0 factory upgrade

The owner authorized source-tag recovery after the
[v0.10.0 handoff startup failure](https://github.com/tylerbutler/acme/actions/runs/51195826099).
The annotated `v0.10.0` tag points to the exact human-merged
[#312](https://github.com/tylerbutler/acme/pull/312) revision
`9cc39672389a0d71a76c32c1f2f6b913deb8a170`. The tag was
pushed before building. This recovery did not dispatch cargo-dist publication
or create GitHub release downloads.

The separate adoption in [#313](https://github.com/tylerbutler/acme/issues/313)
uses an optimized binary built from that clean tag with Rust 1.88.0 and
`cargo build --locked --release --bin acme`. Its local SHA-256 is
`c47d8e2213b1f30e2e92b0093f74d90f72f45c65415c11b7374d5a2121af2fd8`.
Agent sources were compiled with gh-aw v1.4.8 and actionlint 1.7.12; their
installed source and lock bytes did not change.

Ordinary sync applies the released handoff fix and exact Changie checks,
updates the managed record to format 2, and claims four existing native
settings. Cargo-dist remains 0.32.0, Changie remains 1.27.0, and
`dispatch-releases` remains true. Sync adds ownership comments and refreshes
the external snapshot for the changed cargo-dist config bytes. It does not
change the generated publisher, stage enablement, budgets or repository
settings. A second sync and `sync --check` are clean.

Read-only doctor passes 112 checks while retaining seven `UNVERIFIED` and
three `DEFERRED` reports. Those reports do not establish hosted handoff,
publication, token permissions, authored release-intent semantics or absence
of other writers. The adoption PR records the remaining validation evidence;
local checks and a source tag do not prove GitHub artifact publication.

### Build authorization and installed routes

Follow [AGENTS.md](../AGENTS.md#build-authorization). Verify task coverage,
resolve design decisions and confirm prerequisite implementation merges and
required manual acceptance before dispatch. Do not start historical pending
work or infer authorization from a roadmap or research document.
Human merge of a spec or spec amendment authorizes the bounded tasks that it
defines, within the coverage in [merged specs](../AGENTS.md#merged-specs).
Specs must not disclaim that authorization. Any agent may then start a covered `task` issue through the
[merged-spec route](../AGENTS.md#build-routes).
The owner may also explicitly approve a concrete existing-spec amendment and
its bounded implementation through the direct route described below. That
accepted amendment need not merge separately before implementation.

Full GitHub PR merge-metadata and prerequisite verification runs at
[dispatch time](../AGENTS.md#dispatch-time-verification), performed by
Build-cloud and `scripts/check-build-approval.py`, the assigning agent, or the
owner. For the assigned issue itself, a Build-cloud `ready-for-agent` dispatch,
an owner direct assignment or a merged-spec route assignment establishes build
authorization; the builder
runs only the local [builder-time checks](../AGENTS.md#builder-time-checks) on
the checkout and visible issue/PR context rather than blocking because PR merge
metadata cannot be queried from the builder sandbox. Additional or out-of-scope
tasks still require their own dispatch-time verification and authorization.

Keep human code merge and separate owner consent for release publication,
credential provisioning, live target operations and automation activation.
Automatic dispatch under specs 0010/0011 is retired. [Spec 0031](specs/0031-intake-validated-bug-assignment.md)
proposes a separate opt-in job for new bugs from verified repository admins.
Projects would enable that job with a separate switch.

Build-cloud checks both the original actor and the rerun actor against the
repository owner. Only the `ready-for-agent` label can trigger this workflow's
assignment. The owner can also direct an agent to assign a specific task
or assign Copilot directly. Follow [Build routes](../AGENTS.md#build-routes)
for owner approval and agent assignment checks. Direct assignment skips the
workflow approval job and credit cap. Do not impersonate
the owner or bypass workflow checks.

Before inference, a read-only approval job checks that linked specs exist on
the default branch. When an issue identifies a `Spec PR`, the check uses the
pull-request API's `merged` field, verifies its base repository and branch, and
confirms that it changes a linked spec. An issue API's `closed` state does not
prove whether a PR merged. Missing or unreadable evidence blocks the build
and appears in the approval job summary. Main-only spec links remain supported
for the existing owner-ready path; this is not automatic coordinator approval.
Identify a spec PR with `Spec PR: https://github.com/OWNER/REPO/pull/NUMBER`
or a Markdown link whose label starts with `Spec PR:`. The `Merged`, `Approved`
and `Proposed` prefixes are also supported. Ordinary prose and unrelated PR
links are not approval declarations.

### Check an issue before assignment

Routine bounded bugs do not require a separate spec. When linking a spec,
put a full spec file URL in the issue body. A code-formatted path, a shorthand
PR number, a link in a comment or a link only in the spec PR body does not
satisfy the checker. For example:

```markdown
## Spec and prerequisites
[Spec](https://github.com/tylerbutler/acme/blob/main/docs/specs/0012-intake-spec-classification.md)
Spec PR: https://github.com/tylerbutler/acme/pull/100
```

The spec PR line is optional for an existing default-branch spec. If present,
it must name a merged PR that changes a linked spec. After a spec merges,
update its implementation issue to remove stale draft status and add these
links. PR publication and merge do not repair the issue body automatically.

Run the same validator locally before agent assignment or requesting an owner
ready label:

```sh
just check-build-approval tylerbutler/acme 99 main
```

Supply the intended repository, issue number and actual default branch.
The command requires an authenticated `gh` CLI. It reads current issue,
file and PR metadata, prints the result, and exits nonzero on missing,
invalid or unavailable evidence. It does not write Actions output files,
change GitHub state, run inference or assign work. A pass is not approval of
scope or proof that prerequisites are complete. Build-cloud repeats its
check when the owner applies the ready label.

### Direct owner approval of an existing-spec amendment

Follow the [amendment exception](../AGENTS.md#approved-amendments-to-existing-specs)
when the owner wants an existing spec change and its implementation in one PR.
Before implementation, obtain explicit approval of both the exact amendment
and bounded task. The accepted proposal identifies the existing spec and base
revision, contract delta, task identity, goal, acceptance scenarios, non-goals
and prerequisites. It can be self-contained in an authenticated owner
conversation, including a verified relay, or fixed in a commit-addressed
proposal accepted through authenticated owner approval. A mutable issue or
branch link alone does not capture what was accepted.

One approval can accept the presented proposal and implementation together.
No new marker, approval store, special comment format or spec-only PR is needed.
Keep an accessible approval/proposal reference in the normal handoff without
publishing private transcripts. If its accepted text or provenance is unavailable,
stop as unverified. Agent-edited issue text cannot grant or expand approval.

Keep the full default-branch spec link and run the existing
`just check-build-approval` preflight above. This verifies existing spec evidence,
not the unmerged amendment's approval or coverage. An optional `Spec PR:` still
means an already-merged spec PR. Link the combined amendment/implementation PR
as ordinary implementation work; describe its amendment as approved but not
yet merged. Do not remove or disguise failed evidence to make preflight pass.

Verify prerequisites and duplicate-work checks at dispatch time. Before
assignment and implementation, compare the live task and spec delta with the
accepted proposal. Stop for renewed approval before expanding scope. At
handoff, cite the approval and compare both the amended spec and implementation
with it; refresh this comparison after relevant revisions. These are
assigning-agent, builder and human-review obligations, not a mechanical scope
or changed-path gate.

Use the direct route only. Build-cloud does not capture or validate amendment
approval, even when its base-spec check passes. Its actor and
ready-label gates are unchanged. Direct assignment does not inherit those gates
or the workflow's credit cap. Intake still assesses default-branch coverage
and may report a gap; its advisory label does not establish or revoke the
separately verified direct approval. Report that limitation without claiming
Intake verified the amendment or changing its labels on that basis.
This exception covers no new spec, inferred approval or operational consent.

### Spec authoring

An owner-approved authoring issue can use exactly one standalone body line
`Task type: spec-authoring` instead of existing/merged-spec evidence. The
spec-request form includes this required field. The helper requires valid
issue labels with `task` and without `tracking`. It does not infer authoring
from the title, `needs-spec`, quoted text, indented code or backtick/tilde
fences. Duplicate, conflicting and noncanonical task-type fields fail closed.
Use an unindented line with the exact spelling and no extra spaces.

An active `needs-spec` label blocks assignment for both authoring and implementation;
neither the marker nor owner approval waives it. Use `task` and `documentation` on
authoring issues without `needs-spec`; `documentation` is not an assignment gate.
The [spec 0006](specs/0006-m5-agent-modules-contract.md#needs-spec-hard-assignment-block)
and [spec 0022](specs/0022-spec-implementation-issue-lifecycle.md#needs-spec-hard-assignment-block)
amendments define this policy. The released helper and current bundled sources still
accept marked authoring with the label, so verify its absence separately.
#539 changes bundled sources; installed assets change only through a separate
released-version upgrade. The source implementation issue retains `needs-spec`
and its native blocker link under the existing lifecycle.

The prospective spec URL is optional and its file need not exist. An explicit
`Spec PR:` is rejected on this path; move implementation evidence to a separate
implementation task. Preflight and Actions evidence identify
`task_type: spec-authoring` and `scope: spec-authoring` in the bundled helper,
without claiming a spec was merged. The installed helper still reports
`scope: documentation-only` until a released-version upgrade. The workflow
passes that evidence into builder instructions, so removing the live marker
cannot broaden an authoring approval.

This permits spec documentation, directly related documentation, the behavioral
tests listed by the spec and their ordinary unprivileged PR CI integration.
It does not permit other product code, automation activation or ruleset changes.
The installed workflow retains its narrower prompt until a released-version
upgrade. The bundled workflow and builder prompts carry the updated restriction;
no mechanical changed-path policy is added.
It does not grant
implementation approval. Owner approval, the ready-label workflow route,
actor gates, prerequisites and all other boundaries still apply.
Unmarked tasks keep their existing spec checks and role convention.

### Enforcement gaps and follow-up

The dispatch/builder split and exceptions above do not expand installed enforcement. These limits still apply:

| Asset | Current limit and follow-up |
| --- | --- |
| `.github/workflows/build-cloud.md`, its compiled lock and `modules/build-cloud/assets/build-cloud.md` | Owner actor/rerun checks and a required ready label still gate assignment. Spec-merge dispatch or amendment validation would need a separate scoped workflow change and publication/activation approval; the amendment exception uses the direct route only. Do not remove or bypass the installed checks. |
| `scripts/check-build-approval.py` and its bundled copy under `modules/build-cloud/assets/` | The helper checks spec file presence and optional spec-PR merge/base/file metadata, or marked authoring eligibility. The bundled copy also rejects a `blocked` label, an assignee, open "blocked by" issues, blockers that GitHub reports but does not list, and open linked pull requests that close the issue. The installed copy gains these checks only through a later released-version upgrade. Neither copy checks owner approval, the human merger, implementation readiness, linked task coverage, manual evidence, unlinked pull requests or prerequisites named only in text. The assigning agent must verify those conditions; a helper pass alone is insufficient. |
| `src/render/agent_sources.rs` | Agent-source validation requires the `owner-ready-for-agent` spec gate. The renderer has no switch for automatic bug assignment. |
| `.github/workflows/intake.md` and `modules/intake/assets/intake.md` | The prompt still describes owner-only build approval. Intake remains triage-only; aligning authored and rendered prompts requires a separate workflow change and recompilation, not new assignment authority for Intake. |

The retired declaration/receipt machinery in specs 0010/0011 is not a
prerequisite for assignment at the owner's explicit direction.

[Proposed spec 0022](specs/0022-spec-implementation-issue-lifecycle.md) separates
spec-authoring issues from implementation issues and defines a duplicate-safe
creation handoff. No such handoff is installed. The proposal does not dispatch
work, migrate existing issues or repair the enforcement gaps above.

### Continuous operation

The owner approved leaving both agent workflows enabled with live safe outputs. Intake handles admin-opened issues.
Build-cloud still requires the owner to add `ready-for-agent`.
Since v0.14.0, the workflows do not read the `ACME_AGENT_WORKFLOWS_ENABLED` and
`ACME_CLOUD_ASSIGNMENT_ENABLED` variables. To stop a stage, disable its workflow.
`max-ai-credits: 5000` caps each main agent run. The pinned firewall rejects the
negative no-cap value before inference, so this limit must be positive.
`max-daily-ai-credits: -1` keeps the daily cap off.
Threat detection keeps its separate compiler-default credit limit.

## Recompile workflow fixtures

Install the pinned compiler and actionlint, then run:

```sh
gh extension install github/gh-aw --pin v1.4.8
just workflows
```

Review the `.lock.yml` diffs and commit them with their Markdown sources.
Do not edit lock files by hand. See the upstream
[gh-aw docs](https://github.github.com/gh-aw/) for the current authentication
requirements. The compiler pins the generated action references.

## Initial bootstrap settings

After the initial push, authenticate `gh` as the repository owner and run:

```sh
just bootstrap-github
```

This applies labels and the main ruleset, restricts the default Actions token
to read access, disables auto-merge and disables both agent workflows.
It creates a missing ruleset or updates the existing one by name. Re-running
it intentionally turns the agent workflows and enablement variables off again.
Use the continuous-operation commands below to restore the approved operating
state afterward.

`.github/labels.yml` is JSON-compatible YAML so the temporary Python tool needs
no YAML dependency. Use explicit doctor repairs for supported setting drift.
Do not run the bootstrap tool as a repair: it disables live workflows and gates.

## Doctor repairs

On 2026-12-29 the owner dropped the live M2 exit check. No live `doctor --fix` repair
was recorded for this repository, and `--fix` does not support its release modules.
Tests cover repairs with fake remote state only. A live repair in any repository needs
the owner's explicit approval.

Doctor validates a complete plan before any writes. It blocks conflicting
checkout identity, missing admin access, unreadable state and duplicate managed
rulesets. It repairs only managed labels, the named `main` ruleset, documented
repository settings and Actions defaults. It never writes local source files.
Inherited rulesets require action by their owner.

After writes, doctor reads fresh state and runs the same checks. It stops on the
first write failure and reports partial application. An API error can occur
after a change took effect. There is no transaction or rollback. Review the
fresh report before approving a retry; remaining drift or unreadable state
still exits unsuccessfully.

Do not change secrets, workflow enablement, variable gates, staging, budgets,
assignments or issue state as part of a repair. Never invoke
`just bootstrap-github` from doctor or as a repair.

## Credentials and explicit owner actions

The repository secret `GH_PAT` supplies both authentication paths:

- `engine.env.COPILOT_GITHUB_TOKEN` maps to `secrets.GH_PAT` in both workflows.
- `safe-outputs.assign-to-agent.github-token` references `secrets.GH_PAT`.

No duplicate `COPILOT_GITHUB_TOKEN` or `GH_AW_AGENT_TOKEN` secrets are needed.
Do not put the token in workflow-level environment variables. Do not read or
print its value, reuse the operator's local `gh` credential, or paste it into
an issue. To replace it, use the hidden prompt:

```sh
gh secret set GH_PAT --repo tylerbutler/acme
```

The shared fine-grained PAT must have resource owner `tylerbutler`, repository
access limited to `acme`, and both permission sets:

- Repository permissions: Metadata read; Actions, Contents, Issues and Pull
  requests read and write.
- Account permissions: Copilot Requests read.

Its owner must have Copilot access, and the repository must allow cloud-agent
assignment. Inference and live assignment passed in the M0 test recorded below.
Never add token values to the config or to version control.

The owner approved continuous paid operation of Intake and Build-cloud.
This does not authorize auto-merge or enable any deferred module.

### Continuous operation

Authenticate `gh` as the repository owner and enable the approved stages:

```sh
gh workflow enable intake.lock.yml --repo tylerbutler/acme
gh workflow enable build-cloud.lock.yml --repo tylerbutler/acme
```

Leave these settings on between normal runs. Intake can apply its allowed
labels and one comment, but never `ready-for-agent`. The owner must still add
that label to approve each specified build. All PRs need human review and merge.
Enabling workflows does not replay old issue events.

### Verify the live loop

1. Merge the reviewed live-workflow changes before testing live writes.
2. Choose a small issue with a goal, acceptance scenarios, non-goals and an
   approved spec link.
3. Have the owner remove and reapply `ready-for-agent` on that issue to create
   a new label event.
4. Verify the actual Copilot assignment, one draft PR, green required CI, and a
   human review and merge. Leave the approved workflows and variables enabled.

A staged preview alone does not verify live assignment permissions. Set
`bootstrap.live_loop_verified=true` only after the live loop passes.

### Retry an unfinished build

Closing a builder PR does not remove Copilot from its issue. The assignment
handler skips issues that already have Copilot assigned. A successful workflow
can also report a no-op instead of starting a builder; inspect its outputs.

For a same-issue retry, the owner must first confirm that no builder or open
implementation PR remains active. Close the old PR without merge, remove
Copilot from the issue, then remove and reapply `ready-for-agent`. Reopening
the old PR or rerunning the workflow does not clear the existing assignment.
Approval failures must be resolved before retrying; do not bypass the gate.

To remove Copilot, use the GraphQL API. Copilot is the bot `copilot-swe-agent`.
`gh issue edit --remove-assignee Copilot` and the REST assignees API report
success but do not remove it. First, get the issue ID and the bot ID:

```sh
gh api graphql -F number=ISSUE_NUMBER -f query='query($number: Int!) {
  repository(owner: "tylerbutler", name: "acme") {
    issue(number: $number) {
      id
      assignedActors(first: 20) { nodes { ... on Bot { id login } ... on User { login } } }
    }
  }
}'
```

Then remove the bot. The output must not list `copilot-swe-agent`:

```sh
gh api graphql -f issue=ISSUE_ID -f bot=BOT_ID -f query='mutation($issue: ID!, $bot: ID!) {
  removeAssigneesFromAssignable(input: {assignableId: $issue, assigneeIds: [$bot]}) {
    assignable { ... on Issue { assignedActors(first: 20) { nodes { ... on Bot { login } ... on User { login } } } } }
  }
}'
```

When scope needs a split, keep the parent as a tracker and create
bounded child issues with their own goal, acceptance scenarios, non-goals and
any applicable spec links. Verify build authorization (an owner trigger or a
covering merged spec), spec requirements and prerequisites for each child. Scope expansion requires explicit owner
approval before implementation; parent approval does not transfer. The owner-only
ready-label workflow remains available under its unchanged rules.

### Factory-value evidence

Use acme's normal approved work to test factory value. Add observations to
the existing acceptance record or linked issue/PR comments; do not create a
separate metrics system. Link the issue, workflow runs, resulting PR and
relevant config version or revision.

For the [PR review pilot](specs/0017-pr-review-handoff.md), use the
[pilot observation and decision format](superpowers/plans/2026-11-24-pr-review-pilot.md#observe-normal-work).

For each observed path, record:

- Owner interventions and active effort, separate from elapsed time and waits.
- Repeated explanations, manual configuration edits and failed handoffs.
- Whether the PR met its acceptance scenarios and what rework was required.
- Benefits or added work compared with direct owner assignment, when comparable
  evidence exists; otherwise, mark the comparison unavailable.

Record failures and unknowns as well as successful paths. Do not infer measured
savings from a completed loop, generated files or an unavailable comparison.
Before preset expansion implementation, record the owner's review of benefits,
significant unresolved friction and the next improvement. Missing evidence
leaves the review incomplete.

This records evidence, not approval. Normal work remains subject to its existing
approvals; new test events, repositories, activation changes and paid acceptance
runs still need separate owner approval. Historical acceptance results and
exceptions remain unchanged. Sample projects test installation and portability,
not factory value.

#### Stalled-builder candidates

Record confirmed attempts in the
[stalled-builder tracker](https://github.com/tylerbutler/acme/issues/513) as
linked factory-value evidence, not a separate metrics system. Follow the
[incomplete-builder handoff guidance](../AGENTS.md#incomplete-builder-handoff).
The [PR #496 incident](https://github.com/tylerbutler/acme/issues/513#issuecomment-8277954143)
separates its original spec conflict from the later recovery gap.

With an authenticated GitHub CLI, this read-only query lists open draft PRs
whose current diff has zero changed files:

```sh
gh pr list --repo tylerbutler/acme --state open --draft --limit 100 \
  --json number,title,url,author,createdAt,updatedAt,changedFiles,headRefOid \
  --jq '.[] | select(.changedFiles == 0)'
```

These are candidates, not confirmed stalls. A new or active builder can have
an empty draft, and a justified stop is not automatically a builder error.
Zero changed files describes the current diff against the base, not the work
attempted or retained elsewhere. PR timestamps do not measure execution time
or active effort. The query covers at most 100 open drafts; increase the limit
or use date-bounded `--search` queries for larger sets. It misses closed PRs,
partial implementations and attempts without a PR, including closed PR #496.
Include those attempts when independently observed.

Before recording a candidate:

1. Confirm the builder attempt from the source issue, assignment and available
   public run or session evidence; the PR author alone is not enough. Inspect
   the current revision, diff, commits, comments and execution status. An empty
   draft or successful workflow alone does not establish stopped execution or
   successful delivery.
2. Compare expected delivery with the observed result and retained work.
   Verify the stated blocker against the applicable spec and owner decisions.
   Separate the original stop from later recovery actions and gaps; mark
   unsupported causes unknown and unverified recovery results explicitly.
3. Check tracker comments for the same attempt. Add one incident using the
   tracker format, or update its existing comment with new evidence. Record
   owner interventions separately from waits and state the condition for a
   retry. Do not publish private transcripts, credentials or restricted logs.

Candidate review and incident reporting do not authorize assignment, retries
or workflow activation. Follow the unchanged
[retry procedure](#retry-an-unfinished-build) for any owner-approved retry.
Do not change installed managed assets or restart
[#482](https://github.com/tylerbutler/acme/issues/482) as part of this reporting.

#### PR review pilot: first checkpoint

On 2026-12-13, the owner reviewed the first three pilot PRs. All three used the
label route: `ready-for-agent`, Build-cloud and Copilot.

| Issue/PR | Change | Owner minutes | Clarification rounds | Missed criteria | Result | Observation |
| --- | --- | --- | --- | --- | --- | --- |
| #142/#143 | Production fix: macOS `TMPDIR` | 10 | 0 | 0 | Accepted | [#143](https://github.com/tylerbutler/acme/pull/143#issuecomment-7681734581) |
| #144/#147 | gh-aw `v1.4.8` compiler upgrade | 10 | 0 | 0 | Accepted | [#147](https://github.com/tylerbutler/acme/pull/147#issuecomment-7681734805) |
| #149/#152 | Documentation | 2 | 0 | 0 | Accepted | [#152](https://github.com/tylerbutler/acme/pull/152#issuecomment-7682088786) |

**Decision: keep** the manual practice. Example: in #147, the handoff put the
blocking permission decision first and marked the affected scenario as blocked,
not met.

**Savings: inconclusive.** No comparable direct-assignment PR has measured owner
minutes, so there is no baseline. Do not claim time savings from this checkpoint.

Limits of this evidence:

- For #143 and #147, an assistant in the owner's session did most of the
  verification: compiler proofs, the permission comparison and macOS runs.
  Owner minutes do not include that work.
- The three changes differ in size and risk. They are not comparable to each
  other.
- No handoff linked a run or gave the exact command for its claims, although
  `AGENTS.md` requires this. This is builder compliance, not a wording problem,
  so the practice is not revised.
- The first Build-cloud run for #149 did not assign Copilot because of an
  `AGENTS.md` conflict (#150, fixed in #151). This is factory friction, not
  review time.

On 2026-12-29 the owner dropped the planned baseline measurement. Savings stay
unproven, and the decision to keep the practice stands. The CLI stays unchanged.

### Verified M0 loop

The owner-approved live build loop passed on 2026-10-26:

| Gate | Evidence |
| --- | --- |
| Approved issue | [tylerbutler/acme#11](https://github.com/tylerbutler/acme/issues/11), now closed |
| Live assignment | [Build cloud run](https://github.com/tylerbutler/acme/actions/runs/40282626400), all six jobs passed |
| Copilot builder | [Cloud agent run](https://github.com/tylerbutler/acme/actions/runs/40282969821), passed |
| Draft PR | [tylerbutler/acme#13](https://github.com/tylerbutler/acme/pull/13), only `CONTRIBUTING.md` changed |
| Required CI | [CI run](https://github.com/tylerbutler/acme/actions/runs/40283093471), passed on the PR head |
| Human merge | Owner merged [05ac0f0](https://github.com/tylerbutler/acme/commit/05ac0f08291e3f00f717c8e825e2eb7904e90df3) |

This verifies the live assignment, builder, CI and human-merge path.
`modules.build_cloud.token_verified` and `bootstrap.live_loop_verified` are
`true`. Both workflows and their enablement variables remain on.

### Stop new runs or restore preview mode

Set both enablement variables to `false` to stop future activation, and disable
the workflows if needed. This does not cancel a running workflow or a separate
builder that was already assigned.

Both workflows are live. A staged preview first needs a reviewed and merged
change that sets `safe-outputs.staged: true` for the relevant workflow, updates
its `staged` value in `factory/factory.toml` and recompiles the lock file.
Do not enable a live workflow expecting a preview. Staged runs still use AI
credits.

## Deferred safeguards and exceptions

- No monthly or daily budget; each main agent run has a 5000-AI-credit cap.
- Live Intake label/comment writes were not exercised in this build loop.
  [Staged Intake](https://github.com/tylerbutler/acme/actions/runs/40277232574)
  passed separately.
- The live config still uses bootstrap mode. Its `target_version` is a build
  target, not an enforced install pin.
- No automated review. Copilot will run review with a different model from build.
- No enforceable agent-author/path gate yet. CODEOWNERS and risk paths document
  the policy; they do not enforce it. M2 must add the policy check.
- No hard cloud-agent runtime limit yet. The 59-minute scope is an instruction,
  not a platform-enforced timeout.
- No holdout, build-local, release, ops, merge queue or second template repo.

## Owner-only stage0 adoption

Only the owner may build and tag stage0, approve the non-bootstrap pin, and
adopt the live factory. Agents must not publish releases or change the live
bootstrap flag. A tag alone does not prove adoption.

1. Select a reviewed, human-merged revision. Use the pinned Rust toolchain.
   Run `just check`, then build the binary by hand:

   ```sh
   cargo build --locked --release --bin acme
   ```

   Record the source revision, `Cargo.toml` package version, toolchain and build
   result. Preserve the resulting binary outside the build directory.
2. Verify that the package version is the intended concrete version. The owner
   publishes the corresponding `v<target_version>` tag on that exact revision.
   If the tag already exists, verify its revision; never move it to newer code.
   Changes after stage0 require a new version and tag. There is no release
   automation, self-update or automatic download.
3. Install that exact binary explicitly. In a reviewed config change, set
   `[acme.toolchain.acme]` to `bootstrap = false` and set `target_version` to its
   package version, without `v`. Keep `acme.schema_version = 0` and all unrelated
   settings unchanged. Use the supporting binary's exact version and matching
   tag, not HEAD, `latest` or a range.
4. With the installed binary, render the approved config into a fresh temporary
   directory:

   ```sh
   preview=$(mktemp -d)
   acme render --config factory/factory.toml --output "$preview"
   ```

   Compare every rendered file with its matching checkout path using raw bytes.
   Include hidden `.github` paths. The current inventory is the CI workflow,
   Rust setup action, labels, ruleset and four issue-form files.
   Require zero golden diff for initial adoption. Do not copy unexpected output
   over reviewed fixtures. Resolve incompatible schema or module contracts
   through a reviewed migration before retrying; do not bypass validation.
5. Inspect `acme sync --check`. An initial ownership-record change is expected
   and makes check mode fail. Resolve any conflict manually. Approve and run
   `acme sync`, then run `acme sync --check` again. The second check must succeed
   without output or metadata drift.
6. Approve and run read-only `acme doctor` with authenticated `gh`. Do not pass
   `--fix`. Record the installed binary's version and source revision, tag,
   golden comparison, sync reports and doctor report. Missing credentials or
   unresolved checks mean adoption is not verified.
7. Review the pin and `factory/managed-files.json` diff. Human-merge the adoption
   changes only after the checks pass. Only then claim self-hosting adoption.

### Stage0 adoption evidence

Recorded on 2026-10-28 from source revision
`997a365af1e2b167b2c209f84798006c77860feb`. The package version was `0.1.0`.
The pinned Rust toolchain resolved to `rustc 1.85.1
(4eb161250 2025-03-15)`. `TMPDIR=/private/tmp just check` passed; 26 Python
tests ran and 2 were skipped.

The owner authorized retargeting the existing `v0.1.0` tag. Its previous
commit was `0342c130b30658eb91d4aaacba8a77a87345e70b`; it now points to
`997a365af1e2b167b2c209f84798006c77860feb` through annotated tag object
`22e77755b4018ac2e85efbf06e5971c8dbd11831`. This is an exception to step 2
above. Existing clones may still retain the previous target.

`cargo build --locked --release --bin acme` passed. A copy of the binary was
preserved outside the build directory; its SHA-256 is
`87c2c902492e6525ae1f32d89a6e01c5e2695ee692877f0af0c7f79818c8c0cb`.
That binary rendered all 8 inventory files, each matching the checkout
byte-for-byte. The first `sync --check` requested only
`factory/managed-files.json`; sync wrote that record, and the next check was
clean.

Read-only `doctor --config factory/factory.toml` reported 56 PASS, 0 FAIL and
3 DEFERRED: path-author enforcement, model separation and token-scope
verification. These safeguards remain unimplemented or unenforced. No
`doctor --fix` command was run. Adoption remains pending human review and merge.

For an upgrade, approve a new concrete config pin and explicitly install the
matching tagged binary. Render, review the output diff, sync, check again and
run read-only doctor. Unchanged outputs may require only an ownership-record
version change. The next sync must be a no-op. Do not edit recorded hashes to
override modified owned files.

## Owner-only M5 release and adoption

Track this work in [#96](https://github.com/tylerbutler/acme/issues/96), under
the [M5 contract](specs/0006-m5-agent-modules-contract.md). The implementation
prerequisites merged in
[#105](https://github.com/tylerbutler/acme/pull/105),
[#106](https://github.com/tylerbutler/acme/pull/106) and
[#107](https://github.com/tylerbutler/acme/pull/107).

The `0.4.0` release includes the M5 implementation and the compiler compatibility
fix from [#110](https://github.com/tylerbutler/acme/pull/110). The existing `v0.2.0`
tag identifies older code; never move it to this implementation. The live
factory stays pinned to `0.1.0` until the owner approves a separate adoption
change. Preparing this release does not publish it, install a binary or adopt
workflow files.

Only the owner may publish the release. Publication, installation and live
adoption require explicit owner action or approval. Keep the current workflow
enablement, variable gates, staging, model choices, secret references and
budgets unchanged. Do not use bootstrap mode or a fictitious pin. Do not run
`doctor --fix`, provisioning, workflow jobs or paid acceptance tests.

### Build and publish the merged release

1. Select the human-merged release-preparation revision on `main`. Confirm that
   its package version is `0.4.0` and the checkout is clean. Use the pinned Rust
   toolchain, then record these commands and their results:

   ```sh
   git rev-parse HEAD
   rustc --version
   just check
   just prove-compilation
   cargo build --locked --release --bin acme
   shasum -a 256 target/release/acme
   ```

   Preserve the binary outside `target/`, together with its revision, package
   version, toolchain and SHA-256. Do not rebuild it from an unmerged adoption
   branch and call it the released binary.
2. The owner publishes a new immutable `v0.4.0` tag on that exact merged
   revision. If it already exists, verify its target; do not move it. Record
   the tag and release evidence in #96. Changes to released code require a new
   package version and tag.
3. Explicitly install the preserved binary at the intended executable path.
   Retain the previous binary until adoption is complete. Compare the installed
   binary's SHA-256 with the recorded build hash, and use that explicit path
   for every command below. The examples call it `acme_binary`:

   ```sh
   acme_binary="$HOME/.local/bin/acme"
   shasum -a 256 "$acme_binary"
   ```

   The path is an example, not an installation command. The CLI has no
   self-update or automatic download step.

### Prepare and verify the adoption change

1. On a separate adoption branch, review a change to only
   `toolchain.acme.target_version` in `factory/factory.toml`, from `"0.1.0"`
   to `"0.4.0"`. Keep `bootstrap = false` and all other config values unchanged.
   The package version, real release tag and installed binary must match.
2. Install gh-aw `v1.4.8`, native actionlint `1.7.12` or later, and Git `2.28`
   or later if missing.
   Tool installation is an explicit prerequisite, not part of compilation.
   With the approved config, compile and render into separate new directories:

   ```sh
   review=$(cd "$(mktemp -d)" && pwd -P)
   preview=$(cd "$(mktemp -d)" && pwd -P)
   "$acme_binary" compile --config factory/factory.toml --output "$review"
   "$acme_binary" render --config factory/factory.toml \
     --compiled-inputs "$review" --output "$preview"
   ```

   Use canonical directory paths without symlink components, as above.
   Compilation resolves the system temporary path; no `TMPDIR` override is
   needed on macOS. Keep temporary compilation outside Git checkouts.
   Compilation does not run inference or workflow jobs.
3. Compare every rendered file with its matching checkout path using raw bytes.
   Require all 13 files to match: the 8 M2 files listed in stage0 adoption,
   both workflow Markdown files, both compiled locks and
   `scripts/check-build-approval.py`. Include hidden `.github` paths.
   Review the compilation record and preserve the comparison evidence.
   `compiled-workflows.json` is review metadata, not a managed checkout file.
   Stop on any difference; do not copy output over live files or edit locks
   or recorded hashes to force adoption.
4. Inspect the complete sync plan:

   ```sh
   "$acme_binary" sync --check --config factory/factory.toml \
     --compiled-inputs "$review"
   ```

   Before adoption, an ownership-record change is expected and makes check
   mode fail. It must not request workflow content changes. Resolve conflicts
   through review before proceeding. After explicit owner approval, run:

   ```sh
   "$acme_binary" sync --config factory/factory.toml --compiled-inputs "$review"
   "$acme_binary" sync --config factory/factory.toml --compiled-inputs "$review"
   "$acme_binary" sync --check --config factory/factory.toml \
     --compiled-inputs "$review"
   "$acme_binary" doctor --config factory/factory.toml \
     --compiled-inputs "$review"
   ```

   The first sync adopts exact outputs and writes ownership metadata. The
   second sync must be a no-op, and the final check must pass. Doctor is
   read-only and requires authenticated `gh`. Record all results, including
   failures, unavailable API evidence and deferred checks. Do not claim that
   credential-name checks verify token scopes or assignment capability.
5. Review the config pin and `factory/managed-files.json` diff. Expect the
   generating version to become `0.4.0`, with the existing M2 entries preserved
   and five exact agent-module ownership entries added. No workflow, helper or
   other rendered content may change for this adoption. Link the draft adoption
   PR, release revision/tag, installed binary hash, compilation record,
   comparison, sync reports and fresh doctor report in #96. Preserve the review
   directory outside the checkout until review is complete.

Only the owner reviews and merges the adoption PR. Keep #96 open until its
release and adoption evidence is complete and the adoption change is
human-merged. Staged/live event acceptance is separate work with separate
owner approval.

### M5 0.3.0 adoption attempt: blocked

On 2026-10-30, the owner published annotated tag `v0.3.0` with tag object
`9a9fcc0b8d189c4de8c8d7d6e745e99d52c0ce18`, targeting human-merged revision
`a771d3336c40d02cfe88c914338c4895afc72b0f`. The release build used
`rustc 1.85.1 (4eb161250 2025-03-15)`. Both
`TMPDIR=/private/tmp just check` and
`cargo build --locked --release --bin acme` passed. The ordinary check skipped
the installed-compiler proof and three Python checks.

The preserved binary was installed at an explicit session-local path. Its
SHA-256 before and after installation was
`14be19b8fa67117e8b7c72f1d4c537c6bd57cfd9ac59ca7fe8325f61c1eb6b6f`.
The adoption branch proposes only the config pin change from `0.1.0` to
`0.3.0`; this is not a completed adoption.

Explicit compilation with that binary, gh-aw `v0.93.5` and native actionlint
`1.7.12` failed at actionlint with exit status 1. No completed
`compiled-workflows.json` was published. The CLI reported only
`actionlint failed (exit status: 1):`, without the validator diagnostics.
Running the same actionlint options against the reviewed checkout locks
reported six errors:

- Intake: unsupported `concurrency.queue` at lines 64 and 1230, and
  unsupported `job.workflow_ref` at line 132.
- Build-cloud: unsupported `concurrency.queue` at lines 64 and 1285, and
  unsupported `job.workflow_ref` at line 134.

No validation was suppressed, no lock bytes were edited, and sync was not run.
The ownership record and all live workflow files remain unchanged. The full
13-file rendered comparison and sync idempotence checks remain unverified.

Fresh read-only doctor failed `local.agent.compiled-inputs` because no reviewed
compiled inputs were available. The remote workflow-state, activation-variable
and configured secret-name checks passed. Path-author enforcement, model
separation and token-scope verification remain deferred. Doctor did not repair
settings or start inference.

The `0.3.0` pin was not adopted. PR #110 resolved the compiler and validator
blockers in `0.4.0`. The next section records the repeated adoption checks.

### M5 0.4.0 adoption verification: pending human merge

On 2026-10-30, the owner published annotated tag `v0.4.0`, with tag object
`e91573142f631033f36e88bb74acca5a623a29b3`, targeting merged revision
`556001a110a5de9fab8ee9da70858ce1f7f82e3c` from #110.
The clean release checkout passed `TMPDIR=/private/tmp just check`,
`TMPDIR=/private/tmp just prove-compilation` and
`cargo build --locked --release --bin acme`, using
`rustc 1.85.1 (4eb161250 2025-03-15)`.
Both installed-compiler proofs passed. Three optional Python checks were skipped.
[Merged-revision CI](https://github.com/tylerbutler/acme/actions/runs/41131271250)
also passed.

The preserved binary was installed at an explicit session-local path beside
the previous binary. Both copies have SHA-256
`9cce85ee825cce28e983543db7796600853b32d30261ddf865c87c7af1f4413d`.
Every adoption command used that installed path, not a build from this branch.
The config changes only `toolchain.acme.target_version` to `0.4.0`.

Compilation passed with gh-aw `v0.93.5` and actionlint `1.7.12`.
The reviewed `compiled-workflows.json` has SHA-256
`4a2ce6cf4d827fc73ea22f5ad4e2e7cf5d825402656219621b41b186c40622c9`.
All 13 rendered files match the checkout byte for byte, including hidden paths.
The comparison report has SHA-256
`2d8860a0420f0458516df577c4ac800596615880558346341436dddb4fa9d133`.
The review directory, compilation record, comparison and command reports remain
outside the checkout until review is complete. Evidence is linked from #96 and
the adoption PR [#109](https://github.com/tylerbutler/acme/pull/109).

The first read-only sync plan correctly rejected stale ownership hashes for
`bug.yml`, `idea.yml` and `spec-request.yml`. Merged
[#103](https://github.com/tylerbutler/acme/pull/103) added the spec-reference
fields to these files without changing their recorded hashes. All three old
hashes match the files before #103; all three current files match the renderer.
The owner explicitly approved correction of only these three hashes and local
sync. No file bytes were changed to satisfy the record.

After that correction, `sync --check` requested only an ownership-record update.
The first sync wrote that record, the second reported `Sync is clean.`, and
the final `sync --check` reported `Sync is clean.`. The record now has version
`0.4.0`, the eight M2 entries with the three approved hash corrections, and five
new agent-module entries. No workflow, helper or other rendered bytes changed.

Fresh read-only doctor exited 0 with 88 PASS, 0 FAIL and 3 DEFERRED.
Path-author enforcement, model separation and token-scope verification remain
deferred. Secret-name checks do not prove token scopes or assignment capability.
No remote repair, workflow activation, gate change or paid test was performed.
Keep #96 open until the owner merges #109. Staged/live event acceptance remains
separate work.

## M4 release preparation and template handoff

The `0.2.0` candidate adds deterministic local `acme init` for an approved
CLI/Rust config. It does not publish a release or complete the
[M4 sample acceptance](specs/0005-m4-init-template-contract.md#acceptance-scenarios).
The adopted `v0.1.0` binary has no init command.

The live factory remains pinned to `0.1.0`, with its existing ownership record.
Keep that installed binary for live factory operations. The `0.2.0` candidate
must reject the old pin before render, sync or init writes. Do not change
bootstrap mode or the live pin to bypass this check.

1. After human merge, the owner selects the exact reviewed revision with
   package version `0.2.0` and uses the pinned toolchain:

   ```sh
   just check
   cargo build --locked --release --bin acme
   git rev-parse HEAD
   rustc --version
   sha256sum target/release/acme
   ```

   Record the revision, package version, toolchain, binary hash and check
   results. Preserve this binary outside the build directory. These results
   verify a candidate; they do not prove publication or live adoption.
2. Verify rendering with a temporary copy of the complete factory config.
   Change only that copy's `toolchain.acme.target_version` to `"0.2.0"`.
   Use the candidate's explicit path and `render --config PATH --output DIR`
   with a fresh output directory. Compare every generated byte with the
   reviewed M2 inventory, including hidden paths. Do not run sync in the live
   checkout or change its ownership record.
3. The owner publishes a new immutable `v0.2.0` tag on that exact merged
   revision. Never move `v0.1.0` or reuse it for the init implementation.
   Explicitly install the matching binary for new projects. Upgrading the
   live factory still requires the separate reviewed pin, render, sync and
   read-only doctor procedure above.
4. Only after publication, prepare a separate change in
   [`tylerbutler/acme-template`](https://github.com/tylerbutler/acme-template).
   Pin the actual release and verify the bundled schema against that revision.
   Copy the generated schema unchanged if an update is needed. Update the
   README, agent map, interview guidance and scenario checks for the released
   init command.
5. In that template change, keep all modules off by default. Permit the
   interview to propose supported CI only when the owner explicitly requests
   it. Keep agent stages, workflow/assignment flags and automatic dispatch off.
   The interview stays read-only and requires complete config review before a
   human invokes init. Publishing the generated CI workflow needs separate
   approval; it does not authorize agent workflows or paid work.

Keep [#86](https://github.com/tylerbutler/acme/issues/86) open. Creating the sample
repository and running its brief-to-human-merge test require separate owner
approval. Record elapsed time, waits and failures; a successful local render
or init is not the milestone exit check.
