# Built-in Rust library preset

For current document paths, use [spec 0019](0019-namespaced-factory-config.md):
acme fields are under `[acme]`. Preset behavior and historical acceptance
evidence below are unchanged.

**Status: revision proposed for #113; pending review and merge.**

The original contract merged in #115. This revision resumes Rust-library
design only. #116 and #117 need this revision merged and separate owner build
approvals, in that order. No Rust-library runtime support exists yet.

## Goal and basis

Let a single-package Rust library use factory assets while keeping its authored
CI and project toolchain. The concrete onboarding target is
[tiny-update-check](https://github.com/tylerbutler/tiny-update-check).
This is the Rust-library design slice in the
[preset plan](0013-builtin-factory-presets.md). The deferred
[TypeScript library slice](0015-typescript-library-preset.md) must then test the
same boundary outside Cargo before acme claims broader preset support.

Keep the [M1 config contract](0002-m1-config-contract.md),
[M2 doctor boundary](0003-m2-doctor-contract.md),
[M3 ownership rules](0004-m3-render-sync-contract.md),
[init approval boundary](0005-m4-init-template-contract.md) and
[M5 compiled-input contract](0006-m5-agent-modules-contract.md).
This contract extends project support, not permissions.

## Approaches and proposed decision

Use the existing `profile` and `languages` fields to select a built-in
combination. A new `preset` field would require migration and conflicting-field
rules. External packs add distribution and trust contracts these slices do
not need. Share internal selection across planning, init and doctor; keep
module dependencies, rendering, sync and agent compilation shared.

For CI, add an explicit ownership choice to the existing CI section.
Omission keeps generated CI. An existing-CI choice supplies required-check
configuration without owning workflows. Requiring every library to replace CI
would discard the target's MSRV, feature, cross-platform and release checks.
Disabling CI and inventing an external stage would obscure this case behind
capability wiring. A custom workflow executor would add unneeded authority.

The owner chose to preserve existing CI and manage factory assets only.
The representation below is a design proposal for that choice, not a claim
that the owner has approved these new fields or their implementation.

## Configuration and compatibility

```toml
schema_version = 0
profile = "library"
languages = ["rust"]
```

These are fields within a complete approved factory config. Resolve exactly
`cli`/`["rust"]` and `library`/`["rust"]` in this slice. Reject unknown
combinations, extra languages and duplicate languages before writes. Do not
detect the preset from source files. TypeScript remains a deferred slice.

Keep schema version 0, unknown-field rejection and the distinction between
parsing and command support validation. Add no required field or migration;
do not narrow the existing profile/language strings in the raw schema.
Existing CLI configs, accepted commands, bundled doctor fixtures and golden
bytes stay unchanged. Do not apply library command restrictions or mandatory
library preflight to the legacy CLI path. Keep concrete acme version checks.

For the library, require L3, disabled automatic dispatch, enabled CI in one
mode below, human merge and disabled deferred modules. Preserve stage approval,
budget and model rules. Init still requires agent modules and activation flags
off. Later explicit compile/render/sync may use supported M5 modules; preset
selection does not activate them.

### CI ownership configuration

Add optional `modules.ci.management`, an enum with values `"generated"` and
`"existing"`. Omission means `"generated"`; Rust and generated-schema
validation must agree. Reject other values. Keep all existing fields and types:

```toml
[modules.ci]
enabled = true
management = "existing"
gate = "required-status-check"
required_checks = ["CI Result"]
commands = []
step_names = []
provides = ["ci"]
```

This section illustrates proposed library config, not an instruction to edit
the target. Confirm the exact GitHub status context before approving onboarding
config. Do not join workflow and job display names to invent a context.

| Mode | Required checks | Commands and step names | Owned CI outputs |
| --- | --- | --- | --- |
| `generated` | Exactly one nonempty name | Four library commands below; one nonempty step name per command | The two existing `ci` paths |
| `existing` | One or more nonempty, distinct literal names, in approved order | Both lists must be empty | None |

Reject leading/trailing whitespace and control characters in existing-mode
check names. Preserve case, internal spaces, punctuation and order. Map names
unchanged to ruleset contexts; multiple contexts do not create generated jobs.

In this slice, `existing` requires `library`/`["rust"]` and `enabled = true`.
Reject it for disabled CI or another preset. CLI/Rust keeps its existing
validation and bytes with omitted or explicit `generated`. Do not reinterpret
existing disabled-CI configs or external capability declarations.

Both enabled modes provide the built-in `ci` capability and retain configured
`provides` behavior and duplicate-provider checks. In existing mode, select
the CI module with an empty output inventory. It declares an external check
obligation, not successful CI execution. Do not add a second provider or change
the static M1 manifest format. Human merge still selects the managed ruleset.

The proposed [spec 0025 ownership amendment](0025-configurable-repo-and-ruleset-settings.md#partial-adoption-ownership-amendment)
separates that default ownership from required protection. With explicit
verify-only or unmanaged ruleset ownership, human merge and existing CI retain
their remote protection requirements but own no `.github/rulesets/main.json`.
Verify-only compares explicit project-ruleset expectations; unmanaged mode
discovers protection only for selected-module prerequisites. Missing or
unreadable required evidence fails. Repository and Actions policy checks follow
their independent selectors, not implicit adoption of every legacy default.
Recorded ruleset ownership requires a non-destructive owner-reviewed handoff
before sync. Omitted selectors retain this spec's inventory and checks.
Authored CI remains unverified and `doctor --fix` remains unsupported.
This reconciliation is documentation only; implementation needs a separate task.

Older binaries reject the new field. Onboarding needs a supporting released
binary and matching concrete pin, not an implicit mode or config rewrite.

## Supported authored project

Support one Cargo package at the repository root:

| Authored input | Required contract |
| --- | --- |
| `Cargo.toml` | Nonempty package name and literal version; `edition = "2024"`; literal `rust-version`; no workspace or inherited fields |
| `src/lib.rs` | Existing nonempty regular Rust source file |
| `rust-toolchain.toml` | Numeric stable channel; components include `rustfmt` and `clippy`; optional `llvm-tools-preview`; no alternate toolchain file |
| `Cargo.lock` | Nonempty parseable lockfile with `version = 4`, authored for version control |

Accept channel and MSRV strings `1.MINOR` or `1.MINOR.PATCH`, with decimal
components and no leading zeros, suffixes or ranges. Treat omitted patches as
zero for comparison; preserve the authored channel spelling for generation.
Require MSRV at least 1.85 for edition 2024 and channel at least MSRV.
The target's channel `1.89` and MSRV `1.87` pass. Reject moving channels
(`stable`, `beta`, `nightly`), dates, paths and custom toolchains.
Support only `channel`, `components` and optional standard `profile`
(`minimal`, `default` or `complete`) in `[toolchain]`, with no other top-level
tables. Components must be distinct entries from the three names above.
Reject targets and other keys. Do not change acme's compiler, install the
project toolchain or run an MSRV build during preflight. Numeric compatibility
does not prove a build.

Allow an omitted `[lib]`, or an omitted path or `path = "src/lib.rs"`.
Support ordinary Rust libraries: omitted `crate-type`, `["lib"]` or `["rlib"]`,
and no enabled `proc-macro`. Reject binary targets, `src/main.rs`, discovered
`src/bin` targets, custom library paths and root build scripts, including a
configured build script. Allow integration tests in `tests/*.rs`.
Dependency build scripts are not a claim of sandboxed execution.

Allow ordinary examples and benches at `examples/NAME.rs`,
`examples/NAME/main.rs`, `benches/NAME.rs` and `benches/NAME/main.rs`, including
source helper modules. Honor Cargo's `autoexamples` and `autobenches` booleans.
Allow `[[example]]` and `[[bench]]` entries with a nonempty `name`, optional
`path` equal to one of these ordinary paths for that name, optional boolean
`harness`, and optional distinct `required-features` naming declared package
features or implicit optional-dependency features. Reject other target keys,
custom paths, missing entry points and ambiguous duplicate targets; an explicit
entry for one discovered target configures that target, not a duplicate.
Apply safe-path and regular-file checks to discovered entry points and
directory traversal. Do not execute examples or benchmarks during preflight.

Reject `[workspace]`, `package.workspace`, workspace inheritance and local
path dependencies, including target-specific and development dependencies.
Do not use `cargo metadata` to discover or repair the layout.

Preflight checks current lockfile bytes, not Git index or HEAD state.
The user must commit the lockfile before CI; acme does not require a Git checkout,
stage the file or prove it is committed.

### Bounded Cargo config

Allow an absent `.cargo/config.toml` or that file with only these settings:

| Setting | Accepted value |
| --- | --- |
| `[alias]` | Any subset of `b = "build"`, `c = "check"`, `t = "test"`, `r = "run"`, `d = "doc"` |
| `[build].jobs` | A nonzero integer, including `-1` |
| `[net].retry` | A nonnegative integer |
| `[target.x86_64-unknown-linux-gnu]` | An empty table |

Comments and empty allowed tables do not change validation. This covers the
target's config without accepting arbitrary aliases or execution overrides.
Reject legacy `.cargo/config`, including coexistence, and any unlisted key or
table. Runner, linker, rustflags, rustc/workspace wrappers, environment entries,
source replacement, credentials and other targets are outside this contract.
Do not execute aliases, rewrite config or generate a replacement.

Inspect repository-local inputs only. Do not read user Cargo credentials or
claim to validate ambient Cargo config, environment variables, dependency build
scripts or included source behavior. Later fixture execution needs a controlled
environment; static preflight is not a Cargo sandbox.

The user authors and reviews source, tests, examples, benches, manifests,
lockfiles, toolchain pins, Cargo config, brief, specs and instructions. Acme
does not generate or edit them. Keep M5 authored prerequisites when enabled.

## CI execution and evidence

In generated mode, require these four commands in this order:

```text
cargo fmt --all -- --check
cargo clippy --locked --all-targets --all-features -- -D warnings
cargo test --locked --all-features
cargo doc --locked --no-deps --all-features
```

Require one nonempty step name per command. Reject other commands, shell
operators and extra flags in library generated mode. Do not insert missing
commands. `cargo test` covers unit, integration and documentation tests;
do not skip documentation tests or add publication.

Retain workflow events, read-only permissions, timeout, concurrency, checkout
and the SHA-pinned Rust setup action. For library generated CI, pass the
captured authored channel and component list to that action instead of fixed
Rust 1.85 and `rustfmt,clippy`. Preserve component order. The composite action
bytes stay unchanged; CLI generated output stays fixed.
Dependency fetching and project execution occur in CI, not local validation.
These commands are not safe execution of an untrusted project.

In existing mode, do not inspect, generate, rename or run authored CI commands,
workflows or setup actions. The owner retains their feature matrix, platforms,
MSRV jobs, action versions and release pipelines. Empty command lists mean
acme has no execution contract for that CI, not that checks are unnecessary.
Do not infer mutually exclusive features from names or comments; the target's
use of `--all-features` is not evidence of a compile failure.

Read-only doctor checks approved context names against required ruleset
contexts and common supported repository settings. Report existing-CI workflow
semantics, event coverage, action pins, toolchain use, MSRV execution, feature
coverage and actual run results as unverified, not passing checks.
Do not require or fetch a successful run, infer success from a matching name,
or fail solely because doctor cannot certify those out-of-scope semantics.
Missing required settings, drift and failed required API reads still fail.
The owner reviews workflow semantics and concrete runs during later adoption;
this design authorizes no target execution.

## Exact managed inventory

Reuse current module names and paths:

| Module | Paths | Selection |
| --- | --- | --- |
| `ci` | `.github/workflows/ci.yml`, `.github/actions/setup-rust/action.yml` | Generated mode only; existing mode owns neither |
| `ruleset` | `.github/rulesets/main.json` | Required through human merge |
| `labels` | `.github/labels.yml` | Existing Intake dependency |
| `issue-forms` | `.github/ISSUE_TEMPLATE/idea.yml`, `.github/ISSUE_TEMPLATE/bug.yml`, `.github/ISSUE_TEMPLATE/spec-request.yml`, `.github/ISSUE_TEMPLATE/config.yml` | Existing Intake dependency |
| `intake` | `.github/workflows/intake.md`, `.github/workflows/intake.lock.yml` | Only when enabled and validated under M5 |
| `build_cloud` | `.github/workflows/build-cloud.md`, `.github/workflows/build-cloud.lock.yml`, `scripts/check-build-approval.py` | Only when enabled and validated under M5 |

No project file becomes a module-owned output. Init may copy approved config
to `factory/factory.toml`; init and sync maintain `factory/managed-files.json`
as bookkeeping. Rendered directories contain outputs, not config or records.
In existing mode, the CI exclusion applies even if authored files use the two
generated-mode paths. Do not adopt them, compare them to generated bytes,
require them to exist or add them to the record. Other workflows remain
authored in both modes.

## Command behavior and safe changes

Pure config planning resolves combination, mode and required capabilities
without filesystem access. Library final-byte planning consumes captured,
validated project inputs for channel/components; do not make a config-only API
read the current directory or invent a default toolchain.
Root-aware render, init, sync and compile validate the project before creating
outputs. Read-only doctor reports the same project failures.
The source root is the checkout/current repository root, not the render
destination or an alternate config file's parent.

Reuse regular-file and safe-path checks. Reject missing, malformed, symlinked,
non-regular and unsupported prerequisites before mutation, including unsafe
ancestors. Do not run Cargo, install Rust, fetch dependencies or contact GitHub
for project validation. Parsing a lockfile does not prove resolution.

- `render --output DIR` keeps new-or-empty behavior. Validate project inputs
  and M5 review bytes before creating the destination.
- `init --config PATH` preserves approved config bytes and rejects configured
  projects with guidance to sync. Prepare only the supported local change set.
- `sync` and `sync --check` use the same validated plan. Check mode reports
  output or metadata drift without writes. A second unchanged sync is clean.
- `doctor` compares selected assets to planned bytes; compare CI commands only
  in generated mode. Existing mode skips CI asset/command comparisons and
  reports the evidence limits above. Keep common GitHub checks and CLI fixture
  behavior. No local repair or project execution occurs. Remote reads need
  authenticated `gh`; this slice does not extend `doctor --fix`.
- `compile` keeps explicit M5 tools, isolated compilation, review records and
  source/lock/helper validation. CI ownership changes none of those gates.

Support explicit CLI/library config changes after the user supplies destination
prerequisites. Returning to CLI retains existing CLI preflight behavior; do not
add a CLI-target requirement, convert source or rewrite approved config.

Keep record format 1 and `acme_version` handling. Validate old entries against
the finite union of shipped inventories, not only the selected destination.
A path outside that union or with the wrong owner remains invalid.
Verify recorded hashes and destination conflicts before writes. Preserve
authored/unrelated files and unowned obsolete-looking files. Remove only
recorded, unmodified obsolete outputs, subject to the CI exception below.
Recreate missing owned outputs; missing obsolete outputs need no deletion.
Stage replacements and write the record last. Keep M3 partial-I/O and
concurrent-writer limits; do not promise rollback.

CI ownership changes need an additional boundary:

- Generated to existing: if the record contains either `ci` path, reject sync
  and check mode before mutation with ownership-handoff guidance. Do not
  delete files or drop entries as routine module removal. The owner must review
  a manual handoff preserving files and removing both CI ownership entries.
  Add no force, migration or ownership-release command in this slice.
- Existing to generated: an explicit approved mode change enables M3 exact-byte
  adoption on those paths. Different authored bytes block the plan; matching
  names alone never authorize overwrite or adoption.
- Existing to existing: preserve authored CI bytes and the absence of CI
  ownership through render, init, repeated sync and no-write check mode.

Apply these rules across preset changes too. Other removals retain M3 behavior.
Missing owned outputs do not bypass CI handoff. A manual handoff permits no
unsafe paths, forged owners or unvalidated entries for other modules.

## Acceptance scenarios and local proof

These are later implementation requirements, not evidence from this revision:

1. Cover omitted/explicit generated mode, existing mode, invalid combinations
   and schema/type agreement. Existing CLI configs and golden bytes remain
   unchanged. A root library fixture with channel `1.89`, MSRV `1.87`,
   `llvm-tools-preview`, ordinary examples (including a required-feature
   example), a bench and bounded Cargo config passes read-only preflight.
   Negative cases cover each boundary and unsafe filesystem inputs.
2. In generated mode, two renders match byte-for-byte, select the authored
   toolchain and pass actionlint. Run the four fixed commands on the fixture's
   authored toolchain; record results and scope. In existing mode, prove zero
   CI outputs and no CI ownership, including authored files at generated-mode
   paths and a fixture with multiple required contexts.
3. Root-aware render, init, sync, check and compile share preflight and preserve
   captured authored inputs on success and failure. Failed render leaves a new
   destination absent. Init preserves config bytes and rejects a configured
   project; second sync is clean and check mode writes nothing. Cover preset
   and CI-mode transitions, handoff rejection, exact adoption, modified or
   conflicting files and unsafe records.
4. With fake GitHub state, doctor finds project, selected-asset, ruleset-context
   drift and API failures. Existing mode reports authored semantics and run
   outcomes as unverified while requiring no generated CI. M5 source/lock/helper
   ownership and compile/review gates remain intact in both modes.
   No test invokes a live agent or changes remote settings.
5. Link the owner's [factory-value review](../bootstrap.md#factory-value-evidence)
   and completed Intake prerequisite #120 via #121. Run `just check` and focused
   checks above during implementation; report unavailable checks and
   current-revision evidence. Fixtures do not prove target CI, MSRV or feature
   coverage, successful onboarding, or reduced owner effort.

Use complete local authored fixtures and golden inventories under the existing
test tree, not a new remote repository or private holdout. The builder chooses
internal names and focused commands and records them in the implementation PR.
Missing tools block execution evidence; do not change the contract to hide it.

## Implementation boundaries and approval

The owner review required the Intake fix; #120 is complete through merged
#121. Preserve that history. It does not approve these builds. After this
revision merges, use separately approved sequential issues:

| Slice | Deliverable | Prerequisite |
| --- | --- | --- |
| A: #116 | Internal selection, additive CI-mode config/schema and read-only library/toolchain/Cargo preflight; compatibility tests | Revised contract merged and separate owner approval |
| B: #117 | Root-aware command integration, mode-specific inventory and doctor evidence, safe transitions and user docs | A merged and separate owner approval |

Slice A is internal groundwork, not public library support. Slice B enables
the contract after all command paths pass. Do not claim support in `AGENTS.md`
earlier. TypeScript implementation depends on the completed boundary, not just
its parser, and remains paused along with other preset implementation.

After both slices merge, a supporting release and target onboarding require
their own owner-approved, reviewed changes. Keep separate 0.6.0 adoption
work (#160) unchanged. This design does not publish a release, modify or execute
the target, repair remote settings or authorize new agent stages.

## Non-goals

No runtime implementation in this revision. No workspaces, binary/library
hybrids, procedural macros, arbitrary command execution, project scaffolding,
publication, public plugins, new sample repositories, workflow activation or
dispatch changes. This spec grants no build, live adoption, remote repair,
paid test or merge approval.
