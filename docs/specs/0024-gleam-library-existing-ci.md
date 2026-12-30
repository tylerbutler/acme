# Gleam library preset with existing CI

**Status: implemented in [#213](https://github.com/tylerbutler/acme/pull/213).
[Schema 2](0035-factory-config-v1.md#schema-2-amendment) removed the `profile` and
`languages` fields and the empty CI lists shown below. The rules for existing CI and
authored Gleam files still apply.**

## Goal and scope

Support a single-language Gleam library with authored GitHub Actions CI, so a
project such as `tylerbutler/shelf` can use acme without generated CI.
Use the existing preset selection and CI ownership model from
[spec 0014](0014-rust-library-preset.md), the existing-CI command and safety
precedent in [spec 0018](0018-existing-rust-cli-compatibility.md), and the
namespaced configuration in [spec 0019](0019-namespaced-factory-config.md).
Spec 0019's implementation was human-merged in
[#184](https://github.com/tylerbutler/acme/pull/184).
Gleam remains deferred by [spec 0013](0013-builtin-factory-presets.md) and
the standing preset pause. This proposal does not lift that pause.

Add one built-in combination rather than a new preset field or an external
package. Reuse shared existing-CI handling instead of copying a Rust preset or
generating a placeholder workflow. Existing Rust CLI and library behavior,
including generated output bytes and doctor fixtures, must not change.
Coordinate with [#180](https://github.com/tylerbutler/acme/issues/180) if it
changes shared existing-CI handling; its completion is not a prerequisite.

## Configuration and validation

Resolve the preset from the approved configuration, not from discovered files:

```toml
[acme]
profile = "library"
languages = ["gleam"]

[acme.modules.ci]
enabled = true
management = "existing"
gate = "required-status-check"
required_checks = ["CI"]
commands = []
step_names = []
provides = ["ci"]
```

This is an excerpt, not a complete configuration. The owner must use the
literal required-check contexts from the target repository, not infer them from
workflow or job names. The issue's `ci.mode` refers to
`acme.modules.ci.management` in the current namespaced contract.

- Accept exactly `profile = "library"`, `languages = ["gleam"]` and
  `acme.modules.ci.management = "existing"` with enabled CI. Apply the same
  L3, disabled automatic dispatch and review, human merge, deferred-module,
  capability and other library guardrails as the Rust library preset.
- In existing mode, require `gate = "required-status-check"`, one or more
  distinct, nonempty literal required-check names without leading or trailing
  whitespace or any control characters, and empty `commands` and `step_names`.
  Preserve names and their order exactly in ruleset contexts.
- Reject Gleam library with `management = "generated"`, including the default
  when the field is omitted. The error must say that Gleam generated CI is
  unsupported and direct the user to configure existing CI.
- Reject `profile = "cli"` with `languages = ["gleam"]` with an error that
  identifies Gleam CLI as unsupported and points to the supported Gleam library
  existing-CI combination. Reject mixed, duplicate and other unsupported
  language combinations before writes; do not silently select a preset.
- Preserve schema version 0, strict nested validation and the open profile and
  language string fields. Rust parsing and generated schema must agree. Keep
  the namespaced document and existing version-pin and init activation rules.

## Root-aware preflight

For the Gleam preset, `init`, `render`, `sync`, `sync --check`, read-only
`doctor`, and `compile` must check these two inputs at the checkout root
(the command's current repository root), not at the config file's parent or
the render or compile destination:

| Input | Requirement |
| --- | --- |
| `gleam.toml` | Present, readable regular file at the root |
| `.github/workflows/ci.yml` | Present, readable regular authored workflow |

Use `render::read_regular` or the same safety contract for each input:
reject symlink files, symlink directory components, non-regular files,
non-directory ancestors and read errors. Treat a missing input, including
`read_regular` returning `None`, as an error naming the path and telling the
user to prepare the authored file. Check both before creating outputs or
changing the checkout; `sync --check` never writes.
Read-only doctor reports a failed local preflight. `doctor --fix` rejects as
specified below regardless of whether the files exist.

Unlike Rust library existing CI in spec 0014, this preset requires a safe
read of the fixed workflow path. A project with CI only at another path must
prepare `.github/workflows/ci.yml` before using this preset; arbitrary workflow
path configuration is outside this scope.

These are presence and safe-read checks only. Do not parse `gleam.toml`, infer
package or compiler settings, validate YAML or workflow semantics, execute
Gleam, Git, project scripts or authored CI, or walk unrelated project trees.
Empty regular files satisfy this bounded preflight; their suitability remains
the owner's responsibility. No `Cargo.toml`, Cargo lockfile, Rust toolchain or
Rust source is required for this preset. Pure config planning remains free of
filesystem access. `compile` retains its existing compiler and review
requirements; this preflight does not execute the target project's CI.

## Ownership, commands and doctor

Enabled existing CI provides the existing `ci` capability but owns no CI
output paths. Render and sync must not generate, adopt, compare, overwrite or
delete the authored workflow or `.github/actions/setup-rust/action.yml`.
Apply the existing selected inventory for other modules and preserve authored
config bytes and non-owned files. Init copies only the approved config as
already specified and does not activate agents. Existing compiled-input
validation and binding remain in force when agent modules are enabled.

Sync must retain the existing generated-to-existing handoff guard: if the
managed-files record owns generated CI paths, fail before any write with manual
handoff guidance. Reject unsafe or invalid records and unsafe target paths as
before. Switching from another existing-CI preset must not acquire authored
CI paths; preserve existing conflict and exact-byte adoption rules for other
managed outputs. These rules do not authorize an automatic migration.

After local preflight, read-only doctor checks the selected managed assets,
configured ruleset contexts and supported repository settings under the
existing contract. Report both `unverified.ci.existing-workflow` and
`unverified.ci.existing-execution` as `UNVERIFIED`, as for Rust library existing
CI. The required safe-read establishes only that the specified path is a
readable regular file; it does not verify that it is a valid, effective or
executed CI workflow. Job names, events, action pins, toolchains, coverage and
actual run results remain unverified. Do not treat matching check names as
proof of execution. Missing inputs, managed drift and required API failures
still fail; unverified semantics alone do not fail doctor.

Reject `doctor --fix` for this preset with actionable guidance to use
read-only doctor and apply reviewed settings changes manually. Reject before
any GitHub API read or write, even when local preflight would also fail.
No live adoption, remote repair or agent activation is authorized here.

## Bounded implementation task

**Task:** Implement the Gleam library existing-CI preset described above,
including focused tests and directly related support documentation. This is
one implementation task, not authorization for other presets.

**Prerequisites:** Human merge of this implementation-ready spec and
verification of its coverage, the human-merged
[#184](https://github.com/tylerbutler/acme/pull/184), and the standing
authorization and duplicate-work checks in
[AGENTS.md](../../AGENTS.md#build-authorization). No separate implementation
issue currently exists. A maintainer must identify and link the bounded
implementation issue, obtain an owner decision lifting the preset pause for
this slice, and establish an applicable build route before work starts. Spec
merge alone does not waive the pause or the standing linked-task requirement.
The proposed lifecycle in [spec 0022](0022-spec-implementation-issue-lifecycle.md)
is not an installed handoff and does not create that issue.

**Acceptance scenarios:**

1. Valid namespaced Gleam library existing-CI configuration selects the
   preset; generated or omitted management, Gleam CLI, mixed languages and
   invalid existing-CI inputs fail with actionable errors before writes. Schema
   and parser agree, and existing Rust cases and golden outputs remain intact.
2. With the two regular files at the checkout root, all six root-aware commands
   pass the Gleam preflight without Rust inputs. Alternate config and output
   paths do not change the root. Missing, unreadable, symlinked and non-regular
   inputs or unsafe ancestors fail before any output or checkout changes, and
   check mode writes nothing. Existing partial-I/O and concurrent-writer limits
   still apply after preflight.
3. Render, init, sync and repeat sync/check preserve authored CI bytes and
   record no CI-owned files. A Rust-library generated-to-Gleam existing change
   with recorded CI ownership fails before writes with handoff guidance. Tests
   also cover cross-preset existing-CI transitions, conflicts and unsafe
   ownership records without deleting or adopting authored CI.
4. Fake-remote doctor tests verify selected assets and exact ruleset contexts,
   both `UNVERIFIED` reports, and failure on preflight, settings drift or API
   errors. A transport that rejects all calls proves `doctor --fix` rejects
   before GitHub access, including with missing local inputs.
5. Focused command, schema and regression tests plus `just check` pass. Support
   documentation describes only implemented behavior and its evidence limits;
   no live target execution or remote mutation is needed for these checks.

**Non-goals:** Generated Gleam CI, Erlang/OTP matrices, Hex publishing,
multi-language repositories, Gleam CLI, expanded `doctor --fix`, target
onboarding or releases, remote provisioning, workflow activation and dispatch.
Implementation remains human-merged under L3. Any live adoption or repair
requires separate owner approval.
