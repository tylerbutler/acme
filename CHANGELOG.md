# Changelog

All notable changes to this project will be documented in this file.

## [unreleased]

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
