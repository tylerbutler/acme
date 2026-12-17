# Module-scoped composition and compatibility contract

**Status: proposed for human review. Specification only; implementation requires
explicit owner authorization.**

## Goal and boundary

Decouple per-module implementation selection and prerequisite preflight from
whole-project presets so Acme's implemented modules work across six target
repositories (`tylerbutler/trellis`, `tylerbutler/tiny-update-check`,
`tylerbutler/shelf`, `tylerbutler/tty`, `tylerbutler/lattice`, and
`tylerbutler/slate`) while preserving exact backward compatibility for existing
valid configurations. Follow [ADR 0002](../adr/0002-modular-factory-composition.md),
[spec 0002](0002-m1-config-contract.md), [spec 0004](0004-m3-render-sync-contract.md),
and [spec 0019](0019-namespaced-factory-config.md).

## Pinned six-target baseline and responsibility map

| Repository | Default-branch SHA | CI responsibility | Release intent | Release execution & custom boundary |
| --- | --- | --- | --- | --- |
| `tylerbutler/trellis` | `cf42d60eaa45aca66a5ab6e8986a6d3532a52b9c` | Managed Rust CI + MSRV (`1.88`) | Changie | `rust_coordinated`: crates.io + `cargo-dist` (`existing`) + local Homebrew reusable workflow |
| `tylerbutler/tiny-update-check` | `b7d8fd5660d5d1e6603d489610aaf0a69c79e341` | Managed Rust CI + project checks / companion auxiliary checks | Changie + `prepare_command` (`just record-size`) | `rust_coordinated`: crates.io + tag/GitHub Release |
| `tylerbutler/shelf` | `6f7bdd8d2b6d6a2d0904108fe20ad72db77fe395` | Managed Gleam CI + examples/package/SBOM project checks | Trellis (`hex`) | `trellis_hex`: single-package Hex + SBOM attestation |
| `tylerbutler/tty` | `c9546b968da1773cfa6c8578e5bef2098e0afda0` | Managed Gleam CI with separate OTP (`26`, `27`, `28`) and Node (`20`, `22`, `24`, `20.0.0`, `20.15.0`) matrices + PTY project checks | Trellis (`hex`) | `trellis_hex`: single-package Hex |
| `tylerbutler/lattice` | `095b84ed76f34f473ab5c6f61959eaff5032c872` | Managed Trellis-workspace CI (Erlang + JavaScript) + SBOM/attestation project checks | Trellis (`hex`) | `trellis_hex`: workspace dependency-ordered Hex + per-package tags + lockfile follow-up PR |
| `tylerbutler/slate` | `8352bb0533d12b8dab4ea5e3784437cd93575b1c` | Managed Gleam CI + local reusable native qualification workflow | Trellis (`hex`) | `trellis_hex`: Hex + exact-revision native qualification & original-SBOM recovery |

No existing check, artifact, or publication destination is silently removed.
Specialized companion workflows (such as auxiliary security audit or coverage
checks) may remain project-owned alongside managed CI.

## Module selection and schema compatibility

Keep `schema_version = 0`, strict `#[serde(deny_unknown_fields)]` under `[acme]`,
generated JSON Schema agreement (`schema/factory.schema.json`), and foreign root
preservation under [spec 0019](0019-namespaced-factory-config.md).

### Independent `labels` and `issue_forms` selection

Add optional tables `[acme.modules.labels]` and `[acme.modules.issue_forms]`,
each containing a single field `enabled: bool`.

- When omitted (`None`): the module is enabled if and only if
  `acme.modules.intake.enabled == true` (preserving exact legacy
  `ConfigBinding::EnabledDependency("modules.intake")` semantics and normalized
  config serialization).
- When explicitly present: `enabled = true` selects the module independently of
  `intake`; `enabled = false` disables it.
- Conflict rule: if `acme.modules.intake.enabled == true`, explicitly setting
  `labels.enabled = false` or `issue_forms.enabled = false` fails validation
  before any write because Intake depends on both modules.
- Preserve existing ownership identities `labels` (`.github/labels.yml`) and
  `issue-forms` (`.github/ISSUE_TEMPLATE/*.yml`) in `factory/managed-files.json`.

### Project metadata and language combinations

`acme.profile` (`"cli"` or `"library"`) and `acme.languages` (nonempty list of
distinct supported language identifiers from `{"rust", "gleam"}`, such as
`["rust"]`, `["gleam"]`, or `["gleam", "rust"]`) remain descriptive metadata and
default-implementation selectors. They no longer reject unrelated
language-independent modules.

### Example configuration (language-independent assets without Cargo inputs)

```toml
[acme]
schema_version = 0
repository = "example/docs-repo"
profile = "library"
languages = ["gleam"]
autonomy = "L3"
solo = true

[acme.toolchain.acme]
bootstrap = false
target_version = "0.7.0"

[acme.toolchain.gh_aw]
version = "1.4.8"

[acme.budget]
enforce_monthly = false
enforce_ai_credits = true
max_ai_credits_per_run = 5000
reason = "Per-run credit cap."

[acme.engines.intake]
engine = "copilot"
token_secret = "GH_PAT"

[acme.engines.build_cloud]
engine = "copilot"
model = "claude-sonnet-4.6"
token_secret = "GH_PAT"

[acme.engines.review]
engine = "copilot"
enabled = false
model_policy = "different-from-builder"

[acme.modules.labels]
enabled = true

[acme.modules.issue_forms]
enabled = true

[acme.modules.intake]
enabled = false
gate = "read-only"
staged = false
workflow_enabled = false
roles = ["triage"]
needs = []
provides = []

[acme.modules.spec]
enabled = true
implementation = "human"
gate = "human-merge"
needs = []
provides = ["approved-spec"]

[acme.modules.build_cloud]
enabled = false
gate = "owner-label"
staged = false
workflow_enabled = false
assignment_enabled = false
token_secret = "GH_PAT"
token_configured = false
token_verified = false
max_repositories = 1
max_pull_requests = 1
target_minutes = 15
needs = []
provides = []

[acme.modules.ci]
enabled = false
management = "existing"
gate = "required-status-check"
required_checks = ["CI"]
commands = []
step_names = []
provides = []

[acme.modules.merge]
enabled = true
implementation = "human"
gate = "required-ci-and-resolved-threads"
required_approvals = 0
require_extra_approval_for_unattributed_changes = true
auto_merge = false
needs = []
provides = []

[acme.modules.review]
enabled = false

[acme.modules.holdout]
enabled = false

[acme.modules.build_local]
enabled = false

[acme.modules.release]
enabled = false

[acme.modules.ops]
enabled = false

[acme.risk]
human_merge = ["factory/**"]
never_agent = [".github/workflows/**"]
agent_editable = ["src/**"]

[acme.bootstrap]
stage = 0
live_loop_verified = false
```

## Validation and preflight boundaries

### Global validations (always enforced)

- `schema_version == 0`, strict unknown-field rejection, safe relative paths.
- `autonomy == "L3"`, `coordinator.automatic_dispatch == false`, disabled
  deferred modules (`review`, `holdout`, `build_local`, `ops`), disabled
  `engines.review.enabled` when strict guardrails apply.
- `merge`: `implementation == "human"`, `auto_merge == false`, nonempty
  `required_checks` when enabled.
- `acme.github` repository and ruleset settings validation.
- Non-bootstrap `acme.toolchain.acme.target_version` matching `CARGO_PKG_VERSION`
  in shared render/sync planning.

### Implementation-specific preflight (only when selected and enabled)

- `labels`, `issue-forms`, `ruleset`, `intake`, `build_cloud`: require no
  `Cargo.toml` or `gleam.toml`.
- `ci` (`generated`, `rust`): Rust library preflight (`Cargo.toml` and
  `rust-toolchain.toml`) when `profile == "library"`; legacy Rust CLI behavior
  preserved when `profile == "cli"`.
- `ci` (`generated`, `gleam`): requires regular `gleam.toml` with a `[name]`
  package name.
- `ci` (`generated`, `trellis_workspace`): requires regular `gleam.toml` with a
  `[tools.trellis]` table and root mise config.
- `ci` (`existing`, enabled): requires regular `.github/workflows/ci.yml` plus
  the project manifest for each declared language (`Cargo.toml` for `"rust"`,
  `gleam.toml` for `"gleam"`). When `ci.enabled == false`, no CI preflight runs.
- `release_intent`: runs its own Changie or Trellis preflight only when enabled.
- `release`: runs preflight for its selected implementation only when enabled.

Every preflight failure aborts `render`, `init`, and `sync` before any file
write or ownership-record update.

## Ownership and safe transitions

- One owner per managed path in `factory/managed-files.json`.
- Different implementations of a module may own different path sets (for
  example, Rust generated CI owns `.github/workflows/ci.yml` and
  `.github/actions/setup-rust/action.yml`, whereas Gleam generated CI owns only
  `.github/workflows/ci.yml`).
- Switching implementations removes obsolete owned files only when their
  on-disk SHA-256 matches the recorded hash. An edited owned file blocks the
  entire sync before writes.
- Unowned authored files are never overwritten; exact-byte adoption remains the
  only adoption path.
- Switching `modules.ci.management` from `generated` to `existing` remains a
  rejected manual handoff whenever `.github/workflows/ci.yml` is recorded as
  owned by `ci`.
- `doctor --fix` remains restricted to generated Rust CLI configs without
  `release_intent` or multi-target release extensions, rejecting unsupported
  configurations before contacting GitHub.

## Acceptance criteria

1. Existing valid configs (Rust CLI, Rust library, Gleam library with existing
   CI, and `factory/factory.toml`) parse, validate, and render byte-for-byte
   identically.
2. Selecting `labels` and `issue_forms` with `intake.enabled = false` and
   `ci.enabled = false` succeeds in a directory with no `Cargo.toml` or
   `gleam.toml` (Review Focus 1).
3. Selecting `ci` (`generated`, `rust` library) or `ci` (`generated`, `gleam`)
   with missing `Cargo.toml` or `gleam.toml` fails preflight before any write
   (Review Focus 1).
4. Switching module implementations removes only unmodified obsolete owned
   files, rejects edited owned files, and never adopts mismatched authored
   files (Review Focus 5).
5. `schema/factory.schema.json` matches `FactoryConfig::from_toml` on valid and
   invalid cases.
