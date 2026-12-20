# Existing Rust CLI compatibility

**Status: proposed for Step 3 of the project-readiness sequence; pending review and merge.**

This contract specifies bounded existing-CI support for single-package Rust CLI
projects. It changes design only and preserves `#116` (`#163`) and `#117`
(`#164`) unchanged. Implementation builds on merged `#117` and requires this
spec merged plus separate owner build approval. No existing-CLI runtime support
exists yet.

## Goal and basis

Let an existing single-package Rust CLI adopt factory assets while preserving
its authored CI, toolchain arrangement, `build.rs` and release automation.
The concrete onboarding target is
[trellis](https://github.com/tylerbutler/trellis) (`trellis-gleam` crate,
edition `2024`, MSRV `1.88`, `[[bin]] name = "trellis"`, root `build.rs`
invoking Git for development-version metadata, `Cargo.lock` v4, no root
`rust-toolchain.toml`, non-Rust `examples/gleam-hex-release.yml`,
`tests/{common,fixtures,snapshots}/`, unrelated `website/` tree containing
`node_modules/` symlinks, authored `.github/workflows/ci.yml` emitting GitHub
Actions check `"test"` and authored `changie`/`release-plz`/`cargo-dist`/
Homebrew workflows).

Keep the [M1 config contract](0002-m1-config-contract.md),
[M2 doctor boundary](0003-m2-doctor-contract.md),
[M3 ownership rules](0004-m3-render-sync-contract.md),
[init approval boundary](0005-m4-init-template-contract.md),
[M5 compiled-input contract](0006-m5-agent-modules-contract.md) and
[Spec 0014](0014-rust-library-preset.md) existing-CI ownership and evidence
rules. Follow [proposed ADR 0002](../adr/0002-modular-factory-composition.md)
by separating declared capability (`ci`), external implementation (authored CI
and release workflows), exact asset ownership (no owned CI files) and
observable evidence (doctor checks ruleset contexts and settings without
certifying authored workflow semantics or runs). This contract adds no schema
fields, migrations, validation bypasses or target-source workarounds.

## Configuration and compatibility

Reuse `schema_version = 0`, `profile = "cli"`, `languages = ["rust"]` and the
optional `modules.ci.management` enum added by Spec 0014 / `#116`:

```toml
schema_version = 0
profile = "cli"
languages = ["rust"]

[modules.ci]
enabled = true
management = "existing"
gate = "required-status-check"
required_checks = ["test"]
commands = []
step_names = []
provides = ["ci"]
```

This snippet illustrates an approved existing-CLI CI section, not an instruction
to edit `trellis`. Confirm the exact GitHub Actions status check contexts
(`integration_id = 15368`, such as `"test"`, and optionally `"plan"`) before
approving onboarding config. Non-Actions checks (such as Cloudflare
`Workers Builds: trellis`, integration ID `85455`) are outside the current
GitHub Actions ruleset template; checks skipped on draft PRs (such as
`"Changelog"`) should not be inferred as required.

| Mode (`cli` / `["rust"]`) | Required checks | Commands and step names | Owned CI outputs |
| --- | --- | --- | --- |
| omitted or `generated` | Existing legacy CLI rules unchanged | Existing legacy CLI rules unchanged | The two existing `ci` paths |
| `existing` | One or more nonempty, distinct literal names, in approved order | Both lists must be empty | None |

Compatibility boundaries:

- **Legacy CLI unchanged**: `profile = "cli"`, `languages = ["rust"]` with
  omitted or `"generated"` `modules.ci.management` keeps its exact current
  config validation, accepted commands, bundled M2 doctor fixtures, `doctor
  --fix` behavior and golden bytes. Do not apply existing-CLI preflight or
  library command restrictions to the legacy generated-CLI path.
- **Existing-CLI policy guardrails**: Require `modules.ci.enabled = true`,
  `gate = "required-status-check"`, `autonomy = "L3"`,
  `coordinator.automatic_dispatch = false`, `modules.merge.enabled = true`
  (human merge, `required-ci-and-resolved-threads`, `auto_merge = false`),
  `engines.review.enabled = false` and all deferred stub modules disabled
  (`review`, `holdout`, `build_local`, `release`, `ops`). Preserve stage
  approval, budget, model and concrete acme version-pin rules.
- **Check-name validation**: Reject leading/trailing whitespace and control
  characters in existing-mode `required_checks`. Preserve case, internal
  spaces, punctuation and order. Map names unchanged to ruleset contexts.
- **Capability wiring**: Enabled existing CI provides the built-in `ci`
  capability with an empty output inventory and preserves duplicate-provider
  checks. `init` still requires agent modules (`intake`, `spec`, `build_cloud`)
  and activation flags off; later explicit `compile`/`render`/`sync` may enable
  supported M5 modules when their authored prerequisites exist (`AGENTS.md`,
  and `commit-types.json` when `build_cloud` is enabled).

## Supported authored project

Root-aware `render`, `init`, `sync`, `sync --check`, `compile` and read-only
`doctor` run read-only existing-CLI preflight when `profile = "cli"`,
`languages = ["rust"]` and `modules.ci.management = "existing"`. The source
root is the checkout/current repository root, not the render destination or an
alternate config file's parent.

Preflight inspects only the scoped repository-local Cargo/factory inputs below
using safe-path and regular-file checks (`render::read_regular`). It must
**never** recursively walk unrelated top-level directories (such as `website/`
containing `node_modules/` symlinks, `assets/`, `.changes/` or `apm_modules/`)
and must never run Cargo, Git, build scripts or external tools.

| Authored input | Required contract |
| --- | --- |
| `Cargo.toml` | Regular UTF-8 single-package manifest; nonempty literal `name` and `version`; `edition = "2024"`; literal `rust-version >= 1.85`; no workspace, inheritance or local `path` deps |
| Binary target(s) | At least one nonempty regular UTF-8 `.rs` binary target (`[[bin]]`, `src/main.rs` or `src/bin/*`) |
| Companion `[lib]` | Optional ordinary library (`src/lib.rs`, `crate-type` omitted/`["lib"]`/`["rlib"]`, no `proc-macro`) |
| `build.rs` / `package.build` | Optional; if absent or `build = false`, valid; if root `build.rs` or safe relative `.rs` path, regular nonempty UTF-8 file without inspecting or executing its commands |
| `Cargo.lock` | Existing regular nonempty parseable lockfile with `version = 4` |
| Toolchain file | Optional (absent allowed); reject coexistence of `rust-toolchain` and `rust-toolchain.toml`, symlinks and malformed files if present |
| `.cargo/config.toml` | Optional; reject legacy `.cargo/config`; when present, enforce Spec 0014's bounded Cargo-config allowlist |

Detailed validation rules:

1. **Manifest & dependencies**: Parse literal `rust-version` as `1.MINOR` or
   `1.MINOR.PATCH` with decimal components and no leading zeros, suffixes or
   ranges, requiring at least `1.85` for edition `2024` (matching Spec 0014
   and `trellis`'s `1.88`). Reject `[workspace]`, `package.workspace`,
   workspace inheritance (`*.workspace = true` in package, lints or
   dependencies) and local `path` dependencies across `dependencies`,
   `dev-dependencies`, `build-dependencies`, `target.*`, `patch.*` and
   `replace`.
2. **Binary targets**: Honor `package.autobins` (default `true`). Support
   explicit `[[bin]]` entries with a nonempty `name` (which may differ from
   `package.name`, as in `trellis-gleam` -> `trellis`), optional safe relative
   `.rs` `path` (or Cargo's default path for that `name`), optional boolean
   `test`/`bench`/`doc` and optional distinct `required-features` naming
   declared package features or implicit optional-dependency features. Reject
   unlisted target keys, custom escaped/absolute paths, missing entry points
   and duplicate binary names; an explicit entry matching a discovered target
   configures that target, not a duplicate. Require at least one valid binary
   target overall.
3. **Optional companion library**: Allow CLIs without `src/lib.rs` (`trellis`)
   as well as CLIs with an ordinary companion library (`src/lib.rs`, `[lib]`
   omitted or `path = "src/lib.rs"`, `crate-type` omitted/`["lib"]`/`["rlib"]`,
   no enabled `proc-macro`). Reject `proc-macro = true`, custom library paths
   and non-ordinary crate types.
4. **Build scripts**: Accept absent `build.rs`, `package.build = false`,
   default root `build.rs` or an explicit safe relative `.rs` `package.build`
   string. Validate the resolved file with `read_regular` as nonempty UTF-8
   without parsing, sandboxing or executing it. Static preflight does not
   prove build-script safety or reproducible builds.
5. **Lockfile**: Reuse Spec 0014's `Cargo.lock` `version = 4` validator on
   current file bytes. Preflight does not inspect Git index state or prove
   dependency resolution.
6. **Optional toolchain file**: Because existing CI owns toolchain selection,
   allow both `rust-toolchain.toml` and `rust-toolchain` to be absent. Reject
   coexistence of both files, symlinks and non-regular files. If
   `rust-toolchain.toml` exists, require valid UTF-8 TOML with a nonempty
   `[toolchain].channel` string; if `rust-toolchain` exists, require a
   nonempty regular UTF-8 file. Do not require a fixed channel/component list,
   install toolchains or run MSRV checks.
7. **Bounded Cargo config**: Reject legacy `.cargo/config` (including
   coexistence). Allow absent `.cargo/config.toml`; when present, apply Spec
   0014's exact bounded Cargo-config allowlist (rejecting runner, linker,
   rustflags, wrappers, environment entries, source replacement, credentials
   and unlisted keys).
8. **Examples, benches and tests**: Honor `autoexamples`, `autobenches` and
   `autotests`. Validate explicit `[[example]]`, `[[bench]]` and `[[test]]`
   entries with safe relative `.rs` paths, valid `required-features`, no
   duplicate targets and `read_regular` checks. In `examples/`, allow non-`.rs`
   regular files (such as `examples/gleam-hex-release.yml`) without rejecting
   them as malformed Rust examples; validate discovered `examples/NAME.rs` and
   `examples/NAME/main.rs` entry points and reject symlinks or unsafe entries
   inside `examples/`. In `benches/`, validate discovered `benches/NAME.rs`
   and `benches/NAME/main.rs` entry points with safe-path/non-symlink checks.
   In `tests/`, allow integration test files (`tests/*.rs`, `tests/*/main.rs`)
   plus helper, fixture and snapshot subdirectories (such as `tests/common/`,
   `tests/fixtures/` and `tests/snapshots/`) without rejecting non-`.rs`
   fixtures; reject symlinks on `tests/` root entries and validated `.rs`
   entry points.

## CI ownership, transitions, doctor and M5 boundaries

The proposed [spec 0025 ownership amendment](0025-configurable-repo-and-ruleset-settings.md#partial-adoption-ownership-amendment)
qualifies the inventory and doctor comparisons below only when ownership is
explicit. Verify-only and unmanaged rulesets own no local JSON file, while CI
and human merge still require remote protection. Verify-only compares explicit
expectations for a project-owned ruleset; unmanaged mode discovers required
default-branch evidence without assuming a `main` name. Missing protections or
unreadable required evidence fail. Repository and Actions settings follow their
independent ownership selectors; they are not implicit existing-CI obligations.
This distinction applies only to explicit selectors; omitted selectors preserve
the existing repository and Actions comparisons.
Recorded ruleset ownership blocks sync before any writes until an owner-reviewed,
non-destructive handoff preserves the file and releases only its record entry.
Omitted selectors retain the inventories, comparisons and transitions below.
This documentation reconciliation changes neither authored-CI `UNVERIFIED`
reporting nor the early rejection of `doctor --fix`, and authorizes no code.

Existing-CLI mode shares Spec 0014's exact existing-CI runtime boundaries:

- **Exact managed inventory**: `ci` owns neither `.github/workflows/ci.yml`
  nor `.github/actions/setup-rust/action.yml`, even when authored files exist
  at those paths. `ruleset`, and when enabled `labels`/`issue-forms` and M5
  `intake`/`build_cloud`, keep their exact inventories. Authored CI and release
  workflows (`ci.yml`, `pr.yml`, `release.yml`, `release-plz.yml`,
  `changie-release.yml`, `publish-homebrew-tap.yml`) remain unowned, untouched
  and uninspected.
- **Command behavior & transitions**:
  - `render --output DIR` validates prerequisites and M5 review bytes before
    creating a new destination directory.
  - `init --config PATH` preserves approved config bytes, rejects configured
    projects with sync guidance and prepares only the supported local change
    set.
  - `sync` and `sync --check` reuse the same validated plan, preserve record
    format 1 and finite shipped-inventory validation, perform no writes in
    `--check`, and remain idempotent on a second sync.
  - **Ownership handoff**: Any transition into `existing` CI
    (`RustCli generated -> RustCli existing`, `RustLibrary generated ->
    RustCli existing`, etc.) with recorded `ci` paths in
    `factory/managed-files.json` fails before mutation with manual
    owner-reviewed handoff guidance (no deletion, no `--force`, no silent
    release). `existing -> generated` requires explicit config change and M3
    exact-byte adoption. `existing -> existing` preserves authored CI bytes
    and zero CI ownership.
- **Read-only `doctor`**: Routes `RustCli` + `Existing` through `#164`'s
  planned-asset, selected-module and existing-CI evidence-limit path rather
  than legacy fixed CLI fixtures:
  - Compares selected local assets (such as `.github/rulesets/main.json`) and
    remote `github.ruleset.required-ci` against planned bytes for configured
    `required_checks` (e.g., `["test"]`).
  - Checks common GitHub repository and Actions settings.
  - Skips CI asset, command and action-pin checks, and emits `#164`'s
    non-failing informational `UNVERIFIED` entries
    (`unverified.ci.existing-workflow`, `unverified.ci.existing-execution`)
    covering authored CI workflow semantics, event coverage, action pins,
    toolchain selection, MSRV execution, feature coverage and actual run
    outcomes — never as passing checks.
  - Missing required settings, ruleset drift, project preflight failures and
    required API failures still fail.
- **`doctor --fix` boundary**: Explicitly rejected before any GitHub API reads
  or writes for `RustCli` + `Existing` in this slice (matching `#164`'s
  boundary for `RustLibrary` and `existing` CI), preventing hardcoded `"CI"`
  ruleset writes or unselected label creation. Extending `doctor --fix` to
  repair planned rulesets and selected labels for existing-CI presets is a
  separate optional follow-up.
- **M5 (`compile`)**: Reuses root-aware preflight, isolated compilation,
  captured review bytes and `config_sha256` binding (so changing
  `modules.ci.management` invalidates stale compiled review inputs).

## Acceptance scenarios and local proof

These are implementation requirements for the separately approved code slice,
not evidence from this spec:

1. **Config & scoped preflight**: `RustCli` + `Existing` passes config/preset
   validation with the guardrails above; invalid combinations fail before
   writes; legacy `RustCli` + `Generated` configs and golden bytes remain
   unchanged. A representative `trellis`-shaped local fixture (`[[bin]]` name
   differing from `package.name`, `edition = "2024"`, `rust-version = "1.88"`,
   root `build.rs`, `Cargo.lock` v4, absent toolchain file, non-`.rs`
   `examples/*.yml`, `tests/{common,fixtures,snapshots}/`, authored
   `.github/workflows/ci.yml` and release workflow, plus a symlinked unrelated
   `website/node_modules/` tree in a temporary workspace) passes read-only
   preflight; negative cases cover each rejected boundary and unsafe filesystem
   inputs.
2. **Deterministic inventory & zero CI ownership**: Root-aware `render`,
   `init`, `sync` and `sync --check` emit zero CI outputs and zero CI
   ownership even with authored `.github/workflows/ci.yml`, map single and
   multiple literal `required_checks` into `.github/rulesets/main.json`, leave
   a failed render destination absent, preserve config and authored bytes,
   pass clean second sync and write nothing in `sync --check`.
3. **Safe transitions & handoff**: `RustCli generated -> RustCli existing` and
   `RustLibrary generated -> RustCli existing` with recorded CI paths fail
   before mutation with handoff guidance; `existing -> generated` enforces M3
   exact-byte adoption; `RustCli existing <-> RustLibrary existing` updates
   only recorded unmodified managed outputs; modified/conflicting files and
   unsafe records block writes.
4. **Doctor, `--fix` boundary and M5**: Fake-remote read-only `doctor` detects
   project preflight failures, selected-asset drift, ruleset-context drift and
   API failures while reporting authored CI semantics, pins, toolchain/MSRV
   and run results as unverified; `doctor --fix` explicitly rejects `RustCli`
   + `Existing` without remote mutations; M5 `compile` and review-record
   validation stay intact and invalidate stale records on CI-mode changes.
5. **Verification & docs**: `just check` and focused tests pass on the
   implementation revision; user docs (`README.md`, `AGENTS.md`) state
   existing-CLI support and evidence limits only after all command paths pass.
   No test invokes a live agent, executes `build.rs` or target CI, or mutates
   remote repositories.

## Delivery boundary and release fit

Implementation is one bounded slice building on merged `#117` (`#164`),
requiring this spec merged and separate owner build approval:

| Slice | Deliverable | Prerequisite |
| --- | --- | --- |
| Spec (this doc) | Bounded existing-CLI compatibility contract | Owner review and merge |
| Implementation | Enable `RustCli` + `Existing` in `presets::select`, add scoped `preflight_existing_cli`, wire into `#164`'s root-aware commands, handoff guard, read-only doctor and `--fix` rejection, add fixtures/tests and user docs | This spec merged and separate owner build approval (`#117` already merged in `#164`) |
| Optional follow-up (deferred) | Extend `doctor --fix` to use planned ruleset contexts and selected modules for existing-CI presets (`RustLibrary` + `RustCli`) | Separate spec and owner approval |

Because `#116` (`#163`) already added `modules.ci.management` with zero schema
changes and `#117` (`#164`) provides the root-aware command, empty-CI
inventory, handoff and existing-CI doctor infrastructure, the implementation
slice fits cleanly into `0.7.0` (or can be staged in `0.8.0` if the owner
releases `0.7.0` for `tiny-update-check` first). Release tagging and target
onboarding (`trellis`, Step 4) remain separate owner-approved work.

## Non-goals

No runtime implementation in this spec. No schema changes, Cargo workspaces,
`proc-macro` targets, `build.rs` execution or sandboxing, authored workflow
linting/rewriting, non-Actions ruleset integration IDs, `doctor --fix`
extension, target repository edits, release publication, workflow activation
or automatic dispatch changes.
