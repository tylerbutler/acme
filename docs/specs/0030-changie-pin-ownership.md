# Setting-level TOML ownership: the Changie pin

**Status: proposed for owner review.** [Issue #256](https://github.com/tylerbutler/acme/issues/256)
targets 0.9.0 for planning, independent of [#254](https://github.com/tylerbutler/acme/pull/254).
This document does not authorize implementation. After spec merge, use separate
bounded tasks with owner authorization. Target adoption, workflow activation
and publication need separate approval.

## Goal and contract changes

Let a project delegate the Changie version in its root mise file without
giving Acme control of the file. In the [#201 rehearsals](https://github.com/tylerbutler/acme/issues/201),
`latest` worked for local use but could not supply the exact version that
`Changelog` reads from the PR base. A whole-file hash would also treat a
maintainer's edit to `just` as Changie drift.

- [ADR 0002](../adr/0002-modular-factory-composition.md): extend the unit of
  asset ownership from an exact file to an exact file or declared setting.
  Selecting a provider, granting write permission and proving a check ran
  remain separate decisions.
- [Spec 0026](0026-release-intent-module.md): `release_intent` still owns
  exactly two whole files, `.github/workflows/changelog-check.yml` and
  `.github/workflows/release-intent.yml`. Amend its no-edit rule for one
  opt-in version setting and its guidance comment during `init` and `sync`.
  Replace the format 1 restriction for that setting as described below.
  Keep the workflow
  bytes, `version_source = "mise"`, trusted-base check and all other
  prerequisites unchanged.
- [Spec 0027](0027-module-scoped-composition.md#ownership-and-safe-transitions)
  and [M3](0004-m3-render-sync-contract.md#sync-and-ownership-contract):
  retain one owner per whole file or non-overlapping setting. Extend the
  record and adoption rules below for settings only. Whole files keep
  exact-byte adoption, SHA-256 checks, recreation and removal rules.

## Permission and compatibility

The built-in module declares its supported file choices, logical key, value
forms and compatibility check. The sole declaration is `release_intent` with
`implementation = "changie"`, one existing root `mise.toml` or `.mise.toml`,
and `tools.changie`. In table form only its `version` string is writable.
The project selects a mode, never a path, selector or editing operation.

| `pin_management` | What the project can expect |
| --- | --- |
| `managed` | Require `pin_version`. `init` and `sync` write that version. `sync --check` and read-only `doctor` report drift without writing. |
| `validated` (default) | Check the project's pin against spec 0026. Accept any compatible exact version. Report incompatibility, never setting ownership drift. Do not claim or edit the key. |
| `unmanaged` | Preserve the setting without a desired value, ownership check or optional policy. Enforce only mandatory safety requirements of enabled consumers. |

Enabled Changie requires one exact pin in **all** modes. Use the same
[exact-version check](../../src/release_intent.rs) as spec 0026. Even in
`unmanaged` mode, `latest`, a missing pin or an unsafe file blocks use.
Changie has no additional optional compatibility policy. With no enabled
consumer and no claim to release, skip this check.

## Managing the pin

Proposed `factory/factory.toml` excerpt, not accepted by today's CLI:

```toml
[acme.modules.release_intent]
enabled = true
implementation = "changie"

[acme.modules.release_intent.changie]
version_files = ["Cargo.toml:package.version"]
version_source = "mise"
pin_management = "managed"
pin_version = "1.27.0"
```

Keep schema version 0. Require an exact spec 0026 version string for
`managed` and forbid `pin_version` otherwise. Reject unknown fields, modes,
wrong types and these fields on the Trellis definition. Validate disabled
config but grant no writes from it. Preserve omitted-field serialization,
compiled-input binding and existing outputs for legacy configs.

The owner opts in by approving `pin_management = "managed"` and `pin_version`.
That config is the source of truth from the first `acme init` or `acme sync`.
Neither command requires a separate adoption step. If the value already
matches, keep its spelling and add the guidance comment if missing.

Before, in `mise.toml`:

```toml
[tools]
just = "latest"
changie = "latest"  # local previews
rust = '1.89.0'
```

After:

```toml
[tools]
just = "latest"
# Managed by Acme. Edit acme.modules.release_intent.changie.pin_version in the factory config (default: factory/factory.toml).
changie = "1.27.0"  # local previews
rust = '1.89.0'
```

Place the comment on its own line immediately above the assignment that
contains the pin: `changie` for a string or inline table, `version` under
`[tools.changie]`, or the corresponding dotted assignment. Keep the same
indentation and line ending. Use the fixed text above even with `--config`;
never embed a local path. Preserve project comments, including inline notes.

Treat only that exact standalone TOML comment as Acme's marker. It grants
no ownership. While managed, keep one copy at the assignment. Restore it
if missing and move it with the pin if the form changes. Leave edited
comments as project text. A second sync must not add another copy.

Resolve both root names with M3 safe reads. Fail if both exist or neither
exists. Reject unsafe ancestors, symlinks, non-regular files, invalid UTF-8
and malformed TOML, including duplicate definitions. Do not create a root
file or run project tools.
Parse the entire document and resolve TOML key segments, not text matches.

- For a string, replace only its contents. For `changie = { version = "latest",
  os = ["linux"] }` or `[tools.changie]` with `version = "latest"`, replace
  only the version string. Keep the form, quotes and sibling options.
- For an absent `changie`, insert the configured pin as a string on the
  first line under an explicit `[tools]` header. If `tools` is absent,
  append a `[tools]` section with that line. Use the file's line ending (first one,
  LF if none) and preserve its final-newline convention.
- Reject insertion into implicit or inline `tools` tables, a non-table
  `tools`, arrays, missing or non-string table versions and other unsupported
  inputs. Ask the project to prepare a supported form. Never replace an
  existing table with a scalar.

Preserve all bytes outside the edit, including comments, whitespace, tool
order and unrelated tables. For managed preview, `init` and `sync`, plan
the edit in memory **before** checking local pin compatibility. This lets
the owner replace `latest` or add a missing key. Reparse the candidate and
verify the intended change and all selected prerequisites against it. If
safe editing is impossible, stop before writing anything.

## Ownership record, drift and conflicts

Read `factory/managed-files.json` format 1 as whole-file `entries` with zero
setting claims. Do not infer claims or migrate on read. On the first
successful claim set `format_version` to `2`. Keep M3's `acme_version`,
sorted whole-file `entries` and hash rules. Add a nonempty `settings` array
sorted by path then key segments. Example element:

```json
{
  "module": "release_intent",
  "path": "mise.toml",
  "key": ["tools", "changie"],
  "form": "string",
  "last_value": "1.27.0"
}
```

`table` uses the same logical key and records only its version, not sibling
fields or a file hash. Compare decoded strings exactly, without stripping
`v` or normalizing versions. Quote changes, project comments and unrelated
edits do not count as drift. Write format 1 without `settings` when no claims
remain, including after the last handoff. Older clients must reject format
2, not discard claims. Before downgrading, use a supporting binary to
relinquish ownership and remove unsupported config fields.

Validate the old record and the full proposed inventory together before
any write. Reject malformed or unsupported records, unknown owners, paths,
keys, forms or invalid last pins. Apply M3 path and collision checks.
Reject duplicate claims, parent/child keys, a whole file plus any setting
in it, and competing owners, even during a transition. For example, a
claim on `tools` or `tools.changie.version` overlaps `tools.changie`.
A retained claim by the same owner counts once. Never retarget a claim to
the other root name. The record cannot extend the built-in declaration.

Use `last_value` to distinguish local edits from config changes. A local
edit does not block sync. Running `acme sync` reconciles the setting with
the approved config, even without a preview. To keep a local version,
change `pin_version` or stop managing the pin before running sync.

| Checkout after recording `1.27.0` | Approved `pin_version` | `sync` result |
| --- | --- | --- |
| `1.27.0` with the marker | `1.27.0` | No setting or record change. |
| `1.27.0` without the marker | `1.27.0` | Restore only the guidance comment. |
| `1.27.0` | `1.28.0` | Apply the approved update and advance `last_value`. |
| Locally changed to `1.26.0` | `1.27.0` | Report drift and overwrite `1.26.0` with `1.27.0`. |
| Locally changed to `1.26.0` | `1.28.0` | Report both changes and write `1.28.0`. |
| Locally changed to `1.28.0` with the marker | `1.28.0` | Update the record only. |
| Deleted `changie` key | `1.27.0` | Restore the key using the insertion rules above. |

If the project switches between supported string and table forms, keep
the current form, set its version and update the record. A different value
is drift, not an ownership conflict. An unsafe or ambiguous file, a changed
root filename, an unsupported structure or overlapping claims still block
the entire plan before writes. Identify the file, key and reason.

## Commands and handoff

- **Preview:** `sync --check [--config PATH]` shows the owner, file, key,
  form, recorded, current and configured values, and proposed comment and
  record changes. Distinguish a new claim, approved update, local drift, relinquishment,
  incompatibility and conflict. Exit nonzero on pending changes, metadata
  drift or error. Write nothing, including temporary files.
- **`render --output DIR`** keeps spec 0026 preflight against the actual
  pin. Emit only the normal whole-file inventory to a new or empty
  destination, never a copy of the mise file or a claim.
- **`init`** applies the managed pin and records it alongside the workflow
  entries. Keep [M4](0005-m4-init-template-contract.md) restrictions and
  approved config bytes. Reject an existing installation.
- **`sync`** checks current inputs and the complete plan, then applies the
  configured value. Stage replacements beside their targets and write the
  record last. Report partial I/O failure without advancing the record.
  M3 promises neither rollback nor concurrent-writer protection.
  A second sync and a subsequent check must be clean, including after an
  unrelated edit to `just`.
- **Read-only `doctor`** checks the actual checkout, not a candidate. Report
  compatibility separately from missing claims, local drift (including a
  missing or misplaced marker) and pending changes in managed mode.
  Fail on any of these discrepancies. Leave pending handoffs to
  `sync --check`. Preserve spec 0026's checks,
  `UNVERIFIED` limits and `--fix` restriction. Local success proves nothing
  about the PR base or execution.

To relinquish ownership, approve a change to `validated` or `unmanaged`
without `pin_version`, omit or disable the module, or switch implementation.
On the next sync, drop the setting record and remove only the exact Acme
marker from the recorded file. Leave the pin, project comments and local
edits or deletions intact. Without a prior claim, `validated` and `unmanaged`
never add, check or remove the marker. Any remaining consumer must still
pass its compatibility checks. Disabling still removes only unmodified owned
workflows under spec 0026; an edited workflow blocks the whole operation.
Re-enabling management applies the configured version again.

## Pin-first rollout and acceptance

For a project starting with `latest`, have the owner merge a **pin-only**
change first, leaving dependent workflows inactive. Use the previewed edit
as a guide for that project-owned change. Applying `init` or `sync` locally
can prepare both changes but cannot verify the remote base. Do not ship the
workflows alongside the first pin. After verifying the trusted base, review
workflow adoption separately. Projects can leave the matching pin under
validation or select `managed` in the approved config. A local plan, factory
config, ownership record or PR-head pin cannot satisfy `Changelog`.

Read-only rehearsal evidence for the two Rust projects using Changie:

| Workflow PR | Pin-only merge | Observed PR base (`main`) |
| --- | --- | --- |
| [tylerbutler/trellis#242](https://github.com/tylerbutler/trellis/pull/242) | [tylerbutler/trellis#243](https://github.com/tylerbutler/trellis/pull/243) | [e44fffd6](https://github.com/tylerbutler/trellis/blob/e44fffd6ddff73bce8000980149c708aea6020c3/mise.toml) |
| [tylerbutler/tiny-update-check#85](https://github.com/tylerbutler/tiny-update-check/pull/85) | [tylerbutler/tiny-update-check#86](https://github.com/tylerbutler/tiny-update-check/pull/86) | [8dddcd9b](https://github.com/tylerbutler/tiny-update-check/blob/8dddcd9bee9f0fc7fe871eacb07032192a046d5b/mise.toml) |

Each merge changed only `mise.toml` from `latest` to `1.27.0`. To repeat
without changing either repository, read the workflow PR's `baseRefName`,
`baseRefOid` and `headRefOid` with `gh pr view`. Inspect the root Git tree
at that base SHA and parse its sole regular mise blob. Require the reviewed
exact pin there. Inspect the proposed workflow for base checkout, pin
validation and installed-version verification before head checkout. For
run evidence, match the event's base and head SHAs and check the `Changelog`
result and logs. Refresh on either revision change. Missing evidence leaves
execution unverified; a stale run against `latest` cannot qualify. Do not
trigger runs or treat these snapshots as activation approval.

Owner review must cover config-based consent, overwriting local pin edits
and non-destructive handoff before implementation. Future acceptance must exercise
the modes, before/after examples, record transitions and command outcomes
above with local fixtures. Compare entire checkout bytes on conflicts and
checks, and verify that a head-only pin fails with a simulated `latest`
base. Run `just check`. No generic merge engine, user-selected paths, YAML
editing, other tool pins, Cargo or cargo-dist management are in scope.
