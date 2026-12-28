# Coordinated Rust releases

**Status: proposed for human review. Implementation needs owner approval.**

**Trellis:** [spec 0032](0032-trellis-release-execution.md) defines Trellis
releases. This spec covers only `rust_coordinated`.

## Goal

Extend the built-in `release` module (`github-release-execution`) to support:

- Rust releases to several destinations through `rust_coordinated`.

The `cargo-dist` implementation follows
[spec 0020's ownership amendment](0020-github-release-execution.md#proposed-cargo-dist-ownership-and-acme-integration-amendment-review-only).
This document's `rust_coordinated` contract is unchanged by that replacement.
Neither documentation amendment changes the currently installed binary.

## Ownership and configuration

`[acme.modules.release]` is the only release-execution owner, named
`github-release-execution`. For `rust_coordinated`, it owns
`.github/workflows/acme-release.yml` and `.github/acme/release.py`. It also
owns `dist-workspace.toml` when
`rust_coordinated.cargo_dist = "generated"`. The `cargo-dist` implementation
does not own cargo-dist config or generated files; it additionally owns
separate Acme check and status workflows.

Set `implementation` to one of these values:

1. `"cargo-dist"`: Rust CLI releases under
   [spec 0020](0020-github-release-execution.md), including its ownership and
   handoff amendment.
2. `"rust_coordinated"`: Rust releases for `trellis` and `tiny-update-check`.
   Configure `[acme.modules.release.rust_coordinated]`:
   - `crates_io`: `bool`, default `true`. Publish to crates.io with the secret
     named by `crates_io_token_secret`, default `"CARGO_REGISTRY_TOKEN"`.
   - `crates_io_token_secret`: a secret name matching `^[A-Z][A-Z0-9_]*$`,
     without the `GITHUB_` prefix.
   - `cargo_dist`: optional `"existing"` | `"generated"`. The generated option
     also requires `binary` and `include`.
   - `post_publish_workflow`: optional local reusable workflow at
     `./.github/workflows/<name>.yml`, such as
     `./.github/workflows/publish-homebrew-tap.yml` for `trellis`. Call it after
     creating the tag and GitHub Release. Pass `tag` and `commit_sha`;
     do not use `secrets: inherit`.
   - Release order: verify the approved release PR's `merge_commit_sha`;
     create or verify `v<version>`; publish the crate; run `cargo-dist` if
     configured; create or update the GitHub Release; then call
     `post_publish_workflow` if configured. Reject a tag at another commit.
     Skip crate publication if that exact version already exists on crates.io.

## Approved release commit

Resolve the approved release PR's `merge_commit_sha`. Use that exact commit for
checkouts, tags, artifacts and publication calls. Do not substitute current
branch `HEAD`.

## Failures and retries

The Rust responses remain:

| Failure state | Required response |
| --- | --- |
| Existing tag points to a commit other than `merge_commit_sha` | Reject before any publish or release write. Do not move or delete the tag. |
| Exact crate version exists on crates.io; `cargo-dist` or a later step failed | Skip crate publication. Resume the remaining destinations for the same `merge_commit_sha`. |

## Preflight, permissions and doctor

- For `rust_coordinated`, check `Cargo.toml`, `CHANGELOG.md` and any configured
  `cargo-dist` prerequisites. Reject overlapping release workflows.
- Store secret names only. Do not read or log secret values.
- Keep `doctor` read-only. Check owned release files, action pins and configured
  secret names. Report hosted publication and qualification runs as `UNVERIFIED`.
- `doctor --fix` must reject `rust_coordinated` before contacting GitHub.

## Acceptance criteria

1. Existing `cargo-dist` configs parse, validate and render unchanged. Existing
   Rust and Python tests pass.
2. `rust_coordinated` renders deterministic `acme-release.yml` and `release.py`.
   It enforces destination order, skips published crates on retry, rejects tags
   at another commit, and passes `tag` and `commit_sha` to `post_publish_workflow`.
3. Switching release implementations preserves ownership and edited-file
   conflict checks. Do not leave two active publishers (Review Focus 5).
4. Existing Rust fixtures stay unchanged. Do not add generic hooks.
