# Managed CI and project-workflow integration contract

**Status: primary-toolchain amendment proposed for human review.**

## Goal and boundary

Extend `[acme.modules.ci]` with built-in module-scoped CI implementations for
Rust (`rust`), single-package Gleam (`gleam`), and Trellis workspaces
(`trellis_workspace`), plus bounded project-owned command hooks and local
reusable-workflow calls. Follow [spec 0027](0027-module-scoped-composition.md)
and preserve exact existing rendered bytes, except for the explicit MSRV
check-step environment correction in the amendment below.

## Primary Rust CI toolchain amendment

This amendment settles [#239](https://github.com/tylerbutler/acme/issues/239),
authored under [#418](https://github.com/tylerbutler/acme/issues/418).
It uses the current [schema 2 layout](0035-factory-config-v1.md#schema-2-amendment):
ordered `acme.modules.ci.steps`, implementation-local
`acme.modules.ci.rust.msrv`, and the fixed generated `CI` context. The original
configuration examples below retain their historical field spelling.
Spec 0035 supersedes their omitted-implementation defaults and legacy-layout
rules; this amendment does not restore those inputs.

### Selection, default and precedence

This section applies to enabled, generated CI with `implementation = "rust"`.
Existing, disabled or omitted CI does not select a primary compiler through
Acme. There is no new factory primary-toolchain field or Mise ownership of
Rust pins.

| Root input for generated Rust CI | Primary toolchain |
| --- | --- |
| Supported `rust-toolchain.toml` | Its `[toolchain].channel`, with the authored spelling preserved |
| Neither root toolchain filename exists | Literal `stable` |
| `rust-toolchain` exists, alone or with `rust-toolchain.toml` | Reject before writes; the legacy filename is not supported for generated Rust CI |

Accept `stable` or a numeric stable channel `1.MINOR` or `1.MINOR.PATCH`.
Numeric components use decimal digits without leading zeros. A root file
wins over the missing-file default.
Neither `rust.msrv`, `Cargo.toml`'s `package.rust-version`, Acme's build
compiler, the runner default, nor a Mise Rust entry supplies or overrides the
primary channel. Setting MSRV alone must never select the primary compiler.

This is a bounded refinement of spec 0035's native-pin requirement: generated
Rust CI can use an authored `stable` channel or run without a root toolchain
file. This section controls where that requirement differs for generated
Rust CI. Other consumers retain their own native-input requirements. Acme
must not create, rewrite, adopt or record ownership of either Rust toolchain
file to make this selection work.

### Failures before writes

Shared CI preflight must reject the following before creating render outputs,
writing init config, or changing synchronized files or ownership metadata:

- A legacy `rust-toolchain` file, both root filenames, symlinks, non-regular
  files, unsafe ancestors, unreadable files, invalid UTF-8 or malformed TOML.
  An invalid root input must not fall back to `stable`.
- A missing or non-string root `toolchain.channel`, empty or whitespace-padded
  channels, `beta`, `nightly`, dated channels, paths, custom toolchains,
  host-qualified channels, version ranges, control characters or expressions.
- Unsupported root-file structure. Keep the existing allowlist: only a
  `[toolchain]` table with `channel`, `components` and optional `profile`;
  distinct components must include `rustfmt` and `clippy` and may also include
  `llvm-tools-preview`; profile may be `minimal`, `default` or `complete`.
  Reject targets and other keys. With no root file, use `rustfmt` and `clippy`.
- A factory primary-toolchain override or Rust options on another CI
  implementation or on existing CI. Keep strict unknown-field and
  implementation-option validation; do not silently ignore competing inputs.

Keep existing package validation and pinned MSRV syntax. Do not add a new
numeric ordering check between primary, package minimum and CI MSRV inputs.
Cargo checks compiler/package compatibility during execution. `stable` is a
moving channel, not an exact version resolved during planning; preflight must
not install it or query rustup to infer a version. Neither a numeric comparison
nor a valid channel proves that either job builds successfully.

### Primary checks and the separate MSRV job

Rendered setup must install and activate the resolved primary channel and its
components before the primary job's formatting, Clippy and test steps.
Unqualified Cargo and Rust commands in those steps must use that channel,
not an ambient runner default or a later tool setup's replacement. Preserve
the current setup-action interface and supported root component order.

`rust.msrv`, when set, still adds a separate job that installs that numeric
toolchain and runs `cargo check --locked --all-targets`. The check step must
set `RUSTUP_TOOLCHAIN` to that MSRV explicitly, so a root toolchain file cannot
redirect the check to the primary compiler. Merely changing rustup's default
is insufficient. This job neither replaces the primary checks nor changes
their compiler. Both jobs must feed the required `CI` gate, including failure
and cancellation. Selecting `stable` does not add an MSRV job when
`rust.msrv` is omitted.

For a trellis-shaped, CI-only CLI fixture with no root toolchain file, package
minimum `1.88` and `rust.msrv = "1.88"`, the result is:

| Job | Toolchain | Checks |
| --- | --- | --- |
| Primary Rust | `stable`, with `rustfmt` and `clippy` | `cargo fmt --all -- --check`, `cargo clippy --locked --all-targets --all-features -- -D warnings`, `cargo test --locked --all-features` |
| MSRV | `1.88` | `cargo check --locked --all-targets` |

These example primary steps are not new mandatory commands for every
project. Project-owned scripts, explicit compiler overrides in custom commands
and called workflows remain project-owned behavior; toolchain selection alone
does not certify their compiler use. Execution evidence must identify the
actual compiler and components used by the primary checks. A rendered
`toolchain: stable` line alone does not establish a compiler version.

### Init, rendering and compatibility

`init`, root-aware `render`, `sync`, `sync --check`, `compile` and read-only
`doctor` must share the generated-Rust selection and validation rules.
Resolve from the same captured, validated native inputs used by the plan,
including applicable planned settings, rather than reopening the checkout or
resolving a second default while rendering. Config-only planning must not
read an ambient directory or interpret missing captured inputs as confirmed
file absence; it must retain the inputs-required error. Init acceptance must
therefore produce setup bytes that select exactly the primary channel it
validated. This parity covers toolchain selection and validation, not command
acceptance; init's existing command allowlist stays unchanged.

For unchanged supported numeric-root inputs without MSRV, preserve
byte-for-byte workflow and setup-action output and component order. With MSRV
enabled, permit only the additional MSRV check-step environment needed to
force its compiler; preserve the primary job and setup-action bytes. Only
newly supported choices use the new default or `stable`-file behavior. Do not
bump any compiler pin or rewrite a target's toolchain to enable adoption.
Existing CI retains zero managed CI outputs and no new primary-channel
validation; disabled or omitted CI gains no Rust prerequisite.

Keep the existing exact-byte adoption, owned-hash verification and manual CI
handoff rules. A successful init or render does not authorize replacing an
authored workflow, repairing a separate checkout defect, or adopting trellis.

### Bounded implementation task

The one implementation task for this amendment is
[#239: Select the primary Rust CI toolchain independently of MSRV](https://github.com/tylerbutler/acme/issues/239).
After this amendment merges, implement the shared resolver, generated setup
integration, directly related user documentation and focused tests together.
Existing generated Rust CI support is the implementation prerequisite. The
separate checkout fix noted in #239 gates target adoption, not this design or
its fixture-based implementation.

Acceptance evidence for #239 must cover:

1. Numeric and `stable` root pins, absent-file `stable` selection, every
   pre-write rejection class above, and identical selection across init and
   root-aware consumers. Rejected write commands leave outputs and ownership
   records unchanged.
2. The trellis-shaped example above: validate the rendered workflow with
   actionlint, then execute its primary and MSRV commands on a local fixture.
   Record compiler/component identities and each result, not just YAML
   assertions or an aggregate CI status. Include any enabled tool-preparation
   steps in that execution. Repeat with a root channel different from MSRV to
   prove it cannot override the MSRV check. Verify both jobs are required.
3. Golden-byte compatibility for unchanged numeric-root CLI and library
   inputs without MSRV, and only the stated MSRV environment delta when
   enabled; authored workflow preservation in existing mode; and no Rust
   prerequisites from disabled or omitted CI.
4. Focused resolver/command tests and `just check`, with unavailable execution
   evidence identified as unverified.

This task excludes Gleam CI, inbound workflow callers, new presets,
distribution changes, Rust version updates and target toolchain rewrites.
Release publication, target adoption and remote operations retain their
separate operational approvals.

## Primary Rust CI toolchain amendment

This amendment settles [#239](https://github.com/tylerbutler/acme/issues/239),
authored under [#418](https://github.com/tylerbutler/acme/issues/418).
It uses the current [schema 2 layout](0035-factory-config-v1.md#schema-2-amendment):
ordered `acme.modules.ci.steps`, implementation-local
`acme.modules.ci.rust.msrv`, and the fixed generated `CI` context. The original
configuration examples below retain their historical field spelling.
Spec 0035 supersedes their omitted-implementation defaults and legacy-layout
rules; this amendment does not restore those inputs.

### Selection, default and precedence

This section applies to enabled, generated CI with `implementation = "rust"`.
Existing, disabled or omitted CI does not select a primary compiler through
Acme. There is no new factory primary-toolchain field or Mise ownership of
Rust pins.

| Root input for generated Rust CI | Primary toolchain |
| --- | --- |
| Supported `rust-toolchain.toml` | Its `[toolchain].channel`, with the authored spelling preserved |
| Neither root toolchain filename exists | Literal `stable` |
| `rust-toolchain` exists, alone or with `rust-toolchain.toml` | Reject before writes; the legacy filename is not supported for generated Rust CI |

Accept `stable` or a numeric stable channel `1.MINOR` or `1.MINOR.PATCH`.
Numeric components use decimal digits without leading zeros. A root file
wins over the missing-file default.
Neither `rust.msrv`, `Cargo.toml`'s `package.rust-version`, Acme's build
compiler, the runner default, nor a Mise Rust entry supplies or overrides the
primary channel. Setting MSRV alone must never select the primary compiler.

This is a bounded refinement of spec 0035's native-pin requirement: generated
Rust CI can use an authored `stable` channel or run without a root toolchain
file. Other consumers retain their own native-input requirements. Acme must
not create, rewrite, adopt or record ownership of either Rust toolchain file
to make this selection work.

### Failures before writes

Shared CI preflight must reject the following before creating render outputs,
writing init config, or changing synchronized files or ownership metadata:

- A legacy `rust-toolchain` file, both root filenames, symlinks, non-regular
  files, unsafe ancestors, unreadable files, invalid UTF-8 or malformed TOML.
  An invalid root input must not fall back to `stable`.
- A missing or non-string root `toolchain.channel`, empty or whitespace-padded
  channels, `beta`, `nightly`, dated channels, paths, custom toolchains,
  host-qualified channels, version ranges, control characters or expressions.
- Unsupported root-file structure. Keep the existing allowlist: only a
  `[toolchain]` table with `channel`, `components` and optional `profile`;
  distinct components must include `rustfmt` and `clippy` and may also include
  `llvm-tools-preview`; profile may be `minimal`, `default` or `complete`.
  Reject targets and other keys. With no root file, use `rustfmt` and `clippy`.
- A factory primary-toolchain override or Rust options on another CI
  implementation or on existing CI. Keep strict unknown-field and
  implementation-option validation; do not silently ignore competing inputs.

Keep existing package validation and pinned MSRV syntax. Do not add a new
numeric ordering check between primary, package minimum and CI MSRV inputs.
Cargo checks compiler/package compatibility during execution. `stable` is a
moving channel, not an exact version resolved during planning; preflight must
not install it or query rustup to infer a version. Neither a numeric comparison
nor a valid channel proves that either job builds successfully.

### Primary checks and the separate MSRV job

Rendered setup must install and activate the resolved primary channel and its
components before the primary job's formatting, Clippy and test steps.
Unqualified Cargo and Rust commands in those steps must use that channel,
not an ambient runner default or a later tool setup's replacement. Preserve
the current setup-action interface and supported root component order.

`rust.msrv`, when set, still adds a separate job that installs that numeric
toolchain and runs `cargo check --locked --all-targets`. The check step must
set `RUSTUP_TOOLCHAIN` to that MSRV explicitly, so a root toolchain file cannot
redirect the check to the primary compiler. Merely changing rustup's default
is insufficient. This job neither replaces the primary checks nor changes
their compiler. Both jobs must feed the required `CI` gate, including failure
and cancellation. Selecting `stable` does not add an MSRV job when
`rust.msrv` is omitted.

For the trellis-shaped CLI with no root toolchain file, package minimum
`1.88` and `rust.msrv = "1.88"`, the result is:

| Job | Toolchain | Checks |
| --- | --- | --- |
| Primary Rust | `stable`, with `rustfmt` and `clippy` | `cargo fmt --all -- --check`, `cargo clippy --locked --all-targets --all-features -- -D warnings`, `cargo test --locked --all-features` |
| MSRV | `1.88` | `cargo check --locked --all-targets` |

These are approved primary steps, not new mandatory commands for every
project. Project-owned scripts, explicit compiler overrides in custom commands
and called workflows remain project-owned behavior; toolchain selection alone
does not certify their compiler use. Execution evidence must identify the
actual compiler and components used by the primary checks. A rendered
`toolchain: stable` line alone does not establish a compiler version.

### Init, rendering and compatibility

`init`, root-aware `render`, `sync`, `sync --check`, `compile` and read-only
`doctor` must share the generated-Rust selection and validation rules.
Resolve from the same captured, validated native inputs used by the plan,
including applicable planned settings, rather than reopening the checkout or
resolving a second default while rendering. Config-only planning must not
read an ambient directory. Init acceptance must therefore produce setup
bytes that select exactly the primary channel it validated.

For unchanged supported numeric-root inputs without MSRV, preserve
byte-for-byte workflow and setup-action output and component order. With MSRV
enabled, permit only the additional MSRV check-step environment needed to
force its compiler; preserve the primary job and setup-action bytes. Only
newly supported choices use the new default or `stable`-file behavior. Do not
bump any compiler pin or rewrite a target's toolchain to enable adoption.
Existing CI retains zero managed CI outputs and no new primary-channel
validation; disabled or omitted CI gains no Rust prerequisite.

Keep the existing exact-byte adoption, owned-hash verification and manual CI
handoff rules. A successful init or render does not authorize replacing an
authored workflow, repairing a separate checkout defect, or adopting trellis.

### Bounded implementation task

The one implementation task for this amendment is
[#239: Select the primary Rust CI toolchain independently of MSRV](https://github.com/tylerbutler/acme/issues/239).
After this amendment merges, implement the shared resolver, generated setup
integration, directly related user documentation and focused tests together.
Existing generated Rust CI support is the implementation prerequisite. The
separate checkout fix noted in #239 gates target adoption, not this design or
its fixture-based implementation.

Acceptance evidence for #239 must cover:

1. Numeric and `stable` root pins, absent-file `stable` selection, every
   pre-write rejection class above, and identical selection across init and
   root-aware consumers. Rejected write commands leave outputs and ownership
   records unchanged.
2. The trellis-shaped example above: validate the rendered workflow with
   actionlint, then execute its primary and MSRV commands on a local fixture.
   Record compiler/component identities and each result, not just YAML
   assertions or an aggregate CI status. Repeat with a root channel different
   from MSRV to prove it cannot override the MSRV check. Verify both jobs are
   required.
3. Golden-byte compatibility for unchanged numeric-root CLI and library
   inputs without MSRV, and only the stated MSRV environment delta when
   enabled; authored workflow preservation in existing mode; and no Rust
   prerequisites from disabled or omitted CI.
4. Focused resolver/command tests and `just check`, with unavailable execution
   evidence identified as unverified.

This task excludes Gleam CI, inbound workflow callers, new presets,
distribution changes, Rust version updates and target toolchain rewrites.
Release publication, target adoption and remote operations retain their
separate operational approvals.

## Configuration

Optional fields on `[acme.modules.ci]` (all default/omitted on legacy configs
and omitted from normalized serialization when unset):

- `implementation`: `"rust"` | `"gleam"` | `"trellis_workspace"`.
  - When omitted and `management = "generated"`: defaults to `"rust"` when
    `languages == ["rust"]`, and requires an explicit `implementation` for
    Gleam-only and multi-language configs (preserving spec 0024 backward
    compatibility when `implementation` is omitted on a Gleam library).
  - Must be omitted or ignored only when `management = "existing"` (reject
    non-empty `msrv`, `gleam`, `project_checks`, or `workflows` in `existing`
    mode).
- `msrv`: optional Rust MSRV string (`X.Y` or `X.Y.Z`, e.g. `"1.88"`). Valid
  only for `implementation = "rust"`. Adds an `MSRV` job running
  `cargo check --locked --all-targets` on the pinned toolchain.
- `gleam`: optional `[acme.modules.ci.gleam]` table, valid only for
  `implementation = "gleam"` or `"trellis_workspace"`:
  - `erlang_versions`: optional list of distinct literal OTP versions
    (e.g. `["26", "27", "28"]`). When nonempty, renders a dedicated `Erlang`
    matrix job over `strategy.matrix.otp`.
  - `node_versions`: optional list of distinct literal Node versions
    (e.g. `["20", "22", "24", "20.0.0", "20.15.0"]`). When nonempty, renders a
    dedicated `JavaScript` matrix job over `strategy.matrix.node`.
  - **Non-Cartesian invariant (Review Focus 2):** `erlang_versions` and
    `node_versions` always render as **separate jobs**, never as a combined
    Cartesian product. For `tty` (`3` OTP × `5` Node), total matrix cells are
    `3 + 5 = 8`, not `15`.
- `project_checks`: optional list of `{ name, command }` entries. Each `name`
  and `command` must be a nonempty single-line UTF-8 string without control
  characters or `${{`. Runs project-owned commands (for example `just ...` or
  `python3 scripts/test-erlang-tty.py`) as steps in the CI workflow.
- `workflows`: optional list of `{ name, path, ref_input }` entries calling
  local reusable project workflows:
  - `name`: nonempty single-line job display name (no control chars or `${{`).
  - `path`: safe local reusable workflow path matching
    `^\./\.github/workflows/[A-Za-z0-9._-]+\.ya?ml$` (no `..`, no remote
    `owner/repo`, no `${{`).
  - `ref_input`: optional input name (matching `^[A-Za-z_][A-Za-z0-9_-]*$`)
    through which Acme passes `github.sha` as the immutable revision handoff.
  - Caller job grants `permissions: contents: read` and never uses
    `secrets: inherit`.

## Owned inventory

- `implementation = "rust"` (`generated`): owns `.github/workflows/ci.yml` and
  `.github/actions/setup-rust/action.yml`.
- `implementation = "gleam"` and `"trellis_workspace"` (`generated`): own only
  `.github/workflows/ci.yml`.
- `management = "existing"`: owns no CI files.

## Example configurations

### `tylerbutler/tty` (separate OTP and Node sweeps + PTY commands)

```toml
[acme.modules.ci]
enabled = true
management = "generated"
implementation = "gleam"
gate = "required-status-check"
required_checks = ["CI"]
commands = ["gleam format --check src test", "gleam check"]
step_names = ["Format", "Check"]
provides = ["ci-status"]

[acme.modules.ci.gleam]
erlang_versions = ["26", "27", "28"]
node_versions = ["20", "22", "24", "20.0.0", "20.15.0"]

[[acme.modules.ci.project_checks]]
name = "Erlang PTY tests"
command = "python3 scripts/test-erlang-tty.py"

[[acme.modules.ci.project_checks]]
name = "JavaScript PTY tests"
command = "python3 scripts/test-javascript-tty.py"
```

### `tylerbutler/slate` (Gleam checks + local native qualification workflow)

```toml
[acme.modules.ci]
enabled = true
management = "generated"
implementation = "gleam"
gate = "required-status-check"
required_checks = ["CI"]
commands = ["gleam format --check src test", "gleam check"]
step_names = ["Format", "Check"]
provides = ["ci-status"]

[[acme.modules.ci.workflows]]
name = "Native Qualification"
path = "./.github/workflows/native-qualify.yml"
ref_input = "commit_sha"
```

## Trust, pins, and required-check contexts

- Workflow-level `permissions: contents: read`.
- Every `actions/checkout` uses `persist-credentials: false`.
- Every external `uses:` pin comes from `action-pins.toml` with a 40-hex SHA
  and `# ratchet:` comment.
- Gleam and Trellis-workspace workflows use pinned `jdx/mise-action` to install
  exact tool versions from the repository's root mise config.
- When `msrv`, separate matrix jobs, or `workflows` are present, a final
  gatekeeper job named after `required_checks[0]` (or direct job name when
  single-job) depends on all CI jobs via `needs:` so required status checks
  fail whenever any matrix cell or called workflow fails or is cancelled.
- When none of `msrv`, `gleam`, `project_checks`, or `workflows` is set on
  `implementation = "rust"`, `.github/workflows/ci.yml` renders byte-for-byte
  identically to the existing golden template.

## Acceptance criteria

1. Legacy Rust CLI and Rust library configs render byte-for-byte identically.
2. Rust CI with `msrv = "1.88"` renders a dedicated `MSRV` job and preserves
   required check aggregation.
3. Gleam CI for `tty` renders separate `Erlang` (3 versions) and `JavaScript`
   (5 versions) matrix jobs (8 cells total, non-Cartesian) plus both PTY
   project check commands (Review Focus 2).
4. Trellis-workspace CI for `lattice` renders deterministic workspace check
   steps using pinned `jdx/mise-action` and requires `gleam.toml` with
   `[tools.trellis]`.
5. Gleam CI for `slate` calls `./.github/workflows/native-qualify.yml` with
   `commit_sha: ${{ github.sha }}`, `permissions: contents: read`, and no
   `secrets: inherit`.
6. Invalid workflow paths (remote refs, `..`, `${{`), invalid MSRV strings, and
   control characters fail config validation before writes.
