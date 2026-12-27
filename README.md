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
An enabled module can be staged or have its workflow off. The map does not
verify GitHub settings, execution or results. Use `acme doctor` for drift checks.

### Draw the factory in Markdown

Run `acme map --format mermaid` and paste the output inside a `mermaid` code
fence. GitHub draws the diagram. For example, a [project that keeps its own
CI](tests/fixtures/factory-v1-no-agents.toml) and requires human merge has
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
<summary>See Acme's eight-module factory, from issue forms to cargo-dist</summary>

This snapshot of [Acme's config](factory/factory.toml) shows the owner-label
route, not every way to assign work. Intake sends triage back to the issue.
The owner decides when to apply `ready-for-agent`. Blue marks automation,
purple marks agents, yellow marks human decisions and green marks work products.

```mermaid
flowchart TB
  issue_forms["Issue forms"]
  intake["Intake<br/>Copilot"]
  spec{"Spec<br/>Human approval"}
  build_cloud["Build-cloud<br/>Copilot assignment"]
  ci["CI<br/>Rust"]
  merge{"Human merge"}
  release_intent["Release intent<br/>Changie"]
  release["Release<br/>cargo-dist"]
  issue(["Issue"])
  issue_forms --> issue
  issue -->|"New issue by admin"| intake
  intake -.->|"Triage"| issue
  issue --> spec
  spec -->|"Owner adds ready-for-agent"| build_cloud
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
  class issue_forms,ci,release_intent,release automation
  classDef agent fill:#fbefff,stroke:#8250df,color:#24292f
  class intake,build_cloud,builder agent
  classDef human fill:#fff8c5,stroke:#9a6700,color:#24292f
  class spec,merge,release_merge human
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

This catalog describes current `main` (see [version prerequisites](docs/adoption.md#start-with-a-supported-binary-and-project)). Configure modules under `[acme.modules]`. Each module declares the labels it uses; Acme combines them into one factory-owned `.github/labels.yml`. Forms are independently selected, and merge requires the `ruleset` capability.

| Responsibility | Selection | Owned files or boundary |
| --- | --- | --- |
| CI | `ci`: `management = "generated"` (Rust) or `"existing"` (Rust, Gleam) | Generated: `.github/workflows/ci.yml`, `.github/actions/setup-rust/action.yml`. Existing: no CI files. |
| Issue intake | `intake`: bundled Copilot `gh-aw` workflow | `.github/workflows/intake.{md,lock.yml}`. Declares its labels; does not require forms. |
| Issue forms | Optional `issue_forms`, explicitly `enabled = true` | `.github/ISSUE_TEMPLATE/{idea,bug,spec-request,tracking}.yml`. Declares its static labels. |
| Issue management | Optional `issue_management`, requires `approved-spec` | `.github/workflows/issue-management.yml`, `.github/acme/issue-management.py` and `.github/acme/issue_management/`. See [setup](#issue-management). |
| Spec and build auth | `spec`: `enabled = true`, fixed human stage | No generated files. A human defines scope under [build routes](AGENTS.md#build-routes). |
| Implementation | `build_cloud`: bundled Copilot assignment workflow | `.github/workflows/build-cloud.{md,lock.yml}`, `scripts/check-build-approval.py`. |
| Review and merge | `merge`: `enabled = true`, fixed human stage | `.github/rulesets/main.json`. Human review and merge at L3 autonomy. |
| Release intent | Optional `release_intent`: `"changie"` or `"trellis"` | `.github/workflows/changelog-check.yml`, `.github/workflows/release-intent.yml`. Prepares release PRs without publishing ([spec 0026](docs/specs/0026-release-intent-module.md)). |
| Release execution | Optional `release` (Rust CLI): `implementation = "cargo_dist"` with `.cargo_dist` options | Acme handoff, check and status workflows plus `.github/acme/release.py`. Project-owned cargo-dist config selects packaging; cargo-dist generates its publisher. `automatic_handoff_enabled` defaults off and does not disable manual cargo-dist releases ([setup and migration](docs/adoption.md#publish-github-releases)). |
| Deferred modules | `review`, `holdout`, `build_local`, `ops` | Unimplemented stubs; keep them disabled. Automatic dispatch remains paused. |

Modules are built-ins; Acme has no plugin registry. Selecting a module does not provision secrets, authorize paid runs, activate workflows, or publish releases. See [ADR 0002](docs/adr/0002-modular-factory-composition.md) and the [SDLC module proposal](docs/sdlc-factory-module-proposal.md) for module contracts.

Identical label definitions coalesce; conflicts fail before writes. There is no
selectable labels module. Omitted forms are disabled. Optional
`[acme.github.issue_forms]` with `blank_issues_enabled = false` (or `true`)
independently selects the factory-owned chooser policy. See the
[resource migration](docs/adoption.md#migrate-label-and-form-packaging).

### Issue management

Choose an open `tracking` issue in `acme.repository` for reports. Enable the
human spec provider. Labels come from the selected modules. Spec needs no Intake.
Built-in manifests own dependency edges; project `needs`, `provides` and `gate`
overrides are forbidden. Build-cloud is optional.
For example, in the approved factory config:

```toml
[acme.modules.issue_management]
enabled = true
report_issue = 42
schedule = { day = 2, hour = 6, minute = 15 }

[acme.modules.issue_management.coverage]
"docs/specs/demo.md" = 43
```

Use your own issue numbers. Omit `coverage` if you have no known mappings.
The example schedules Tuesday at 06:15 UTC (Sunday is 0). Omit `schedule`
for manual runs only. Review the `acme render` output before adoption.
`acme sync --check` and read-only `acme doctor` detect local drift. Disabling
the module removes its unchanged managed files on the next sync.

The installed workflow reads `AGENTS.md` and `docs/specs/` from the default
branch. Manual runs default to preview. Preview makes no issue writes but
uses paid inference. The owner must approve each [operational gate](docs/specs/0023-scheduled-issue-management.md#workflow-installation-and-qualification-193)
before use. The Rust CLI never runs Copilot.

## Shared factory configuration

Acme reads the case-sensitive `[acme]` table in `factory/factory.toml` (or `--config PATH`) and validates the document against [`schema/factory.schema.json`](schema/factory.schema.json). Other root keys belong to other tools; Acme preserves them and does not rewrite or migrate the file.

The current source requires integer `acme.schema_version = 1` before decoding
owned settings. Schema 0 and mixed layouts fail with manual migration guidance;
there is no compatibility reader or automatic rewrite. See the
[manual migration guide](docs/adoption.md#proposed-migration-from-schema-0-to-1)
and the [no-agent v1 fixture](tests/fixtures/factory-v1-no-agents.toml).
This repository's installed `factory/factory.toml` remains schema 0 on its
approved released binary until a separate released-version factory upgrade.

Omit an off module or declare only `enabled = false`. Other disabled settings
must form a complete, locally valid retained configuration. They supply no
capabilities, compiler requirements, secret checks or outputs. Enabled Intake
and Build-cloud each require a module-local `.engine` with `provider = "copilot"`
and `inference_token_secret`, plus an explicit approved AI budget. Build-cloud
also requires `engine.builder_model` and `assignment_token_secret`; these secret
names may differ. No global engines or compiler pin belong in project config.

Optional `[acme.github.repository]` and `[acme.github.ruleset]` tables declare repository and branch-ruleset expectations for read-only `doctor` checks ([spec 0025](docs/specs/0025-configurable-repo-and-ruleset-settings.md)). Acme writes the managed ruleset fixture to `.github/rulesets/main.json` even if the configured ruleset name differs.

## Supported presets

### Rust CLI and library presets

Acme supports single-package Rust 2024 projects across `init`, `render`, `sync`, `compile`, and read-only `doctor` ([spec 0014](docs/specs/0014-rust-library-preset.md), [spec 0018](docs/specs/0018-existing-rust-cli-compatibility.md)). Preflight rejects Cargo workspaces, custom `.cargo/config` files, and path dependencies.

- **CLI (`profile = "cli"`, `languages = ["rust"]`)**: requires MSRV >= 1.85, a version-4 `Cargo.lock` for locked commands or existing CI, and at least one binary target. Preflight allows companion libraries and unexecuted build scripts.
- **Library (`profile = "library"`, `languages = ["rust"]`)**: requires a library target (`src/lib.rs` or `[lib]`), a valid `Cargo.lock` for locked commands, and no binary targets or root build scripts.

Select CI ownership through `acme.modules.ci.management`:

- **`"generated"` (default)**: requires an explicit `implementation = "rust"` for these presets and renders `.github/workflows/ci.yml` and `.github/actions/setup-rust/action.yml`. Optional Rust inputs belong in `.rust`, such as `.rust.msrv`. CLI configs accept bounded `cargo fmt`, `check`, `build`, `test`, and `clippy` commands. Library configs require a pinned `rust-toolchain.toml` channel with `rustfmt` and `clippy`, `required_checks = ["CI"]`, and the four standard checks (`cargo fmt --all -- --check`, `cargo clippy --locked --all-targets --all-features -- -D warnings`, `cargo test --locked --all-features`, `cargo doc --locked --no-deps --all-features`).
- **`"existing"`**: requires one or more distinct `required_checks`, empty `commands` and `step_names`, and no generated implementation or options. Acme writes those check contexts into `.github/rulesets/main.json` and leaves authored CI files untouched.

CI `required_checks` is the only ordered status identity list. Bare `"CI"`
binds App ID `15368`; other bare contexts accept any integration. A detailed
entry such as `{ context = "CI", integration_id = 15368 }` binds a positive
App ID; omitting its ID accepts any integration. Duplicate contexts are invalid.

Switching a synced project from `generated` to `existing` CI requires a manual ownership handoff; `sync` rejects recorded generated CI files before writing. Switching from `existing` to `generated` adopts existing CI files on exact byte match.

### Gleam library with existing CI

Configure `acme.profile = "library"`, `acme.languages = ["gleam"]`, and `acme.modules.ci.management = "existing"` with distinct `required_checks` and empty `commands` and `step_names` ([spec 0024](docs/specs/0024-gleam-library-existing-ci.md)). Acme does not support generated Gleam CI or Gleam CLI projects.

Preflight requires readable regular `gleam.toml` and `.github/workflows/ci.yml` files at the checkout root and needs no Rust inputs. Acme owns no CI files in this preset, and `doctor` reports workflow structure and execution as `UNVERIFIED`.

## Workflows and safety

### Local sync

`acme sync` records owned files in `factory/managed-files.json` (format 1 for whole files, format 2 when managed settings exist). Run `acme sync --check` to preview file and setting changes without writing; it exits nonzero on output or metadata drift.

`init` and `sync` restore [managed TOML settings](docs/adoption.md#manage-individual-toml-settings) without taking ownership of the whole file. Module manifests own the exact supported tool versions: Changie 1.27.0, Trellis 1.9.0 and cargo-dist 0.34.0. Select a release-intent implementation, not a version override. The cargo-dist integration requires `dist-workspace.toml` and fixes `cargo-dist-version` and `dispatch-releases` there. It also pins `tools.cargo-dist` in an existing root mise file. Other packaging choices stay with the project.

- First sync adopts existing files on exact byte match.
- Sync verifies each owned file's recorded hash before updating or removing it, recreates missing owned files, and removes unmodified recorded outputs when you disable a module.
- Outside bootstrap mode, `render` and `sync` require `acme.toolchain.acme.version` (without a `v` prefix) to match the running binary.
- Sync rejects symlinks, non-regular targets, and malformed records before writing. It stages replacements in sibling files, renames them into place, and writes `factory/managed-files.json` last. It provides no rollback on I/O failure and no concurrent-writer protection; resolve partial changes by hand before retrying.

See [spec 0004](docs/specs/0004-m3-render-sync-contract.md) for render/sync rules and [spec 0005](docs/specs/0005-m4-init-template-contract.md) for `acme init`.

### External-tool outputs

Modules can declare external tools and their input/output paths without taking ownership of those files. The cargo-dist release integration is the first supported case. Ordinary `acme sync` requires cargo-dist `0.34.0` on `PATH`, runs `dist --version` and `dist generate --mode ci --check`, and records the validated input/output SHA-256 hashes in `factory/external-files.json`. It does not install tools or regenerate their files. After changing external inputs, run the pinned generator, then sync and review both the external changes and the updated record.

When Changie release intent and cargo-dist execution are both enabled, generated release preparation records the snapshot after version/lockfile updates and any project preparation command, before creating the release PR. Normal generated release PRs need no manual sync. The narrow `prepare-release` command checks the trusted Git HEAD baseline and permits only configured manifest version changes and lockfile updates; it rejects other protected drift. It requires a matching non-bootstrap Acme pin and an existing validated baseline, but no compiled agent inputs. See [release setup](docs/adoption.md#publish-github-releases).

`sync --check` and `doctor` verify the recorded tool version, generation options and file hashes without invoking external tools or refreshing the record. Missing or stale snapshots fail verification. Release handoff checks the snapshot from the exact approved release commit, not the current checkout. CI still runs cargo-dist's generation check and non-publishing plan. Hashes detect drift from a validated snapshot; they do not prove generator authenticity.

`init` remains local and does not create an unvalidated snapshot. Render, sync and module removal never overwrite or delete externally owned files. Disabling the module also preserves its external-file record.

Recorded text files require LF line endings so their hashes agree with Git's committed bytes. On CRLF checkouts, set `text eol=lf` for the recorded paths in project-owned `.gitattributes` and convert existing files before syncing. Do not apply content-changing Git filters to these paths. Acme reports incompatible line endings without rewriting the files.

### Agent workflow compilation

Enabling `intake` or `build_cloud` requires authored `AGENTS.md` (plus `commit-types.json` for `build_cloud`) and compiled inputs from `acme compile --output DIR` ([spec 0006](docs/specs/0006-m5-agent-modules-contract.md)).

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
records bind typed v1 settings and cannot reuse schema-0 review records;
foreign data, comments and source paths do not affect that binding.

## Development

`rust-toolchain.toml` pins the Rust toolchain, and Python 3 runs the config-sync and bootstrap scripts.

```sh
just build
just check
cargo run -- doctor --config /path/to/approved-v1.toml
cargo run -- doctor --config /path/to/approved-v1.toml --compiled-inputs /tmp/acme-agent-review
```

`just check` runs `rustfmt`, Clippy, config and schema sync checks, and Rust and Python tests. Two optional proof targets run additional local verification:

- `just prove-compilation`: verifies `gh-aw` compilation repeatability and model-role separation (requires local `gh-aw` `v1.4.8` and `actionlint`).
- `ACME_GH_AW_ACTIONS=/path/to/gh-aw-actions just prove-event-gates`: runs compiled workflow gate scripts against fake GitHub state using `github/gh-aw-actions` at `77d9990c6365a3aec005be071518ac236abafce5` and Node.js. `test_missing_issue_scope_blocks_assignment` fails because prompt instructions enforce issue scope while deterministic guards do not.

### Doctor checks and limits

`acme doctor` runs read-only checks against local assets, compiled agent inputs (if supplied), and GitHub repository settings, workflows, variables, and secret-name presence. It does not read secret values, verify token scopes, run CI, enforce path-author policy or model separation, or inspect authored CI workflows. Uncheckable areas (such as authored CI execution or unmodeled `[acme.github]` ruleset parameters) report as `UNVERIFIED`.

With CI and merge disabled, read-only `doctor` checks the labels required by selected modules and independently selected issue forms without requiring project manifests, CI files, or a ruleset. It skips the label API when no labels are required and still checks repository settings and Actions defaults.

With explicit owner approval and repository-administration `gh` access, `acme doctor --fix` repairs required labels, the `main` ruleset, repository merge settings, and Actions defaults, then re-verifies fresh state. It never deletes live labels. It stops on the first failed write without rollback and does not provision secrets or change workflow activation. `--fix` supports generated-CI Rust CLI configs; it rejects library presets, non-Rust configs, existing-CI mode, configurable repository/ruleset settings, `release_intent`, and `release` before contacting GitHub. A policy-only `[acme.github.issue_forms]` table does not expand that repair scope.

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
