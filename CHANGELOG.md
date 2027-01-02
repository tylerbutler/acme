# Changelog

All notable changes to this project will be documented in this file.

## [0.19.0] - 2027-01-02

### Changed

- Build-cloud rejects every task with `needs-spec`, including spec-authoring tasks. New spec-authoring issues use `task` and `documentation` labels without `needs-spec`; their source issues keep the design gate and prerequisite link. ([#552](https://github.com/tylerbutler/acme/pull/552))

## [0.18.0] - 2027-01-02

### Breaking

- Issue management now uses a compiled `gh-aw` workflow. If `issue_management` is enabled, install `gh-aw` v1.4.8 and native `actionlint` 1.7.12 or later. Run `acme compile --output DIR`, review the output, then run `acme sync --compiled-inputs DIR`. Sync removes an unmodified `issue-management.yml`. Use `issue-management.lock.yml` for manual runs and `github.agent.*` instead of `github.issue-management.*` for `acme doctor` checks. Existing settings, secrets and journals remain valid. For new projects, enable the module after `acme init`. ([#548](https://github.com/tylerbutler/acme/pull/548))

### Added

- With toolchain management enabled, `acme sync` now manages the `gh-aw` and `actionlint` versions required by your agent modules in the root mise config. ([#548](https://github.com/tylerbutler/acme/pull/548))
- Changie release PRs can link each changelog entry to the PR that added it. To show the links, add the `PR` custom value to `changeFormat` in `.changie.yaml`, as described in the adoption guide. ([#548](https://github.com/tylerbutler/acme/pull/548))
- The optional `review` module supports a named Copilot code reviewer, a separate ruleset for automatic reviews and read-only `acme doctor` checks. Apply GitHub settings manually. The module adds no workflow or merge gate. ([#548](https://github.com/tylerbutler/acme/pull/548))
- Cargo-dist binary releases can now publish Homebrew formulas using a GitHub App instead of a tap token. Set `homebrew_publisher = "github-app"`, specify both App secret names and select `./acme-publish-homebrew` in `publish-jobs`. `acme doctor` checks the tap and secret names. ([#548](https://github.com/tylerbutler/acme/pull/548))
- The optional `next_build` module automatically assigns eligible issues authorized by merged specs to Copilot as soon as you adopt the workflow. It requires `build_cloud` and `spec_issues`. Build-cloud's AI-credit cap does not apply. The only spending control is `max_active_builds`, which defaults to 3. ([#548](https://github.com/tylerbutler/acme/pull/548))
- The optional `outside_tools` setting in `spec_issues` validates declarations that map tool-dependent claims to pin files, behavioral tests and dedicated required CI checks. It does not run the tests. ([#548](https://github.com/tylerbutler/acme/pull/548))
- The optional `agent_failure` module can report failed, timed-out and startup-failed runs of enabled Acme agents as comments on their source issues or pull requests. It replaces native `gh-aw` failure issues. Ambiguous source metadata produces no comment, and delivery is at most once per attempt. ([#548](https://github.com/tylerbutler/acme/pull/548))
- The `spec_issues` module now opens spec-authoring issues and links them as blockers for eligible `needs-spec` issues, including the existing backlog. Adoption starts scans on label events and every six hours, but assigns no builder. Provision the labels declared by the version you adopt before enabling the workflow. Set `comment_on_skip = true` to add comments for outside labelers and issues already named by a spec. ([#548](https://github.com/tylerbutler/acme/pull/548))
- `acme sync` now upgrades schema-2 factory configs pinned to Acme 0.14.0 or later. Run `acme sync --check` for a read-only preview; it exits nonzero while an upgrade is pending. Missing required settings need your decision before sync can finish. ([#548](https://github.com/tylerbutler/acme/pull/548))

### Changed

- The Changie changelog check no longer requires an entry for `refactor` commits. Breaking changes, including `refactor!`, still need one. ([#548](https://github.com/tylerbutler/acme/pull/548))
- Release checks and builds now install prebuilt `cargo-dist`, `cargo-zigbuild` and Zig with mise. With toolchain management enabled and `macos_builder = "zigbuild"`, `acme sync` also manages the `cargo-zigbuild` and `zig` pins. ([#548](https://github.com/tylerbutler/acme/pull/548))
- With `macos_builder = "zigbuild"`, pull requests now build every release target, not only macOS. Native targets install `cargo-dist` with PowerShell when its build plan selects `pwsh`, and with Bash on POSIX. Releases and pull requests use the same build steps, and both keep workflow artifacts for three days. ([#548](https://github.com/tylerbutler/acme/pull/548))
- With toolchain management enabled, `acme sync` updates the Trellis pin and generated workflows together while preserving compatible action pins. Failed generation leaves checkout workflows unchanged. After an interrupted update, fix the cause and rerun with the same config; later manual edits block recovery. If Git history cannot verify older recorded workflows, use the printed manual handoff. Manage `gleam.toml` settings separately. ([#548](https://github.com/tylerbutler/acme/pull/548))
- Issue management now keeps the original submission and skips only the affected issue when a quote is wrong or an individual assessment is invalid. Other valid repairs can still proceed. ([#548](https://github.com/tylerbutler/acme/pull/548))
- Issue forms now guide authors to use `Area: specific outcome` titles, while preserving category prefixes and role labels. ([#548](https://github.com/tylerbutler/acme/pull/548))

### Fixed

- New Trellis pins use a tool name that mise can install. Existing aliases are preserved. ([#548](https://github.com/tylerbutler/acme/pull/548))
- `acme sync` no longer requires unused Changie or `cargo-dist` mise pins when toolchain management is disabled. ([#548](https://github.com/tylerbutler/acme/pull/548))
- Issue-management evidence quotes now allow whitespace differences while still rejecting other text changes. ([#548](https://github.com/tylerbutler/acme/pull/548))
- Issue management no longer blocks unrelated corrections when evidence contradicts only one proposed change. ([#548](https://github.com/tylerbutler/acme/pull/548))
- `acme sync` preserves later stable `actionlint` versions and recognizes existing `aqua:rhysd/actionlint` pins in mise. ([#548](https://github.com/tylerbutler/acme/pull/548))
- Disabling toolchain management now removes the "Managed by Acme" comments from mise pins. ([#548](https://github.com/tylerbutler/acme/pull/548))
- Trellis and `cargo-dist` recovery commands now use the same Acme binary that ran `acme sync`, even when mise selects another version. ([#548](https://github.com/tylerbutler/acme/pull/548))
- Native release builds install cargo-dist with the shell selected by its build plan, so Windows PowerShell installers no longer run in Bash. ([#550](https://github.com/tylerbutler/acme/pull/550))

## [0.17.0] - 2026-12-30

### Breaking

- Adopting issue management now activates it. The `ACME_ISSUE_INFERENCE`, `ACME_ISSUE_SCHEDULE` and `ACME_ISSUE_WRITES` variables have no effect. If your config has `schedule`, each scheduled run now writes repairs; omit `schedule` to keep manual runs only.

### Fixed

- Block Build-cloud assignment when the issue is blocked, assigned, has an open closing pull request, or is blocked by an open issue.
- Block Build-cloud assignment when an open pull request is linked to the issue manually, or when GitHub reports blockers that it does not list.
- Remove stale needs-spec labels after merged specs first name implementation issues, only after their prerequisite links succeed.
- Build macOS archives with `macos_builder = "zigbuild"` that support macOS 11.0 (Apple silicon) and 10.12 (Intel), the same as native cargo-dist builds. They needed macOS 15.0. Packaging now fails if a binary needs a newer version.
- When cargo-dist's generated workflow is stale, `acme sync` now names the `dist-workspace.toml` settings to add before you regenerate it.

## [0.16.0] - 2026-12-30

### Added

- Select a label in a manual issue-management run to assess only the open issues that have it.
- Set `inference_token_secret` in `[acme.modules.issue_management]` to select the repository secret for the assessment step. The default is still `ACME_ISSUE_COPILOT_TOKEN`. Read-only `acme doctor` now checks that the selected secret exists.
- Enable `[acme.modules.spec_issues]` to check that each new or edited spec names its implementation issue, and to add "blocked by" links for the spec's prerequisites after the merge. The module uses no model or stored secret.

### Changed

- The spec request form now asks for checks of the spec, and leaves implementation checks to the spec itself.

### Removed

- Remove tracker creation for specs from issue management, which now assesses open issues only. Delete the `[acme.modules.issue_management.coverage]` table from your config; a config that keeps it fails validation.

### Fixed

- Let issue management assess a large repository. A run captures evidence with fewer requests, gives the model the open issues in a bounded prompt, and lets it open the other issues, specs and PRs as local read-only files. The assessment step now uses arguments that the pinned Copilot CLI accepts.

## [0.15.0] - 2026-12-30

### Added

- Use your own cargo-dist custom jobs in a binary release, such as a Homebrew publisher that authenticates with a GitHub App. Acme accepts each workflow that a cargo-dist job setting names, and release status reports custom publish jobs.

### Changed

- Simplify generated Changie workflows and manage the release-preparation Acme mise pin.

### Removed

- Remove `ubuntu-22.04` from the release-intent `runs_on` values. The Changie actions need Python 3.11 or later. Use `ubuntu-24.04` or `ubuntu-26.04` instead.

### Fixed

- Stop `acme doctor` from rejecting the generated release workflow when `macos_builder = "zigbuild"` is selected.

## [0.14.0] - 2026-12-29

### Breaking

- Replace factory schema 1 with strict schema 2: use module-local settings, optional native Mise pin management, native Changie replacements, and explicit CI steps or checks. Migrate configuration manually and recompile agent reviews before a separately approved released-version upgrade.
- Use the workflows that Trellis generates: `release_intent` and `release` now accept `implementation = "trellis"` with no other settings, and `acme sync` checks and records the workflows. This replaces `trellis_hex` and the `[acme.modules.release_intent.trellis]` table, and requires Trellis 1.11.0.

### Added

- Support native cargo-dist release handoff for a single Rust library with a project-owned crates.io publisher.
- Use `acme map` to see configured modules, their main inputs and outputs, and which steps rely on people, agents or automation. Use `--details` or `--module NAME` to inspect the handoffs offline.
- Use `acme map --format mermaid` to draw configured handoffs in Markdown. Add `--details` for triggers and gates or `--module NAME` to focus on one module.
- Add an optional cargo-dist macOS builder that cross-builds macOS release archives on Linux with cargo-zigbuild, while cargo-dist still uploads every asset.

### Fixed

- Require a verified, human-merged release PR and publish its exact merge commit for coordinated Rust releases.

## [0.13.0] - 2026-12-26

### Breaking

- Require schema-1 factory configuration with module-local engines, manifest-owned dependencies and compiler pins, and nested CI and release options. Migrate schema-0 configurations manually and recompile reviewed agent inputs; installed factories remain on their approved release until a separate upgrade.

## [0.12.0] - 2026-12-24

### Breaking

- Compose required labels from module declarations, retire modules.labels, and make issue forms and blank-issue policy explicit and independent of Intake. Preserve hash-checked upgrades for existing label and chooser ownership.

### Fixed

- Check supported cargo-dist release preparation with the pinned released Acme before merge, and share tool provisioning with release intent.
- Keep release preparation on the provisioned Rust toolchain so Cargo does not implicitly install conflicting development components.

## [0.11.0] - 2026-12-23

### Added

- Discover Acme commands and options with clap-generated --help or -h, without requiring a repository, configuration or external tools. Invalid command arguments produce usage diagnostics and exit with status 2.

## [0.10.3] - 2026-12-23

### Fixed

- Release handoff now checks the GitHub GraphQL API when the REST response omits merge settings. It still requires verified squash-only merges.

## [0.10.2] - 2026-12-23

### Fixed

- Use cargo-dist 0.34.0 so Apple Silicon releases run on macos-15 instead of the retired macos-14 image. Regenerate the release workflow and run `acme sync` when upgrading.

## [0.10.1] - 2026-12-23

### Fixed

- Catch stale cargo-dist snapshots in generated required CI without installing cargo-dist or refreshing metadata.

## [0.10.0] - 2026-12-22

### Breaking

- Enabled release intent now requires an exact Changie or Trellis version in `acme.modules.release_intent.settings`. Cargo-dist requires `dist-workspace.toml`; keep only package overrides in `Cargo.toml`. Init and sync manage release intent pins, the cargo-dist pin in an existing root mise file, fixed workspace settings and approved TOML claims. Use `sync --check` to preview changes.
- Use module-owned exact versions for cargo-dist, Changie and Trellis. Remove the retired release_intent.settings table; init and sync restore supported native pins, and generated checks reject mismatched trusted-base versions before tool use.

### Fixed

- Restore automatic release handoff on merged pull requests without requiring a pull_request_target Actions policy exception.

## [0.9.1] - 2026-12-22

### Fixed

- Prepare validated cargo-dist snapshots automatically with Changie release pull requests, without a manual factory sync.

## [0.9.0] - 2026-12-21

### Breaking

- Replace Acme cargo-dist publishing and mirrored packaging settings with project-owned cargo-dist configuration, default-off automatic handoff, and integrated release checks and status. Existing installations require an explicit ownership handoff.

### Added

- Opt into issue management to install a repository-specific GitHub Actions workflow for manual previews, scheduled checks and bounded repairs. Inference, schedules and writes require separate approval.
- Automatic release-label handoff for Changie release preparation.
- Verify module external-tool inputs and generated outputs with snapshots recorded automatically by sync, starting with cargo-dist.

### Changed

- Allow projects to omit [acme.bootstrap] metadata when they have no bootstrap history to record.

### Fixed

- Allow supported Cargo settings for cargo-dist releases and release-enabled init without changing package publication settings.
- Allow sync to clean up unchanged managed outputs explicitly retired by their former module during upgrades, without adopting unowned retired files.
- Report a passing Changie changelog check when a pull request adds an entry, instead of saying the check failed before completing.

## [0.8.0] - 2026-12-17

### Features

- Add `acme --version` and `-V` to print the package version without a
  repository or config (#225).
- Manage labels, issue forms or both without enabling Intake. With CI
  disabled, these modules need no project manifest (#228).
- Support mixed Gleam/Rust projects and generate CI for Gleam packages and
  Trellis workspaces with separate Erlang and JavaScript test matrices.
  Add optional Rust MSRV checks, project commands and calls to local
  reusable workflows (#228).
- Add an optional Changie `prepare_command` after batching and support
  Trellis release intent for workspaces and mixed Gleam/Rust projects (#228).
- Render `rust_coordinated` release workflows for crates.io and optional
  cargo-dist builds, and `trellis_hex` workflows for single packages and
  workspaces. Hosted execution and production publishing remain unverified
  (#228).

### Bug Fixes

- Fix read-only `doctor` for projects that select labels or issue forms
  with CI and merge disabled. These checks no longer require a project
  manifest or a GitHub ruleset (#230).
- When `.changie.yaml` is missing, warn users to back up `CHANGELOG.md`
  before running `changie init` at the project root (#249).
- Fix Python discovery in generated Trellis changelog and release preparation
  workflows without overwriting the project's `.tool-versions` (#234).
- Disable credential persistence in generated Rust, Gleam and Trellis CI
  checkout steps (#247).
- Run `trellis run test` with explicit Erlang and JavaScript targets in
  generated Trellis workspace CI jobs (#235).
- Write the isolated Python config to the runner temporary directory before
  mise setup in generated Changie workflows. Preserve checkout tool settings
  and trusted-base Changie version validation (#227).

## [0.7.0] - 2026-12-16

### Features

- Add opt-in GitHub release execution with `existing` or `generated`
  `dist_config` modes (managed `dist-workspace.toml` provisioning for fresh
  repos and project-owned cargo-dist inputs for customized repos), five native
  binary targets, admin-authenticated `acme doctor` ruleset bypass enforcement,
  and revision-bound publication without crates.io. Selection does not activate
  publication.
- Support optional GitHub repository and ruleset expectations in rendering and
  read-only doctor. Reject `doctor --fix` when these settings are present.
- Require acme settings under `[acme]` in the shared factory document, with a
  matching whole-document schema. Root-only configs are no longer supported.
  Preserve foreign settings and source bytes; compiled binding uses only
  normalized acme settings.
- Allow explicitly marked, owner-approved spec-authoring tasks without an
  existing or merged spec, restricted to documentation-only authoring.
- Add Rust library preset (`profile = "library"`, `languages = ["rust"]`)
  support across `render`, `init`, `sync`, `compile`, and read-only `doctor`
  in both `generated` and `existing` CI modes.
- Enforce a manual ownership handoff when switching a Rust library from
  `generated` to `existing` CI, report explicit `UNVERIFIED` doctor entries
  for existing CI workflow and execution limits, and reject `doctor --fix`
  for library and existing-CI configurations.
- Support `existing` CI mode for Rust CLI projects (#202).
- Add built-in release-intent module (`[acme.modules.release_intent]`) for
  Changie and Trellis using `jdx/mise-action` (#209, #220).
- Add Gleam library preset (`profile = "library"`, `languages = ["gleam"]`)
  with `existing` CI mode (#213).
- Relax the Build-cloud and Intake spec gate so spec-free bounded tasks are
  eligible by default and `needs-spec` is opt-in (removed from `bug.yml`,
  kept on `idea.yml`) (#221).

### Bug Fixes

- Resolve macOS OS root directory aliases (`/tmp`, `/var`) during `render`,
  `compile`, and `sync` while rejecting user symlinks, and add
  `[acme.github.ruleset].target_ref` and `dismiss_stale_reviews_on_push`
  options (#219).
- Distinguish unavailable GitHub API evidence from established specification
  gaps in Intake and Build-cloud (#183, #191, #196).

## [0.6.0] - 2026-12-13

### Features

- Add `tracking` and `task` issue roles, a tracking form, and matching managed
  labels and task forms. Role labels do not grant build approval.

## [0.5.0] - 2026-12-13

### Features

- Prepare version 0.5.0 with gh-aw `v1.4.8` as the only supported workflow
  compiler and recompile the Intake and Build-cloud locks. This does not
  change the live acme version pin or adopt the release.

### Bug Fixes

- Compile workflows with the default macOS temporary directory, including
  temporary paths with symlinked ancestors.

## [0.4.0] - 2026-10-30

### Bug Fixes

- Prepare version 0.4.0 with scoped actionlint compatibility for valid generated
  `concurrency.queue` and `job.workflow_ref` syntax, while preserving unrelated
  lint failures.
- Include stdout and stderr diagnostics when compilation or validation fails.
- Initialize an isolated Git repository for workflow compilation so generated
  failure-issue expiry matches the reviewed locks. Enabled workflow compilation
  now requires Git 2.28 or later.

## [0.3.0] - 2026-10-30

### Features

- Prepare version 0.3.0 with deterministic Intake and Build-cloud source plans,
  explicit workflow compilation, and validated compiled inputs for render and sync.
- Add optional controller and detection model settings, separate from the
  assigned builder model.
- Extend read-only doctor checks to agent workflow files, guards, activation
  settings and credential-name metadata.

### Documentation

- Document the owner-run M5 release and live adoption procedure. Release
  preparation does not change the live factory pin or adopt its agent files.
