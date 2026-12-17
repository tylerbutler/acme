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
     `lattice`, and `slate` only after separate qualification and explicit
     adoption approval; repository names never enable it).
   - `qualification_workflow`: optional local reusable workflow path
     `./.github/workflows/<name>.yml` (for `slate` native qualification).

## Authoritative release identity

Execution never substitutes current branch `HEAD` for an approved release
revision. Every publisher resolves the approved release PR's `merge_commit_sha`
and pins all checkouts, tags, artifacts, and publication calls to that exact
commit.

## Published Hex SBOM evidence

This amendment retains `[acme.modules.release.trellis_hex]` and the
`github-release-execution` owner. It does not introduce an implementation named
`trellis`, a second release owner or a generic execution hook. The alternative
configuration and manual-dispatch proposal in
[#217](https://github.com/tylerbutler/acme/issues/217) and
[draft #218](https://github.com/tylerbutler/acme/pull/218) requires reconciliation
before implementation; this amendment does not adopt that proposal or change
spec 0027.

Three evidence types have different meanings:

| Evidence | Claim and limit |
| --- | --- |
| Attestation whose subject is an SBOM file | Identifies that file; does not bind it to a package downloaded from Hex. |
| CI build provenance | Describes the artifact CI produced; does not establish that CI built a different registry tarball. |
| Published-package SBOM attestation | Uses the Hex tarball's outer SHA-256 as subject and the validated CycloneDX document as predicate. It binds that document to those downloaded bytes, not to the contents of every source file. |

With `require_sbom_attestation = false`, preserve existing caller generation,
SBOM checks and attachments without adding signing permissions or implicitly
enabling this policy. With `true`, require all checks below. A CI export may
differ from the registry tarball in timestamps or member order. Do not compare
their hashes for equality, normalize either archive, or manufacture build
provenance for registry bytes.

### Single-root pilot and coordinator boundary

The initial required-attestation path supports exactly one approved root Hex
package. Resolve its literal name and version from the trusted release PR's
`merge_commit_sha`, not from a repository name or current `main`. Pass that
name as `sbom_package` and the existing boolean as the shared coordinator's
explicit `require_sbom_attestation` input. Both require a reviewed compatible
full-SHA workflow pin. Setting `sbom_package` alone never enables the policy.
Use the existing Trellis path to `gleam publish --yes`, including its native
package checks and documentation upload; never add a second package writer.

Before any publication, reject missing or ambiguous exact tool pins, unsupported
workflow revisions, conflicting release-intent settings, overlapping publishers,
and modes that cannot enforce the complete policy. Use exactly one regular root
`mise.toml` or `.mise.toml` and reuse the exact-pin parsing contract from
[spec 0026](0026-release-intent-module.md). Accept `trellis` or
`github:tylerbutler/trellis`, and `licence_audit` or
`github:tylerbutler/licence_audit`; reject both identifiers for either tool.
Accept literal string or table-form `version` pins, including an exact approved
`licence_audit` prerelease. Require exact Gleam and Erlang pins as well.
Required Trellis versions must provide a qualified native publication-outcome
interface. Trellis 1.8.2 is not assumed to provide that interface.
The pilot excludes `git_only`, mixed publication, non-root packages, workspaces
and custom native execution. These exclusions do not remove the broader
workspace or native requirements below: their migration remains blocked until
each complete qualification and recovery path is independently supported.

The supported publication event is a closed, merged, same-repository release PR
to the configured base from the configured release branch. Fetch trusted PR
state and verify the event's merge SHA against it. Reruns must retain the
original repository, approved merge, caller and reusable workflow revisions,
and original evidence chain. A new run or attempt is not a new publication
authorization. Neither `github.sha` alone nor a caller-supplied `release_sha`
establishes approval.

At coordinator review revision
`b4980d28d8c7ad0044fc2d3fdff208cb5aa2a112` in `tylerbutler/actions`,
`publish` and `complete` require the merged-PR event; `workflow_dispatch` is
reserved for preparation. An Acme caller requiring manual publication dispatch
is blocked until a compatible upstream contract or explicit owner-approved
narrower event contract exists. Do not route a dispatch through preparation to
publish. Preserve `release_sha`, `publication_state`, `complete`,
`preparation_eligible` and the existing `trellis/release` status interface.
Preparation remains owned by `release_intent`; a failed or incomplete release
must not trigger it.

### Publication, verification and finalization

1. Validate the original CycloneDX 1.6 JSON, root package/version, dependency
   inventory and scopes against approved manifests and lock data. Keep the
   export-inclusion check and retain the original JSON bytes, not a regenerated
   or reformatted document.
2. Before the write, upload an immutable original-SBOM artifact and release record
   bound to repository, merge SHA, package/version, tag, caller/coordinator
   revisions, run ID/attempt and SBOM digest. Retain the immutable artifact ID
   from the upload result outside the archive. Require recoverable evidence and
   a trusted reservation before publication.
3. Observe the version absent, then allow one native package write attempt.
   Require trusted per-package `published`, `skipped` or `unknown` outcomes;
   only confirmed `published` for the selected package permits fresh signing.
   A skip, command exit code, log substring, registry presence, timeout or docs
   failure cannot establish publication ownership. An uncertain write requires
   human reconciliation, never an automatic second write.
4. Fetch exact Hex release metadata and the registry tarball. Validate package,
   version and docs availability, and compare the entire download's SHA-256
   with Hex's outer release checksum before parsing. Stream exactly one regular
   `contents.tar.gz` and one regular `priv/<package>.cdx.json`. Reject duplicate
   names and aliases, links, non-regular entries, missing entries, truncated
   compression and excessive input or decompression. Use explicit reviewed read,
   member-count and size limits and bounded read retries without filesystem
   extraction or re-entering the publisher. Require embedded SBOM byte equality
   with the retained original. The checksum proves consistency with Hex, not
   independent build provenance.
5. In a separate signing job, validate artifact/run origin and all transferred
   digests against the immutable record. The signer has no product checkout,
   project script execution, Hex secrets or App credentials. Use the reviewed,
   full-SHA `actions/attest` SBOM interface with the verified tarball as
   `subject-path` and original JSON as `sbom-path`. Grant only required job
   permissions; validate the reusable caller's permission ceiling as well.
   Keep signing permissions out of build and publication jobs.
6. Verify the signature and the expected repository, signer workflow/revision,
   approved release source, subject SHA-256 and predicate type
   `https://cyclonedx.org/bom`. Require JSON equality between predicate and
   original SBOM, while retaining the original bytes separately. A SLSA
   statement, attestation on the SBOM alone, or valid signature for another
   subject, signer, revision or predicate fails this gate.
7. Only then verify or create the tag at the approved merge, reconcile the
   GitHub Release and attach the original SBOM byte-for-byte. Reject conflicting
   tags and duplicate or different assets without moving tags or overwriting
   assets. Mark `trellis/release` completed and allow subsequent preparation
   only after every required stage succeeds. Missing, failed, skipped or
   cancelled required jobs must reach the failure reporter even when downstream
   jobs did not run.

A post-publication failure can leave a package available to consumers on Hex.
Do not report rollback, release completion or attestation success in that state.

### Recovery and migration

Persist separate immutable publication, signing and finalization receipts.
Each references the original upload ID/digest/run, the preceding receipt and
the release identity. Verify origin using GitHub run and artifact metadata;
the progress status alone is not evidence. Resume only missing steps under the
original approved workflow revisions. Reuse an existing valid matching
attestation. Missing, expired, conflicting or unverifiable evidence stops
automatic recovery. Never regenerate the original from current `main`, infer
ownership of a pre-existing version or newly attest an old completed release
as a fresh publication.

Migration keeps `.github/workflows/acme-release.yml` and
`.github/acme/release.py` under `github-release-execution`. The incumbent
`trellis_hex` helper cannot remain an alternate publication path. A separately
reviewed handoff must retire its direct writer and every overlapping authored
writer in the same adoption change, preserving edited-file conflict checks.
Do not remove an authored workflow automatically. Any retained helper must be
non-publishing; the shared coordinator remains the sole writer.

Activation is default-off and separate from rendering. No caller permission
changes, credentials, target cutover or live release follow from this amendment.
The existing Shelf caller may qualify the shared coordinator independently of
Acme migration, without replacing its publisher. Before a write, rollback keeps
the previous caller; after a write, freeze and reconcile before future cutover.
No historical backfill or republishing is part of this contract.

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
| Hex accepts a write but the client times out or docs fail | **Stop** before signing, tagging or automatic republishing; require human reconciliation of the uncertain outcome. |
| Confirmed Hex publication, later required signing/tagging/attachment failed | **Verify** original receipts and identity; resume only missing work, never the package write. |
| Missing/expired original SBOM artifact or conflicting signer/workflow revision | **Stop** automatic recovery without regenerating evidence or marking completion. |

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

These pre-publication checks remain mandatory independently of the published
Hex checks. The qualified native archive and the outer Hex tarball are distinct
objects with distinct digests. Post-publication verification cannot replace
native qualification. When required attestation is selected, tag creation
also waits for the published-package verification and attestation above.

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
- For required Hex attestation, local checks include exact tool/workflow pins,
  coordinator wiring and declared caller/job permissions. Report incorrect
  local wiring as drift and hosted signing, permission effectiveness, artifact
  retention and publication results as `UNVERIFIED` without direct evidence.
  Static inspection is not proof of successful issuance or recovery.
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
6. A synthetic package with different CI and registry timestamps/member order
   passes when Hex's outer checksum and the original embedded SBOM match. The
   proposed subject equals the downloaded tarball digest, not the CI digest.
   Historical fixtures are read-only and never backfilled.
7. Wrong package/version, malformed metadata, missing docs after bounded retries,
   checksum or SBOM tampering, duplicate/aliased or non-regular members, truncated
   compression and inputs above reviewed limits fail without verified outputs.
   Test each limit at its boundary and above. Reject before publication when
   knowable then; otherwise no signing, tag, release finalization or success.
8. Wrong subject/signer/revision/predicate, provenance-only evidence and failed,
   skipped or cancelled required signing block completion and preparation.
   Unrelated PRs, untrusted SHAs or a second eligible package produce zero writes.
9. Interrupt after original upload, Hex acceptance, signing and tagging, then
   retry twice. Observe one package write and one release with original evidence,
   or a reconciliation stop for uncertain ownership; lost/expired evidence and
   revision conflicts stop recovery without overwrite or a second publisher.
10. Existing opt-out callers retain behavior and permission requirements; legacy
    Rust fixtures remain unchanged. No generic hooks or weaker workspace/native
    qualification are introduced. Hosted issuance and cross-job permissions
    require separately authorized verification before activation.
