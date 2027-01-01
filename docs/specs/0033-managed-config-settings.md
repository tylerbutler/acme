# Managed settings in project-owned config files

Implementation issues: https://github.com/tylerbutler/acme/issues/301,
https://github.com/tylerbutler/acme/issues/394,
https://github.com/tylerbutler/acme/issues/395

## Schema 2 amendment

The owner approved [#374](https://github.com/tylerbutler/acme/issues/374)
against `430ed943f22c5f8ca967cb2631aa2b99f15ec58f`; see
[spec 0035](0035-factory-config-v1.md#schema-2-amendment).
Toolchain management is optional. Enabled Mise management owns supported
selected-tool pins and may create a missing root `mise.toml`.
Release modules retain publishing-setting claims, not tool-provisioning claims.
Transfer valid legacy Mise pin claims only after path/record/value checks,
without changing native assignment bytes. If management is disabled or
omitted, verify old pin values and remove only their ownership metadata.
Do not edit native files or comments during that transition; changed/missing
owned pins require explicit handoff. Consumers still validate requirements.
All unrelated lossless-editing, claim-conflict, path-safety and ownership
contracts remain unchanged. This does not implement the deferred JSON/text phases.

**Status: merged in #278. Phase 1 includes the owner-approved #301
amendment to this spec and spec 0020 at `be8f32e`. Generalizes
[spec 0030](0030-changie-pin-ownership.md). Merging this spec authorizes
implementation of all three delivery phases below under the merged-spec rule
in `AGENTS.md`, with no further owner approval. See
[Authorization](#authorization).**

## Goal

Let Acme own declared parts of files that a project otherwise owns. The
[#201 rehearsals](https://github.com/tylerbutler/acme/issues/201) showed that
adopting projects keep hand-written config that Acme needs to touch only in
part: the Changie pin in `mise.toml` ([#256](https://github.com/tylerbutler/acme/issues/256))
and Cargo settings ([#252](https://github.com/tylerbutler/acme/issues/252)).
A whole-file hash treats unrelated edits as drift. Code written for one
setting, as in spec 0030 and [#276](https://github.com/tylerbutler/acme/pull/276),
does not scale.

Provide one mechanism: a **claim** on a key or block inside an existing file.
A built-in module declares a setting and the project's approved factory
config supplies its value, or the project declares its own claim. One engine
plans, applies, records and checks all claims.

## Contract changes

- [ADR 0002](../adr/0002-modular-factory-composition.md): the unit of asset
  ownership is an exact file, or a claim on a key or block inside a file.
  Built-in modules own whole files and claims on their declared settings.
  The project owns its own claims.
- [M3](0004-m3-render-sync-contract.md#sync-and-ownership-contract): the
  ownership record stays bookkeeping. Validate setting claims against module
  setting declarations and the approved config. The approved
  config may grant writes to project-selected paths, but only within the rules
  below. Whole-file rules are unchanged.
- [Spec 0030](0030-changie-pin-ownership.md): remove its `pin_management`
  and `pin_version` fields, its modes, its marker text and its record shape.
  No released client accepts or writes them. `release_intent` instead
  declares a required `changie` module setting (see
  [Release intent pins](#release-intent-pins)). This replaces 0030's `validated`
  default: Acme always manages the pin of an enabled Changie config. Keep
  0030's exact-pin requirement, its drift behavior (now general, below) and
  its pin-first rollout guidance, without the option to leave the pin
  unmanaged. This spec lifts 0030's exclusions of a generic engine and
  user-selected paths for this mechanism only. Phase 1 reuses parts of #276
  (see [Reuse from #276](#reuse-from-276)).
- [Spec 0026](0026-release-intent-module.md): each implementation declares a
  required pin setting, `changie` for Changie and `trellis` for Trellis. Keep
  the exact-pin checks, the trusted-base workflow checks and the Trellis
  `gleam.toml` requirement unchanged.
- [Spec 0027](0027-module-scoped-composition.md#ownership-and-safe-transitions):
  one owner per whole file or non-overlapping claim, counting the project as
  an owner.
- [Spec 0025](0025-configurable-repo-and-ruleset-settings.md): the amendment
  for [#266](https://github.com/tylerbutler/acme/issues/266) defines managed,
  verify-only and unmanaged GitHub settings. Use the same mode names in both
  places where the meaning is the same.

## Claims and modes

A claim has an owner (a module or the project), a file, a target (a key
path or a block ID), a mode and a value.

| Mode | Effect |
| --- | --- |
| `managed` | Acme owns the target. `init` and `sync` write the configured value. `sync --check` and read-only `doctor` report drift. The claim is recorded. |
| `verify` | Project claims only. Compare the target with the configured value. Never write, record or add a marker. A mismatch fails `doctor` and `sync --check`. |

A target without a claim is unmanaged: Acme neither writes nor compares it.

Module requirements are separate from claims. An enabled module's mandatory
checks run whether or not a claim exists, and block use when they fail. For
example, enabled Changie always requires one exact pin (spec 0030). `init`
and `sync` check requirements against the planned result, so a managed claim
can fix a value that would fail, such as `latest`. Read-only `doctor` checks
the actual checkout.

## Declaring claims

### Module settings

A built-in module may declare **settings** that it claims. For each setting,
the module fixes the file choices (exactly one must exist), the key and any
alternate spellings of it (at most one may exist), the value type, any
alternate value locations, and whether the setting is required. When no
spelling exists, insert the first one. The
project supplies only the value, in the module's `settings` table:

```toml
[acme.modules.release_intent.settings]
changie = "1.27.0"
```

- A value makes a managed claim owned by the module. Module settings have no
  `verify` mode.
- A **required** setting must have a value whenever its module is enabled. A
  missing value fails config validation before any write. The error names the
  module, the setting and the table to add.
- An **optional** setting may be omitted. Then there is no claim, and the
  module's requirements still apply.
- Where a module has several implementations, each implementation declares
  its own settings. Reject a setting that the selected implementation does not
  declare.
- The schema and the Rust parser check each declared setting's value type.
  Where the declarations live (module manifest or code) is the builder's call.

### Project claims

The project declares its own claims for targets that no module setting covers:

```toml
[[acme.settings]]
file = "mise.toml"
key = "tools.just"
mode = "managed"
value = "1.43.0"

[[acme.settings]]
file = "Cargo.toml"
key = "workspace.lints.rust"
mode = "verify"
value = { unsafe_code = "forbid" }
```

- `file` is required. `key` (for structured formats) or `block` (for text
  blocks, phase 3) is required, but not both. `mode` is `managed` or `verify`.
  `value` is required and must suit the file format. Reject unknown fields.
  Phases 2 and 3 add the optional `format` and `comment` fields.
- Parse `key` with TOML dotted-key syntax, so quoted segments may contain dots
  (`tools."npm:@biomejs/biome"`). Store it as an array of segments.
- Approving the factory config is the consent, as in spec 0030. There is no
  separate adoption step.
- The schema stays at version 0. Omitted `acme.settings` keeps legacy output,
  serialization and compiled-input binding byte for byte.

Path rules for `file`:

- Repository-relative and normalized, with no `..`, absolute or empty segments.
- Read with M3 safe reads. The file must already exist as a regular file.
  Reject symlinks and unsafe ancestors.
- Forbidden: the active factory config, `factory/managed-files.json`, anything
  under `.git/`, and any path that a module owns as a whole file.
- The file extension selects the format: `.toml` is TOML (phase 1). `.json`
  and `.jsonc` are JSON (phase 2). Reject `key` for other extensions.

### Release intent pins

Each `release_intent` implementation declares one **required** setting for
its tool pin:

| Implementation | Setting | Key in the root mise file |
| --- | --- | --- |
| `changie` | `changie` | `tools.changie` |
| `trellis` | `trellis` | `tools.trellis` or `tools."github:tylerbutler/trellis"` |

```toml
[acme.modules.release_intent.settings]
changie = "1.27.0"   # with implementation = "changie"
# trellis = "1.8.2"  # with implementation = "trellis"
```

For both:

- File: the root `mise.toml` or `.mise.toml`. Exactly one must exist.
- The value is an exact version string. It lives at the key (string form) or
  at the key's `version` field (table form). Keep the form and the key
  spelling that the file already uses. When the pin is absent, insert the
  string form under the first spelling (`changie` or `trellis`). Reject a file
  that uses both Trellis spellings.
- Requirement: the exact-version check from spec 0026. Trellis also keeps its
  `gleam.toml` `[tools.trellis]` requirement, which is a check, not a setting.

Every enabled `release_intent` config must supply the value for its
implementation. This is a breaking change for existing configs, including
acme's own `factory/factory.toml`. After the upgrade, their validation fails
with an error that names the table and key to add. If the value equals the
current pin, the first sync adds only the marker and the record.

### Fixed cargo-dist settings (#301)

An enabled `release` module using `cargo-dist` declares two workspace settings
whose only supported values come from the integration, not factory config:
`cargo-dist-version = "0.32.0"` and `dispatch-releases = true`.
Claim the keys only in `[dist]` of the required `dist-workspace.toml`.
Root `Cargo.toml` may supply supported `[package.metadata.dist]` overrides,
never these keys. Only the spec 0020 `init` starter may supply a missing
file, and only when package metadata does not configure cargo-dist.

When one root `mise.toml` or `.mise.toml` exists, also manage
`tools.cargo-dist` with the same exact version as `cargo-dist-version`.
Preserve the string or table form as for release intent pins. Insert a
missing pin as a string. Reject both files together. If neither exists,
skip this claim without creating a file. This does not relax the separate
release intent requirement for a mise file.

The owner is `release` and the setting is the native key name. Use this
marker instead of directing users to a nonexistent factory field:

```toml
# Managed by Acme. The cargo-dist integration requires <setting>.
```

Apply the same collision, preview, drift, record and relinquishment rules
as for pins. Keep optional settings with valid defaults and multi-value
constraints validation-only. Validate the proposed inputs with the pinned
generator before sync writes and record the validated candidate hashes.
Neither a claim nor its removal gives Acme ownership of a publisher.

## Values

- Allowed: strings, integers (64-bit), finite floats, booleans, and arrays and
  tables of these. Datetimes are out of scope for now. In TOML, an array value
  may hold inline tables, but a target written as an array of tables
  (`[[name]]`) is not supported in phase 1.
- Compare decoded values by type and value, without normalization. `"v1.2.3"`
  differs from `"1.2.3"`, and `1` differs from `1.0`.
- A table value owns the whole subtree. A managed sync makes the subtree's
  keys equal to the value, adding, updating and removing keys inside it. Keys
  outside the subtree are never touched.
- The record stores `last_value` as JSON: tables as objects, arrays as arrays.

## TOML editing (phase 1)

These rules generalize spec 0030's editing rules.

- Parse the whole document. Reject invalid UTF-8, malformed TOML and duplicate
  definitions. Resolve targets through the parsed document, never by text match.
- Replace only the value. Preserve every byte outside the edit, including
  comments, inline notes, whitespace, key order and other tables.
- Keep the existing string quoting when it can represent the new value.
- Replacing a scalar or array with another scalar or array is allowed. A change
  between a table and a non-table is a conflict, not drift.
- For a table value, edit keys inside the existing table form (explicit table
  or inline table) without changing that form. Nested tables follow the same
  rules.
- An absent key goes under the explicit header of its parent table. If the
  parent is absent, append a header with the parent's full dotted path. Reject
  insertion into implicit tables, inline tables, tables defined by dotted keys,
  arrays of tables and non-table parents. Name the file, key and reason, and
  ask the project to prepare a supported form.
- Use the file's first line ending (LF if none) and keep its final-newline
  convention.
- Plan every edit in memory. Reparse the candidate. Verify that each claim
  reads back its configured value and that all module requirements pass.
  Only then write.

## Guidance marker

For a managed claim in a format with comments, keep one standalone comment
line directly above the assignment or table header. For a module setting:

```toml
# Managed by Acme. Edit acme.modules.<module>.settings.<setting> in the factory config (default: factory/factory.toml).
```

For a project claim:

```toml
# Managed by Acme. Edit the matching [[acme.settings]] entry in the factory config (default: factory/factory.toml).
```

Never embed a local path. Only the exact text is a marker, and it grants no
ownership. Restore it when missing, move it with the assignment, never add a
second copy, and remove only the exact text on relinquish. Formats without
comments get no marker.

## Ownership record

Format 2 of `factory/managed-files.json` adds a `settings` array, sorted by
path and then target:

```json
"settings": [
  {
    "owner": "project",
    "path": "Cargo.toml",
    "key": ["workspace", "lints", "rust"],
    "last_value": { "unsafe_code": "forbid" }
  },
  {
    "owner": "release_intent",
    "setting": "changie",
    "path": "mise.toml",
    "key": ["tools", "changie"],
    "last_value": "1.27.0"
  }
]
```

- Record managed claims only. `owner` is the module name or `project`. A
  module claim also records its `setting` and its logical key; resolve the
  value location again on each run.
- Read format 1 as zero claims. Write format 2 only while claims exist, and
  format 1 otherwise. Keep M3's `acme_version`, whole-file `entries` and hash
  rules. Older clients reject format 2 instead of discarding claims.
- The record never grants writes by itself. Each recorded claim must match a
  current module setting value or `acme.settings` entry, or be relinquished
  in this plan. A recorded claim with no config value is relinquished, never
  applied again.
- Validate the old record and the full proposed inventory together before any
  write. Reject an identical target claimed twice (including a module and a
  project claim on the same target), parent and child keys,
  a whole-file owner plus any claim in that file, and claims on alternate
  names of the same file. `verify` claims count for these checks.

## Drift and sync

Use `last_value` to tell a local edit from a config change:

| Checkout compared with record and config | `sync` result |
| --- | --- |
| Current, recorded and configured values all match | No change. Restore the marker if it is missing. |
| Current matches the record; the config changed | Apply the update and advance the record. |
| Local edit; the config is unchanged | Report drift and write the configured value. |
| Local edit; the config also changed | Report both and write the configured value. |
| Current matches a new configured value | Update the record only, and restore the marker if it is missing. |
| Target deleted | Restore it with the insertion rules. |
| Change between table and non-table | Conflict. Stop before any write. |

A `verify` claim compares the current value with the configured value and
never writes.

## Commands

- **`sync --check`:** for each claim, show the owner, file, target, mode,
  recorded, current and configured values, and marker and record changes.
  Classify each as a new claim, approved update, local drift, relinquishment,
  verify mismatch or conflict. Exit nonzero on a pending change, verify
  mismatch, metadata drift or error. Write nothing, including temporary files.
- **`init` and `sync`:** apply the managed claims. Stage replacements beside
  their targets and write the record last. Report verify mismatches and exit
  nonzero, but do not let them block managed writes elsewhere. Keep M4's
  `init` restrictions.
- **`render --output DIR`:** emit only the whole-file inventory. Never copy a
  project file or a claim. Module requirements still check the checkout.
- **Read-only `doctor`:** check the checkout, not a candidate. Report managed
  drift (value, marker or record), verify mismatches, and missing or unsafe
  files separately. Fail on any of them. `doctor --fix` does not apply claims;
  `sync` does.

## Relinquishing a claim

These changes relinquish a claim:

- removing a `[[acme.settings]]` entry;
- changing its mode from `managed` to `verify`;
- removing an optional module setting's value;
- disabling the module, or switching to an implementation that does not
  declare the setting.

On the next sync, drop the record entry and remove only the exact marker.
Leave the value, project comments and local edits intact. Adding the claim
back applies the configured value again.

## Delivery phases

1. **TOML:** the engine, record format 2, module settings and claims on
   `.toml` files, including the required release intent pins. Reuse the
   parts of #276 listed below.
2. **JSON:** the same key and value model for `.json` and `.jsonc`. Use an
   editor that preserves bytes outside the target, and refuse any edit it
   cannot preserve. `.jsonc` allows comments and gets markers. `.json` is
   strict JSON with no markers unless the entry sets `format = "jsonc"`.
3. **Text blocks:** `block = "<id>"`, where the value is the block's text.
   Acme owns the lines between `<prefix> BEGIN acme <id>` and
   `<prefix> END acme <id>`. Set the comment prefix with `comment`; default it
   to `#` for `.gitignore`, `justfile`, `.editorconfig` and `.toml`, and
   require it for other files. Append an absent block at the end of the file.
   Reject duplicate, nested or unbalanced markers. The record stores the block
   ID and its last text.

YAML is out of scope until a concrete need exists. Log needs in
[#490](https://github.com/tylerbutler/acme/issues/490).

### Reuse from #276

[#276](https://github.com/tylerbutler/acme/pull/276) implements spec 0030
directly, at commit `409a79d`. Start phase 1 from `main` and port these parts:

- **Tests** in [`tests/release_intent.rs`](https://github.com/tylerbutler/acme/blob/409a79d1b353c0ee0e0ce8c9ec3f712f4caa7dde/tests/release_intent.rs),
  [`tests/init.rs`](https://github.com/tylerbutler/acme/blob/409a79d1b353c0ee0e0ce8c9ec3f712f4caa7dde/tests/init.rs) and
  [`src/render/sync/tests.rs`](https://github.com/tylerbutler/acme/blob/409a79d1b353c0ee0e0ce8c9ec3f712f4caa7dde/src/render/sync/tests.rs). They cover the
  drift table, conflicts before any write, marker restoration, record
  transitions, a clean second sync, a single `init` claim, and a head-only pin
  against a `latest` base. Change their config to
  `[acme.modules.release_intent.settings]`.
- **Record format 2** in [`src/render/sync.rs`](https://github.com/tylerbutler/acme/blob/409a79d1b353c0ee0e0ce8c9ec3f712f4caa7dde/src/render/sync.rs): the
  optional `settings` array, the format 1 and 2 read rules, the sort check,
  writing format 1 when no claims remain, and the `OwnershipState` split for
  callers. Replace `module` with `owner` and `setting`, drop `form`, and store
  `last_value` as JSON.
- **Overlap checks:** `validate_setting_collisions` and `setting_keys_overlap`
  in the same file.
- **TOML editing** in [`src/mise_pin.rs`](https://github.com/tylerbutler/acme/blob/409a79d1b353c0ee0e0ce8c9ec3f712f4caa7dde/src/mise_pin.rs): find spans with
  `toml_edit`, splice the value into the original text, keep the quote style,
  insert under an explicit header, and add, detect and remove markers.
  Generalize it from `tools.changie` and the fixed marker to any key path and
  marker text.
- **Planned-result checks:** `preflight_with_mise` in
  [`src/release_intent.rs`](https://github.com/tylerbutler/acme/blob/409a79d1b353c0ee0e0ce8c9ec3f712f4caa7dde/src/release_intent.rs).
- **Doctor checks** in
  [`src/doctor/release_intent.rs`](https://github.com/tylerbutler/acme/blob/409a79d1b353c0ee0e0ce8c9ec3f712f4caa7dde/src/doctor/release_intent.rs), and the
  setting lines in `SyncReport`.
- The `toml_edit` dependency.

Do not port the `ChangiePinManagement` enum, `pin_version`, their schema
entries, the `form` record field, or the Changie-only checks in
`plan_settings` and `validate_record_settings`.

Keep #276's branch until phase 1 merges. After this spec merges, close #276
and [#272](https://github.com/tylerbutler/acme/issues/272) as superseded.

## Acceptance scenarios (phase 1)

Later implementation tests use local fixtures and compare whole checkout bytes:

1. **Legacy:** configs with no claims and no enabled module that has a
   required setting keep byte-identical outputs and a format 1 record.
2. **Managed claims:** module and project claims with string, integer,
   float, boolean, array and table values. `init` and `sync` write the value and marker and record the
   claim. A second sync and a check are clean. Unrelated edits elsewhere in the
   file are not drift.
3. **Drift:** each row of the drift table above.
4. **Insertion:** an absent key under an explicit header, and an absent parent
   table, succeed. Each rejected parent form fails with the file, key and
   reason, and writes nothing.
5. **Verify:** a match passes. A mismatch fails `doctor` and `sync --check`,
   and never writes, marks or records.
6. **Release intent pins:** for each implementation, an enabled config
   without its pin value fails validation before any write, naming the table
   and key. With the value, the string and table forms keep their form, an
   absent pin gets the string form, and `latest` is replaced because
   requirements check the planned result. For Trellis, either key spelling is
   kept, an absent pin is inserted as `trellis`, and a file with both
   spellings fails. Spec 0030's drift scenarios pass for both. Disabling the
   module or switching implementation relinquishes the claim. Port #276's
   tests that still apply. Drop its tests for `pin_management` and
   `pin_version`.
7. **Conflicts:** overlapping claims in any mode (including a project claim
   on a module's target), whole-file
   overlap, forbidden paths, escaping paths, symlinks, missing files and
   invalid TOML fail before any write.
8. **Relinquish:** the record entry is dropped, only the exact marker is
   removed and the value is kept. The record returns to format 1 when no
   claims remain. A recorded claim without a config entry is never applied
   again.
9. **Schema:** the schema and the Rust parser agree. They reject unknown
   fields, invalid modes, values that do not suit the format, `key` with
   `block`, missing required module settings and settings that the selected
   implementation does not declare.
10. `just check` passes.
11. **Fixed release settings:** both cargo-dist locations support insertion,
    repair and clean repeat sync. Preserve unrelated config bytes. Read-only
    checks report drift. Invalid packaging prerequisites or generator failure
    prevent writes. Disabling leaves the native values intact.

## Non-goals

- No file creation or deletion through claims. Whole-file ownership covers that.
- No YAML, and no workflow edits through claims.
- No templates, expressions, merge patches, regular expressions or scripts in
  values.
- No remote GitHub settings. Spec 0025 and its #266 amendment cover those.
- No automatic migration of existing configs. Projects add required module
  settings by hand.

## Authorization

**Merging this spec is the owner's authorization to implement it.** This
follows "Merged specs" under "Build authorization" in `AGENTS.md`. Any agent
may start each phase through the merged-spec route.

- It covers all three delivery phases, including porting the parts of #276
  listed in [Reuse from #276](#reuse-from-276).
- Implement the phases in order. Start a phase only after the previous
  phase's implementation PR is human-merged. Each phase is one bounded task,
  with one issue and one PR.
- No further approval label, assignment or owner sign-off is needed to start
  any of these phases.

It does not cover:

- scope beyond this spec, which needs explicit owner approval;
- merging implementation PRs, which stays human review and human merge;
- adopting claims in a target repository, which needs separate approval.
