# Coordinated multi-destination release execution contract

**Status: proposed for human review. Specification only; implementation requires
explicit owner authorization.**

## Goal and boundary

Extend the single built-in `release` module (`github-release-execution`) to
support coordinated multi-destination Rust publication (`rust_coordinated`) and
Trellis/Hex publication for single-package, multi-package workspace, and
native-component Gleam repositories (`trellis_hex`), while preserving the
existing `cargo-dist` contract in [spec 0020](0020-github-release-execution.md)
without regression.

## Single execution owner and selection

`[acme.modules.release]` remains the sole release-execution owner
(`github-release-execution`). It owns `.github/workflows/acme-release.yml` and
`.github/acme/release.py` (plus `dist-workspace.toml` only when `cargo-dist`
or `rust_coordinated` sets `dist_config = "generated"`).

`implementation` selects one of:

1. `"cargo-dist"`: unchanged [spec 0020](0020-github-release-execution.md)
   Rust CLI binary-distribution contract.
2. `"rust_coordinated"`: coordinated Rust publication for `trellis` and
   `tiny-update-check`, configured via `[acme.modules.release.rust_coordinated]`:
   - `crates_io`: `bool` (default `true`). Publishes to crates.io using the
     configured `crates_io_token_secret` (default `"CARGO_REGISTRY_TOKEN"`).
   - `crates_io_token_secret`: secret name matching `^[A-Z][A-Z0-9_]*$` without
     `GITHUB_` prefix.
   - `cargo_dist`: optional `"existing"` | `"generated"` (with `binary` and
     `include` when `"generated"`).
   - `post_publish_workflow`: optional local reusable workflow path
     `./.github/workflows/<name>.yml` (for example
     `./.github/workflows/publish-homebrew-tap.yml` for `trellis`), called
     after tag and GitHub Release creation with explicit `tag` and `commit_sha`
     inputs and no `secrets: inherit`.
   - Ordering and idempotency: verify approved release PR `merge_commit_sha` ->
     create or verify tag `v<version>` (rejecting any existing tag pointing to
     a different commit) -> publish crate (skip if exact version already
     published on crates.io) -> run `cargo-dist` if configured -> create/update
     GitHub Release -> call `post_publish_workflow` if configured.
3. `"trellis_hex"`: Trellis/Hex publication for `shelf`, `tty`, `lattice`, and
   `slate`, configured via `[acme.modules.release.trellis_hex]`:
   - `workspace`: `bool` (default `false`; `true` for multi-package Trellis
     workspaces like `lattice`).
   - `hex_api_key_secret`: secret name (default `"HEX_API_KEY"`).
   - `app_id_secret`: secret name (default `"RELEASE_APP_ID"`).
   - `app_private_key_secret`: secret name (default `"RELEASE_APP_PRIVATE_KEY"`).
   - `lockfile_refresh`: `bool` (default `false`; `true` for `lattice` to open
     a scoped follow-up lockfile refresh PR after workspace publication).
   - `require_sbom_attestation`: `bool` (default `false`; `true` for `shelf`,
     `lattice`, and `slate`).
   - `qualification_workflow`: optional local reusable workflow path
     `./.github/workflows/<name>.yml` (for `slate` native qualification).

## Authoritative release identity

Execution never substitutes current branch `HEAD` for an approved release
revision. Every publisher resolves the approved release PR's `merge_commit_sha`
and pins all checkouts, tags, artifacts, and publication calls to that exact
commit.

## Partial-failure and retry contract

| Failure state | Required retry behavior |
| --- | --- |
| Existing tag points to a different commit than `merge_commit_sha` | **Reject** before any publish or release write. Never move or delete an existing tag. |
| Crate already published on crates.io at exact version, `cargo-dist` or post-publish failed | **Skip** crate publish; **resume** remaining destinations for the same `merge_commit_sha`. |
| Workspace package A published and tagged (`A-vX.Y.Z` -> `merge_commit_sha`), dependent package B failed | **Skip** package A; **resume** dependency-ordered publication starting at package B (Review Focus 3). |
| Workspace publication succeeded, follow-up lockfile PR failed | **Skip** already-published packages; **retry** lockfile PR creation only. |
| Qualification workflow failed or returned `qualified_sha != merge_commit_sha` | **Reject** before Hex publish or tag creation (Review Focus 4). |
| Downloaded archive or SBOM SHA-256 differs from qualified digest | **Reject** before Hex publish or tag creation (Review Focus 4). |
| Recovery run for a previously qualified native release | **Verify** original `qualified_sha`, archive digest, and original SBOM digest/bytes rather than regenerating from current `main` (Review Focus 4). |

## Native qualification handoff (`slate`)

When `trellis_hex.qualification_workflow` is set:

1. `acme-release.yml` calls the local reusable workflow with
   `commit_sha: <merge_commit_sha>` (unprivileged build context; never passes
   `HEX_API_KEY` or `secrets: inherit`).
2. The qualification job must emit five required outputs: `qualified_sha`,
   `archive_artifact`, `archive_sha256`, `sbom_artifact`, and `sbom_sha256`.
3. The publication job verifies `qualified_sha == merge_commit_sha`, downloads
   the exact artifacts, verifies both SHA-256 digests against the qualification
   outputs, preserves the original SBOM bytes for attestation/release upload,
   and only then publishes to Hex and creates the release tag.

## Preflight, permissions, and doctor

- `rust_coordinated` preflight verifies `Cargo.toml` and `CHANGELOG.md` (plus
  `cargo-dist` prerequisites when `cargo_dist` is set) and rejects overlapping
  release workflows.
- `trellis_hex` preflight verifies `gleam.toml` with `[tools.trellis]`, root
  mise config with an exact Trellis pin, and local `qualification_workflow`
  existence when configured.
- Secret fields carry secret *names* only; never log or read values.
- `doctor` checks owned release files, action pins, and configured secret names
  (read-only) and reports hosted publication and qualification execution as
  explicit `UNVERIFIED`.
- `doctor --fix` rejects `rust_coordinated` and `trellis_hex` before contacting
  GitHub.

## Acceptance criteria

1. Legacy `cargo-dist` configs parse, validate, render, and pass existing Rust
   and Python tests unchanged.
2. `rust_coordinated` renders deterministic `acme-release.yml` and `release.py`,
   enforces destination ordering, skips already-published crates on retry,
   rejects tag-to-different-commit conflicts, and passes explicit `tag` and
   `commit_sha` to `post_publish_workflow`.
3. `trellis_hex` workspace mode preserves dependency order, package-scoped tags
   (`<pkg>-v<ver>`), partial-failure resumption, and follow-up lockfile PR
   retry (Review Focus 3).
4. `trellis_hex` with `qualification_workflow` rejects wrong/stale
   `qualified_sha`, tampered archive digest, changed original SBOM bytes, and
   failed qualification, and recovers cleanly at the original revision
   (Review Focus 4).
5. Switching between release implementations respects exact ownership and
   edited-file conflict checks without leaving two release writers active
   (Review Focus 5).
