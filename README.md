# acme

Deterministic software-factory CLI in Rust. `acme` reads an approved `[acme]` configuration from `factory/factory.toml` and initializes, renders, syncs, compiles, and verifies repository workflows and guardrails. The binary does not call an LLM, provision credentials, or activate automation.

Start with the [adoption guide](docs/adoption.md) to configure a project, or read the [architecture overview](docs/factory-architecture.md) and [bootstrap operations](docs/bootstrap.md) for design and live-factory details.

## Commands

Run `acme --help` to list commands, or `acme sync --help` for a command's
options and an example. Both forms also accept `-h`. Help accepts no other
arguments, needs no repository, config or external tools, and writes no files.
Clap generates help, usage and argument diagnostics from the command definitions.
Invalid arguments exit with status 2; command execution failures exit with status 1.

| Command | Purpose |
| --- | --- |
| `acme map [--config PATH] [--format FORMAT] [--all] [--details] [--module NAME]` | Show configured handoffs as `text` (default) or `mermaid` without contacting GitHub. |
| `acme init [--config PATH]` | Prepare an unmanaged repository from an approved config (agent modules off) and write `factory/managed-files.json`. |
| `acme render --output DIR [--config PATH] [--compiled-inputs DIR]` | Render the deterministic file inventory into a new or empty directory without modifying the checkout. |
| `acme sync [--check] [--config PATH] [--compiled-inputs DIR]` | Apply or verify managed files in the current checkout and update `factory/managed-files.json`. |
| `acme prepare-release [--check] [--config PATH]` | Validate Changie/cargo-dist release preparation and record only `factory/external-files.json` before the release PR is created. |
| `acme compile --output DIR [--config PATH]` | Compile enabled `gh-aw` agent workflows into an isolated review directory with `compiled-workflows.json`. |
| `acme doctor [--fix] [--config PATH] [--compiled-inputs DIR]` | Run read-only checks against local assets and GitHub settings using authenticated `gh`. Pass `--fix` with owner approval to repair supported remote drift. |

Each command reads `factory/factory.toml` by default, operates on the current working directory, and validates its supported inputs before writing. The CLI does not install tools or merge PRs. Sync and release preparation run their fixed external validation commands.

## Read the factory map

Run `acme map` to see one row per enabled module, grouped by stage. Read each
row across, not as a sequence of steps that automatically trigger one another.
For example, Intake can triage an issue but cannot assign a builder:

```text
  INPUT                        MODULE                     OUTPUT
  New issue by admin         → Intake           [agent] → Triage
  Owner adds ready-for-agent → Build-cloud      [agent] → Copilot assignment
  PR + required checks       → Merge            [human] → Merged change
```

`[auto]` marks other automation. `--all` includes disabled and omitted modules
as `[off]`. `--details` adds the implementation, trigger, declared gate,
capabilities and selected tool requirements. Use `acme map --module build_cloud`
to focus on one module by its config name. Use `--config PATH` to inspect
another config, even outside a checkout. Set `NO_COLOR=1` to disable terminal
colors. Redirected output is always plain text.

The map uses local configuration and the running binary's bundled manifests.
It needs no compiled workflows, matching installed version or external tools.
The map does not verify GitHub settings, workflow activation, execution or
results. Use `acme doctor` for drift checks.

### Draw the factory in Markdown

Run `acme map --format mermaid` and paste the output inside a `mermaid` code
fence. GitHub draws the diagram. For example, a [project that keeps its own
CI](tests/fixtures/factory-v2-no-agents.toml) and requires human merge has
just two enabled modules:

```mermaid
flowchart LR
  ci["Existing CI"]
  merge{"Human merge"}
  pr(["Pull request"])
  pr --> ci
  ci -->|"Required checks pass"| merge
  main(["main"])
  merge --> main
  accDescr: Configured state. Not verified against GitHub.
  classDef automation fill:#ddf4ff,stroke:#0969da,color:#24292f
  class ci automation
  classDef human fill:#fff8c5,stroke:#9a6700,color:#24292f
  class merge human
  classDef artifact fill:#dafbe1,stroke:#1a7f37,color:#24292f
  class pr,main artifact
```

<details>
<summary>See a schema-2 eight-module factory, from issue forms to cargo-dist</summary>

This snapshot of the [schema-2 example](tests/fixtures/factory-cargo-dist.toml) shows the owner-label
route, not every way to assign work. Intake sends triage back to the issue.
The owner decides when to apply `ready-for-agent`. Blue marks automation,
purple marks agents, yellow marks human decisions and green marks work products.

```mermaid
flowchart TB
  toolchain["Toolchain<br/>Mise"]
  issue_forms["Issue forms"]
  intake["Intake<br/>Copilot"]
  build_cloud["Build-cloud<br/>Copilot assignment"]
  ci["CI<br/>Rust"]
  merge{"Human merge"}
  release_intent["Release intent<br/>Changie"]
  release["Release<br/>cargo-dist"]
  issue(["Issue"])
  issue_forms --> issue
  issue -->|"New issue by admin"| intake
  intake -.->|"Triage"| issue
  issue -->|"Owner adds ready-for-agent"| build_cloud
  builder["Copilot builder"]
  build_cloud --> builder
  builder --> pr
  pr(["Pull request"])
  pr --> ci
  ci -->|"Required checks pass"| merge
  pr -->|"Human review"| merge
  main(["main"])
  merge --> main
  main -->|"Changie fragments"| release_intent
  release_pr(["Release PR"])
  release_intent --> release_pr
  release_merge{"Human merge of qualifying PR"}
  release_pr --> release_merge
  release_merge --> release
  accDescr: Configured state. Not verified against GitHub.
  classDef automation fill:#ddf4ff,stroke:#0969da,color:#24292f
  class toolchain,issue_forms,ci,release_intent,release automation
  classDef agent fill:#fbefff,stroke:#8250df,color:#24292f
  class intake,build_cloud,builder agent
  classDef human fill:#fff8c5,stroke:#9a6700,color:#24292f
  class merge,release_merge human
  classDef artifact fill:#dafbe1,stroke:#1a7f37,color:#24292f
  class issue,pr,main,release_pr artifact
```

</details>

Arrows show possible handoffs, not installation dependencies or verified runs.
For architecture docs, add `--details` for triggers and declared gates, or
`--module release` for one input and output. Gray dashed boxes have no active
handoff. `--all` also shows omitted and disabled modules. Rerun the command
after changing config to refresh a pasted diagram.

## Modules and implementations

This catalog describes the schema-2 source contract, which this repository's
installed factory also uses. Use a supporting released binary or an explicitly
reviewed source build; see [migration](docs/adoption.md#manual-migration-from-schema-1-to-2).
Configure modules under `[acme.modules]`. Each module declares its labels;
Acme combines them into one factory-owned `.github/labels.yml`. Forms are
independent, and Merge consumes CI's declared checks.

See the [module naming recommendation](docs/module-naming.md) for the proposed
subject/operation names and LLM suffix. The keys below remain the accepted names.

| Responsibility | Selection | Owned files or boundary |
| --- | --- | --- |
| CI | `ci`: `management = "generated"` (Rust) or `"existing"` (Rust, Gleam) | Generated: `.github/workflows/ci.yml`, `.github/actions/setup-rust/action.yml`. Existing: no CI files. |
| Tool pins | Optional `toolchain`: `implementation = "mise"` | Supported selected-tool keys in root `mise.toml` or `.mise.toml`; never Rust's primary toolchain or the whole file. |
| Issue intake | `intake`: bundled Copilot `gh-aw` workflow | `.github/workflows/intake.{md,lock.yml}`. Declares its labels; does not require forms. |
| Issue forms | Optional `issue_forms`, explicitly `enabled = true` | `.github/ISSUE_TEMPLATE/{idea,bug,spec-request,tracking}.yml`; optional module-local chooser policy. Declares its static labels. |
| Issue management | Optional `issue_management` | `.github/workflows/issue-management.{md,lock.yml}`, `.github/acme/issue-management.py` and `.github/acme/issue_management/`. A bundled Copilot `gh-aw` workflow. See [setup](#issue-management). |
| Spec issues | Optional `spec_issues` | `.github/workflows/acme-spec-issues.yml` and `.github/acme/spec-issues.py`. See [setup](#spec-issues). |
| Next build | Optional `next_build` | `.github/workflows/acme-next-build.yml` and `.github/acme/next-build.py`. See [setup](#next-build). |
| Agent failure reports | Optional `agent_failure` | `.github/workflows/acme-agent-failure.yml`, watching only enabled Acme agent workflows. See [adoption](docs/adoption.md#report-agent-workflow-failures). |
| Implementation | `build_cloud`: bundled Copilot assignment workflow | `.github/workflows/build-cloud.{md,lock.yml}`, `scripts/check-build-approval.py`. |
| Advisory review | Optional `review`: named `copilot_code_review` reviewer | `.github/rulesets/acme-review.json` for automatic reviews; no workflow or merge gate. See [adoption](docs/adoption.md#add-copilot-code-review). |
| Merge | `merge`: `enabled = true`, fixed human stage | `.github/rulesets/main.json`, using CI's declared contexts. Human review and merge remain required. |
| Release intent | Optional `release_intent`: `"changie"` or `"trellis"` | `.github/workflows/changelog-check.yml`, `.github/workflows/release-intent.yml` and `.github/acme/link-changelog-prs.py`. Prepares release PRs without publishing ([spec 0026](docs/specs/0026-release-intent-module.md)). Trellis generates its own workflows; Acme owns none ([spec 0032](docs/specs/0032-trellis-release-execution.md)). |
| Release execution | Optional `release`: `"cargo_dist"`, `"rust_coordinated"` or `"trellis"` | Acme handoff/check/status workflows and `.github/acme/release.py`. Native publishers own their outputs. Cargo-dist uses the fixed `release` label and validated human-merged handoff; other variants retain their options and qualification boundaries. |

Modules are built-ins; Acme has no plugin registry. Selecting a module does not provision secrets, authorize paid runs, activate workflows, or publish releases. Spec authoring and build authorization remain human policy, not a selectable Spec module. The optional `next_build` module starts only issues that already qualify through the merged-spec route; the automatic-dispatch designs in specs 0010/0011 remain retired. See [ADR 0002](docs/adr/0002-modular-factory-composition.md) for module contracts.

Identical label definitions coalesce; conflicts fail before writes. There is no
selectable labels module. Omitted forms are disabled. Set
`acme.modules.issue_forms.blank_issues_enabled` to `false` or `true` to
select the module-owned chooser policy. Enabled forms with that setting
omitted emit forms but no chooser file.

### Issue management

Choose an open `tracking` issue in `acme.repository` for reports.
Labels come from the selected modules; no phantom Spec provider is required.
Built-in manifests own dependency edges; project `needs`, `provides` and `gate`
overrides are forbidden. Build-cloud is optional.
For example, in the approved factory config:

```toml
[acme.modules.issue_management]
enabled = true
report_issue = 42
schedule = { day = 2, hour = 6, minute = 15 }
```

Use your own issue number. If your config has an
`[acme.modules.issue_management.coverage]` table, delete it. The module assesses open
issues only and does not create issues for specs.
The example schedules Tuesday at 06:15 UTC (Sunday is 0). Omit `schedule`
for manual runs only. This module is a `gh-aw` workflow: run `acme compile --output DIR` and review its
output before `acme sync --compiled-inputs DIR`, even if it is your only agent module.
Start it by its file name, `issue-management.lock.yml`. An upgrade from version 0.17 or
earlier removes an unmodified `issue-management.yml`.
`acme sync --check` and read-only `acme doctor` detect local drift. Disabling
the module removes its unchanged managed files on the next sync.

The agent reads its Copilot token from the `ACME_ISSUE_COPILOT_TOKEN`
repository secret. To use another secret, name it (never its value):

```toml
inference_token_secret = "GH_PAT"
```

Use a dedicated token that has only Copilot access if you can. `gh-aw` keeps the token
outside the agent's container, and the agent has only file lookup tools and one submit
tool. A dedicated token limits the damage if those limits fail while the agent reads
untrusted issue text. A shared
token can have wider access, such as permission to assign builders. The setting cannot
name `ACME_ISSUE_JOURNAL_KEY`. Read-only `acme doctor` checks that the selected
repository secret exists, but not what the token can do. It reports `UNVERIFIED` if it
cannot read the secret names.

The installed workflow reads `AGENTS.md` and `docs/specs/` from the default
branch. Manual runs default to preview, and can select a label to assess only the open
issues that have it. If the open issues do not fit the evidence limit, the report lists the
issues that the run did not assess and the run is `incomplete`. A result with a wrong
quote or an invalid field is rejected for its issue only. The report gives the reason, and
the run is `incomplete`, but valid repairs for other issues still apply. The `check`
artifact keeps the agent's raw submission. Preview makes no issue writes but
uses paid inference.

Adoption activates the module; no repository variables are required. Manual runs write
repairs only if you select `apply`. **If you set `schedule`, each scheduled run writes
repairs.** To review results first, omit `schedule` and start manual previews. Runs that
write need an `ACME_ISSUE_JOURNAL_KEY` secret: a unique random value of at least 32 bytes.
To stop the module, disable its workflow in GitHub, or set `enabled = false` and sync.
The Rust CLI never runs Copilot.

### Spec issues

This optional module makes sure that no spec merges without an issue that tracks its
work. It uses no model and no stored secret.

```toml
[acme.modules.spec_issues]
enabled = true
comment_on_skip = false
```

The module opens a spec-authoring issue and links it as a blocker for each eligible
open `needs-spec` issue. It scans on label events and every six hours, including issues
labeled before adoption and labels added by Intake. It accepts the last labeler only
with current write access, or `github-actions[bot]`. It skips tracking and authoring
issues, reuses existing spec issues, and skips issues already named by a default-branch
spec or an open spec PR. Closing the spec issue declines it.

The opening job uses `issues: write`. Each run creates at most 10 issues, oldest first,
with fixed bodies and no assignee. The
[hard-block amendment](docs/specs/0022-spec-implementation-issue-lifecycle.md#needs-spec-hard-assignment-block)
requires `task` and `documentation` on authoring issues, without `needs-spec`;
the source keeps `needs-spec` and its native blocker link. `documentation` is not
an assignment gate. Current bundled and released creation assets still use `task`
and `needs-spec` until #539 and a separate released-version upgrade, respectively.
Provision the labels declared by the version you adopt.
Serialized runs repair missing links and recover lost create responses
without retrying creation in the same run. The summary reports each outcome.
`comment_on_skip` defaults to `false`; when enabled, the job adds one fixed comment per
reason for outside labelers and existing specs, at most 10 comments per run.

Open the implementation issue when you write the spec. Then name it in the spec:

```markdown
Implementation issue: https://github.com/OWNER/REPO/issues/5

## Prerequisites

- https://github.com/OWNER/REPO/issues/12
- The owner approves the sample output.
```

The `Spec issues` check runs on each PR. For each spec under `docs/specs/` that the PR adds
or edits, it fails if the line is missing or the link is not an issue in the repository. A new
spec needs an open issue. If an edited spec names only closed issues, the check gives a
warning. For a spec that needs no implementation, write `Implementation issue: none, REASON`.
A spec can name more than one issue. To stop a merge, make `Spec issues` a required check in
your ruleset; Acme does not do that.

The `Prerequisites` section is optional. After the spec change merges, the workflow adds a
"blocked by" link from the implementation issue to each open issue that the section links.
The check shows those links before the merge. The link job never removes a link, and never
creates, edits or closes an issue. It does not link PRs, issues in other repositories or
entries without a link. If the workflow fails, correct the cause and run the job again.

To run the check on your committed changes before you open the PR:

```sh
GH_TOKEN="$(gh auth token)" python3 .github/acme/spec-issues.py check \
  --repository OWNER/REPO --base origin/main
```

See [spec 0022](docs/specs/0022-spec-implementation-issue-lifecycle.md).

#### Outside-tool declarations and evidence

Opt in to checking the outside tools that a spec relies on:

```toml
[acme.modules.spec_issues]
enabled = true
outside_tools = ["Trellis", "gh-aw"]
```

Omitting `outside_tools` preserves the existing check and rendered workflow bytes.
An empty list enables declarations without searching for tool mentions. Names are
unique ignoring case, contain 1–64 ASCII letters, digits, spaces, dots, hyphens or
underscores, and start and end with a letter or digit.

A new spec, or an edit that names a new open implementation issue in that spec,
requires one `Outside tools` section. Other edits without a section warn. An
implementation declaration of `none, REASON` is exempt.

```markdown
## Outside tools

- Trellis: claim "Acceptance 6"; pin `modules/release-intent/module.toml`; test `tests/trellis_sync_rules.rs`; check "Spec tool evidence"
- GitHub Actions: claim "Event delivery"; untested, live-only, needs a live repository
```

Use one single-line entry per claim, in the fixed field order above. Multiple test
paths use inline code separated by commas. The pin selects the tested version;
native files such as `.python-version` need not contain the tool's name. Pin and
test paths must name safe regular files in the PR commit, not symlinks. If there
are no tool-dependent claims, write `None, REASON` in the section. The check warns
once for each unlisted configured tool mentioned outside code blocks, comments and URLs.
It checks declarations only: it runs no listed tests or spec commands, prints no
spec text, and supplies no execution evidence. The link job ignores declarations.
For a local declaration check, add `--outside-tools '["Trellis","gh-aw"]'` to the
command above, or `--outside-tools '[]'` without mention search.

Before merge, each named, dedicated project-owned CI check must pass for the
current revision. Make these checks required through the project's normal
ruleset configuration. Run fixed test commands in ordinary unprivileged PR CI,
including fork PRs, without secrets. Tests read the declared pin and run the real
tool; report the resolved version and listed tests executed. Missing tools,
download failures, wrong versions, failed or skipped tests, and zero executed
tests for a tested entry must fail. Old results, skipped jobs and green aggregate
CI are not evidence. Refresh evidence after spec, test or pin changes.

Map claims to behavioral assertions, not smoke tests. Preservation claims test
both what a tool's check accepts and what its next operation changes or deletes.
For a known counterexample, show the command and result that reject the original
rule, then those that accept the correction. Spec authors can add listed tests
and their ordinary PR CI integration, without product implementation or managed
asset hotfixes. See the focused project-owned example in
[`tests/fixtures/spec-tool-evidence/`](tests/fixtures/spec-tool-evidence/).

`untested, live-only, REASON` warns and remains an owner-reviewed, unverified gap.
Only genuinely live-service claims qualify; runnable local-tool claims need tests.
The helper does not judge coverage, inspect CI policy, generate test jobs or
change rulesets. See [adoption guidance](docs/adoption.md#spec-issues-and-outside-tool-evidence).

### Next build

This optional module starts hosted Copilot on the next qualifying issue after a
default-branch merge. It also runs when an issue closes, when `blocked` or
`needs-spec` is removed, after the Spec issues workflow completes, or through a
manual workflow run. Every run scans the full queue in ascending issue-number
order; the event issue does not get priority.

Enable `build_cloud` and `spec_issues`, then configure:

```toml
[acme.modules.next_build]
enabled = true
max_active_builds = 3
```

The limit must be positive and defaults to `3`. The module uses Build-cloud's
`builder_model` and `assignment_token_secret`. Add the named assignment secret
before enabling the workflow. That secret is available only to the assignment
step. This module assigns hosted Copilot directly, so Build-cloud's AI-credit
limit does not apply; `max_active_builds` is its only spending control.

The queue requires an open issue with `task` and without `tracking`,
`needs-spec` or `blocked`. The issue must pass the Build-cloud approval checks,
must not be a spec-authoring task, and every prerequisite named by every
authorizing spec must be a closed issue or merged pull request in this
repository. It does not rely on "blocked by" links being present. Each prerequisite
entry needs exactly one issue or pull request link; the script ignores other text in
the entry. Put a manual condition in its own entry, without a link, so that it holds
the issue.

Each assignment has a start comment. Confirmed rejections are marked `not
started` and can be retried by a later run. A `starting` or `uncertain` comment
is never retried automatically. If an active issue has no open pull request
that closes it, the report flags it and keeps its slot. A person must confirm
that no build is running, then remove the Copilot assignment and start comment
before trying again.

Run a read-only preview from the repository root with a `GH_TOKEN` that can
read the repository:

```sh
GH_TOKEN="$(gh auth token)" python3 .github/acme/next-build.py preview
```

Preview writes nothing. It reports the active queue and the issues that would
start. Read-only `acme doctor` checks rendered-file drift; it does not contact
GitHub on behalf of this module.

## Shared factory configuration

Acme reads the case-sensitive `[acme]` table in `factory/factory.toml` (or `--config PATH`) and validates the document against [`schema/factory.schema.json`](schema/factory.schema.json). Other root keys belong to other tools; Acme preserves them and does not rewrite or migrate the file.

The current source requires integer `acme.schema_version = 2` before decoding
owned settings and a concrete root `acme.version`. Schema 0/1 and mixed layouts fail with manual migration guidance;
there is no compatibility reader or automatic rewrite. See the
[manual migration guide](docs/adoption.md#manual-migration-from-schema-1-to-2)
and the [no-agent v2 fixture](tests/fixtures/factory-v2-no-agents.toml).
This repository's installed `factory/factory.toml` uses schema 2 and pins Acme
v0.14.0, the first release that supports it. Equal source and released version
strings do not prove feature compatibility.

Omit an off module or declare only `enabled = false`. Other disabled settings
must form a complete, locally valid retained configuration. They supply no
capabilities, compiler requirements, secret checks or outputs. Enabled Intake
and Build-cloud each require a module-local `.engine` with `provider = "copilot"`
and `inference_token_secret`, plus its own explicit positive
`max_ai_credits_per_run`. No cap defaults or shared allowance are inferred.
Build-cloud also requires module-level `builder_model` and `assignment_token_secret`; these secret
names may differ. No global engines or compiler pin belong in project config.
Global profile/language/autonomy/solo, budget/risk/bootstrap, staging and
workflow/assignment-switch fields are not accepted. Native project files and
module implementations supply the relevant project inputs.

Optional `[acme.github.repository]` and `[acme.github.ruleset]` tables declare repository and branch-ruleset expectations for read-only `doctor` checks ([spec 0025](docs/specs/0025-configurable-repo-and-ruleset-settings.md)). Acme writes the managed ruleset fixture to `.github/rulesets/main.json` even if the configured ruleset name differs.

## Native projects and CI

### Rust projects

Acme reads native Cargo targets and `rust-toolchain.toml`, not a global profile
or language list. Single-package Rust CLI and library projects are supported
across `init`, `render`, `sync`, `compile`, and read-only `doctor`.
Generated CI retains supported CLI/library layouts, including mixed library
and binary targets, without implicitly enabling publication. Locked steps
require a valid Cargo.lock, and generated Rust CI requires an exact native
primary channel with `rustfmt` and `clippy`. There is no fallback channel.
Existing-CI and publication validators retain their separate, narrower
project contracts, including their edition/MSRV/target requirements.
Preflight rejects unsupported workspaces, custom Cargo configuration and path
dependencies.

Select CI ownership through `acme.modules.ci.management`:

- **`"generated"` (default)**: selects `implementation = "rust"` for Rust projects and renders `.github/workflows/ci.yml` and `.github/actions/setup-rust/action.yml`. Ordered `steps = [{ name = "Tests", command = "cargo test --locked --all-features" }]` replaces parallel command/name arrays. Optional Rust inputs belong in `.rust`, such as `.rust.msrv`. The generated implementation declares the fixed `CI` context; projects approve their own supported steps.
- **`"existing"`**: declares one or more distinct `checks`, with no generated implementation, options or placeholder step arrays. Merge and ruleset/doctor checks consume those exact contexts, while Acme leaves authored CI files untouched.

CI's declared checks are the only ordered status identity list. Bare `"CI"`
binds App ID `15368`; other bare contexts accept any integration. A detailed
entry such as `{ context = "CI", integration_id = 15368 }` binds a positive
App ID; omitting its ID accepts any integration. Duplicate contexts are invalid.

Switching a synced project from `generated` to `existing` CI requires a manual ownership handoff; `sync` rejects recorded generated CI files before writing. Switching from `existing` to `generated` adopts existing CI files on exact byte match.

### Gleam library with existing CI

Select `acme.modules.ci.management = "existing"` with distinct `checks` for
a native Gleam library ([spec 0024](docs/specs/0024-gleam-library-existing-ci.md)).
Do not add global language/profile fields or empty generated arrays.
Acme does not add general generated Gleam CI or Gleam CLI support.

Preflight requires readable regular `gleam.toml` and `.github/workflows/ci.yml` files at the checkout root and needs no Rust inputs. Acme owns no CI files in this preset, and `doctor` reports workflow structure and execution as `UNVERIFIED`.

## Workflows and safety

### Local sync

`acme sync` records owned files in `factory/managed-files.json` (format 1 for whole files, format 2 when managed settings exist). Run `acme sync --check` to preview file and setting changes without writing; it exits nonzero on output or metadata drift.

With a newer binary, sync first upgrades a schema-2 config pinned to Acme
0.14.0 or later. It preserves unrelated bytes, reports changes and notices,
and moves `acme.version` with the converted settings. Copy behavior notices
into the PR description. If a required setting needs a decision, sync writes
only the config and fails; fill it in and rerun. Check mode reports the same
upgrade without writing or checking generated outputs. See
[config upgrades](docs/adoption.md#upgrade-a-schema-2-config) for the full flow.

`init` and `sync` restore managed TOML keys without owning the whole file.
Module manifests require Changie 1.27.0, Trellis 1.11.0 and cargo-dist 0.34.0.
Optional `modules.toolchain` with `implementation = "mise"` manages selected
supported pins and may create a missing `mise.toml`; no required pins means
no empty file. For agent modules, it also manages the
`"github:github/gh-aw"` pin with `bin = "gh-aw"`. Omission/disable leaves native
pins project-owned and validates active consumers, but does not require the
gh-aw pin. Disabling verifies owned pin values, removes only their
ownership records and "Managed by Acme" comments and preserves everything else; modified or
missing pins require a manual handoff. Existing release-owned Mise claims
transfer only after path/value/record validation. Release keeps its publishing
keys in `dist-workspace.toml`; other packaging choices stay with the project.

- First sync adopts existing files on exact byte match.
- Sync verifies each owned file's recorded hash before updating or removing it, recreates missing owned files, and removes unmodified recorded outputs when you disable a module.
- `render` and `init` require root `acme.version` (without a `v` prefix) to match the running binary. Sync upgrades supported older pins first. There is no bootstrap exemption. Root-aware render validates planned native settings without editing the checkout.
- Sync rejects symlinks, non-regular targets, and malformed records before writing. It stages replacements in sibling files, renames them into place, and writes `factory/managed-files.json` last. It provides no rollback on I/O failure and no concurrent-writer protection; some failures need manual recovery. Trellis-specific recovery is described below.

See [spec 0004](docs/specs/0004-m3-render-sync-contract.md) for render/sync rules and [spec 0005](docs/specs/0005-m4-init-template-contract.md) for `acme init`.

### External-tool outputs

Modules can declare external tools and their input/output paths without taking ownership of those files. The cargo-dist and [Trellis](docs/adoption.md#trellis-releases) release integrations use this. For cargo-dist, ordinary `acme sync` requires cargo-dist `0.34.0` on `PATH`, runs `dist --version` and `dist generate --mode ci --check`, and records the validated input/output SHA-256 hashes in `factory/external-files.json`. It does not install tools or regenerate their files. After changing external inputs, run the pinned generator, then sync and review both the external changes and the updated record.

With toolchain management enabled, `acme sync` updates the Trellis pin and
runs the exact required Trellis through `mise exec` to generate workflows.
This can download Trellis. Sync protects manual edits, preserves updated action
pins, and records hashes without action versions or `TRELLIS_VERSION`.
Generation runs in a private Git workspace, so failed generator writes leave
checkout workflows unchanged. A failed update leaves a pending record with
exact managed before/after bytes; fix the cause and rerun with the same config.
Later manual edits block recovery. Legacy raw hashes can migrate through
hash-matched Git history; unavailable history requires the printed manual handoff.
`sync --check` and `doctor` run no tools and reject pending updates.
Without toolchain management, sync only checks installed Trellis and records
current workflows; the project must update the pin and generate workflows.

Changie uses project-owned `.changie.yaml` replacements through native batch
and merge, not Acme version-file lists or arbitrary preparation hooks. Its
optional `pr_title_template` belongs directly to `modules.release_intent`.
Trellis titles remain in native `tools.trellis.release.title_format`; an Acme
title override is rejected. Applicable Cargo.lock refresh is fixed and
version-only. Native replacements cannot authorize nonversion Cargo,
dependency, protected-file or ownership-record changes.

When Changie and cargo-dist execution are both enabled, release preparation
records the validated snapshot after native version/lockfile updates and before
creating the PR. Normal generated release PRs need no manual sync. The narrow
`prepare-release` command validates the trusted Git HEAD baseline and rejects
other protected drift. It requires matching root `acme.version` and an existing
validated baseline, but no compiled agent inputs.

`sync --check` and `doctor` verify the recorded tool version, generation options and file hashes without invoking external tools or refreshing the record. Missing or stale snapshots fail verification. Release handoff checks the snapshot from the exact approved release commit, not the current checkout. CI still runs cargo-dist's generation check and non-publishing plan. Hashes detect drift from a validated snapshot; they do not prove generator authenticity.

`init` remains local and does not create an unvalidated snapshot. Render, sync and module removal never overwrite or delete externally owned files. Disabling the module also preserves its external-file record.

Recorded text files require LF line endings so their hashes agree with Git's committed bytes. On CRLF checkouts, set `text eol=lf` for the recorded paths in project-owned `.gitattributes` and convert existing files before syncing. Do not apply content-changing Git filters to these paths. Acme reports incompatible line endings without rewriting the files.

### Agent workflow compilation

Enabling `intake`, `build_cloud` or `issue_management` requires a nonempty `AGENTS.md` and compiled inputs from `acme compile --output DIR`. Only `build_cloud` also requires `commit-types.json`. See the [agent setup guide](docs/adoption.md#prepare-bundled-agent-workflows) and [spec 0006](docs/specs/0006-m5-agent-modules-contract.md).

```sh
acme compile --output /tmp/acme-agent-review
acme render --compiled-inputs /tmp/acme-agent-review --output /tmp/acme-render
acme sync --check --compiled-inputs /tmp/acme-agent-review
acme sync --compiled-inputs /tmp/acme-agent-review
```

Compilation requires local `gh-aw` `v1.4.8`, `actionlint` >= `1.7.12`, and Git >= `2.28`. Acme compiles in an isolated temporary workspace with fixed compiler flags and bundled action pins, then writes `compiled-workflows.json` last. `render`, `sync`, and `doctor` validate the record, versions, inventory, and file hashes before using the captured bytes, rejecting missing, stale, or modified inputs. Plain hashes detect drift; they do not authenticate an untrusted review directory. Recompile into a fresh directory after config, asset, or binary changes.

Selected agent manifests own the exact `gh-aw = "=1.4.8"` requirement.
Commands with no selected agents need no compiler. Explicit empty compilation
uses the two bundled agent manifests' common requirement. Format-2 compilation
records bind typed schema-2 settings and cannot reuse schema-0/1 review records;
foreign data, comments and source paths do not affect that binding.

## Development

`rust-toolchain.toml` pins the Rust toolchain, and Python 3 runs the config-sync and bootstrap scripts.

```sh
just build
just check
cargo run -- doctor --config /path/to/approved-v2.toml
cargo run -- doctor --config /path/to/approved-v2.toml --compiled-inputs /tmp/acme-agent-review
```

`just check` runs release/installed-factory checks, `rustfmt`, Clippy, config and schema sync checks, and Rust and Python tests. Two optional proof targets run additional local verification:

- `just prove-agent-limits /path/to/copilot`: runs the pinned Copilot CLI with the compiled issue-management arguments against a local fake model, and checks that the agent can only look up files and submit. It uses no token.
- `just prove-compilation`: verifies actual `gh-aw` repeatability, model-role separation, and compile→render→sync→toolchain-disable lifecycle (requires local `gh-aw` `v1.4.8` and `actionlint`).
- `ACME_GH_AW_ACTIONS=/path/to/gh-aw-actions just prove-event-gates`: runs source-v2 compiled guard scripts against fake GitHub state using `github/gh-aw-actions` at `77d9990c6365a3aec005be071518ac236abafce5` and Node.js. `test_missing_issue_scope_blocks_assignment` remains an expected failure: scope is owner/builder guidance, not a deterministic assignment gate. It is a qualification gap, not a proved restriction.

### Doctor checks and limits

`acme doctor` runs read-only checks against local assets, native prerequisites,
compiled agent inputs (if supplied), GitHub repository settings/workflows, and
secret-name presence. It does not check retired source workflow-gate variables.
Workflows installed by schema-1 releases keep their gates until upgraded.
It does not read secret values, verify token scopes, run CI, enforce path-author
policy or model separation, or prove authored CI execution. Uncheckable areas
report as `UNVERIFIED`.

With CI and merge disabled, read-only `doctor` checks the labels required by selected modules and independently selected issue forms without requiring project manifests, CI files, or a merge ruleset. It skips the label API when no labels are required and still checks repository settings and Actions defaults. An enabled `review` module independently checks its review ruleset and settings.

With explicit owner approval and repository-administration `gh` access, `acme doctor --fix` repairs required labels, the `main` ruleset, repository merge settings, and Actions defaults, then re-verifies fresh state. It never deletes live labels. It stops on the first failed write without rollback and does not provision secrets or change workflow activation. `--fix` retains its generated-CI Rust CLI boundary; it rejects native library projects, unsupported project kinds, existing CI, configurable repository/ruleset settings, `review`, `release_intent`, and `release` before contacting GitHub. Module-local chooser policy does not expand repair scope.

## Documentation

| Document | Contents |
| --- | --- |
| [Adoption guide](docs/adoption.md) | Step-by-step recipes for existing CI, issue-to-PR workflows, release PRs, and GitHub Releases. |
| [Bootstrap operations](docs/bootstrap.md) | Live M0 factory setup, build-approval checks, and owner-only acceptance procedures. |
| [Agent instructions](AGENTS.md) | Repository map, build authorization routes, risk boundaries, and engineering rules. |
| [Contributing](CONTRIBUTING.md) | Local prerequisites, commit conventions, and issue roles. |
| [Architecture overview](docs/factory-architecture.md) | Diagrams, recorded verification, and system boundaries. |
| [Specs](docs/specs/) and [ADRs](docs/adr/) | Normative contracts and architecture decisions. |

## License

MIT OR Apache-2.0. See [`LICENSE-MIT`](LICENSE-MIT) and [`LICENSE-APACHE`](LICENSE-APACHE).
