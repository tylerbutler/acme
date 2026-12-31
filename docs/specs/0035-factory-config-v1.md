# Factory configuration: module-local settings

**Status: schema 2 is implemented in [#376](https://github.com/tylerbutler/acme/pull/376)
and replaces schema 1.**

## Schema 2 amendment

Implementation issue: https://github.com/tylerbutler/acme/issues/374

The owner approved this concrete amendment and its bounded implementation for
[#374](https://github.com/tylerbutler/acme/issues/374) in a direct CLI
plan-approval interaction, against default-branch revision
`430ed943f22c5f8ca967cb2631aa2b99f15ec58f`. This section supersedes conflicting
v1 provisions below and in specs 0027, 0033, 0034, 0006, 0026 and 0020.
Unchanged contracts and historical evidence remain valid. This does not
authorize release publication, target adoption, remote changes or activation.

### Document and selection

Require `acme.schema_version = 2`, `acme.repository`, `acme.modules` and a
concrete root `acme.version`. Check the namespace version before decoding
owned fields. Reject schema 0/1 with manual-migration guidance; there is no
compatibility reader or automated migration. Preserve foreign root settings,
strict unknown-field rejection, normalized serialization and raw-document
Draft 7 schema agreement. Before applicable writes, require the version pin
to match the running binary.

Remove global `profile`, `languages`, `autonomy`, `solo`, `toolchain`, `budget`,
`risk` and `bootstrap`, including the toolchain bootstrap escape hatch.
Human review, human merge and repository safety instructions remain
invariants, not configurable alternatives. Historical bootstrap evidence
stays in documentation.

Remove `spec`, `review`, `holdout`, `build_local` and `ops` from the public
module model and schema. Preserve omission/minimal-disabled selection and
local validation of complete retained configurations. Disabled modules have
no active providers, external prerequisites or new outputs.
The optional coordinator configuration is unchanged. Dispatch under specs
0010/0011 is retired.

### Native prerequisites and tool management

Validate native project inputs only for their consuming modules. A Rust
package may have both supported library and binary targets without an
exclusive global classification. Do not infer publication from a library
target. Preserve unrelated bounded-support, native publisher and manual
CI-handoff restrictions.

Add optional `modules.toolchain`, with `enabled` and
`implementation = "mise"` and no implementation-specific options table.
Selected manifests define exact tool requirements. Resolve equal versions
once and reject conflicts with the tool and requesting modules identified.
Mise management owns supported Changie, Trellis and cargo-dist native pins;
it does not install tools or provision a GitHub CLI extension.
Generated Rust CI reads the approved native `rust-toolchain.toml` pin.
Keep MSRV as a CI test input, not a new primary Rust setting.

With enabled Mise management, require at most one safe regular root
`mise.toml` or `.mise.toml`. If neither exists and supported pins are needed,
create `mise.toml` containing only those pins. Preserve unrelated bytes,
comments, table-form tool options and an existing qualified Trellis alias.
Reject unsafe/ambiguous files, duplicate aliases and conflicting claims
before writes.

When management is omitted or disabled, do not edit native pin files, except
to remove the guidance comments of pins that Acme no longer manages.
Validate a requirement only if a generated workflow or command reads that pin
from the project's mise config ([#463](https://github.com/tylerbutler/acme/issues/463)).
Verify formerly owned pins against their records, then remove only
their records and guidance comments. Leave the pins, authored comments and all
other bytes unchanged. Changed or
missing owned pins block automatic relinquishment. Transfer valid legacy
release-module Mise claims to toolchain ownership without deleting or
reinserting their assignments.
Release retains native publication-setting ownership. Ordinary obsolete-key
handling for enabled management remains bounded to verified owned keys.

### Agents and module graph

Use one engine-settings type for Intake and Build-cloud: Copilot provider,
inference secret name, a required positive `u32` `max_ai_credits_per_run`,
and independent optional controller/detection models. Values may differ
between modules. Preserve literal model and secret-name checks. Remove
budget enforcement flags and explanatory reason; infer no spending allowance.

Intake keeps role restrictions and declared safe outputs. Build-cloud keeps
module-level `builder_model`, assignment secret, owner/triggering-owner,
ready-label and per-issue eligibility checks. Remove staging, duplicate
workflow/assignment enablement, token-status metadata, fixed repository/PR
limit inputs and instructional timing input. Keep one repository, one
draft PR, bounded tasks and read-only agent permissions internally.
Remove both Acme variable gates from new bundled sources and doctor checks,
not from installed assets or remote settings.

Remove artificial `approved-spec` capability requirements from Build-cloud
and issue management. Preserve actual scope, authorization, spec evidence
and prerequisite checks. Build-cloud declares `blocked`; shared labels
still coalesce and conflicting definitions fail.

### CI, forms and merge

Generated CI accepts ordered `steps = [{ name = "...", command = "..." }]`
instead of parallel arrays. Its implementation declares the standard `CI`
context and established integration binding; no configurable generated
required-check list remains. Preserve meaningful implementation-local test
options, project checks and reusable workflows.

Existing CI declares its ordered `checks` once, with existing string/object
context and integration validation. It has no generated steps, implementation
options or empty-array placeholders. Do not infer authored job names.
Merge, rulesets and doctor consume the same declared contexts.
Remove Merge's `auto_merge` field; human merge remains mandatory.
Keep approval-count and extra-approval inputs.

Move `blank_issues_enabled` under `modules.issue_forms`. Enabled forms with
omitted policy produce no chooser file. Disabled/omitted forms produce
neither forms nor chooser. The chooser belongs to issue forms; migrate the
known old factory-owned path only after validating recorded bytes.

### Native releases

Changie release intent has no `.changie` table. Remove Acme version-file,
lock-refresh, prepare-command, missing-hint and version-source inputs.
Project-owned `.changie.yaml` replacements drive native batching/merging.
Keep `pr_title_template` at module level for Changie, with its existing
default and literal `{version}` validation. Trellis titles remain solely in
native `tools.trellis.release.title_format`; reject an explicit Acme title
override for that implementation. Preserve meaningful Trellis options.

Required Cargo.lock consistency is fixed validated preparation, not a
configurable hook. Native replacements never authorize unrelated Cargo
settings/dependencies, publisher files or ownership-record changes.
Preserve trusted Git/config inputs and version-only protected-diff checks.

Cargo-dist release selection needs no empty backend table,
`automatic_handoff_enabled` or configurable `release_label`.
Use the fixed shared `release` label and validated human-merged-release-PR
handoff. Keep authenticated current-revision checks, native publisher
ownership, external snapshots and all publishing prerequisites.
Other meaningful release variants retain their contracts.
Disabling Acme integration neither disables native publishing nor cancels runs.

### Bounded delivery and acceptance

Implement the public model, generated schema, directly dependent CLI and
Python consumers, bundled assets and development fixtures together.
Tests must cover strict schema parity, independent module/native input
selection, optional safe Mise ownership, native protected-release behavior
and current-revision compiled agent evidence. Run `just check`.
Unavailable compiler/runtime evidence is unverified, not an inferred pass.

Do not modify this repository's installed factory to match unreleased
sources. After publication, separately approve and perform a released-version
upgrade. This amendment excludes package.json management, new presets,
arbitrary hooks/tool installation, dispatch, paid/live tests and target rollout.

## Historical schema 1 proposal

**Historical contract for [#257](https://github.com/tylerbutler/acme/issues/257),
implemented in [#354](https://github.com/tylerbutler/acme/pull/354).** Schema 2 replaced it.
The current reader rejects schema versions 0 and 1.

## Goal

A project can select existing CI, human merge and release intent without
inventing agent credentials, models, a credit budget or a compiler version.
To understand an enabled module, read its table for project choices and its
bundled manifest for fixed requirements. No project can override a built-in
gate or declare a capability that the factory does not supply.

This follows [ADR 0002](../adr/0002-modular-factory-composition.md). It changes
the input contract, not the set of supported projects, authorizations or
workflows. See the [manual migration guide](../adoption.md#proposed-migration-from-schema-0-to-1).

## Document and module selection

Require integer `acme.schema_version = 1`. Parse the whole TOML document,
select the exact `acme` table and check its version **before** decoding
version-specific fields. For version 0, identify `acme.schema_version` and
direct the reader to the manual migration guide. Do not try another reader.
Reject mixed layouts even when the values agree. Preserve foreign root keys,
including `engines`, `modules` and `schema_version`, without interpreting them
or copying them into diagnostics.

Keep `repository`, `profile`, `languages`, `autonomy`, `solo`, `toolchain`,
`risk` and `modules` required under `acme`. Keep `coordinator`, `github`,
`settings` and bootstrap history optional. Preserve their existing meanings
except where specified below. No global `engines` table, shared agent
defaults, inheritance or project-supplied manifest fields.

| Module declaration | Meaning |
| --- | --- |
| Omitted | Off. No module inputs, providers, tool requirements, secret checks or new outputs. |
| Only `enabled = false` | Same selection as omission. No implementation or engine needed. |
| `enabled = false` with other fields | Retain a complete configuration. Check local types, values and variant rules, not external prerequisites. Never use it as an active provider. |
| `enabled = true` | Require the complete selected configuration and validate its dependencies, including when staged or remotely disabled. |

Every present module requires a boolean `enabled`. Reject empty module tables,
partial retained configurations and unknown fields at every owned level.
Retained workflow flags never override `enabled = false`. As in v0,
`init` requires workflow and assignment flags off even in retained settings.
`review`, `holdout`, `build_local` and `ops` cannot be enabled. Review alone
may retain `[acme.modules.review.engine]` with both `provider = "copilot"`
and `model_policy = "different-from-builder"`; there is no engine switch.
Omitting this table does not relax model separation or enable review.

The public Rust model, serialized settings and generated Draft 7 schema use
these same names and variants. No translation back to a v0 runtime model.
Represent absence by omission, not a TOML null or a fabricated enabled
configuration. Preserve a retained configuration when serializing. Bind
compiled inputs to the typed v1 settings, not the source path, wrapper,
comments or foreign data.

## Shared requirements

| Input | Consumer and rule |
| --- | --- |
| `[acme.toolchain.acme]` | All projects. Require `bootstrap` and `version`. Outside bootstrap, the concrete binary version must match before writes. `init` still forbids bootstrap. `[acme.bootstrap]` is unrelated history. |
| `[acme.risk]` | All projects, including non-agent changes to managed files. Preserve all five fields and human-merge and never-agent boundaries. This does not implement path-author enforcement. |
| `[acme.budget]` | Required if Intake or Build-cloud is enabled, including staged workflows. Otherwise optional. A present table must be complete. For active consumers require `enforce_monthly = false`, `enforce_ai_credits = true`, a positive `max_ai_credits_per_run` and `reason`. Preserve each project's approved limit. No implicit allowance or new spending authority. |
| `gh-aw` | Each consuming agent manifest declares `gh-aw = "=1.4.8"` under `[dependencies]`. No factory field. With Mise toolchain management enabled, Acme manages the pin `tools."github:github/gh-aw"` with `bin = "gh-aw"`. Issue management declares this compiler, but has fixed credit limits and no `[acme.budget]` requirement ([spec 0023](0023-scheduled-issue-management.md#amendment-run-the-assessment-with-gh-aw)). Release intent consumes neither. |
| Release tools and App credentials | Selected release integrations retain their manifest pins, trusted-base and native-file checks, and credential-name requirements even with no agents. No inference token substitutes for an App credential. |

### Example A: no agents

This is a complete proposed document for an existing Rust CLI. `1.2.3`
illustrates a matching future binary, not a claim that a release exists.
Assume a supported checkout with authored CI, Changie inputs and a root mise
file. Omitted release App names default to `RELEASE_APP_ID` and
`RELEASE_APP_PRIVATE_KEY`; the workflow still needs those credentials.

```toml
[acme]
schema_version = 1
repository = "owner/project"
profile = "cli"
languages = ["rust"]
autonomy = "L3"
solo = true

[acme.toolchain.acme]
bootstrap = false
version = "1.2.3"

[acme.risk]
default = "human-merge"
auto_merge = []
human_merge = ["**"]
never_agent = ["**/.env", "secrets/**", "credentials/**", "scenarios/private/**"]
path_gate_enforced = false

[acme.modules.ci]
enabled = true
management = "existing"
required_checks = ["CI"]
commands = []
step_names = []

[acme.modules.merge]
enabled = true
required_approvals = 0
require_extra_approval_for_unattributed_changes = false
auto_merge = false

[acme.modules.release_intent]
enabled = true
implementation = "changie"

[acme.modules.release_intent.changie]
version_files = ["Cargo.toml:package.version"]
```

Adding `[acme.modules.intake]` with only `enabled = false` leaves the
selected inventory unchanged. Disabling a previously installed module still
requires the ownership transition below.

## Agent inputs

Use `.engine` for the engine settings proposed as `.agent` in #257. This
keeps workflow controls on the module and avoids two names for the same
table. Require `provider = "copilot"` and `inference_token_secret` for
each configured engine. Only Build-cloud has an assigned builder; it also
requires `engine.builder_model` and the module's `assignment_token_secret`.
The two secret names can be equal or different. Do not infer either one
from the other.

`controller_model` and `detection_model` are independent optional engine
fields. Omission leaves the corresponding compiler default untouched.
Never use `builder_model` as a fallback. Each supplied model must match
`^[A-Za-z0-9][A-Za-z0-9._-]{0,127}$`. Agent secret names are 1 to 255 ASCII
letters, digits or underscores; no leading digit or case-insensitive
`GITHUB_` prefix. Check names only, never values.

### Example B: Intake alone

Add the following to A. Use this same budget once for B, C or both.
All workflow controls below are required, not default-on switches.
Intake requires 1 to 50 roles drawn from `admin`, `maintainer`, `maintain`,
`write`, `triage` and `read`. It does not require issue forms.

```toml
[acme.budget]
enforce_monthly = false
enforce_ai_credits = true
max_ai_credits_per_run = 5000
reason = "Approved limit per main agent run"

[acme.modules.intake]
enabled = true
staged = true
workflow_enabled = false
roles = ["admin"]

[acme.modules.intake.engine]
provider = "copilot"
inference_token_secret = "INTAKE_INFERENCE"
```

### Example C: Build-cloud without Intake

Add the budget from B and these tables to A. Human Spec supplies
`approved-spec`; the existing CI in A supplies `ci`. No Intake or implied
triage step is required. Keep the one-repository, one-draft-PR limits and
the 1 to 59 minute instructional target. The token status booleans remain
required metadata, not evidence of permission.

```toml
[acme.modules.spec]
enabled = true

[acme.modules.build_cloud]
enabled = true
staged = true
workflow_enabled = false
assignment_enabled = false
assignment_token_secret = "BUILDER_ASSIGNMENT"
token_configured = false
token_verified = false
max_repositories = 1
max_pull_requests = 1
target_minutes = 59

[acme.modules.build_cloud.engine]
provider = "copilot"
inference_token_secret = "BUILD_INFERENCE"
builder_model = "gpt-6.1-sol"
```

### Selection is not activation

1. **Plan and compile:** Validate all selected inputs, budgets, manifests,
   project prerequisites and authored assets even with workflow flags off.
   Compile explicitly and offline. No secret access, paid inference or
   execution of repository commands. Require reviewed compiled inputs for
   full render and sync of selected agents. Never reuse a v0 record.
2. **Stage:** Preserve the configured safe-output staging flag. Intake's
   source gate follows `workflow_enabled`; Build-cloud requires both
   `workflow_enabled` and `assignment_enabled`. Doctor checks the selected
   sources, workflow state, variables and secret names even for staged
   modules. Staged runs can still use paid inference.
3. **Activate:** No command here enables workflows, sets variables, assigns a
   builder or provisions credentials. Preserve owner approval, event gates,
   variable gates, human merge and separate operational consent. A present
   secret name does not prove its scope or successful assignment.

## Manifest resolution

Use the same selected manifests for normal and agent planning, not a second
set of project declarations. Reject `gate`, `needs`, `provides` and tool
dependency declarations in project module tables. Keep built-in gate
identifiers and capability names unchanged. Spec and Merge are fixed human
stages, not selectable implementations.

| Consumer | Required capabilities | Provides |
| --- | --- | --- |
| Intake | None | `triaged-issue` |
| Human Spec | None | `approved-spec` |
| Build-cloud | `approved-spec`, `ci` | `draft-pr` |
| CI, generated or existing | None | `ci` |
| Human Merge | `ci`, `ruleset` | `merged-pr` |
| Issue management | `approved-spec` | `issue-management` |

Move Merge's implicit requirements into its manifest. Keep current ruleset
selection and other manifest requirements. Every needed capability must
have one enabled provider. Reject missing providers, ambiguous providers and
cycles before writes. Use deterministic dependency order. Declarations do
not prove that an external check ran or a person approved a change.

Resolve equal exact tool versions once. Reject a missing required pin or
conflict with the tool and requesting modules named. Derive the compiler
check, `--action-tag`, action-cache lookup and review record from the same
version, adding `v` for gh-aw's tag spelling. Retain the reviewed action SHA
and options; reject unqualified combinations. Never resolve a moving tag.
With no agents, normal commands need no compiler. Explicit `compile` of an
empty selection retains the empty review contract: use the common compiler
version from both bundled agent manifests, fail if they disagree, do not
compile a workflow, and reject stale nonempty inputs. This explicit
operation does not select a module or create a project tool claim.

## CI, GitHub and releases

- Keep `modules.ci.management` defaulting to `generated`. Configured generated
  CI requires explicit `implementation = "rust"`, `"gleam"` or
  `"trellis_workspace"` and exactly one check. Only its matching options
  table is allowed; omit it if no options are needed. Put optional `msrv`
  in `.rust`; put `erlang_versions`
  and `node_versions` in `.gleam` or `.trellis_workspace`. These are test
  requirements, not a choice of primary development toolchain. Keep
  `commands`, `step_names`, `project_checks` and `workflows` on CI.
  Existing CI needs nonempty checks and empty `commands` and `step_names`,
  with no implementation, generated options, project checks or workflows.
  It owns no CI workflow or setup action.
- `modules.ci.required_checks` alone defines ordered check identities.
  `"CI"` binds to GitHub integration `15368`; `{ context = "lint" }` accepts
  any integration; `{ context = "test", integration_id = 42 }` binds to 42.
  Allow mixed forms. Preserve case and order. Reject duplicate contexts
  across both forms, empty names, edge whitespace, controls and IDs outside
  `1..9223372036854775807`. Use the same contexts for jobs, rulesets and
  doctor. Reject `github.ruleset.required_status_checks`.
- Keep repository settings and remaining ruleset policy under `github`.
  `github.issue_forms.blank_issues_enabled` controls the chooser independently
  of `modules.issue_forms.enabled`. GitHub auto-merge availability does not
  grant merge permission.
- Configured `modules.release` requires exactly one implementation and its
  same-named table. Use `cargo_dist` or `rust_coordinated`.
  [Spec 0032](0032-trellis-release-execution.md) adds `trellis`, without a table.
  Only `.cargo_dist` takes required `release_label` and optional
  `automatic_handoff_enabled` (false by default). Keep cargo-dist's project
  files external. In `.rust_coordinated`, require `binary` and nonempty
  `include` only with `cargo_dist = "generated"`; otherwise forbid both.
  Keep the existing default targets internally. No top-level packaging
  fields, `targets`, `dist_config` or `publication_enabled`. Preserve
  profile, publication, secret, workflow and bypass restrictions.
- Configured `modules.release_intent` keeps its common fields and exactly
  the selected `.changie` table. Keep tool pins in manifests
  and native settings in their existing ownership model. Snake case applies
  to Acme implementation names, not the external `cargo-dist` command,
  manifest keys, workflow identifiers, or GitHub values.

## Acceptance and migration boundary

These are requirements for future implementation, not observed v1 results.
Use clean supported projects, matching binaries and reviewed inputs. Check
each command independently; `init` targets an unconfigured project.

| Input | Rust and raw-document JSON Schema | `init` | `render` and `sync --check` | Read-only `doctor` |
| --- | --- | --- | --- | --- |
| A, omitted or minimal disabled agents | Accept | Prepare local non-agent assets after project checks | No agent assets, compiler or review directory; check detects drift without writes | No agent metadata or secret checks; report authored CI execution `UNVERIFIED`; keep release checks |
| B, C or both | Accept | Reject enabled agents, even staged | Require fresh review inputs for exactly the selected workflows; check never writes | Check selected workflows and corresponding credential roles only |
| Missing budget for B, missing C assignment name, competing variants, legacy or unknown fields, enabled deferred module | Reject | Fail | Fail before writes | Fail locally before remote checks |
| Missing provider, conflicting pins or stale compiled evidence | Structural acceptance is not proof of readiness | Reject unsupported selection or failed prerequisites | Fail at applicable planning or review boundary before writes | Report the applicable failed check; never repair |

Keep Rust and schema aligned on local shape, types, enums, conditional
requirements and representable ranges. Rust additionally checks cross-form
context uniqueness, graph and project semantics. Name the full offending
path and remedy, for example:
`acme.modules.build_cloud.assignment_token_secret is required; set the assignment secret name, not the inference setting`.
Do not include source excerpts or secret values.

Compare v0 and manually migrated v1 fixtures for equivalent selected outputs
and checks. Account explicitly for changed helper readers, pins and review
records. Retain the previous behavior of unchanged workflow logic. Disabling
one module removes only its recorded, unmodified outputs after review;
preserve shared resources still needed elsewhere. Conflicts block writes.
Keep native settings and external snapshot rules, including manual CI
handoff. Disabling a local module does not turn off remote automation.

### Changes to earlier contracts

| Prior contract | V1 change; other requirements remain |
| --- | --- |
| [0002](0002-m1-config-contract.md), [0019](0019-namespaced-factory-config.md) | Replace version, required stubs, global engines and field layout. Keep the namespace, strict parsing and generated schema. |
| [0004](0004-m3-render-sync-contract.md), [0005](0005-m4-init-template-contract.md), [0006](0006-m5-agent-modules-contract.md) | Rename the binary pin, move engine fields and compiler requirements, and rebind review inputs. Preserve ownership, init restrictions and offline compilation. |
| [0023](0023-scheduled-issue-management.md), [0025](0025-configurable-repo-and-ruleset-settings.md), [0027](0027-module-scoped-composition.md), [0028](0028-managed-ci-implementations.md) | Apply uniform selection, manifest-only edges, one status list and implementation-local CI options. Keep independent resource selection. |
| [0020](0020-github-release-execution.md), [0026](0026-release-intent-module.md), [0029](0029-multi-target-release-execution.md), [0032](0032-trellis-release-execution.md) | Nest release fields and update bundled readers. No change to publisher ownership or activation. |
| [0033](0033-managed-config-settings.md), [0034](0034-exact-tool-dependencies.md) | Preserve project claims and exact release pins. Add a compiler requirement and its managed mise pin, not a command to install gh-aw. |

### Delivery boundaries

1. Qualify the shared graph and exact compiler resolution with selected,
   absent and conflicting consumers. Do not ship a partially migrated format.
2. Cut over the Rust model, schema, CLI consumers, bundled Python readers,
   fixtures and current guidance together. Verify the matrix above, including
   v0 diagnostics and repeated clean sync. Keep the installed factory check
   using its pinned release independently of development fixtures.
3. Only after publication and separate owner approval, migrate this
   repository in a released-version upgrade. Review custom edges first.
   Do not hotfix installed assets, ownership hashes or generated locks.

No automated migration, plugin system, primary Rust toolchain selection,
new presets, dispatch changes, live testing or remote operations are part
of this contract.
