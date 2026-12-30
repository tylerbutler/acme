# Module-scoped composition and compatibility contract

## Schema 2 amendment

The owner-approved [#374](https://github.com/tylerbutler/acme/issues/374)
amendment at `430ed943f22c5f8ca967cb2631aa2b99f15ec58f` is defined in
[spec 0035](0035-factory-config-v1.md#schema-2-amendment).
For schema 2, native prerequisites belong to consuming implementations,
not global language/profile settings. Remove the standalone Spec module
and artificial `approved-spec` graph edges without removing issue-level
authorization checks. Build-cloud supplies the `blocked` label.
Issue forms own their optional chooser policy and output; omitted policy
produces no chooser. Validate old factory-owned chooser bytes before transfer.
Other ownership, label-conflict, native-tooling and rollout boundaries remain.
The historical schema-0/1 compatibility provisions below do not apply to
the breaking schema-2 format.

**Status: proposed for human review. Specification only; implementation requires
explicit owner authorization.**

**Resource amendment:** The owner approved the bounded amendment below and its
implementation together for [task #309](https://github.com/tylerbutler/acme/issues/309)
in an authenticated CLI conversation on 2026-12-22. Its base is
`b445ab6945f9a0dd557957340dbec7f978745e94`; this spec last changed at
`dc7d96a7b30e165fe4a47b656c809e6ee37148c9`. Human review and merge remain required.
This approval does not authorize the broader six-target rollout.

## Goal and boundary

Decouple per-module implementation selection and prerequisite preflight from
whole-project presets so Acme's implemented modules work across six target
repositories (`tylerbutler/trellis`, `tylerbutler/tiny-update-check`,
`tylerbutler/shelf`, `tylerbutler/tty`, `tylerbutler/lattice`, and
`tylerbutler/slate`) while preserving exact backward compatibility for existing
valid configurations except for the explicit resource migration below. Follow [ADR 0002](../adr/0002-modular-factory-composition.md),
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

### Module-owned labels and independent forms (approved resource amendment)

This section replaces the former independent-labels selection contract. It
supersedes only conflicting label/form packaging provisions in specs 0002,
0003, 0004, 0016 and 0023. No new automation, tool-dependency framework, dispatch
route, operational permission or target onboarding is included.

Module manifests can declare self-contained definitions:

```toml
[[labels]]
name = "needs-spec"
color = "D4C5F9"
description = "Needs an explicit spec and acceptance scenarios"
```

Definitions have exactly these fields. Names contain 1 to 50 characters, no
leading/trailing whitespace and no control characters. Colors contain six
hexadecimal digits. Descriptions are nonblank, at most 100 characters, and
contain no control characters. Parse and validate built-in declarations even
when their modules are disabled. Combine only selected modules' effective
requirements:

| Consumer | Declared labels |
| --- | --- |
| Intake | `needs-spec`, `bug`, `idea` |
| Issue forms | `tracking`, `task`, `needs-spec`, `bug`, `idea` |
| Human Spec | `needs-spec`, `ready-for-agent`, `blocked` |
| Build-cloud | `ready-for-agent`, `needs-spec`, `task`, `tracking`, `in-progress` |
| Human merge | `needs-human-review` |
| Issue management | `tracking`, `task`, `needs-spec`, `bug`, `idea`, `blocked` |
| Spec handoff | `task`, `blocked` |
| Cargo-dist release integration | Configured `release_label`, with the module's release-label metadata |

Human-stage declarations express existing lifecycle requirements. They do not
add selectable modules or authorize actors to apply labels. The release
integration instantiates its configured label before generic composition;
the compositor has no release-specific output branch.

Identical definitions coalesce. Conflicting metadata or case-insensitive name
collisions with different spelling fail before writes and identify both
contributing modules. Sort modules and label names deterministically, independent
of catalog order. Removing one consumer retains shared labels until the last
consumer leaves.

There is no selectable `labels` module or `labels` capability.
`[acme.modules.labels]` fails with migration guidance. Approved configs must
remove that table and remove label/form resource dependencies from Intake's
`needs`. Intake has no mandatory form dependency. Issue management retains its
`approved-spec` dependency but no `labels` dependency. These changes do not
change workflow triggers, actor controls, permissions, safe outputs or paid-run
gates.

`[acme.modules.issue_forms]` has one required boolean, `enabled`. Explicit
`true` selects the four existing forms independently of Intake; omission or
`false` disables them. Their contents and single `issue-forms` ownership remain
unchanged. Validate each static form-label reference against the composed label
inventory before writes.

Optional `[acme.github.issue_forms]` has one required boolean,
`blank_issues_enabled`. It controls `.github/ISSUE_TEMPLATE/config.yml`
independently of form selection and Intake. Omission emits no chooser file.
Both boolean values are supported; there is no implicit policy.

One nonselectable `factory` owner emits `.github/labels.yml` when the aggregate
is nonempty and emits the chooser when its policy is configured. The label
fixture uses deterministic JSON-compatible YAML. Local and remote doctor checks
and supported repair planning use the same effective inventory as rendering.
An empty inventory makes no label API request. Policy-only `acme.github`
configuration does not opt into configurable repository/ruleset checks or
expand remote repair scope. No command automatically deletes live GitHub labels.

The approved Acme config explicitly enables forms and disables blank issues,
preserving its existing form experience. Form bodies and label meanings stay
unchanged; label ordering/formatting and ownership metadata intentionally change.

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

[acme.modules.issue_forms]
enabled = true

[acme.github.issue_forms]
blank_issues_enabled = false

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

- Factory label/chooser resources, `issue-forms`, `ruleset`, `intake`, `build_cloud`: require no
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
- Accept only these former owner/path pairs for factory-resource upgrades:
  `labels` with `.github/labels.yml`, and `issue-forms` with
  `.github/ISSUE_TEMPLATE/config.yml`. Do not permit arbitrary owner transfers.
  Existing recorded hashes remain mandatory before updates/removals, including
  migration. Check mode reports metadata drift without writing. Preserve
  format-1/format-2 records, symlink/regular-file checks and record-last behavior.
  Do not rewrite the live record as part of this implementation or bypass
  exact-byte adoption. Live adoption still requires separate owner approval.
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

1. Migrated configs (Rust CLI, Rust library, Gleam library with existing CI,
   and `factory/factory.toml`) preserve all unrelated rendered bytes. Reject
   retired label selection with guidance; omitted forms are disabled.
2. Selecting `issue_forms` with `intake.enabled = false` and
   `ci.enabled = false` succeeds in a directory with no `Cargo.toml` or
   `gleam.toml`. Intake source planning succeeds without forms. Chooser policy
   works without either, and form-label references resolve.
3. Selecting `ci` (`generated`, `rust` library) or `ci` (`generated`, `gleam`)
   with missing `Cargo.toml` or `gleam.toml` fails preflight before any write
   (Review Focus 1).
4. Switching module implementations removes only unmodified obsolete owned
   files, rejects edited owned files, and never adopts mismatched authored
   files (Review Focus 5).
5. `schema/factory.schema.json` matches `FactoryConfig::from_toml` on valid and
   invalid cases.
6. Matching label definitions coalesce in deterministic order; malformed,
   conflicting and case-colliding definitions fail before writes. Configured
   release labels cannot overwrite another module's metadata. Shared labels
   survive removal of one consumer.
7. Both legacy resource-owner upgrades require matching hashes; edited files
   and invalid owners block writes. Repeated sync is clean, check mode writes
   nothing, and chooser removal preserves forms and unrelated files.
8. Local/remote doctor and repair tests use the rendered inventory with fake
   GitHub only. Run focused manifest, config/schema, portability, render,
   agent-source, sync and doctor tests plus `just check`. Recompile with pinned
   gh-aw only if authored workflow bytes change. Do not perform live adoption,
   repairs, activation, remote label deletion or paid acceptance tests.
