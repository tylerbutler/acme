# Onboarding evidence and release boundaries

The December 2026 rehearsal compared Acme with existing Rust and Gleam projects
without installing target changes or activating workflows. Keep authored CI,
release preparation and publication independently selectable. Retain the
incumbent writer until a replacement demonstrates parity.

Use [tracker #233](https://github.com/tylerbutler/acme/issues/233) for findings,
task status and follow-up decisions. This note preserves cross-cutting evidence;
it does not authorize implementation, adoption, settings changes or publication.

The [library-only cargo-dist qualification](cargo-dist-library-qualification.md)
records #364's pinned native generation, custom-publisher and plan probes.
Explicit library tags work locally. Native skip/announce settings and a narrow
linter compatibility exception provide a viable follow-up path without edited
generated workflows. The library adapter is not yet qualified for adoption.
That finding is separate from #365's existing `rust_coordinated` authorization
defect; neither task establishes hosted publication parity.

## What the rehearsal established

The policy-only rehearsal used
[Acme v0.7.0](https://github.com/tylerbutler/acme/tree/0ce9f88ce010afa2f5162bf71f93ce20305aded9)
in disposable copies. Separate offline probes used
[later source](https://github.com/tylerbutler/acme/tree/dc7d96a7b30e165fe4a47b656c809e6ee37148c9).
A matching version string does not prove that a tag contains later features.

Local render/init/sync checks establish deterministic file handling, not hosted
workflow parity. YAML lint and command parsing do not prove execution. Shell
gate simulations do not establish GitHub matrix or cancellation behavior.
Doctor leaves authored CI structure and execution `UNVERIFIED`; successful
PR checks do not prove publication.

No project adopted Acme through this rehearsal. The
[three-project rollout](https://github.com/tylerbutler/acme/issues/201) needs its
own target acceptance, live release-intent evidence and real Release N to
Release N+1 upgrade. A rejected mismatched pin is not upgrade evidence.

## Shelf: matching payloads can have different archive digests

The [Shelf v1.2.1 release](https://github.com/tylerbutler/shelf/releases/tag/v1.2.1)
belongs to commit `01e7b9176da630daf9a40d82fbd677beb0005fde`.
Comparison of its [build artifact](https://github.com/tylerbutler/shelf/actions/runs/48705963149),
[publisher run](https://github.com/tylerbutler/shelf/actions/runs/48705963186)
and [Hex download](https://repo.hex.pm/tarballs/shelf-1.2.1.tar) found:

| Object | SHA-256 |
| --- | --- |
| Release SBOM and embedded `priv/shelf.cdx.json` in both archives | `a4acbc6b8e624e4ed7de49a8ea0f8ef9d86af4e0bcd9073b9205f8aa00d0343c` |
| CI build archive | `58856261d6e6c99f5c414545255a156acbb7c0be7aef1e2577409b2ec33f33c0` |
| Published Hex archive | `adbb1f7a579423f17b9da6fbb4dafb0e6fb63b29078784e5969c4c62dc3d576d` |

All 22 unique inner file names and bytes, `metadata.config` and `VERSION`
matched. Archive order, timestamps and header checksums differed. Verification
restricted to Shelf's build workflow, main ref and release merge passed for
the SBOM and build archive; the repository attestation lookup for the Hex
digest returned HTTP 404. The comparison found matching content, but did not
establish provenance for the exact Hex download. Do not republish 1.2.1 to fill
that evidence gap.

Preserve caller and artifact boundaries when comparing CI: Shelf's sampled PR
produced the SBOM alone; its main build produced the Hex archive and SBOM with
attestation. A later green release run skipped publication and tagging.
Replacing a callable workflow or moving an artifact across events can break
release behavior despite a green final CI job.

## Hex: content evidence is not uploader identity

The [recorded design decision](https://github.com/tylerbutler/acme/issues/231#issuecomment-7821999250)
accepts verified content without claiming exclusive uploader identity or that
CI built the registry archive. For the proposed single-root pilot, only a fresh,
trusted `matched` report for the reserved package/version can advance.
Independently check public docs, equality of the report/Hex/download SHA-256,
and byte equality of the embedded SBOM with the retained original.
The report cannot authenticate its own origin.

Keep the original run, approved merge, reservation and artifact evidence.
Reject missing or uncertain evidence, competing writers and outcomes other
than verified `matched`. A later skip or matching download cannot repair an
uncertain original write. Before finalization, verify the CycloneDX subject,
predicate, signer and source.

Permit bounded Trellis retries only after confirmed non-writes, such as a
transient process-start failure or explicit rate-limit rejection, with fresh
public and staged-state checks. Recover rejected docs alone against unchanged
package bytes; do not reupload the package. A timeout, lost response or absent
version does not establish a non-write. Use bounded reads and human
reconciliation instead of replaying publication.

The [merged upstream contract](https://github.com/tylerbutler/trellis/blob/984e3a8f65d0fb677a56639a9a953538aea24900/website/src/content/docs/docs/publishing.mdx)
defines `matched`, `skipped`, `staged`, `blocked`, `failed` and `unknown`.
Merged code and offline fixtures do not qualify a released tool, hosted signing,
artifact transfer or recovery. Consult the tracker for reconciliation and
qualification work before relying on this design.

## Local reversibility does not establish operational rollback

The Shelf policy rehearsal added a config, ownership record and ruleset fixture
to a disposable copy. All 205 original files, including 17 workflow-directory
files, stayed unchanged. Sync refused edited owned files and restored missing
ones. Applying and reversing the three-file preview restored a fresh copy.

Disabling the sole merge module failed validation on v0.7.0, so module removal
was not a rollback route. For real adoption, compare current bytes and preserve
later edits before reviewing a revert of all three additions. Sync offers no
transactional rollback. This rehearsal changed no remote state and therefore
did not test reversal of settings, activation or publication.
