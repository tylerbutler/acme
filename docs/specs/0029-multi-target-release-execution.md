# Coordinated Rust and Hex releases

**Status: proposed for human review. Implementation needs owner approval.**

## Goal

Extend the built-in `release` module (`github-release-execution`) to support:

- Rust releases to several destinations through `rust_coordinated`.
- Trellis/Hex releases for single-package, workspace and native-component Gleam
  projects through `trellis_hex`.

The `cargo-dist` implementation follows
[spec 0020's ownership amendment](0020-github-release-execution.md#proposed-cargo-dist-ownership-and-acme-integration-amendment-review-only).
This document's `rust_coordinated` and `trellis_hex` contracts are unchanged
by that replacement.

## Ownership and configuration

`[acme.modules.release]` is the only release-execution owner, named
`github-release-execution`. It owns `.github/workflows/acme-release.yml` and
`.github/acme/release.py`. It also owns `dist-workspace.toml` when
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
3. `"trellis_hex"`: Trellis/Hex releases for `shelf`, `tty`, `lattice` and `slate`.
   Configure `[acme.modules.release.trellis_hex]`:
   - `workspace`: `bool`, default `false`. Use `true` for multi-package Trellis
     workspaces such as `lattice`.
   - `hex_api_key_secret`: secret name, default `"HEX_API_KEY"`.
   - `app_id_secret`: secret name, default `"RELEASE_APP_ID"`.
   - `app_private_key_secret`: secret name, default `"RELEASE_APP_PRIVATE_KEY"`.
   - `lockfile_refresh`: `bool`, default `false`. For `lattice`, use `true` to
     open a scoped lockfile refresh PR after workspace publication.
   - `require_sbom_attestation`: `bool`, default `false`. For `shelf`, `lattice`
     and `slate`, enable it only after separate qualification and explicit
     adoption approval. A repository name does not enable it.
   - `qualification_workflow`: optional local reusable workflow at
     `./.github/workflows/<name>.yml`, for native qualification such as `slate`'s.

## Approved release commit

Resolve the approved release PR's `merge_commit_sha`. Use that exact commit for
checkouts, tags, artifacts and publication calls. Do not substitute current
branch `HEAD`.

## Hex SBOM evidence

Keep `[acme.modules.release.trellis_hex]` and the `github-release-execution`
owner. Do not add a `trellis` implementation, another release owner or a generic
execution hook. Before implementation, resolve the differences with the
configuration and manual-dispatch proposal in
[#217](https://github.com/tylerbutler/acme/issues/217) and
[draft #218](https://github.com/tylerbutler/acme/pull/218).
This amendment does not adopt that proposal or change
[spec 0032](0032-trellis-release-execution.md).

The three kinds of evidence make different claims:

| Evidence | What it proves |
| --- | --- |
| Attestation on an SBOM file | Identifies the file, but does not link it to a package downloaded from Hex. |
| CI build provenance | Describes the artifact CI produced. It does not prove CI built a different registry tarball. |
| SBOM attestation on the published package | Links the validated CycloneDX document to the downloaded Hex tarball. The subject uses the tarball's outer SHA-256; the predicate contains the SBOM. It does not verify the contents of every source file. |

With `require_sbom_attestation = false`, keep existing caller generation, SBOM
checks and attachments. Do not add signing permissions or enable the policy.
With `true`, require all checks below.

CI and Hex archives can differ in timestamps or member order. Do not require
equal hashes, normalize the archives or create build provenance for bytes that
CI did not build.

### Single-package pilot

Start with one approved root Hex package. Read its literal name and version
from the trusted release PR's `merge_commit_sha`, not the repository name or
current `main`. Pass the name as `sbom_package` and the configured boolean as
`require_sbom_attestation` to the shared coordinator. Use a reviewed, compatible
workflow pinned to a full commit SHA. `sbom_package` alone does not enable
attestation.

Keep the existing Trellis call to `gleam publish --yes`, including native
package checks and docs upload. Do not add another package publisher.

Before publication, reject missing or ambiguous tool pins, unsupported workflow
revisions, conflicting release-intent settings, overlapping publishers and
modes that cannot enforce all required checks.

Require exactly one regular root `mise.toml` or `.mise.toml`. Reuse the exact-pin
parser from [spec 0026](0026-release-intent-module.md). Accept `trellis` or
`github:tylerbutler/trellis`, and `licence_audit` or
`github:tylerbutler/licence_audit`. Reject configs that use both names for the
same tool. Accept literal string pins or tables with a literal string `version`,
including an exact approved `licence_audit` prerelease. Require exact Gleam
and Erlang pins too.

Require a qualified Trellis version that supplies the
[`trellis.publish/1` report contract](https://github.com/tylerbutler/trellis/blob/984e3a8f65d0fb677a56639a9a953538aea24900/website/src/content/docs/docs/publishing.mdx#hex-publish-reports)
and safe retries below. The merged report format does not qualify a released
version or prove hosted signing and recovery. Do not assume Trellis 1.8.2
provides that interface. This follows the
[recorded decision](https://github.com/tylerbutler/acme/issues/231#issuecomment-7821999250);
it does not authorize implementation or activation.

The pilot excludes `git_only`, mixed publication, non-root packages, workspaces
and custom native execution. Keep the workspace and native requirements below.
Do not migrate those modes until their full qualification and recovery paths
have passed separate checks.

### Events and reruns

Publish only for a closed, merged release PR from the configured release branch
to the configured base in the same repository. Fetch trusted PR state and
compare its merge SHA with the event. On reruns, keep the original repository,
approved merge, caller and reusable workflow revisions, and evidence chain.
A new run or attempt does not authorize another publication. Neither
`github.sha` alone nor a caller's `release_sha` proves approval.

In coordinator revision `b4980d28d8c7ad0044fc2d3fdff208cb5aa2a112` in
`tylerbutler/actions`, `publish` and `complete` require the merged-PR event.
`workflow_dispatch` supports preparation only. Block callers that require
manual publication dispatch until upstream supports it or the owner approves
a narrower event contract. Do not use preparation dispatch to publish.

Keep `release_sha`, `publication_state`, `complete`, `preparation_eligible` and
the `trellis/release` status interface. `release_intent` still owns preparation.
A failed or incomplete release must not trigger preparation.

### Publish, verify and finish

1. Validate the original CycloneDX 1.6 JSON against the approved manifests and
   lock data. Check the root package/version, dependency inventory and scopes,
   and inclusion in the export. Keep the original JSON bytes; do not regenerate
   or reformat them.
2. Before publication, upload an immutable original-SBOM artifact and a release
   record with the repository, merge SHA, package/version, tag,
   caller/coordinator revisions, run ID/attempt and SBOM digest. Keep the upload
   result's immutable artifact ID outside the archive. Confirm that recovery
   can retrieve the evidence and that the run holds a trusted reservation.
3. Under that reservation, check that the version is absent from public and
   staged Hex state before starting one trusted publication operation. Use
   credentials that can read the relevant stages; hidden or unverifiable stages
   cannot establish absence. Require a fresh `trellis.publish/1` report from
   that operation, bound by trusted run/artifact metadata to the original
   approved run, merge and reservation. Use a new report path outside package
   directories. Require exactly one entry in `packages`, with the selected
   root `package` and `version`. Only `matched` may advance to verification.
   It requires Gleam-confirmed package and docs uploads, public docs, and
   Trellis's inner-checksum comparison with the upload's Gleam output.
   Stop on `skipped`, `staged`, `blocked`, `failed`, `unknown`, unrecognized
   outcomes, missing/stale/malformed/incomplete evidence or a competing writer.
   An exit code, log text or existing registry version cannot substitute for
   the original report. A later public match does not resolve an uncertain
   write. Apply only the bounded Trellis retries below; never replay the whole
   publication after a timeout or lost response.
4. Fetch that Hex release's metadata and tarball. Check package, version and
   independently confirm public docs; the report does not identify the served
   docs. Before parsing, require report `sha256` = Hex outer release checksum =
   independently downloaded whole-tarball SHA-256. Stream exactly one regular
   `contents.tar.gz` and one regular `priv/<package>.cdx.json`.
   Reject missing entries, duplicate names
   or aliases, links, non-regular entries, truncated compression and excessive
   input or decompression. Set reviewed read, member-count and size limits.
   Bound read retries; do not extract files to disk or call the publisher again.
   Require the embedded SBOM to match the original bytes. These checks establish
   content equality, not exclusive uploader identity or CI build provenance.
   Another publisher can upload identical bytes; any known conflict stops
   signing and finalization.
5. Use a separate signing job. Check artifact/run origin and transferred digests
   against the immutable record. Do not check out product code, run project
   scripts or pass Hex secrets or App credentials in that job. Use the reviewed,
   full-SHA `actions/attest` SBOM interface: the verified tarball is `subject-path`, and
   the original JSON is `sbom-path`. Grant only required job permissions.
   Check that the reusable caller permits them. Do not give build or publication
   jobs signing permissions.
6. Verify the signature, repository, signer workflow/revision, approved release
   source, subject SHA-256 and predicate type `https://cyclonedx.org/bom`.
   Require the predicate to equal the original SBOM as JSON; keep the original
   bytes too. Reject SLSA-only evidence, an attestation on the SBOM alone, or a
   valid signature for the wrong subject, signer, revision or predicate.
7. After those checks pass, verify or create the tag at the approved merge,
   create or verify the GitHub Release, and attach the original SBOM bytes.
   Reject conflicting tags and duplicate or different assets. Do not move tags
   or overwrite assets. Mark `trellis/release` complete and allow preparation
   only after all required stages succeed. Report missing, failed, skipped or
   cancelled required jobs as failures, even if downstream jobs did not run.

A failure after publication can leave the package available on Hex. Do not
report rollback, release completion or attestation success in that state.

### Recovery and migration

Save separate immutable receipts for publication, signing and finalization.
Each must reference the original upload ID/digest/run, the previous receipt and
the release identity. Check their origin through GitHub run and artifact
metadata. A progress status alone is not evidence.

Resume only missing verification, signing or finalization steps under the
original approved workflow revisions after validating the original `matched`
report, reservation and content evidence. Do not rerun publication to obtain a
replacement report. Reuse an attestation only after verifying its signer,
source, CycloneDX predicate and subject against the original evidence.
Stop automatic recovery if evidence is missing, expired, conflicting or
unverifiable. Do not regenerate the original
from current `main`, infer uploader identity from an existing version or attest
an old completed release as a new publication. A later matching download or a
`skipped` report cannot repair a missing or uncertain original result.

Keep `.github/workflows/acme-release.yml` and `.github/acme/release.py` under
`github-release-execution`. During a separately reviewed adoption change,
retire the current `trellis_hex` helper's direct publisher and all overlapping
authored publishers. Preserve edited-file conflict checks; do not remove authored
workflows automatically. Any helper kept after migration must not
publish. The shared coordinator must be the only publisher.

Leave activation off by default and separate from rendering. This amendment
does not approve permission changes, credentials, target migration or live
releases. Shelf can qualify the shared coordinator through its existing caller
without waiting for Acme migration or replacing its publisher. Before a write,
rollback means keeping the previous caller. After a write, stop and resolve
the incomplete release before changing callers. Historical backfill and
republishing are out of scope.

## Failures and retries

For the required-attestation pilot, only Trellis may retry confirmed non-writes
inside the reserved operation, within reviewed `publish.retry` attempt and
backoff bounds. Before each retry, recheck public and staged state. A transient
failure to start Gleam or an explicit Hex rate-limit rejection can qualify only
when no package write took effect and the version remains absent in both
states. A timeout, lost response or missing public version alone is not proof
of a non-write; allow read-only checks, not another upload.

If Hex explicitly rejects only the docs upload, Trellis may retry
`gleam docs publish` from the same prepared package within those bounds.
First verify unchanged public package bytes and no public or staged docs;
then recheck the package digest and public docs after the retry. Do not repeat
the package upload. Uncertain docs acceptance stops the operation. Only a
fresh final `matched` report and all independent checks can permit signing.
These rules do not change the separate workspace recovery contract.

| Failure state | Required response |
| --- | --- |
| Existing tag points to a commit other than `merge_commit_sha` | Reject before any publish or release write. Do not move or delete the tag. |
| Exact crate version exists on crates.io; `cargo-dist` or a later step failed | Skip crate publication. Resume the remaining destinations for the same `merge_commit_sha`. |
| Workspace package A published and tagged (`A-vX.Y.Z` -> `merge_commit_sha`), but dependent B failed | Skip A. Resume at B in dependency order (Review Focus 3). |
| Workspace publication succeeded, but the lockfile PR failed | Skip published packages. Retry only lockfile PR creation. |
| Qualification failed or returned `qualified_sha != merge_commit_sha` | Reject before Hex publication or tag creation (Review Focus 4). |
| Downloaded archive or SBOM digest differs from its qualified digest | Reject before Hex publication or tag creation (Review Focus 4). |
| Retrying a qualified native release | Verify the original `qualified_sha`, archive digest and SBOM digest/bytes. Do not regenerate from current `main` (Review Focus 4). |
| Hex write times out, its response is lost, or docs acceptance is uncertain | Stop before signing, tagging or republishing. A later public match does not resolve uncertainty; require human review. |
| Confirmed non-write after a transient Gleam start failure or explicit Hex rate-limit rejection | Only Trellis may retry within bounds after public and staged absence checks under the same reservation. |
| Package accepted, but only docs were explicitly rejected | Trellis may retry docs alone within bounds after unchanged-package and public/staged docs absence checks. Require final `matched` evidence. |
| Report is `skipped`, `staged`, `blocked`, `failed`, `unknown`, unrecognized or invalid; or a competing writer is detected | Stop before signing or finalization. Do not replace original evidence with a later public match or replay the operation. |
| Original `matched` and content evidence are verified; required signing, tagging or attachment failed | Verify original receipts and release identity. Resume only missing work; verify signer, source, CycloneDX predicate and subject before finalization. Do not repeat the package write. |
| Original SBOM artifact is missing/expired, or signer/workflow revisions conflict | Stop automatic recovery. Do not regenerate evidence or mark completion. |

## Native qualification (`slate`)

If `trellis_hex.qualification_workflow` is set:

1. Call the local reusable workflow from `acme-release.yml` with
   `commit_sha: <merge_commit_sha>`. Use an unprivileged build job; do not pass
   `HEX_API_KEY` or use `secrets: inherit`.
2. Require five qualification outputs: `qualified_sha`, `archive_artifact`,
   `archive_sha256`, `sbom_artifact` and `sbom_sha256`.
3. Before Hex publication or tag creation, verify
   `qualified_sha == merge_commit_sha`, download the exact artifacts, and
   check both SHA-256 digests against those outputs. Keep the original SBOM
   bytes for attestation and release upload.

Keep these checks before publication, in addition to the published Hex checks.
The qualified native archive and outer Hex tarball are different objects with
different digests. Checks after publication cannot replace native qualification.
If attestation is required, wait for the published-package checks and attestation
before creating the tag.

## Preflight, permissions and doctor

- For `rust_coordinated`, check `Cargo.toml`, `CHANGELOG.md` and any configured
  `cargo-dist` prerequisites. Reject overlapping release workflows.
- For `trellis_hex`, check `gleam.toml` for `[tools.trellis]`, the root mise
  config for an exact Trellis pin, and the local `qualification_workflow`
  file if configured.
- Store secret names only. Do not read or log secret values.
- Keep `doctor` read-only. Check owned release files, action pins and configured
  secret names. Report hosted publication and qualification runs as `UNVERIFIED`.
- For required Hex attestation, check exact tool/workflow pins, coordinator
  connections and declared caller/job permissions. Report incorrect local
  connections as drift. Without direct evidence, report hosted signing,
  effective permissions, artifact retention and publication results as
  `UNVERIFIED`. Local checks do not prove signing or recovery works.
- `doctor --fix` must reject `rust_coordinated` and `trellis_hex` before
  contacting GitHub.

## Acceptance criteria

1. Existing `cargo-dist` configs parse, validate and render unchanged. Existing
   Rust and Python tests pass.
2. `rust_coordinated` renders deterministic `acme-release.yml` and `release.py`.
   It enforces destination order, skips published crates on retry, rejects tags
   at another commit, and passes `tag` and `commit_sha` to `post_publish_workflow`.
3. `trellis_hex` workspace mode keeps dependency order and package tags
   (`<pkg>-v<ver>`). It resumes partial releases and retries failed lockfile PR
   creation (Review Focus 3).
4. With `qualification_workflow`, reject wrong/stale `qualified_sha`, a changed
   archive digest, changed original SBOM bytes or failed qualification.
   Recover at the original revision (Review Focus 4).
5. Switching release implementations preserves ownership and edited-file
   conflict checks. Do not leave two active publishers (Review Focus 5).
6. A fixture with different CI and registry timestamps/member order passes when
   a trusted reservation, initial public/staged absence checks and a fresh
   original-run `trellis.publish/1` report select exactly one root package/version
   with `matched`. Independently verify public docs, report/Hex/download digest
   equality and original embedded SBOM bytes. Use the downloaded tarball digest
   as the attestation subject, not the CI digest. Claim content equality, not
   uploader identity or build provenance. Keep historical fixtures read-only;
   do not backfill attestations.
7. Reject wrong package/version, malformed metadata, missing docs after bounded
   retries, changed checksums/SBOMs, duplicate or aliased paths, non-regular
   entries, truncated compression and inputs above the reviewed limits.
   Emit no verified outputs. Test each limit at and above its boundary.
   Reject before publication when possible. Otherwise, block signing, tagging,
   release finalization and success.
8. Wrong subject/signer/revision/source/predicate, provenance-only evidence, and
   failed, skipped or cancelled required signing block completion and preparation.
   Reject every non-`matched` or unrecognized report outcome, stale/malformed/
   incomplete reports, wrong run/reservation/package/version and competing
   writers before signing or finalization. Unrelated PRs, untrusted SHAs or a
   second eligible package cause zero writes.
9. Interrupt after the original upload, Hex acceptance, signing and tagging.
   Attempt recovery twice. Before publication starts, validate the original
   SBOM evidence and reservation; after a valid original `matched`, resume only
   missing verification, signing or finalization. Observe at most one accepted
   package write and one release. Test bounded Trellis retries for confirmed
   non-writes with public/staged absence, and explicitly rejected docs alone
   with unchanged bytes and no public/staged docs. Verify no whole-operation
   replay after timeouts or lost responses, even if a later download matches.
   Staged uploads, uncertain acceptance, lost/expired evidence and revision
   conflicts stop automatic recovery without overwrites or a second publisher.
   Verify signer, source, CycloneDX predicate and subject before finalization.
10. Callers that opt out keep their behavior and permissions. Existing Rust
    fixtures stay unchanged. Do not add generic hooks or weaken workspace/native
    qualification. Before activation, obtain separate approval to verify hosted
    signing and cross-job permissions.
