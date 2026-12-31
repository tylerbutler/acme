# Exact external tool dependencies for built-in modules

Implementation issue: https://github.com/tylerbutler/acme/issues/463

The owner approved the `cargo-zigbuild` and `zig` pins directly in a separate PR.

**Changie workflows:** [spec 0036](0036-simpler-changie-release-intent.md) replaces the
trusted-workflow version check below for Changie.

## Schema 2 amendment

For the owner-approved [#374](https://github.com/tylerbutler/acme/issues/374)
amendment against `430ed943f22c5f8ca967cb2631aa2b99f15ec58f`, use
[spec 0035](0035-factory-config-v1.md#schema-2-amendment).
Keep exact selected-manifest dependency resolution. Optional Mise toolchain
management supplies supported native pins; without it, validate only pins
read by generated workflows or commands, without editing them. Disabling
management removes the guidance comments of formerly managed pins. Enabled
management may create `mise.toml` when no root Mise file exists. Preserve
aliases, unrelated bytes and safe ownership transitions. Rust uses its native
toolchain pin; gh-aw still requires separate qualified extension/compiler
verification.
No package.json backend or generic tool installation is added.

**Status: implemented for [#303](https://github.com/tylerbutler/acme/issues/303) in
[#308](https://github.com/tylerbutler/acme/pull/308).** Version numbers in the examples
are historical. The module manifests hold the current pins.

## Goal

Projects choose an implementation. Acme chooses the exact external tool
version that implementation supports. A maintainer should be able to change
one declaration and see every affected pin, check and generated asset in
review. A local tool upgrade must not silently change what a release uses.

The baseline is [#302](https://github.com/tylerbutler/acme/pull/302) at
`f7f16daeb5bc6c1f15dcf1edf11f4f80bca47e93`. This proposal extends the
[module manifest](0002-m1-config-contract.md), replaces project-selected
[release intent pins](0033-managed-config-settings.md#release-intent-pins)
and tightens [trusted-base checks](0026-release-intent-module.md). It keeps
the [cargo-dist ownership boundary](0020-github-release-execution.md#factory-settings-and-file-ownership).

## Manifest contract

Add an optional `[dependencies]` table to `module.toml`. Keys identify
external tools, not capabilities. `needs`, `provides` and `gate` keep their
existing meanings. An omitted or empty table declares no external tools.

```toml
# modules/github-release-execution/module.toml
[dependencies]
cargo-dist = "=0.32.0"
```

```toml
# modules/release-intent/module.toml
[dependencies]
changie = "=1.27.0"
trellis = "=1.9.0"
```

Use the Rust [`semver` crate](https://docs.rs/semver/) and Cargo's explicit
exact requirement syntax. Accept only `=` followed immediately by a full
SemVer version. Parse the suffix with `semver::Version`; a `VersionReq`
alone would also accept partial versions and treat a bare version as a
caret range. Compare complete versions, including prerelease and build
identifiers. Reject empty tool names, duplicate keys, non-string values,
whitespace in requirements, `=v1.2.3`, `=1.2`, `1.2.3`, `=1.2.3-01`,
wildcards, ranges and compound requirements. Name the module, tool and
expected syntax in diagnostics where available.

The `=` belongs only in the manifest. Write `1.9.0`, not `=1.9.0`, to
mise. Preserve support for one leading `v` when reading native release
intent pins. Do not relax other tools' native version rules.

## Selection and conflicts

Validate manifest syntax independently of project selection. Resolve only
the requirements used by enabled implementations:

| Selection | Active tool | Managed locations |
| --- | --- | --- |
| `release.implementation = "cargo-dist"` | `cargo-dist` | `dist-workspace.toml` `[dist].cargo-dist-version` and `tools.cargo-dist` in an existing root mise file |
| `release.cargo_dist.macos_builder = "zigbuild"` | `cargo-zigbuild` and `zig` | Root mise `tools.cargo-zigbuild` and `tools.zig`, only with Mise toolchain management enabled |
| `release_intent.implementation = "changie"` | `changie` | Root mise `tools.changie` |
| `release_intent` or `release` with `implementation = "trellis"` | `trellis` | Root mise `tools.trellis` or `tools."github:tylerbutler/trellis"` |
| An enabled `intake`, `build-cloud` or `issue-management` module | `actionlint` | Root mise `tools.actionlint` or `tools."aqua:rhysd/actionlint"`, only with Mise toolchain management enabled |
| Enabled agent modules | `gh-aw` | Root mise `tools."github:github/gh-aw"` with `bin = "gh-aw"`, only with Mise toolchain management |

The release-intent manifest lists alternatives, not two prerequisites.
Selecting Changie must not check, install or modify Trellis, or vice versa.
Other release implementations do not inherit cargo-dist merely because
they share a manifest. Missing required declarations are errors, not a
reason to fall back to a literal in code.

`acme compile` reads the actionlint minimum from the enabled agent modules'
manifest dependencies and accepts stable versions at or above that minimum.
Sync therefore keeps an existing actionlint pin at a later stable version and
records that version. It replaces any other version with the declared one.

Before any writes, group active requirements by tool. Equal versions resolve
to one pin. Different versions fail with the tool, each requesting module
and its requirement, in deterministic order. Never choose by module order
or select the highest version. A shared pin remains managed until the last
consumer leaves. Use one claim per physical target, not one per consumer.
This does not permit overlapping project claims or whole-file ownership.

## Applying the resolved versions

- **Configuration.** Remove `[acme.modules.release_intent.settings]` from
  the factory contract, schema, examples and fixtures. Reject the old table
  even when its value matches. Tell users to remove it, retain their selected
  implementation and its implementation-specific table, then preview with
  `acme sync --check`. Do not rewrite approved factory config automatically.
- **Native files.** Use [spec 0033](0033-managed-config-settings.md) claims.
  Preserve string or table form, table options, tool spelling, comments and
  unrelated bytes. Insert missing pins as strings. When toolchain management
  is disabled, validate a requirement only if a generated workflow or command
  reads that pin from the project's mise config. Reject ambiguous or unsafe
  files and duplicate Trellis or actionlint identifiers. Never create a mise file or edit
  `gleam.toml`.
- **Ownership.** Read existing format-2 records. Replace obsolete Acme
  guidance pointing to removed factory fields with guidance identifying
  the managing integration. Preserve user comments. On final relinquishment,
  remove only the marker and record, not the version. The record never
  supplies a version or grants write permission.
- **Commands.** `init` and ordinary `sync` insert or restore the selected
  pins. Validate planned bytes before writing. `doctor` and `sync --check`
  report drift without writing or installing tools. A clean record does
  not prove the installed executable matches.
- **Cargo-dist.** Derive native pins, starter values, executable checks,
  snapshot identity, generated integration assets and recovery instructions
  from the same declaration. Keep `dispatch-releases = true` as a separate
  managed setting. Ordinary sync still requires the qualified executable
  and a successful generation check. If the active version is wrong, fail
  before writes and show `mise exec cargo-dist@0.32.0 -- acme sync` for
  the initial pin. Never regenerate the project-owned publisher during sync.
- **Trusted workflows.** Render the expected version from the manifest.
  Keep reading the selected pin from the trusted base or approved revision
  required by spec 0026. Reject a missing, malformed or different version
  before installing or running that tool. An exact but different pin is
  not sufficient. Never substitute a PR-head pin or use the expected
  version to bypass trusted-file validation.

## Migration and upgrades

For example, a Changie project removes this entire table:

```toml
[acme.modules.release_intent.settings]
changie = "1.27.0"
```

Keep `[acme.modules.release_intent.changie]` and its version-file settings.
Preview the changes, review native pins and generated assets, then sync
with the qualified tools. Where the trusted base has an older pin, land
the reviewed native pin before relying on a new workflow that requires it.
Do not weaken the trusted-base check to make a transition pass.

Future tool upgrades require a reviewed Acme manifest change, compatibility
evidence and a new Acme version. Review generated differences and refresh
affected external snapshots through validated sync. The three initial pins
do not qualify other integrations or authorize live adoption.

## Acceptance scenarios

1. Existing manifests still load. Exact declarations parse; malformed,
   partial and range requirements fail. A controlled manifest version change
   reaches native pins and rendered checks without a second version edit.
2. Only selected implementations contribute requirements. Equal requests
   coalesce; conflicting requests fail before writes regardless of ordering.
   Removing one consumer leaves a still-required pin managed.
3. Rust and schema reject retired settings. A project migrated from #302
   keeps unrelated TOML bytes and table options, replaces stale guidance,
   and reaches a clean second sync. Disabling the last consumer preserves
   the native value.
4. Read-only checks detect drift without edits. Without toolchain management,
   require only pins read by generated workflows or commands. A wrong
   executable or stale publisher prevents sync from committing planned repairs.
5. For both intent tools, exercise generated checks with matching, missing
   and exact-but-wrong trusted pins. A correct PR-head pin cannot rescue
   a bad base. Show that failure precedes tool use.

## Non-goals

No version ranges, project overrides, automatic upgrades, tool installation
by the CLI, new package managers, arbitrary command hooks, capability
resolver changes, or migration of unrelated toolchains. No workflow
activation or publication.
