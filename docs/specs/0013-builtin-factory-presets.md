# Built-in factory presets

**Status: bounded Rust-library delivery; other presets remain paused.**
[Spec 0014](0014-rust-library-preset.md) merged in #161. #116/#117 retain their
bounded scope, prerequisites and recorded approvals. This roadmap does not
authorize implementation or reopen pending work.
[Proposed ADR 0002](../adr/0002-modular-factory-composition.md) describes built-in
composition and presets as defaults, not a new schema or broader build approval.
Automatic dispatch stays paused. The [PR review pilot](0017-pr-review-handoff.md)
continues alongside the [project-readiness sequence](0001-bootstrap.md#project-readiness-sequence).

## Goal

Expand acme beyond Rust CLI projects with built-in factory presets. Support
Rust CLI, Rust library, TypeScript library, Gleam library and Astro website
projects. Keep the deterministic engine and human approval rules shared.

Rust CLI is the current supported preset, not the long-term product boundary.
This plan does not make the other presets available or promise all five in the
next release. Existing Rust-only command behavior remains unchanged until
authorized implementation lands.

## Approaches and decision

Use built-in presets first. New presets ship with acme and its versioned
templates, checks and fixtures. This keeps compatibility and review within
the existing release boundary.

Presets propose defaults for a supported project; they do not require a complete
pipeline or overwrite approved config. Keep capability, implementation, asset
ownership and evidence separate as proposed in ADR 0002. Human responsibilities
need no dummy automation module; existing automation is not a manual step.
Specific supported selections and checks still need implementation contracts.

Versioned external packs would let users add project types without an acme
release, but need distribution, pinning, compatibility and trust rules.
Defer that public contract until concrete use cases show what it must expose.
Executable plugins are not part of this plan.

## Shared engine and preset boundaries

Keep these responsibilities shared:

- Approved config, schema and binary version validation.
- Deterministic output planning and compiled workflow input validation.
- Module dependencies, exact output ownership and safe render/sync behavior.
- Factory policy, agent stages and human approval requirements.
- Common GitHub assets and settings checks where their behavior is unchanged.

Each built-in preset supplies project prerequisites, language or framework
setup, selected CI ownership and supported command validation. Merged spec 0014
defines existing-CI mode with required-check configuration and no CI asset
ownership, while retaining generated-CI defaults. Doctor checks selected
assets and repository settings; a matching context does not verify authored
workflow semantics or actual executed results.

Project purpose and language/framework are distinct concerns. A library is
not a language, and Astro is not interchangeable with every TypeScript
project. Support explicit combinations, not an unrestricted cross-product.
Decide exact config fields and identifiers in the implementation contract;
this plan does not change `profile = "cli"` or `languages = ["rust"]`.

Reuse the current module catalog and ownership mechanisms where possible.
Do not introduce a public plugin API or a generic provider resolver merely
to support the first additional preset. Keep command validation explicit;
broader project support does not authorize arbitrary shell execution.

## Delivery sequence

Keep the #116-before-#117 dependency and recorded build approvals. Follow
[build authorization](../../AGENTS.md#build-authorization) for future work;
a qualifying human spec merge needs no second build approval.
Keep both acceptance contracts unchanged by this architecture
proposal. A supporting release and tiny-update-check onboarding follow as
separate reviewed work, retaining existing CI/tooling. Existing-CLI
compatibility is proposed separately in
[spec 0018](0018-existing-rust-cli-compatibility.md) for trellis onboarding
building on merged #117 (#164), as the
[readiness sequence](0001-bootstrap.md#project-readiness-sequence) describes.

The table below retains the broader preset direction, not a mandate to finish
all presets before using the factory. The TypeScript contract and later
language/framework work remain deferred. Their designs supply no build approval.

Preset fixtures and second-project runs test portability; they do not replace
self-use evidence or prove reduced development effort. This changes the
roadmap, not current workflow enablement or approvals. Automatic dispatch
remains paused.

| Slice | Target | What it proves |
| --- | --- | --- |
| Baseline | Rust CLI | Existing output and behavior stay compatible |
| 1 | [Rust library](0014-rust-library-preset.md) | Project purpose can change without changing language |
| Deferred | [TypeScript library](0015-typescript-library-preset.md) | Shared factory behavior works outside Cargo |
| Deferred | Gleam library | Another toolchain fits the established boundary |
| Deferred | Astro website | Framework-specific checks fit a non-library project |

Rust CLI/library fixtures alone do not prove non-Rust support. Retain the
TypeScript slice as a future non-Rust qualification without making it a
prerequisite for the two real Rust projects. A modular direction does not
justify a universal extension interface or arbitrary provider support.

Before each slice, verify authorization under a human-merged bounded
implementation contract and satisfy its prerequisites. Historical merges and
this roadmap do not supply that authorization. Each contract must select the
supported project layout, toolchain and package-manager versions, lockfile
rules, CI commands, owned paths and config compatibility behavior. It must
state which existing files and authored project inputs the preset requires.

## Acceptance scenarios

1. Each preset has a representative local project fixture and reviewed golden
   output. The same approved inputs produce the same bytes. Existing Rust
   CLI golden output remains unchanged unless a separate change is approved.
2. Missing prerequisites and unsupported combinations fail explicitly before
   writes. A non-Rust preset does not require Cargo or Rust setup merely
   because the shared engine was first built for Rust.
3. Each preset supports render, init, sync and read-only doctor consistently.
   A second sync is clean, and `sync --check` writes nothing. Tests use local
   fixtures and fake remote state; no live activation follows from success.
4. A supported preset change removes only recorded, unmodified managed
   outputs that are no longer needed. Conflicting or edited files block the
   change before writes. Authored source and unrelated files remain intact.
   Version and ownership compatibility must be explicit, not inferred.
5. Before claiming broader support, verify both Rust library and TypeScript
   library through the shared engine. Run `just check` and the focused
   checks defined by each slice's contract.

## Scope and non-goals

This is a planning update, not approval to implement any slice, create
remote sample repositories, or run paid tests. Current release and adoption
requirements still apply.

Do not add package installation, package publication, website deployment,
workflow activation or remote provisioning as an implicit effect of a preset.
Generated CI may use the dependency setup approved by its slice's contract.
Workspace and monorepo support need their own explicit scope; the new preset
names alone do not enable them.

Do not implement third-party pack loading, executable plugins, automatic
preset detection or arbitrary language/profile combinations in this phase.
Publishing and deployment automation remain separate from library and
website factory support.
