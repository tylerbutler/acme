# Namespaced factory configuration

**Status: owner-reviewed policy for [#166](https://github.com/tylerbutler/acme/issues/166),
recorded on 2026-12-14 in [#172](https://github.com/tylerbutler/acme/pull/172).
Documentation only, not implementation approval.**

## Goal and basis

Let acme and other tools share `factory/factory.toml` without treating another
tool's settings as acme inputs. Keep acme's typed validation and deterministic
output. The filename, default path and existing `--config PATH` options stay
unchanged.

Follow the [M1 config contract](0002-m1-config-contract.md),
[M3 ownership rules](0004-m3-render-sync-contract.md),
[M4 init contract](0005-m4-init-template-contract.md),
[M5 compiled-input contract](0006-m5-agent-modules-contract.md) and
[ADR 0002](../adr/0002-modular-factory-composition.md). Preserve implemented
[Rust-library support](0014-rust-library-preset.md), including #164, and the
separate [existing-Rust-CLI contract](0018-existing-rust-cli-compatibility.md)
merged in #168. Namespacing grants no additional preset support or file ownership.

### Confirmed requirements and owner decisions

Issue #166 requires a dedicated acme namespace, strict validation inside it,
preservation of unrelated settings, consistent readers/schema/examples/docs and
unchanged generated assets for equivalent settings. It requires a reviewed
compatibility, version and mixed-format policy before implementation.

The owner clarified that backward compatibility is not required. Require the
namespaced layout; do not retain a legacy reader, compatibility mode or
deprecation period. During the #172 walkthrough, the owner confirmed each
remaining policy:

| Decision | Owner-approved policy | Tradeoff |
| --- | --- | --- |
| Namespace and version | Use `[acme]`; retain `schema_version = 0` inside it | Keep the existing logical config version; require a supporting binary for the breaking layout change. A version bump would signal the break but would also change the normalized config and compiled hash. |
| Root settings beside `[acme]` | Treat all root entries except `acme` as foreign, including old acme field names | Avoids reserving common names such as `modules` and `toolchain`. Leftover root settings have no acme effect; never merge them into the namespace. |
| Preservation | Keep existing commands byte-preserving; require lossless foreign-content edits if a future approved writer changes the shared document | Protects settings and authored text. Reconstructing the file from typed acme config cannot satisfy this rule. This spec adds no writer. |
| Compiled binding | Hash the normalized typed acme config, excluding the document wrapper and foreign settings | Keeps foreign-only edits from invalidating review inputs. Hashing the whole file would bind unrelated tools and formatting to agent compilation. |

These decisions settle the policy table. The contract below records them;
merging this spec does not approve a build.

## Document format

The canonical layout places the existing config under the exact,
case-sensitive top-level table `acme`. Prefix existing table paths with `acme.`;
move existing root fields into `[acme]`. Do not rename their values or apply
preset defaults as part of this move.

Before, as excerpts from a complete legacy config:

```toml
schema_version = 0
repository = "owner/repo"
profile = "cli"
languages = ["rust"]

[modules.ci]
enabled = true
management = "generated"
```

After, as excerpts from the equivalent shared document:

```toml
[acme]
schema_version = 0
repository = "owner/repo"
profile = "cli"
languages = ["rust"]

[acme.modules.ci]
enabled = true
management = "generated"

[another_tool]
enabled = true
```

Neither excerpt is a complete valid config. All currently required fields,
module sections and disabled stubs remain required. For example,
`[toolchain.acme]` becomes `[acme.toolchain.acme]`, not `[acme.toolchain]`.
Other mappings include `[budget]` to `[acme.budget]`, `[engines.intake]` to
`[acme.engines.intake]`, `[risk]` to `[acme.risk]` and `[bootstrap]` to
`[acme.bootstrap]`. Optional `[coordinator]` becomes `[acme.coordinator]`.

Valid TOML dotted keys and inline tables may express the same structure;
literal header spelling is not the discriminator. An implicit `acme` table
created by `[acme.modules.ci]` still selects the namespaced layout and fails if
required fields are missing. `Acme` is a foreign name, not an alias.

### Parsing and errors

Parse the complete UTF-8 TOML document before reading `acme`. Malformed TOML,
including invalid syntax in a foreign table and duplicate key/table definitions,
fails before command effects. Ignoring foreign settings does not permit invalid
TOML.

| Parsed document | Result |
| --- | --- |
| `acme` exists and is a table | Validate that table as acme config; ignore other root entries |
| `acme` exists but is a scalar or array, including an array of tables | Reject the invalid namespace type |
| `acme` is absent, including an otherwise valid old root config | Reject missing acme configuration with guidance to move approved settings under `[acme]` |

An empty `[acme]`, unsupported acme version or invalid nested field fails.
Do not retry root-level parsing, infer an empty factory or fill missing settings
from the root.

Accept foreign root scalars, arrays and tables, including
unknown nested keys, arrays of tables and TOML dates/times. Do not validate
their tool-specific types or infer capabilities from them. Reserve only the
exact key `acme`; another tool may use root keys such as `modules`, `repository`
or `schema_version`.

This also defines apparently mixed documents: with a complete valid `[acme]`,
old-looking root settings have no acme meaning, even if they conflict with the
namespaced values. For example, root `repository = "other/project"` does not
override `acme.repository`. A partial `[acme]` alongside a complete old root
config fails for the missing namespaced fields. Acme cannot distinguish
leftover legacy settings from another tool's settings and must not delete,
adopt or diagnose their contents as acme configuration.

Keep unknown-field rejection at **each** acme-owned level. For example,
`acme.repositroy`, `acme.modules.ci.enabeld`, unknown module sections and extra
keys in disabled stubs fail. Missing required values and wrong types fail;
foreign settings cannot supply missing acme fields. Preserve defaults such as
omitted coordinator limits and omitted CI management meaning `generated`.
Preserve disabled-module checks and supported model-identifier rules.

Report the offending field or type with useful context. Diagnostics identify
document paths such as `acme.modules.ci.management`. A missing-namespace error
provides migration guidance without classifying foreign keys as legacy config.
Do not echo the full document or foreign values into diagnostics.

### Version and schema contract

Require integer `acme.schema_version = 0`. Omission, wrong types, negative values
and unsupported versions fail. No document-wide version, inferred version,
fallback or version field for another tool controls acme validation. A root
`schema_version` has no acme effect and cannot supply the required nested field.
Keep acme's concrete binary pin distinct from its config schema version.

Generate `schema/factory.schema.json` from the same config definitions and
namespace rules as the Rust reader. The schema describes the **whole document**:

- Require an object-valued `acme` and apply the strict acme schema inside it.
- Permit additional foreign root properties without acme constraints.
- Do not include an alternative root-level config schema.

Keep the declared JSON Schema dialect and deterministic freshness checks.
Validate raw parsed documents, not a filtered acme object that hides a missing
or wrongly typed namespace. The TOML-to-JSON test representation is for
validation only, not a round-trip storage or rewrite format. Foreign TOML
dates/times must not make an otherwise valid shared document fail.

Rust/schema agreement covers the namespace, required fields, types, unknown
fields, versions and existing schema-expressed constraints. Preserve the
distinction between typed loading, runtime semantic guards and preset/command
validation.
This work does not promise that JSON Schema proves project prerequisites or
every command-specific policy.

## Breaking change, migration and preservation

Drop root-level config support in the implementing binary. Do not add a
compatibility flag, legacy parser, automatic fallback or deprecation period.
Update the approved fixture, tests and current config guidance to use the
namespaced layout together with the reader/schema change. Historical root
examples can remain as history or labelled before-migration examples; they
are not supported input examples.

Migration is an explicit human-reviewed edit, not a side effect of `doctor`,
`init`, `render`, `sync` or `compile`:

1. Use a binary that supports this contract and review the approved legacy
   config. Retain the original for comparison.
2. Move the complete acme-owned root config under `acme`, preserving values,
   optional-field omission, list order and disabled modules. Prefix nested
   headers or dotted paths; do not use a textual header replacement that
   misses inline tables or changes string values.
3. Keep unrelated namespaces outside `acme`. Review their full content and
   the complete diff; adding a namespace does not transfer their ownership.
4. Confirm equal normalized acme settings and generated assets in an isolated
   preview. When agent modules require compiled inputs, follow the binding
   rules below. Apply normal version-pin and ownership-conflict checks.

This spec adds no migration command, script, flag, automatic upgrade or generic
configuration editor. A supporting release and target adoption require separate
approval; the spec selects no release version, including 0.7.0. Older binaries
reject namespaced documents as unknown/missing fields; the new binary rejects
old root configs. Do not advertise cross-version input compatibility or alter
approved live pins merely to migrate layout.

### Existing command writes

`FactoryConfig` represents normalized acme settings, not the shared document.
Serializing it alone cannot preserve or reconstruct foreign content.

- Loading and planning leave the source file byte-for-byte unchanged.
  `render`, `sync` (including `--check`), `compile` and read-only `doctor` do
  not rewrite it. Explicit `doctor --fix` retains its existing remote-repair
  boundary; it is not config migration.
- `init --config PATH` validates the acme settings but retains the complete
  approved source bytes, including foreign settings and comments. If the
  destination config is absent, copy those exact bytes as today. If present,
  require identical complete bytes; otherwise reject before writes. Do not
  merge into a destination containing only another tool's settings, or accept
  equal acme settings as permission to overwrite different foreign content.
  The user must prepare one reviewed shared document first.
- Keep configured-project rejection, safe paths, regular-file checks, staged
  replacements and the documented partial-I/O/concurrent-writer limits.
  Namespacing adds no transaction or rollback guarantee.

Any later approved acme config rewrite must retain foreign keys, values and
structure, including quoted/dotted keys, dates/times and arrays of tables.
Preserve foreign comments, spelling, formatting and ordering through lossless
edits; do not reconstruct a shared file from `FactoryConfig` or a JSON value.
If the writer cannot preserve that content, fail before changing the file.
This requirement constrains future writers; it does not authorize one here.

### Ownership and compiled inputs

Acme owns config semantics only inside `acme`. That distinction grants no
managed-file ownership of foreign content or other tools' assets. Keep
`factory/managed-files.json` format 1, exact module inventories, hash-conflict
checks and module-removal limits. Do not add the shared config to a module's
owned output list or delete foreign sections when disabling a module.
Keep generated-to-existing CI's manual ownership handoff unchanged.

Keep `compiled-workflows.json` format 1 and the current `config_sha256`
algorithm: SHA-256 of normalized typed acme settings serialized as
two-space-indented JSON with one trailing newline. Include current typed
defaults; exclude the `acme` wrapper, input layout and foreign entries.
Keep the existing typed field ordering and normalization. For the same binary,
assets and tool options:

- Moving unchanged settings into the namespace preserves the normalized
  config representation. Compare planned inventory and asset bytes with the
  pre-change baseline; the new loader does not accept that baseline's old
  root-level input.
- Foreign-only edits, comments and TOML formatting do not change that hash.
  Do not copy foreign values into workflows, logs or compilation records.
- Acme setting changes retain current stale-input rejection, including changes
  to CI management, models, activation flags or other serialized fields.

Do not relax acme-version, asset, compiler, inventory or output-hash checks to
reuse a review directory from a different binary. A binary upgrade can require
explicit recompilation despite an unchanged logical config hash.
Consumers still call `validate_compiled_inputs` and use its captured bytes;
hashes detect mismatch, not compiler authenticity.

The [build-approver proposal in #171](https://github.com/tylerbutler/acme/pull/171)
can change normalized acme fields, including `solo` and build-approver settings.
Those changes can change the config hash and require recompilation. The
namespace-only equivalence check must use the same normalized fields on both
sides; it does not promise hash equality across separate field changes.
This spec does not choose #171's policies or implementation order.

The paused GitHub state reader also uses config loading, but its protected-main
file-approval check covers the complete config bytes. Excluding foreign entries
from the compilation hash does not exclude them from that existing approval
evidence or authorize dispatch changes.

## Implementation surface

The later approved implementation must cover these connected surfaces, not
just accept a wrapper in one command:

| Surface | Required effect |
| --- | --- |
| `src/config.rs`, `src/bin/generate-schema.rs`, generated schema | Require the namespace, keep strict acme definitions and full-document schema; preserve normalized typed serialization |
| `src/main.rs`, `src/render/sync.rs` init loader | Apply the same loading rules to default and explicit paths; preserve complete approved bytes and conflicts |
| Render/output/sync, presets, agent-source planning | Consume normalized config without layout-dependent output, new capabilities or foreign inputs |
| `src/render/compiled.rs` and compiled consumers | Preserve acme-only binding, explicit compilation and captured review bytes |
| Doctor and repair diagnostics | Use the same parsed settings and correct document paths; preserve generated CLI asset fixtures, library checks, existing-CI `UNVERIFIED` reports and repair restrictions |
| Catalog bindings and paused `src/github_state.rs` reader | Keep logical bindings to normalized acme config; distinguish internal paths such as `modules.ci` from document paths; no new dispatch behavior |
| Config/schema, command, init, golden, ownership and compilation tests | Exercise namespace requirements, root-input rejection and foreign preservation without duplicating unrelated policy tests |
| `factory/factory.toml`, README and current config guidance | Use canonical paths in the approved implementation and explain the breaking change; preserve approved values and live state |

Historical acceptance records remain historical. Add minimal cross-references
where older specs use root paths rather than rewriting their evidence.
The separate template repository and interview/config stubs need a coordinated
follow-up with a supporting binary/schema pin; this spec authorizes no
cross-repository edits or claim that old template copies understand namespaces.

## Acceptance scenarios

These checks belong to the separately approved implementation. This
documentation change does not establish runtime support.

1. **Namespace and schema agreement.** Complete namespaced v0 fixtures load
   and pass the generated whole-document schema; old root configs fail in
   both. Include foreign scalar, table, array-of-tables and date/time values.
   Cover each parsing/error rule: empty or absent namespace, wrong namespace
   type, invalid TOML in foreign content, duplicate keys, unknown acme fields at
   multiple depths, missing fields, wrong types and unsupported versions.
   Confirm no fallback, field merging or foreign-value leakage into errors. Complete
   namespaced configs with conflicting old-looking root fields still pass;
   root `schema_version` cannot affect nested version validation.
2. **Equivalent behavior across commands.** Run default-path and `--config`
   command tests with namespaced input and rejected root-only input. Cover
   existing generated CLI and Rust-library generated/existing-CI fixtures;
   compare planned paths and generated bytes, source bytes and fake-remote
   doctor results against the pre-change baseline for the same settings.
   Preserve existing-CI evidence gaps, `doctor --fix` restrictions and golden
   CLI fixtures. Bad config fails before writes, compiler invocation or remote
   repair. Spec 0018 adds existing-CLI coverage only when its runtime slice
   receives approval and implementation.
3. **Preservation and ownership.** Record complete file bytes around load,
   render, compile, sync/check and fake-remote doctor. `init` copies an approved
   shared file byte-for-byte; different destination foreign content, even with
   equal acme config, blocks the whole change set. Source/destination conflicts
   and unsafe paths retain current no-write preflight. A clean repeat sync is
   a no-op; module removal and CI handoff preserve unowned files and shared
   config. No current command performs migration.
4. **Compiled binding.** With fixed binary/assets/tools, foreign-only edits
   and TOML formatting changes produce equal config hashes and accept the same
   valid review inputs. Changed acme values invalidate them under existing rules.
   Confirm strict record/inventory/output checks and captured-byte consumption
   remain intact. Use local fixtures; run the existing compiler proof for
   repeatable compiled bytes when its pinned tools are available. Mark that
   proof unverified if unavailable; record-only tests do not prove compilation.
5. **Consistent contract delivery.** Repeated schema generation has no diff;
   stale schema fails `just check-schema`. Canonical fixture, examples,
   diagnostics and config-producing guidance agree on acme document paths.
   Keep labelled root-only rejection fixtures, and verify migration changes
   no approved settings or generated assets. Run `just check` and the
   relevant isolated compiler proof; no target or paid acceptance run follows.

## Scope and approval

This spec defines config layout and compatibility only. It adds no generic
module I/O API, capability/provider schema, module manifest format, new preset,
filename change, runtime implementation, rewrite tool or CLI command. Do not
change workflow enablement, variable gates, budgets, human approval rules,
deferred M6/M7/M8 proposals or paused dispatch.

The owner has waived backward compatibility and confirmed schema version 0,
foreign root settings, exact foreign-text preservation and acme-only compiled
binding. No policy decisions remain open in this spec. A later bounded
implementation issue must cite the reviewed spec and receive separate owner
build approval. Releases, template updates, config adoption and target
operations keep their own approvals.
