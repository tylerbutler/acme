# Coordinated Rust and Hex releases

**Status: proposed for human review. Implementation needs owner approval.**

The reconciliation tracked in
[#292](https://github.com/tylerbutler/acme/issues/292) makes
[spec 0032](0032-trellis-release-execution.md) the canonical proposed Trellis
execution contract. It replaces this document's conflicting Trellis
configuration, SBOM, permission and recovery requirements. The Rust contract
below is unchanged. This documentation change does not implement the
replacement or unblock [#273](https://github.com/tylerbutler/acme/issues/273).

The owner-approved
[#377 amendment](https://github.com/tylerbutler/acme/issues/377#issuecomment-8140800186)
against default-branch `f6fc313e0deb0595bb4505cfb3bba742aef41bc2`
was superseded by the owner-approved native-first amendment in spec 0032.
Trellis owns native generation and release behavior; Acme supplies thin
integration adapters and external input/output validation. Task A retains
standalone legacy intent and fails closed for canonical execution.
Follow spec 0032 for that staged boundary; the Rust contract remains unchanged.

## Goal

Extend the built-in `release` module (`github-release-execution`) to support:

- Rust releases to several destinations through `rust_coordinated`.
- Trellis releases under the unified `trellis` contract in spec 0032,
  replacing the implemented legacy `trellis_hex` interface through an explicit
  migration.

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
separate Acme check and status workflows. The prospective Trellis implementation
owns only its thin adapter assets, as specified by spec 0032, never native
generated workflows.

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
3. `"trellis"`: the proposed canonical integration under spec 0032, including
   `git_only`, `hex`, `mixed`, workspace recovery and native qualification.
   These describe native lifecycle combinations, not an Acme `release_mode`
   field. Trellis-native configuration remains project-owned; Acme supplies thin
   adapters and tracks validated native input/output hashes. Do not silently accept
   or convert the legacy `trellis_hex` name or table in the replacement.

The former `trellis_hex` table and its historical requirements are preserved
in the [pre-reconciliation revision](https://github.com/tylerbutler/acme/blob/c81367ca43047d5ae60242b98ad225e9c9312032/docs/specs/0029-multi-target-release-execution.md).
They remain useful migration evidence, not a second proposed execution
contract.

## Approved release commit

Resolve the approved release PR's `merge_commit_sha`. Use that exact commit for
checkouts, tags, artifacts and publication calls. Do not substitute current
branch `HEAD`.

## Hex SBOM evidence

Follow [spec 0032's SBOM contract](0032-trellis-release-execution.md#hex-sbom-evidence).
Selecting `sbom_package` requires the full generation, verification,
attestation and attachment path. An empty selection disables that path.
There is no independent `require_sbom_attestation` switch.

This explicitly replaces the former promise that disabling attestation
preserves SBOM generation, checks, attachments and caller permissions.
Migration must disclose that change; do not describe the two interfaces as
behaviorally identical. The initial required-attestation pilot remains one
root Hex package, not general workspace or native attestation qualification.

### Single-package pilot

Use the canonical pilot limits, exact tools, original SBOM bytes and native
`trellis.publish/1` evidence in spec 0032. A matching published package proves
content equality, not exclusive uploader identity or CI build provenance.
Trellis 1.9.0 being released does not establish hosted qualification.

### Events and reruns

Publish only from a trusted closed, merged release PR. Manual dispatch belongs
to preparation, not publication. Retain the approved merge and original
evidence on recovery; follow
[the canonical recovery rules](0032-trellis-release-execution.md#recovery-and-migration).

### Publish, verify and finish

Acme's module workflow orchestrates pinned native publication, qualified
package/SBOM verification steps, isolated signing and finalization. Trellis
owns publication mechanics and retries; Acme adds no alternate package
uploader or archive parser. Required signing must succeed before tags,
release assets and completion. A failed post-publication step does not roll
back Hex or prove release completion.

### Recovery and migration

The receipt-chain requirement is replaced by recovery using retained original
publisher outputs and the original SBOM artifact. Signing can repeat after
verification. Lost or expired evidence stops automatic recovery; rerunning a
publisher that returns `skipped` cannot manufacture `matched` evidence.

Retire the old direct-publishing helper only through spec 0032's explicit
ownership handoff. Preserve edited-file conflicts and authored publishers.
Do not delete project-owned configuration or imply a snapshot owns it.

## Failures and retries

The Rust responses remain:

| Failure state | Required response |
| --- | --- |
| Existing tag points to a commit other than `merge_commit_sha` | Reject before any publish or release write. Do not move or delete the tag. |
| Exact crate version exists on crates.io; `cargo-dist` or a later step failed | Skip crate publication. Resume the remaining destinations for the same `merge_commit_sha`. |

For Trellis, use the canonical retry/recovery contract in spec 0032. Preserve
workspace partial-release and lockfile-follow-up recovery without treating an
already-public package as new SBOM signing evidence. A timeout, lost response,
unknown outcome or later matching download does not authorize another upload.

## Native qualification (`slate`)

Preserve the existing qualified revision, archive digest and original SBOM
digest/bytes checks under
[spec 0032's native qualification contract](0032-trellis-release-execution.md#workspace-and-native-qualification).
The unified baseline must not drop native or workspace behavior merely
because the initial required-attestation pilot is narrower.

## Preflight, permissions and doctor

- For `rust_coordinated`, check `Cargo.toml`, `CHANGELOG.md` and any configured
  `cargo-dist` prerequisites. Reject overlapping release workflows.
- Store secret names only. Do not read or log secret values.
- Keep `doctor` read-only. Check owned release files, action pins and configured
  secret names. Report hosted publication and qualification runs as `UNVERIFIED`.
- `doctor --fix` must reject `rust_coordinated` before contacting GitHub.
- Trellis preflight, external snapshots, scoped module-job permissions
  and read-only doctor behavior are defined only in spec 0032. No static
  result proves effective hosted permissions, artifact retention or release
  execution.

## Acceptance criteria

1. Existing `cargo-dist` configs parse, validate and render unchanged. Existing
   Rust and Python tests pass.
2. `rust_coordinated` renders deterministic `acme-release.yml` and `release.py`.
   It enforces destination order, skips published crates on retry, rejects tags
   at another commit, and passes `tag` and `commit_sha` to `post_publish_workflow`.
3. Canonical Trellis workspace acceptance preserves dependency order, package
   tags, partial-release recovery and failed lockfile-PR recovery.
4. Canonical native qualification rejects wrong/stale `qualified_sha`,
   changed archive or original SBOM bytes and failed qualification. Recovery
   stays at the original revision.
5. Switching release implementations preserves ownership and edited-file
   conflict checks. Do not leave two active publishers (Review Focus 5).
6. Spec 0032 replaces the previous Trellis SBOM content-evidence criterion.
   Different archive timestamps or member order do not imply different
   package content; only the required native and independent evidence permits
   signing.
7. Spec 0032 defines the native-tool validation and boundary evidence required
   for malformed or conflicting package/SBOM inputs. No Acme-owned archive
   parser or success-shaped fallback substitutes for those checks.
8. Spec 0032 replaces the former SBOM opt-out and caller-permission promises.
   Required signing failure, cancellation or skipping blocks completion.
9. Spec 0032 replaces custom receipt-chain recovery with retained-evidence
   recovery and fail-closed behavior on evidence loss. Do not claim exactly-once
   signing or recovery through a full publisher rerun.
10. Existing Rust fixtures stay unchanged. Do not add generic hooks or weaken
    workspace/native qualification. Hosted signing and cross-job permissions
    remain unverified until separately qualified.

The old criteria 6-10 cited by #273 must not be used as if their conflicting
policy still governed the unified implementation. That issue needs a
separately approved scope revision or replacement tasks after reconciliation;
this authoring change does not assign or unblock it.
