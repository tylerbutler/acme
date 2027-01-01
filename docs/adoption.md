# Choose modules and adopt Acme

Use the [module catalog](../README.md#modules-and-implementations) to choose
what Acme manages. Keep useful existing CI and publishing tools alongside
human review.

This guide covers local preparation. Obtain owner approval before target
adoption, remote setup or activation. Config selection does not authorize
paid inference, assignment, publication or merge.

Read the [onboarding evidence and release boundaries](onboarding-research.md)
for the December 2026 rehearsal's conclusions and limits. Track follow-up work
in [#233](https://github.com/tylerbutler/acme/issues/233).

The schema-2 source contract is defined in
[spec 0035](specs/0035-factory-config-v1.md#schema-2-amendment). Follow the
[schema-2 migration](#manual-migration-from-schema-1-to-2) only with a supporting
released binary or an explicitly reviewed source build.
This repository's installed factory uses schema 2 and pins Acme v0.14.0.

## Spec issues and outside-tool evidence

With a released Acme version that supports it, enable `spec_issues` and set
`outside_tools` to opt in. Omission preserves existing behavior and workflow
bytes; `[]` requires declarations without tool-mention search. This source
change does not enable the setting in Acme or update installed managed assets.

Follow the [declaration format](../README.md#outside-tool-declarations-and-evidence).
New specs and edits that name a new open implementation issue need one
`Outside tools` section; other edits without one warn. An implementation
declaration of `none, REASON` is exempt. List each tool-dependent claim with its
pin file, behavioral test files and dedicated CI check, or write `None, REASON`.
Files must be safe regular files at the PR commit; native pins do not need a
tool name. Missing or malformed entries fail. Unlisted configured mentions warn.

The declaration check establishes fields and file existence, not coverage or
successful execution. The link job does not consume these entries. Configure
separate project-owned evidence jobs with fixed test commands, never command
text read from a spec. Run them in ordinary unprivileged PR CI, including forks,
without repository secrets or the link job's write permissions. Make their
exact check names required through the normal ruleset configuration; Acme
neither generates these jobs nor inspects CI policy or changes rulesets.
Without required evidence checks, the setting is only a declaration gate.

Each listed test must read its declared pin and run the real tool at that
version. Report the resolved version and tests executed for the current
revision. Missing tools, failed downloads, version mismatches, failed or
skipped listed tests, and no executed test for a tested entry must fail the
evidence check. Old results, skipped jobs and green aggregate CI are insufficient.
Refresh the run after changes to the spec, tests or pin. When no tested entry
needs evidence, report that explicitly rather than skipping a required test.

Supply the listed tests in the spec PR or use tests already on the default
branch. Spec authoring can include those tests and ordinary PR CI integration,
but not other product implementation, automation activation or ruleset changes.
For managed CI assets, change bundled sources first and adopt them only through
a separate released-version upgrade. Do not hotfix installed files.

Review behavioral assertions against the named claims. Preservation claims
must test accepted edits and subsequent generated writes or deletions. A known
counterexample must reject the original rule before the corrected rule passes;
record both commands and results for the current revision. The
[focused execution fixture](../tests/fixtures/spec-tool-evidence/) demonstrates
this separation, not a universal test runner or a copy of project CI policy.

`untested, live-only, REASON` is only for genuinely live-service claims. The
declaration check requires the literal marker and a reason, warns, and leaves
the gap unverified for owner review. Missing local tools, download failures,
CI cost or missing implementation are not exceptions. Runnable local-tool
claims need tests. Reviewers still judge coverage, completeness and whether
the live-only reason is true.

## Upgrade a schema-2 config

Run the newer Acme binary against the approved config without changing its pin
first:

```sh
acme sync --check --config factory/factory.toml
acme sync --config factory/factory.toml
git diff
```

Schema 2 with an `acme.version` pin of 0.14.0 or later supports automatic config
upgrades. Sync applies all bundled records needed for that pin, updates the
version and validates the result before writing. It edits only the named
config's `[acme]` namespace and preserves unrelated bytes. Invalid conversions,
rename conflicts, unsupported pins, downgrades and unsafe paths fail without
writes. Older schemas and pins need the manual migration below.

Review the changes and copy each behavior notice into the PR description:
the config diff cannot show those effects. If sync lists a missing required
setting, it writes only the converted config and fails. Choose its value, add
the setting and rerun sync. It does not suggest values or ask interactive
questions. A second sync uses the new pin and does not repeat the conversion.

After conversion, normal sync can still fail, for example on locally edited
owned files or missing compiled agent inputs. The upgraded config stays in
place. For agent workflows, compile and review fresh inputs, then resume:

```sh
acme compile --output /tmp/acme-upgraded-review
acme sync --compiled-inputs /tmp/acme-upgraded-review
acme sync --check --compiled-inputs /tmp/acme-upgraded-review
```

`sync --check` prints the same config upgrade report but writes nothing and
fails while an upgrade is pending. It does not inspect generated files until
the config is upgraded. Other commands never upgrade the config; use sync
when their error directs you to it.

Versions use SemVer precedence. Numbered trial versions such as
`0.18.0-dev.42.g5920fed` sort after `0.18.0-dev.9.gabcdef0`. A dev pin also gets
the records from the preceding stable release boundary, so an idempotent
change does not run twice but a notice can repeat on a later dev upgrade.
Legacy unnumbered pins such as `0.18.0-dev.g5920fed` sort above numbered builds
of the same release. Set that pin by hand once; `just trial` already writes it.

## Manual migration from schema 1 to 2

Schema 2 is a breaking input contract, not an automatic migration.
Leave an installed schema-1 factory on its approved released version until a
separate supported-version upgrade. Never copy unreleased bundled assets into
the installed checkout or edit ownership hashes to accept them.

A minimal no-agent config for authored CI is:

```toml
[acme]
schema_version = 2
version = "0.13.0"
repository = "YOUR_OWNER/YOUR_REPO"

[acme.modules.ci]
enabled = true
management = "existing"
checks = ["Lint", "Tests"]

[acme.modules.merge]
enabled = true
required_approvals = 0
require_extra_approval_for_unattributed_changes = false
```

The version illustrates a matching reviewed source binary; it does not claim
that the v0.13.0 tag supports schema 2. Set `acme.version` to the actual
supporting binary's concrete version and declare the exact authored contexts.
Generated CI instead selects an implementation and ordered step objects;
it declares its standard `CI` check automatically.

For a supported native Rust project, replace the existing-CI section with:

```toml
[acme.modules.ci]
enabled = true
implementation = "rust"
steps = [
  { name = "Format", command = "cargo fmt --all -- --check" },
  { name = "Tests", command = "cargo test --locked --all-features" },
]
```

Keep the root and Merge sections from the complete example above. Approve
the steps for the actual project and supply its exact native
`rust-toolchain.toml` channel and required components. Mixed library/binary
targets do not require a global profile or select a publisher.

Remove global profile/language/autonomy/solo, toolchain/budget/risk/bootstrap
tables and unsupported module placeholders. Keep native Rust/Gleam/package
inputs and repository safety instructions. Remove the standalone Spec module;
real issue authorization and prerequisite checks remain.

Put an explicit positive credit cap inside each selected agent engine.
Move Build-cloud's builder model to its module table and remove staging,
workflow/assignment switches, token-status and fixed limit/timing metadata.
Freshly compile and review selected bundled agent workflows; old review
records are not reusable.

For example, add these module sections to an otherwise valid config:

```toml
[acme.modules.intake]
enabled = true

[acme.modules.intake.engine]
provider = "copilot"
inference_token_secret = "INTAKE_INFERENCE"
max_ai_credits_per_run = 5000

[acme.modules.build_cloud]
enabled = true
builder_model = "gpt-5.3-codex"
assignment_token_secret = "BUILD_ASSIGNMENT"

[acme.modules.build_cloud.engine]
provider = "copilot"
inference_token_secret = "BUILD_INFERENCE"
max_ai_credits_per_run = 5000
```

Each cap is an independent explicit input, not a shared budget or a default.
Secret names are references, not credentials. Supply the selected modules'
authored prerequisites and compile their source into a fresh review directory
before render/sync. Owner, ready-label, eligibility and safe-output restrictions
remain; removing source variable gates does not authorize activation or paid
runs. The runtime proof retains an expected failure for missing issue scope:
the owner and builder must still verify bounded scope.

For native pin management, opt in with:

```toml
[acme.modules.toolchain]
enabled = true
implementation = "mise"
```

Otherwise native pins stay project-owned but must satisfy selected consumers.
Disabling management verifies recorded pins, then removes their records and
"Managed by Acme" comments. The pins and all other content stay unchanged. Modified/missing owned pins require
handoff. Enabled management may create a missing `mise.toml`.

Move chooser policy under issue forms, or omit it for no chooser output.
Remove Merge's auto-merge flag. For Changie, move replacements into native
`.changie.yaml` and keep any Acme PR title at release-intent module level.
Keep Trellis titles in its native configuration. Cargo-dist selection needs
no empty options table or handoff/label flags; its validated handoff uses the
fixed `release` label. Preserve meaningful other release variants.

The Changie and cargo-dist selection is now:

```toml
[acme.modules.release_intent]
enabled = true
implementation = "changie"
pr_title_template = "chore: release {version}"

[acme.modules.release]
enabled = true
implementation = "cargo_dist"
```

These are module sections, not a complete publishing setup. Keep trusted native
Changie replacements, cargo-dist configuration, generated publisher outputs
and validated external snapshots. Applicable Cargo.lock refresh is fixed;
native replacements do not authorize nonversion or protected-file changes.
Removing Acme integration does not disable native publishers or remote runs.

Review the complete change set and ownership transitions with the supporting
binary. Do not enable workflows, change remote variables, provision credentials
or publish as part of this local config migration.

## Historical schema-1 adoption guidance

The examples below describe the prior schema-1 contract. Use the schema-2
migration above with the new source; do not mix layouts.

## Start with a supported binary and project

These examples describe current `main`. The `v0.6.0` source tag predates the
namespaced config and newer presets/modules described here. Do not use that
binary with these examples. Normal adoption needs an owner-published supporting
version and an installed matching binary.

For local evaluation from a reviewed current-source checkout, build with its
pinned Rust toolchain:

```sh
cargo build --locked --bin acme
ACME="$(pwd)/target/debug/acme"
cd /absolute/path/to/target-checkout
APPROVED=/absolute/path/to/approved-factory.toml
```

Run the later commands in the target checkout root, not in the Acme source
checkout. `--config` selects a document; it does not select a project root.
Set `acme.toolchain.acme.version` to the built checkout's `Cargo.toml`
package version, without `v` (`0.13.0` in this source example). Matching version
strings do not prove that an older tag contains these features. Do not use
bootstrap mode to bypass a missing supporting release.

| Project | `acme.profile` / `acme.languages` | Supported `ci.management` |
| --- | --- | --- |
| Single-package Rust CLI | `"cli"` / `["rust"]` | `"generated"` or `"existing"` |
| Single-package Rust library | `"library"` / `["rust"]` | `"generated"` or `"existing"` |
| Gleam library | `"library"` / `["gleam"]` | `"existing"` only |

Existing-CI Rust CLI projects need Rust 2024, MSRV at least 1.85, a version-4
`Cargo.lock` and a supported binary target; companion libraries and unexecuted
build scripts are allowed. Rust libraries need an ordinary `src/lib.rs`, a
supported pinned toolchain and lockfile, without binaries or root build scripts.
Cargo workspaces and path dependencies are unsupported. Check the
[Rust preset limits](../README.md#rust-cli-and-library-presets) before adoption.

Gleam preflight requires readable regular `gleam.toml` and
`.github/workflows/ci.yml`; it does not parse their semantics or need Rust
inputs. Generated Gleam CI, Gleam CLI and other combinations are unsupported.
See [Gleam support](../README.md#gleam-library-with-existing-ci).

## Preserve existing CI

Start with this complete no-agent schema-1 config and review each project
choice. Omitted modules are off; no agent engines, budget or compiler pin are
needed. Do not copy the installed schema-0 factory into the new reader. Leave
release execution off until you adopt [GitHub Releases](#publish-github-releases).

```toml
[acme]
schema_version = 1
repository = "YOUR_OWNER/YOUR_REPO"
profile = "cli"
languages = ["rust"]
autonomy = "L3"
solo = true

[acme.toolchain.acme]
bootstrap = false
version = "0.13.0"

[acme.risk]
default = "human-merge"
auto_merge = []
human_merge = ["**"]
never_agent = ["**/.env", "secrets/**", "credentials/**", "scenarios/private/**"]
path_gate_enforced = false

[acme.modules.ci]
enabled = true
management = "existing"
required_checks = ["CI"]
commands = []
step_names = []

[acme.modules.merge]
enabled = true
required_approvals = 0
require_extra_approval_for_unattributed_changes = false
auto_merge = false
```

Use the profile/language pair from the support table. Replace `["CI"]` with the
distinct literal required status-check contexts your existing CI reports.
Only bare `"CI"` binds App ID `15368`; other bare contexts accept any
integration. Use detailed `{ context = "NAME", integration_id = ID }` entries
for explicit positive IDs, or omit the ID for any integration. CI owns this
ordered list; do not duplicate it in GitHub ruleset settings.
Keep `merge` enabled with its fixed human stage and `auto_merge = false`.
Leave automatic dispatch off; omission of the optional
coordinator table uses that default. If you have that table, keep
`acme.coordinator.automatic_dispatch = false`.

Omit `[acme.bootstrap]` if your project has no bootstrap history to record.
Do not copy Acme's milestone or live-loop claims. This optional metadata table
does not control bootstrap mode or managed asset contents. If you include it,
all four fields are required: `milestone` and `golden_source` are strings,
`live_loop_verified` is a boolean, and `deferred` is an array of strings.
Unknown fields are rejected. `init` preserves your config bytes, including
omitted metadata and any existing metadata.

The separate `acme.toolchain.acme.bootstrap` flag controls bootstrap mode.
Keep it `false` for adoption; a concrete `version` matching the binary
is still required, and `init` still rejects bootstrap mode. Removing metadata
alone does not change managed assets or cause ownership drift. If agent modules
are enabled, it does change the normalized `config_sha256` binding, so recompile
and review compiled inputs before render or sync.

This baseline manages the ruleset fixture but no CI workflow or setup action.
Doctor reports authored CI structure and execution as `UNVERIFIED`; matching
required contexts do not prove a successful run.

For generated Rust CI, use the [preset-specific inputs](../README.md#rust-cli-and-library-presets)
instead of the existing-CI table. Do not switch a synced project from generated
to existing CI by dropping ownership entries: both sync modes reject recorded
generated CI files until a reviewed manual ownership handoff.

### Preview, check and apply locally

Use a fresh preview destination. Render validates selected inputs and writes
only that directory:

```sh
"$ACME" render --config "$APPROVED" --output /tmp/acme-preview
"$ACME" sync --check --config "$APPROVED"
```

Compare the preview, including hidden `.github` paths, with your checkout.
Check mode writes nothing and exits unsuccessfully on output or ownership-record
drift. Missing initial outputs are expected drift; resolve conflicts and
prerequisite failures before applying changes.

For a project without `factory/managed-files.json`, after reviewing the plan:

```sh
"$ACME" init --config "$APPROVED"
git status --short
git diff
git ls-files --others --exclude-standard
"$ACME" sync --check
```

Init requires agent modules and workflow/assignment flags off. It copies the
approved document to `factory/factory.toml` without changing its bytes.
A different destination config or an existing record blocks init.

For an already managed checkout, use sync after review instead. Sync does not
copy an external config file: update the checkout's approved
`factory/factory.toml` through the same reviewed change, then run:

```sh
"$ACME" sync
"$ACME" sync --check
git status --short
git diff
```

Sync adopts unowned files only with exact rendered bytes and rejects modified
owned files.
Disabling a module removes only its recorded, unmodified outputs. Resolve
conflicts by hand; do not delete records to force adoption. Init/sync offer no
rollback or concurrent-writer protection. Review tracked and untracked changes,
run your project checks and submit for human review. See
[sync safety](../README.md#local-sync) for failure recovery.

For remote checks, run `"$ACME" doctor` with authenticated `gh` after local
adoption. Doctor does not apply settings or repair local drift. Optional
`[acme.github]` tables describe [settings expectations](specs/0025-configurable-repo-and-ruleset-settings.md),
not remote setup; for example, `[acme.github.ruleset]` can match existing
rulesets with `name`, `target_ref = "~DEFAULT_BRANCH"`,
`dismiss_stale_reviews_on_push = false`, `required_linear_history`,
`required_review_thread_resolution`, `required_status_checks` or
`bypass_actors`. Read [doctor's limits](../README.md#development); this guide
does not invoke `doctor --fix`.

## Add Copilot code review

The optional `review` module adds advisory review without a workflow or merge
gate. It works with `merge` enabled or disabled and never changes `main.json`.
Use a supporting released Acme version or an explicitly reviewed source build.
Add this to your complete, approved config:

```toml
[acme.modules.review]
enabled = true

[acme.modules.review.reviewers.general]
implementation = "copilot_code_review"
automatic = true
review_drafts = false
review_on_push = false
effort = "balanced"
min_severity = "medium"
custom_instructions_enabled = true
mcp_enabled = false
cross_repo_context_enabled = false
```

Reviewer names contain 1 to 32 lowercase letters, digits or hyphens and start
and end with a letter or digit. An enabled module requires a reviewer. This
phase supports only one `copilot_code_review` reviewer, because its settings
apply to the whole repository. There is no reviewer-level `enabled` setting
or model choice; use `effort` (`lite`, `balanced`, `max` or `adaptive`) instead.

Run local `sync` and `sync --check`, then review the change set. With
`automatic = true` (the default), sync writes
`.github/rulesets/acme-review.json`: an active `acme-review` branch ruleset
for `~DEFAULT_BRANCH`, with no bypass actors and only the Copilot review rule.
It does not apply that ruleset to GitHub.

With separate owner approval and repository-administration access:

1. Import the JSON file on **Settings → Rules → Rulesets**, or create the
   ruleset through GitHub's repository rulesets API. Update the existing
   `acme-review` ruleset instead of creating a duplicate.
2. On **Settings → Copilot → Code review**, set the configured review effort,
   severity filter, custom instructions, MCP and cross-repository context to
   the values in your config. You can also use
   `PATCH /repos/{owner}/{repo}/copilot/code-review/settings`. The API keys are
   `review_effort`, `severity_filter` and the three `*_enabled` names above.
   `min_severity = "low"`, `"medium"` and `"high"` map to filters
   `"no_filter"`, `"low"` and `"low_and_medium"`, respectively.
3. Turn off both **Allow Copilot to approve pull requests** and
   **Allow Copilot approvals to count toward merge requirements** on that page.
4. Run read-only `doctor` with authenticated `gh`. It checks the unique live
   ruleset and each configured setting, including the configured effort rather
   than an inherited effective value.

`effort`, `min_severity` and the three `*_enabled` settings are optional.
Omitting one leaves it outside Acme's checks; doctor reports it as
`UNVERIFIED`. It also reports approvals, Copilot access, remaining credits,
and other rulesets or personal settings that can request reviews as
`UNVERIFIED`. These checks do not prove a live review ran.
See GitHub's [settings API](https://docs.github.com/en/rest/copilot/copilot-code-review)
and [configuration guide](https://docs.github.com/copilot/how-tos/copilot-on-github/set-up-copilot/configure-code-review).

For on-demand review only, set `automatic = false` and keep `review_drafts`
and `review_on_push` false. Sync then owns no review ruleset file, and doctor
fails if a live `acme-review` ruleset remains. People can still request reviews
in GitHub. Delete the reviewer table to remove it, and omit or disable the
module when removing its last reviewer. Sync removes only its recorded,
unmodified local file.
A repository administrator must separately delete the live ruleset after
removal or when switching to on-demand review.

Instructions and skills remain project-owned, including `AGENTS.md` and
`.github/instructions/`. Acme does not write them. GitHub's reviewer reads
instructions and skills from the PR branch, so a PR can change its own review
guidance. Reviews do not add an Acme approval or merge requirement; existing
conversation-resolution rules can still require a person to resolve findings.
`doctor --fix` rejects an enabled `review` module before contacting GitHub.

## Add an issue-to-PR loop

Start after the disabled-agent baseline passes local sync checks. Keep your
existing CI. For a human-operated flow, authors write issues/specs and the
owner assigns Copilot under the [build routes](../AGENTS.md#build-routes);
no Acme assignment workflow is required.

For Acme's bundled intake and assignment workflows, edit these keys in your
complete config, retaining their canonical gates, dependencies and limits:

```toml
[acme.modules.intake]
enabled = true
staged = true
workflow_enabled = false

[acme.modules.spec]
enabled = true
implementation = "human"

[acme.modules.build_cloud]
enabled = true
staged = true
workflow_enabled = false
assignment_enabled = false
token_configured = false
token_verified = false
```

Intake supplies `triaged-issue` and declares its required labels; forms are
optional and independent. Human Spec supplies
`approved-spec`. Build-cloud needs `approved-spec` and `ci` to hand one issue
to Copilot for one draft PR. Intake cannot authorize or assign builds.
Automatic dispatch under specs 0010/0011 is retired.

### Migrate label and form packaging

Use a binary that supports the [resource amendment to spec 0027](specs/0027-module-scoped-composition.md#module-owned-labels-and-independent-forms-approved-resource-amendment).
Remove the retired `[acme.modules.labels]` table and remove `labels` and
`issue-forms` from Intake's `needs`. Preserve any unrelated prerequisites.
Modules now declare their own label definitions; there is no separate labels
selection. Conflicting definitions stop planning before writes.

To keep the existing forms and disabled blank issues, explicitly approve:

```toml
[acme.modules.issue_forms]
enabled = true

[acme.github.issue_forms]
blank_issues_enabled = false
```

Omitted or disabled `issue_forms` generates no forms, even with Intake enabled.
Omitted chooser policy generates no `config.yml`; explicit `true` enables blank
issues. Neither option selects or activates Intake.

Review the rendered label aggregate and chooser before sync. The two files now
have the `factory` owner. Sync accepts only their exact former owner/path pairs
and verifies recorded hashes before changes. Local edits still block sync;
check mode reports metadata drift without writes. Do not edit the ownership
record to force migration. Removing one consumer retains labels required by
others; removing chooser policy does not remove forms. Sync never deletes or
provisions live GitHub labels. Live adoption and remote changes require their
normal separate approval.

### Prepare bundled agent workflows

Create a nonempty `AGENTS.md` before planning. Do not put a compiler version
in project config. With toolchain management, sync manages the
`"github:github/gh-aw"` mise pin with `bin = "gh-aw"`.

- For Intake and Build-cloud, configure each module's `engine` table with
  `provider = "copilot"`, `inference_token_secret` and the approved AI-credit
  budget. Only Build-cloud also needs a valid `commit-types.json` and the
  module-level `assignment_token_secret` and `builder_model`. The assignment
  and inference secret names may differ. See the
  [Intake and Build-cloud examples](specs/0035-factory-config-v1.md#agent-inputs).
- For [issue management](../README.md#issue-management), set `report_issue`
  and omit `engine`. To override the default `ACME_ISSUE_COPILOT_TOKEN` secret
  name, set `inference_token_secret` directly in `[acme.modules.issue_management]`.

Before compilation, install gh-aw `v1.4.8`, native actionlint `1.7.12` or later,
and Git `2.28` or later. After sync adds the gh-aw and actionlint pins,
`mise install` installs both. Sync keeps a later stable actionlint pin.
Compile into a fresh directory, review the source,
locks, helper and record, then preview and check:

```sh
"$ACME" compile --config "$APPROVED" --output /tmp/acme-agent-review
"$ACME" render --config "$APPROVED" --compiled-inputs /tmp/acme-agent-review --output /tmp/acme-agent-preview
"$ACME" sync --check --config "$APPROVED" --compiled-inputs /tmp/acme-agent-review
```

After review, save the same approved config as `factory/factory.toml`, then:

```sh
"$ACME" sync --compiled-inputs /tmp/acme-agent-review
"$ACME" sync --check --compiled-inputs /tmp/acme-agent-review
```

Each selected agent adds a source and a lock file under `.github/workflows/`.
Build-cloud also installs `scripts/check-build-approval.py`. Issue management
adds `.github/acme/issue-management.py` and `.github/acme/issue_management/`.
Check `.github/labels.yml` and, if you selected `issue_forms`,
[the bundled issue-form inventory](../modules/issue-forms/assets).
Review collisions at those paths before adoption. Acme leaves authored
instructions, specs and commit configuration outside its ownership.

Compilation runs local tools, not workflow jobs. Recompile into a fresh directory
after config, asset or binary changes; consumers reject stale inputs and
schema-0 compilation records. No-agent render, sync, init and doctor need no
compiler or inference credentials. See the
[compilation contract](../README.md#agent-workflow-compilation).

Activation needs a later approved config change to staging/workflow flags and
fresh compilation/sync review. The owner must also configure credentials,
apply labels/settings, enable workflows and set the
`ACME_AGENT_WORKFLOWS_ENABLED` / `ACME_CLOUD_ASSIGNMENT_ENABLED` variables through the
[owner setup route](bootstrap.md#credentials-and-explicit-owner-actions).
That procedure records Acme's repository-specific setup; adapt it only within
an approved target operation. Staging does not make inference free. Doctor checks
secret-name presence, not token scope or serving-model identity.

## Open and link spec issues

Add this to an approved config to adopt the [spec issues module](../README.md#spec-issues):

```toml
[acme.modules.spec_issues]
enabled = true
comment_on_skip = false
```

Provision the labels declared by the version you adopt before enabling the workflow.
The [hard-block amendment](specs/0022-spec-implementation-issue-lifecycle.md#needs-spec-hard-assignment-block)
adds `documentation` to the retained `task` and source `needs-spec` labels.
New authoring issues use `task` and `documentation` without `needs-spec`; the source
keeps its label and native blocker link. `documentation` is not an assignment gate.
Current bundled and released assets retain the old creation labels until #539 and
a separate released-version upgrade, respectively.
Review the new `issues: write` job: adoption starts label-event and six-hour scans of
all open `needs-spec` issues, including the existing backlog. Each run opens at most
10 fixed spec-authoring issues, oldest first, and adds their "blocked by" links.
It assigns nobody and starts no build. The job checks the last labeler's current
write access, accepts `github-actions[bot]`, and reuses existing spec issues.
Default-branch specs and open spec PRs that name the issue prevent new issues.

Leave `comment_on_skip` omitted or false to write no skip comments. Enable it to add
fixed, deduplicated comments for outside labelers and issues already named by a spec.
The summary reports skips and failures in either mode. Later scans repair failed links
and recover uncertain creates; fix unreadable evidence or missing permissions before
rerunning. Offline tests do not prove live event delivery or token permissions.
This source change does not upgrade Acme's own installed factory.

## Prepare release PRs

Add release intent without replacing an existing publisher. First check that
no other automation writes the same release branch or the two owned workflow
paths. Acme uses `release/next`. Keep one release-PR writer.

For Changie, add this to the complete baseline config:

```toml
[acme.modules.release_intent]
enabled = true
implementation = "changie"
```

Use this for a supported Rust project with a project-owned `.changie.yaml`,
changelog, change fragments, version file and pinned `rust-toolchain.toml`.
Acme manages the module-declared Changie version, initially `1.27.0`, in the
single root `mise.toml` or `.mise.toml`.

If `.changie.yaml` is missing, **back up any existing `CHANGELOG.md` first**.
Changie can overwrite it even without `--force`. Run `changie init` at the
project root, review the files it creates and retry the Acme command.
If `.changie.yaml` exists but fails preflight, fix it in place instead.

Use native `.changie.yaml` replacements for version files. When both
`Cargo.toml` and `Cargo.lock` exist, the release workflow runs the fixed
`cargo update --workspace` command; review its proposed dependency changes.

To link each changelog entry to the PR that added it, use the `PR` custom value
in `changeFormat` in `.changie.yaml`:

```yaml
changeFormat: '- {{.Body}}{{with .Custom.PR}} ([#{{.}}](https://github.com/OWNER/REPO/pull/{{.}})){{end}}'
```

The release workflow sets the value from the `(#123)` that GitHub appends to
squash commit titles. Previews don't show the link. If your entries can end in a
code block, put the link after the first line of the body instead, so that it
does not break the closing fence. If `changeFormat` doesn't use `PR`, `doctor`
prints the text to add as an `UNVERIFIED` item, which does not fail.

For a Gleam project that uses Trellis, see [Trellis releases](#trellis-releases).

When migrating from project-selected tool versions, remove the entire
`[acme.modules.release_intent.settings]` table, even if its version already
matches. Keep the selected implementation and its implementation-specific
table. Preview with `acme sync --check`, review native pins and generated
assets, then sync with the qualified tools. Acme does not rewrite approved
factory config or install tools.

Both workflows use the Changie version from the module manifest. The changelog
check does not load project tools or mise configuration. It posts the action's
comment output, or a fixed failure message, before failing for a missing entry;
it does not comment on fork PRs. Future tool upgrades require a reviewed Acme
manifest change, compatibility evidence and a new Acme version.

The module owns the selected pin, `.github/workflows/changelog-check.yml`,
`.github/workflows/release-intent.yml` and `.github/acme/link-changelog-prs.py`. It leaves other tool settings, fragments,
version files and release-execution workflows project-owned. Local preflight
checks files and pins without running release tools, validating all changelog
semantics or migrating the tool's inputs.

Use the same render/check/review/sync flow as above. If agent modules are also
enabled, compile fresh inputs and include `--compiled-inputs` in consumers.
The release-intent workflows are ordinary Actions YAML and need no gh-aw
compilation by themselves.

Live release preparation needs an installed GitHub App with Contents and Pull
requests write permissions. The default secret names are `RELEASE_APP_ID` and
`RELEASE_APP_PRIVATE_KEY`; configure names, never values, in the optional module
fields. Selection does not provision the App or credentials. These workflows
include push/manual triggers and have no Acme staging flag: agree on activation
**before merging them to the default branch**.
The owner must approve live runs and check coexistence with the publisher.
See the [release-intent contract](specs/0026-release-intent-module.md)
for configuration and workflow permission details.

## Report agent workflow failures

The optional schema-2 module reports failed, timed-out and startup-failed
attempts of enabled Acme agent workflows:

```toml
[acme.modules.agent_failure]
enabled = true
```

It owns only `.github/workflows/acme-agent-failure.yml`. With no enabled
agents, it emits no workflow. Otherwise its sorted watch list comes from the
selected agent definitions, not from checkout files. It excludes CI, releases,
external workflows and GitHub's hosted Copilot builder.

Compile fresh agent inputs with the pinned gh-aw compiler, review the sources
and locks, then use `acme sync --compiled-inputs DIR` and repeat
`acme sync --check --compiled-inputs DIR`. Enabling reporting changes watched
sources' native failure-report controls and adds numeric source prefixes to
source-mapped run names. The sources and locks still belong to their agent
modules. Do not edit compiled locks or copy changes into installed assets.
Use a supporting released Acme version for adoption.
Compiler-version notification issues are also disabled, including for Issue
management. The compiler-version check and its failure signal remain active.

**Agree on activation before merging to the default branch.** The reporter
must exist there to receive `workflow_run: completed` events. It replaces
native gh-aw failure issues, rather than adding a second channel. Disabling
the module and recompiling restores native reporting and removes only the
reporter's unchanged owned file.

An attributable attempt produces a fixed comment on its source issue or PR,
including closed items, with an attempt-specific Actions link. Issue management
has no single source item; its failures produce only a fixed reporter summary.
Legacy, ambiguous or missing source metadata also produces no comment and
opens no issue. Attribution does not search titles, branches, logs or agent
text.

The reporter uses only `GITHUB_TOKEN`, with Actions read and Issues write.
It runs no model, checkout, repository code or downloaded artifact, and
publishes no source text, agent text or logs. It does not diagnose, retry or
repair failures.

Delivery is **at most once**, not guaranteed exactly once. The earliest
reporter run reserves an attempt; only its first attempt can post once.
Repeated deliveries and reruns cannot take over after an interrupted
publisher, failed read or uncertain POST. Missing or inconsistent reservation
evidence requires human inspection. Retain reporter runs for the normal Actions
retention period; deleted evidence is outside the deduplication guarantee.
Old source runs or busy repositories can reach GitHub's 1,000-run query cap;
incomplete enumeration produces no comment.

Read-only `acme doctor --compiled-inputs DIR` checks the owned bytes and
reporter enablement. Event delivery, effective token access and publication
remain `UNVERIFIED`. Offline tests do not prove GitHub's startup metadata or
Actions-list consistency. At first approved adoption, record live failure,
timeout and startup-failure evidence where GitHub exposes those conclusions,
and verify comment delivery and repeated-delivery behavior. Failures without
a run/completion event, or a reporter that cannot start, remain visible only
in Actions. See [spec 0040](specs/0040-agent-failure-reporting.md) for the
fallback and reservation limits.

## Manage individual TOML settings

Use `[[acme.settings]]` for additional keys in existing project files:

```toml
[[acme.settings]]
file = "mise.toml"
key = "tools.just"
mode = "managed"
value = "1.43.0"

[[acme.settings]]
file = "Cargo.toml"
key = "package.publish"
mode = "verify"
value = false
```

Preview with `acme sync --check`. `init` and `sync` replace local edits to
managed values, add guidance comments and record the claims in format 2 of
`factory/managed-files.json`. A table value owns the entire subtree. Do not
overlap another claim or a managed file. Removing a claim leaves its value
in place. Verify-only mismatches fail checks and commands but do not block
other managed writes. `doctor` reports drift; `doctor --fix` never edits
these files. `render` checks module prerequisites without copying the files.

## Publish GitHub Releases

For a single-package Rust CLI (`profile = "cli"`, `languages = ["rust"]`), the
optional `[acme.modules.release]` module hands a human squash-merged, labeled
release PR to cargo-dist `0.34.0`. Cargo-dist builds and publishes the release.
It requires empty `acme.github.ruleset.bypass_actors` and does not run
`cargo publish` or require crates.io credentials.

Add this section to your complete config:

```toml
[acme.modules.release]
enabled = true
implementation = "cargo_dist"

[acme.modules.release.cargo_dist]
release_label = "release"
automatic_handoff_enabled = false
```

The project owns the required `dist-workspace.toml`.
Targets, binaries, includes, installers, archives, checksums and publishing
settings belong there, not in factory config. `init` can seed missing config
once and does not run Cargo or the generator. In that file `init` and `sync` manage only
`cargo-dist-version = "0.34.0"` and `dispatch-releases = true` and their
guidance comments. They preserve unrelated settings and formatting. Keep
`publish = false`; cargo-dist needs `dist = true` for that package. Supply an
authored `[profile.dist]` with `inherits = "release"` when requested.

If the project has a root `mise.toml` or `.mise.toml`, `init` and `sync`
also pin `tools.cargo-dist` to `0.34.0`. Keep only one of those files.
Cargo-dist alone does not require mise, and Acme never creates a mise file
or installs the executable. If a local upgrade prevents sync, run
`mise exec github:tylerbutler/acme@ACME_VERSION cargo-dist@0.34.0 -- acme sync`
to restore the pin. Replace `ACME_VERSION` with the approved Acme version you
intend to run. Name both tools in one command so mise cannot select a different
Acme version. For an unpublished build, omit the Acme tool argument and replace
`acme` after `--` with the quoted absolute path of that binary.

If you configure cargo-dist only in `Cargo.toml`, move workspace settings
to `[dist]` in `dist-workspace.toml` and regenerate the publisher. Keep only
package overrides such as `features`, `include` and archive formats in
`[package.metadata.dist]`. Acme does not migrate these settings. `init`
seeds a starter only when neither configuration location exists.

When upgrading from cargo-dist `0.32.0`, set `cargo-dist-version` to `0.34.0`
in `dist-workspace.toml` before regenerating the publisher. The new default
Apple Silicon runner is `macos-15`. Review any project runner overrides.
Sync checks the publisher before it writes the updated pins and snapshot.

Run the pinned generator locally after setup, upgrades or packaging changes:

```sh
mise exec cargo-dist@0.34.0 -- dist generate --mode ci
mise exec github:tylerbutler/acme@ACME_VERSION cargo-dist@0.34.0 -- acme sync
acme sync --check
mise exec cargo-dist@0.34.0 -- dist plan --tag vYOUR_VERSION --output-format=json
```

Review cargo-dist's generated `.github/workflows/release.yml` and any other
generated files. Do not patch generated YAML. Configure `github-action-commits`
in project config for SHA-pinned Actions, including all selected features.
Cargo-dist's ordinary generated jobs inherit its `contents: write` permission;
Acme does not make those build jobs read-only.

Ordinary sync runs the pinned generator's `--check` mode and records its
identity, generation options and input/output hashes in
`factory/external-files.json`. Review and commit that record with the
external files. Sync does not regenerate them or add them to managed
ownership. Repeat the validated sync after reviewed packaging changes or
manual changes to other recorded inputs. Missing tools or failed checks stop
sync before Acme writes.

**Automatic release preparation.** When Changie release intent and cargo-dist
execution are both enabled, Acme adds snapshot recording to the generated
release preparation workflow. It runs after the version bump, optional lock
refresh and project `prepare_command`, but before the release PR is committed
or updated. Normal generated version/lockfile bumps need no manual sync.

With Changie and cargo-dist enabled, sync manages `github:tylerbutler/acme`
in the root mise config from `[acme].version`, alongside the module-declared
Changie and cargo-dist pins. If toolchain management is disabled, the project
must supply the same exact Acme and cargo-dist pins; a missing pin or mismatch
fails before any write.
Disabling either module releases ownership of the Acme pin but leaves its value.

The workflow runs one pinned mise setup before it checks release preparation
and obtains the release App token. Mise installs Acme's prebuilt GitHub Release
binary, not a source build; preparation fails if no usable binary is available.
Without cargo-dist, the release-intent workflow needs neither Acme nor mise.
Adopt a supporting Acme release before using these generated workflows.
Sync removes the old `.github/acme/prepare-release.py` only if its owned bytes
are unchanged; a local edit blocks the upgrade.

The fixed `acme prepare-release [--check] [--config PATH]` operation runs from
the Git checkout root. It requires an existing validated baseline, unchanged
approved config and managed assets, and a concrete Acme pin matching the
running binary. It permits configured Cargo version-field changes and expected
root-package lockfile version updates, but rejects dependency resolution changes,
changes to other external inputs or the generated
publisher. It runs cargo-dist's pinned generation check and non-publishing plan,
then replaces only `factory/external-files.json`. It never compiles agents,
runs full factory sync or regenerates cargo-dist files. Project preparation
commands run in a separate Bash process with failure and pipeline checks.
Their shell operators or exits cannot bypass the fixed recorder. Both
preparation invocations use the checkout-relative config path selected by
file-based render/sync, including when handoff is disabled.

`prepare-release --check` verifies the baseline without cargo-dist or
writes. The workflow runs this preflight before obtaining its App token.
Validation failures leave the prior record intact and stop the release-PR
update. Native/project preparation changes can remain in the failed workspace;
the operation does not promise rollback. This integration applies even with
automatic handoff disabled and does not authorize publication.

`sync --check` and `doctor` verify the snapshot without invoking cargo-dist.
Missing or stale snapshots fail; they never refresh hashes. Release handoff
verifies the record at the approved release merge commit. The integration CI
check still runs cargo-dist's own generation check and non-publishing plan.
Disabling the module preserves the external files and snapshot.

For generated CI with cargo-dist release execution enabled, the required CI
job also runs `python3 .github/acme/release.py check-snapshot`. This fast check
compares the current checkout with the baseline without invoking cargo-dist or
refreshing hashes. It does not replace the full release integration check.
Existing-CI projects retain ownership of their workflow; add the snapshot
command to an appropriate required job if desired. Adopt a released Acme
version that includes this command before adding it to authored CI.
With Changie also enabled, generated CI runs `acme prepare-release --check`
after a SHA-pinned mise setup step. Existing-CI projects must add those steps
to their authored CI.
Before switching away from cargo-dist, remove calls to `.github/acme/release.py`
from authored workflows and configured CI commands. The replacement helper
uses the same path but does not support `check-snapshot`.

Keep recorded text files LF-only. On CRLF checkouts, set `text eol=lf` for
snapshot paths in `.gitattributes` and convert existing files before sync.
Avoid content-changing Git filters on these paths. Acme never rewrites line
endings to make hashes match.

In addition to the managed settings, Acme owns `.github/workflows/acme-release.yml`,
`.github/workflows/acme-release-check.yml`,
`.github/workflows/acme-release-status.yml` and `.github/acme/release.py`.
With `macos_builder = "zigbuild"` in `[acme.modules.release.cargo_dist]`, Acme
also owns `.github/workflows/acme-release-build.yml` and manages
`build-local-artifacts` and `local-artifacts-jobs` in `dist-workspace.toml`.
That job cross-builds the macOS targets on Linux with cargo-zigbuild and runs
`dist build` for the other targets. The binaries support macOS 11.0 (Apple
silicon) and 10.12 (Intel) or later, and packaging fails if a binary needs a
newer version. Cargo-dist still uploads every asset.

The release workflows install prebuilt cargo-dist, cargo-zigbuild and Zig with a
pinned mise setup step. With `[acme.modules.toolchain]` enabled, sync also manages
`tools.cargo-zigbuild` and `tools.zig` in the root mise config. If the project commits a
`mise.lock`, run `mise lock` after sync, because the setup step then installs only
locked tools.

To turn on zigbuild in a project that already has `release.yml`:

1. Set `macos_builder = "zigbuild"` in the factory config.
2. Add these settings to the `[dist]` table of `dist-workspace.toml`:

   ```toml
   build-local-artifacts = false
   local-artifacts-jobs = ["./acme-release-build"]
   ```

3. Regenerate `release.yml` with the pinned `dist generate --mode ci`.
4. Run `acme sync`. It takes over the two settings and adds the build workflow.

If you run `sync` before step 2, it writes no files and its error names the settings.

Render and sync do not generate or reconcile cargo-dist's publisher. Disabling Acme
does not disable cargo-dist's publisher. Use the same render/check/review/sync
flow as above for Acme integration assets.

**Migration requires an explicit, reviewed ownership handoff.** Retired
`publication_enabled`, `dist_config`, `targets`, `binary` and `include` fields
are rejected for this implementation, including disabled configurations.
Preserve project cargo-dist config bytes, remove only its old Acme ownership
entry after owner review, and generate/review cargo-dist's publisher. Normal
sync must not delete an old owned config or silently transfer ownership.
Remove project-owned references to Acme assets before disabling those assets.
Existing custom tap publishers need a separate explicit migration.

Cargo-dist integration accepts an absent `.cargo/config.toml` or the
[supported Cargo settings](specs/0014-rust-library-preset.md#bounded-cargo-config):
standard `b`, `c`, `t`, `r` and `d` aliases, nonzero `build.jobs` (including
`-1`), nonnegative `net.retry` and an empty Linux x86-64 target table. The file
stays project-owned and unchanged, including during release-enabled init.
Legacy `.cargo/config` and execution overrides such as linkers, runners,
rustflags, wrappers, environment entries and source replacement remain
unsupported. Static preflight does not validate ambient Cargo configuration.

`enabled` selects Acme assets. `automatic_handoff_enabled` controls only
Acme-initiated dispatch and handoff retries; omitted or false means off.
Both authenticated current default-branch config and the approved merge must
enable it. Acme uses a unique candidate branch at that exact merge, not moving
`main`. Do not retarget candidate branches or delete them automatically.
An ambiguous retry requires inspection of the existing run/ref/release; do not
blindly dispatch again. Acme refuses a later attempt without retained candidate
evidence; inspect the original attempt before owner-directed recovery.
Direct manual cargo-dist runs remain independent of
this switch, and disabling it does not cancel an already dispatched run.

The initial compatibility boundary is Linux x64/ARM64 GNU, macOS Intel/ARM64
and Windows x64 MSVC. Select targets in cargo-dist config. Cargo-dist validates
packaging; Acme's check workflow verifies generation consistency and a
non-publishing plan. Doctor only reads static local inputs and remote metadata;
it does not run the generator or prove generation consistency.

Status distinguishes handoff, build, GitHub release, optional tap and download
verification. Unknown evidence is not success. Post-release verification cannot
prevent publication, and a failed run can leave a published GitHub release.
Rerun Acme status to re-observe without republishing:

```sh
gh workflow run acme-release-status.yml --repo OWNER/REPO --field run_id=RUN_ID
```

Use the correlated cargo-dist run ID, not the Acme handoff run ID. For cargo-dist failures,
inspect individual jobs and existing release assets before choosing a rerun;
do not assume publishing reruns are safe after partial success. Unavailable
platform execution and installation checks remain unverified.

For the default Homebrew publisher, use cargo-dist `installers = ["homebrew"]`,
`tap = "OWNER/homebrew-tap"` and `publish-jobs = ["homebrew"]`, preserving other
selected entries. Use `github-release = "host"` or its automatic host phase,
not `"announce"`, so GitHub downloads exist before tap publication. The owner
provides the existing tap and `HOMEBREW_TAP_TOKEN` with suitable push access and
branch rules. Acme never reads its value; secret-name visibility does not prove
access. An unselected tap adds no credential requirement. Report GitHub success
separately if the tap fails; do not roll back GitHub publication.

For binary releases with `implementation = "cargo_dist"`, you can use an
Acme-managed GitHub App publisher instead of `HOMEBREW_TAP_TOKEN`. Install the
App on the tap with `contents: write`. In `factory/factory.toml`, set the
repository secret names, not their values:

```toml
[acme.modules.release.cargo_dist]
homebrew_publisher = "github-app"
app_id_secret = "RELEASE_APP_ID"
app_private_key_secret = "RELEASE_APP_PRIVATE_KEY"
```

In `[dist]` in `dist-workspace.toml`, keep the `homebrew` installer and `tap`.
Replace the built-in `homebrew` publish job with `./acme-publish-homebrew`
exactly once, preserving other jobs. For example, if this is your only job,
set `publish-jobs = ["./acme-publish-homebrew"]`. Regenerate `release.yml`
with the pinned cargo-dist version, then run `acme sync` to install the
publisher. `acme doctor` checks the tap and secret names, not App permissions.

To use your own job instead, for example to authenticate to the tap with a
GitHub App, name it in a cargo-dist custom job setting such as
`publish-jobs = ["./publish-homebrew-tap"]`. Acme accepts the workflow that each
`./NAME` entry in `plan-jobs`, `global-artifacts-jobs`, `host-jobs`,
`publish-jobs` or `post-announce-jobs` selects. The project owns that workflow,
its credentials and its retry behavior. Acme does not record its hash or check
what it does. Status reports the conclusion of each custom publish job. A
publisher workflow that these settings do not name still needs a handoff.

When Changie intent and cargo-dist execution are both selected, preparation
applies `release_label`. The selected cargo-dist integration contributes that
label to the combined fixture. Matching definitions coalesce; conflicting
metadata or spelling fails before writes. Apply the fixture
through an approved provisioning operation, or have the owner create the label;
sync never provisions remote labels. Existing release PRs may still need the
label applied manually.
The Changie handoff rejects commas in the label because its action accepts a
comma-separated list. Existing label casing is preserved and accepted at release
validation.

These settings require a supporting Acme binary and reviewed adoption of its
integration assets and cargo-dist-generated publisher. Do not mix the new
contract with older installed assets. Selecting or syncing
assets neither provisions credentials nor publishes releases.

Release handoff requires squash-only merges at both the repository and branch
levels. If GitHub omits repository merge settings from the REST response,
Acme queries GraphQL with the same token. The repository ID and name must
match, and all three merge settings must confirm squash-only merges.
Unavailable or conflicting evidence blocks handoff. A squash-only branch
ruleset does not replace the repository check.

Live publication also requires verified empty `bypass_actors` on active
default-branch rulesets (checked via
read-only `acme doctor` with repository-administration `gh` access; `doctor --fix`
is rejected when release execution is enabled). Gleam projects retain their
separate project-owned publishing paths. See
[Spec 0020](specs/0020-github-release-execution.md) for full inputs,
permissions, activation handoff and assurance limits.

### Trellis releases

Trellis generates the workflows; Acme checks and records them
([spec 0032](specs/0032-trellis-release-execution.md)). This Acme version requires
Trellis 1.11.0.

1. Enable `[acme.modules.toolchain]` with `implementation = "mise"` and install
   mise. Sync adds or updates the Trellis pin. Without this module, pin
   `"github:tylerbutler/trellis"` at the required version in the root mise config
   and install that version yourself.
2. Select the workflows in `gleam.toml`:

   ```toml
   [tools.trellis.ci]
   workflows = ["pr", "release"]
   ```

3. Enable the two modules in the factory config. They take no other settings:

   ```toml
   [acme.modules.release_intent]
   enabled = true
   implementation = "trellis"

   [acme.modules.release]
   enabled = true
   implementation = "trellis"
   ```

4. Run `acme sync` and review the pin, workflows and external record.
   Sync uses `mise exec github:tylerbutler/trellis@1.11.0` regardless of other
   mise selections and can download Trellis. The sync root must be the Git
   repository root. After changing Trellis settings,
   run sync again. Without toolchain management, run the pinned
   `trellis ci generate` yourself before sync.
   When toolchain management is enabled, sync rejects managed changes to
   `gleam.toml`: Trellis cannot check the planned contents before sync writes
   them. Remove managed claims for that file and manage its settings separately.
5. Remove any other workflow that publishes the project.
6. Add the repository secrets `RELEASE_APP_ID` and `RELEASE_APP_PRIVATE_KEY`.
   Projects that publish to Hex also need `HEXPM_API_KEY`. `acme doctor`
   checks the names.

A project whose packages are all `git_only` needs no Hex key. To use one module,
list only its workflows: `pr` and `prepare` for `release_intent`, or `publish`
for `release`. The required check for pull requests is `Trellis`.

Sync checks all workflows Trellis can write or delete, including those of
disabled modules and the retired `trellis-release.yml`. It stops before writes
for manual edits, except updated action pins and `TRELLIS_VERSION`.
Trellis preserves action pins and can replace or remove `TRELLIS_VERSION`;
a value newer than the required Trellis prevents generation.
Sync rejects divergent pins for the same action within a workflow because
Trellis would replace them with the first pin. On Unix, sync also rejects
hard-linked workflows before Trellis can modify another file.
Move other edits into `[tools.trellis.ci]`, or run the printed generation
command and review the diff before rerunning sync.

Sync runs generation in a private Git workspace and replaces checkout workflows
only after generation and its check succeed. A failed or interrupted generator
cannot truncate checkout workflows. Sync does not roll back failed updates.
A pending mark in `factory/external-files.json` makes `sync --check` and `doctor`
fail until sync completes. The pending record also stores the exact before and
after bytes of managed changes. Fix the reported cause and rerun with the same
factory config; sync resumes only when each managed file matches one of those
states. Later manual edits block recovery. If settings changed after only some
workflows were replaced, sync may not distinguish that change from a manual edit.

For legacy raw-hash records, sync can accept simultaneous action-pin and settings
changes when Git history contains workflow bytes that match the recorded hash
and differ from the current file only in permitted pins. It never trusts an
unmatched historical revision. If the matching history is unavailable, run the
printed generation command, review the workflows and rerun sync.
Check mode and doctor run no tools and write nothing. Their hashes ignore
action versions and `TRELLIS_VERSION`; review those pins in the PR diff.

To move from `trellis_hex` or `[acme.modules.release_intent.trellis]`, remove
those tables and follow the steps above. Sync deletes the old Acme workflows if
nobody edited them.

### Rust library with an existing native publisher

A single Rust library can select the same `cargo_dist` module with
`profile = "library"` and `languages = ["rust"]`. Use the supported ordinary
`src/lib.rs` layout, no binary/workspace, and a publishable package. Acme does
not add a dummy binary or a second crates.io publisher.

Bring existing project-owned cargo-dist configuration and one reviewed
reusable crates.io publisher, for example `.github/workflows/publish-crate.yml`.
The workflow must accept cargo-dist's required string `plan` input.
Configure its credentials, permissions, exact checkout and publication/retry
behavior yourself. Acme binds the file's bytes, not its correctness.

In the existing `[dist]` table, retain the pinned version, GitHub CI, dispatch
setting, supported targets and SHA Action pins described above, and set:

```toml
pr-run-mode = "skip"
github-release = "announce"
installers = []
publish-jobs = ["./publish-crate"]
```

Do not configure a tap or additional custom phase hooks. The custom job name
must be a simple filename stem without an extension or path. GitHub Release
announcement follows the project publisher. Cargo-dist passes `plan` and
inherited secrets; review its generated caller permissions together with the
reusable workflow before activation.

Replace the CLI's generator and plan commands with explicit package-version
tags, using the literal Cargo package name and version:

```sh
mise exec cargo-dist@0.34.0 -- dist generate --mode ci --tag PACKAGE-vVERSION
mise exec github:tylerbutler/acme@ACME_VERSION cargo-dist@0.34.0 -- acme sync
acme sync --check
mise exec cargo-dist@0.34.0 -- dist plan --tag PACKAGE-vVERSION --output-format=json
```

The integration check and Changie snapshot preparation derive this tag
automatically. Native untagged/`vVERSION` library plans and the manual dispatch
default `dry-run` remain unsupported. Disabling native PR planning prevents its
untagged failure; Acme's read-only explicit-tag check replaces it.
Do not dispatch a publishing tag to test setup.

Cargo-dist emits `$/.github/workflows/publish-crate.yml`. This is GitHub's
self-repository syntax, not a generator bug. It requires github.com and runner
2.336.0 or later. Actionlint 1.7.12 needs this exact-path diagnostic exception:

```sh
actionlint -shellcheck= -pyflakes= \
  -ignore '^reusable workflow call "\$/\.github/workflows/publish-crate\.yml" at "uses" is not following the format ' \
  .github/workflows/release.yml .github/workflows/publish-crate.yml
```

Adapt only the literal publisher stem when you use a different approved file.
Do not suppress unrelated paths or alter generated YAML.

The format-1 external snapshot adds that project-owned publisher as an input
and records the explicit tag in generation options. Publisher drift blocks
verification and handoff. Changie preparation protects its bytes against
trusted HEAD while advancing only permitted version/tag metadata. Reviewed
publisher changes require ordinary validated sync.
For a publisher rename, regenerate cargo-dist's workflow first, then sync.
Read-only checks and release preparation cannot adopt the rename.

Library status can confirm a correlated asset-free public GitHub Release.
It reports the publisher job separately, keeps crates.io publication
**unverified**, and marks binary downloads **not selected**. Green jobs do
not verify registry bytes, installation or platform execution.
Hosted permissions, publication and native retry/partial-failure behavior
still need separate owner-approved qualification. A supporting Acme release,
reviewed adoption and explicit activation are required; this source change
does not migrate a target or modify installed factory assets.

<a id="proposed-migration-from-schema-0-to-1"></a>

## Manual migration from schema 0 to 1

[Spec 0035](specs/0035-factory-config-v1.md) defines the breaking input contract
in current source. Normal adoption still requires an owner-published supporting
release. Schema version 1 is a document format, not an Acme release number.
There is no conversion command, compatibility reader or automatic rewrite.

### Compare requirements before editing

Use the old pinned binary and its reviewed inputs to establish a clean
`sync --check` baseline. Keep the previous approved revision, binary and
review directory available. Record selected modules, check contexts and
integration IDs, secret **names**, credit limits and activation flags.
Do not copy another project's credentials, permissions or activation choices.

Compare every old `gate`, `needs` and `provides` with the
[built-in graph](specs/0035-factory-config-v1.md#manifest-resolution).
Remove redundant declarations, not requirements. A custom capability, gate
or ordering constraint has no project override in v1. **Stop the upgrade**
if the project depends on one; get a reviewed resolution before deleting it.
For example, Acme's schema 0 `modules.spec.needs = ["triaged-issue"]` orders
Spec after Intake. V1 permits human Spec without Intake. Keeping Intake
enabled does not restore that ordering guarantee. Review this difference
even if the generated files look identical.

### Edit the approved document by hand

Only change the `acme` namespace. Preserve foreign tables, keys, comments
and formatting. Paths in this table are relative to `acme`. Replace old
keys; never keep both spellings. The v1 reader rejects mixed layouts.

| Schema 0 | Schema 1 |
| --- | --- |
| `schema_version = 0`, `toolchain.acme.target_version` | Set `schema_version = 1` and `toolchain.acme.version` to the supporting binary version without `v`. Keep `bootstrap` unchanged. |
| `toolchain.gh_aw.version` | Remove the whole gh-aw table. For selected agents, verify the installed compiler against their manifest requirement. |
| Required disabled stubs | Omit an off module or retain just `enabled = false`. To keep other settings, migrate a complete configuration. Every present module needs explicit `enabled`, including `release`. |
| `modules.*.gate`, `.needs`, `.provides` | Remove after the comparison above. Remove `implementation = "human"` from Spec and Merge. Keep approval settings and `auto_merge = false`. |
| `engines.intake` and `engines.build_cloud` | Move to `modules.intake.engine` and `modules.build_cloud.engine`. Rename `engine` to `provider`, `token_secret` to `inference_token_secret`, and Build-cloud `model` to `builder_model`. Keep optional `controller_model` and `detection_model` distinct. |
| `modules.build_cloud.token_secret` | Rename to `modules.build_cloud.assignment_token_secret`. Preserve both names even if they originally matched. Keep staging, workflow, assignment, token status and limit fields on the module. |
| `engines.review.enabled` and `modules.review.enabled` | Review stays off. Resolve conflicts explicitly. Retain only `modules.review.enabled = false` and, if needed, `.engine.provider` and `.engine.model_policy`. Remove `engines` entirely. |
| `budget`, `risk` | Keep the approved budget if either agent is enabled, even if staged. Otherwise it can be omitted. Keep the risk policy for every project. |
| `modules.ci.required_checks` and `github.ruleset.required_status_checks` | If the latter exists, confirm identical ordered contexts and replace the CI strings with those objects verbatim. Otherwise keep the strings. Remove the ruleset list. An object without an ID accepts any integration; only the bare string `"CI"` means `15368`. |
| Generated CI with implicit Rust, `modules.ci.msrv` | Set `implementation = "rust"` explicitly and move `msrv` to `modules.ci.rust.msrv`. Keep common steps, checks and workflow calls on CI. |
| `modules.ci.gleam` | Keep for `gleam`; move the matrix to `.trellis_workspace` for that implementation. Existing CI has neither a selector nor generated options; retain empty `commands` and `step_names`. |
| `modules.release.implementation = "cargo-dist"` | Use `"cargo_dist"` and move `release_label` and `automatic_handoff_enabled` into `modules.release.cargo_dist`. Preserve the reviewed flag; omission means false. Do not rename the external tool or move project packaging into Acme. |
| Coordinated release `modules.release.binary` and `.include` | Move both under `.rust_coordinated` only for `cargo_dist = "generated"`. Do not add `targets` or `dist_config`. |
| `modules.release_intent` | Retain the common fields and only the selected `.changie` table. Keep release App names and native tool settings; do not add a `.settings` table. |

For example, these **partial** Build-cloud tables show two different roles.
The other required fields are in [example C](specs/0035-factory-config-v1.md#example-c-build-cloud-without-intake).

```toml
# Before: schema 0
[acme.engines.build_cloud]
engine = "copilot"
model = "gpt-6.1-sol"
token_secret = "BUILD_INFERENCE"

[acme.modules.build_cloud]
token_secret = "BUILDER_ASSIGNMENT"
```

```toml
# After: schema 1
[acme.modules.build_cloud]
assignment_token_secret = "BUILDER_ASSIGNMENT"

[acme.modules.build_cloud.engine]
provider = "copilot"
builder_model = "gpt-6.1-sol"
inference_token_secret = "BUILD_INFERENCE"
```

### Review and apply the upgrade

1. Use the matching new binary in an isolated checkout. If agents remain,
   run `acme compile --config PATH --output NEW_DIR` and review the new
   sources, locks, helpers and record. Pass `--compiled-inputs NEW_DIR`
   to the following commands. Without agents, skip compilation and that flag.
2. Run `acme render --config PATH --output EMPTY_DIR` and
   `acme sync --check --config PATH`. Expect drift for changed helpers and
   inventory. Review every difference against the previous revision.
   Resolve validation or ownership errors before applying anything.
3. After review, run `acme sync --config PATH`, repeat the check and require
   a clean result. Review the config, generated files and ownership changes
   together. Never edit lock files or ownership hashes to make a check pass.
   Disabling a module permits removal only of its recorded, unmodified files.
   Plan any remote deactivation separately.
4. If the upgrade cannot proceed, return to the previous approved revision,
   matching binary and reviewed inputs together. Inspect any partial local
   writes first. Sync does not promise rollback. Do not feed v1 to the old
   binary or restore old review records alongside new settings.
