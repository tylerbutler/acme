# Managed CI and project-workflow integration contract

**Status: proposed for human review. Specification only; implementation requires
explicit owner authorization.**

## Goal and boundary

Extend `[acme.modules.ci]` with built-in module-scoped CI implementations for
Rust (`rust`), single-package Gleam (`gleam`), and Trellis workspaces
(`trellis_workspace`), plus bounded project-owned command hooks and local
reusable-workflow calls. Follow [spec 0027](0027-module-scoped-composition.md)
and preserve exact existing rendered bytes for all legacy configs.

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
