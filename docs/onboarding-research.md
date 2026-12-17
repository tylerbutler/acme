# Rust and Gleam onboarding research

Research snapshot: 17 December 2026.
[Tracker #233](https://github.com/tylerbutler/acme/issues/233) holds follow-ups;
[task #242](https://github.com/tylerbutler/acme/issues/242) covers this record.
This research does not authorize implementation, adoption, settings changes,
agent activation, signing or publication.

Keep authored CI, release preparation and publication independently selectable.
For now, retain existing workflows where Acme has not demonstrated parity.
Select one writer for each release branch and one publisher for each package.
Public examples below describe comparisons, not adoption recommendations.

## Evidence boundaries

| Evidence | What it establishes | What remains unknown |
| --- | --- | --- |
| [Acme v0.7.0](https://github.com/tylerbutler/acme/tree/0ce9f88ce010afa2f5162bf71f93ce20305aded9) | The rehearsal built this tagged source and exercised local render, init, sync and read-only doctor in disposable copies. | No target adopted Acme through this rehearsal. |
| [Probe base dc7d96a](https://github.com/tylerbutler/acme/tree/dc7d96a7b30e165fe4a47b656c809e6ee37148c9) | Offline probes exercised later module composition and generated CI. | The tag does not contain these later capabilities; a matching version string cannot establish feature parity. |
| [Doctor fix #230](https://github.com/tylerbutler/acme/pull/230), merged as `7633d65` | Main contains the module-selection correction after the probe base. | Merge alone does not establish a supporting published binary or target acceptance. |
| Open Acme/Actions proposals and merged Trellis report support | Reviewable contracts, upstream code and offline experiments. | No released report support or qualified end-to-end hosted signer, recovery path or production cutover. |

These are recorded experiment results, not a fresh execution of downstream
tests. YAML lint, command parsing and shell gate simulations each answer a
smaller question than a hosted workflow run. A successful PR check does not
prove publication. Doctor leaves authored CI structure and execution
`UNVERIFIED`; it does not enforce author/path policy, model separation or token
scopes.

The narrower [rollout #201](https://github.com/tylerbutler/acme/issues/201)
still requires its three named projects, live release-intent evidence and a
real Release N to Release N+1 upgrade. The broader comparisons under #233 do
not meet those criteria. A rejected mismatched pin proves rejection, not an
upgrade. Repeat qualification with two real approved tags and matching binaries;
do not substitute same-version main for Release N+1.

## Findings and next decisions

Each linked issue records its reproduction and acceptance checks. Reproduce
offline cases from the pinned probe base in disposable copies, with agents and
live release operations off. Keep source manifests and authored workflows
unchanged when comparing output.

| Follow-up | Recorded evidence and reproduction | Limit and next decision |
| --- | --- | --- |
| [#229](https://github.com/tylerbutler/acme/issues/229), fixed by [#230](https://github.com/tylerbutler/acme/pull/230): module selection | Twelve cases crossed Rust CLI/Gleam library, generated/existing CI, and labels/forms/both with CI and merge off. Render/init/sync passed; doctor inspected unselected assets and failed against a fake GitHub reader. | Main has the fix. Qualify a released binary before independent-module adoption; retain global settings checks and selected-asset failures. |
| [#234](https://github.com/tylerbutler/acme/issues/234): isolated Python | Both Trellis release-intent templates failed Python discovery in six isolated mise probes across dewdrop, tty and shelf pin sets. Creating the isolated pin exposed Python 3.11.13. | Discovery did not test installation. Fix both templates, preserve project tool files and verify failure handling; [#227](https://github.com/tylerbutler/acme/pull/227) supplies related Changie prior art. |
| [#235](https://github.com/tylerbutler/acme/issues/235): workspace commands | Against lattice root manifests, Trellis 1.8.2 rejected both generated `trellis test` forms with exit 2; authored `trellis run test` forms parsed. The rendered YAML passed actionlint. | No workspace tasks ran. Verify actual Erlang/JavaScript member coverage, workspace-only members, exclusions and failing-member gates before replacement. |
| [#236](https://github.com/tylerbutler/acme/issues/236): checkout credentials | Inspecting Rust and Gleam renders found all five checkout steps missing `persist-credentials: false`, despite clean actionlint results. | Require the explicit setting across generated variants and setup checkouts. Preserve action pins and the existing-CI ownership boundary. |
| [#237](https://github.com/tylerbutler/acme/issues/237): inbound CI and artifacts | Dewdrop's release caller passes a merge ref; its three CI checkouts use `inputs.ref || github.sha`. Shelf distinguishes PR SBOM output from main archive/provenance output. | Outbound `ci.workflows` calls do not expose an inbound `workflow_call` interface. Decide on a bounded callable variant or retain authored CI; preserve event consumers and independent contexts. |
| [#238](https://github.com/tylerbutler/acme/issues/238): Gleam cells | Tty rendered eight independent OTP/Node cells, but omitted strict builds and moved PTY scripts to one separate job. Mise discovery requested Gleam 1.16.0. | No runtime installation or per-cell execution proved parity. Decide whether authored reusable jobs suffice, then qualify strict builds, PTY conditions and hosted failure/cancellation behavior. |
| [#239](https://github.com/tylerbutler/acme/issues/239): primary Rust compiler | The trellis comparison rendered Rust 1.85 for the primary job, below its 1.88 minimum; the separate MSRV job selected 1.88. | Settle primary-toolchain source and precedence. Verify the actual compiler for format, Clippy and tests separately from the minimum-version check. |
| [#240](https://github.com/tylerbutler/acme/issues/240): labels/forms | The tty comparison found missing labels, a conflicting `bug` description and forms that disable blank issues. Existing issues already used the conflicting label. | Review inherited templates, label usage and the ordinary-task submission route. Choose what to preserve, add or defer without installing metadata. |
| [#241](https://github.com/tylerbutler/acme/issues/241): owner policy review | Four of eight policy-only comparisons failed doctor's Actions-default checks despite ruleset parity. | Keep per-repository evidence private. Review bot dependencies and distinguish token write defaults from PR creation/approval permission; retain settings and defer, or authorize a separate change. |

The extracted final gates accepted only the all-success tuple in 16 Rust and
64 Gleam shell cases. Those simulations do not establish GitHub matrix
aggregation or cancellation behavior. Tty exposed `workflow_call`, but the
sample had no local caller; absence of a local caller does not exclude external
consumers.

## Shelf: archive comparison and rollback

At [shelf `6f7bdd8d`](https://github.com/tylerbutler/shelf/tree/6f7bdd8d2b6d6a2d0904108fe20ad72db77fe395),
the policy-only rehearsal added `factory/factory.toml`,
`factory/managed-files.json` and `.github/rulesets/main.json` to a disposable
copy. Acme owned only the ruleset fixture. All 205 original files, including
17 workflow-directory files, stayed unchanged. Repeat render and sync checks
were clean. This comparison did not transfer CI, agent or publication ownership.

The [PR sample, tylerbutler/shelf#140](https://github.com/tylerbutler/shelf/pull/140),
produced the SBOM artifact alone. The
[main build](https://github.com/tylerbutler/shelf/actions/runs/48706417648)
produced `shelf-hex` and `shelf-sbom` and completed attestation. A later green
release run skipped publication and tagging. Preserve `build.yml` calling
`ci.yml`, the push-only archive guard and the incumbent publisher.

The [v1.2.1 release](https://github.com/tylerbutler/shelf/releases/tag/v1.2.1)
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
matched. Archive order, timestamps and header checksums differed.
Verification restricted to the repository's build workflow, main ref and release
merge passed for the SBOM and build archive; the repository attestation lookup
for the Hex archive digest returned HTTP 404. This establishes neither changed
source nor a missing SBOM. It leaves provenance for the exact Hex download
unproved. If required, qualify one archive or attest verified registry bytes
before cutover. Do not republish 1.2.1.

The rehearsal also refused edited owned files and restored missing ones.
Disabling the sole merge module failed validation on v0.7.0, so module removal
was not a rollback route. Applying and reversing the three-file preview on a
fresh copy restored its original inventory. For real adoption, compare current
bytes and preserve later edits before reviewing a revert of all three additions.
Sync offers no transactional rollback; this rehearsal changed no remote state.

## Hex SBOM decisions and proposal gaps

The [recorded design decision](https://github.com/tylerbutler/acme/issues/231#issuecomment-7821999250)
accepts **verified content**, without claiming uploader identity.
A CycloneDX statement would bind the retained original SBOM
to the exact downloaded Hex archive. It would not prove who uploaded it,
exclusive authorship, served docs content or that CI built those archive bytes.
Known competing publishers or conflicting evidence still stop automation.

For the proposed single-root pilot, retain trusted merged-PR selection,
serialization, the version-absence check, native Gleam package/docs publication,
qualified revisions and original evidence. Bind a fresh `trellis.publish/1`
report with exactly one approved package/version to the trusted run, attempt,
merge, reservation and artifact. The report cannot authenticate its own origin.

Only a trusted `matched` result can advance, after independent package/version
and public-docs checks. The downloaded whole-archive SHA-256 must equal both
the report digest and Hex's outer checksum. Validate the archive with bounded
reads and compare its embedded SBOM byte-for-byte with the retained original.
Do not require equality with the CI archive digest. Verify the isolated signer's
signature, revision, repository, source, subject and predicate before tagging,
release reconciliation or completion.

The retry choice permits **bounded retries after confirmed non-writes** within
one coordinator operation. Only Trellis retries transient process-start failures
or explicit Hex rate-limit rejections, after rechecking public and staged state.
Docs-only recovery must preserve package bytes and confirm absent public/staged
docs; it must not upload the package again. Absence alone does not prove a
non-write. Timeouts, lost responses and uncertain writes permit bounded reads
and human reconciliation, not publication replay. A later skip or matching
download cannot replace missing original evidence.

Upstream merged
[tylerbutler/trellis#229](https://github.com/tylerbutler/trellis/pull/229) as
[`984e3a8f`](https://github.com/tylerbutler/trellis/blob/984e3a8f65d0fb677a56639a9a953538aea24900/website/src/content/docs/docs/publishing.mdx).
The report contract
includes `matched`, `skipped`, `staged`, `blocked`, `failed` and `unknown`.
For this pilot, every result except independently verified `matched` stops
advancement. Read failure reports for reconciliation; neither a report nor a
successful rerun alone authorizes signing or finalization. Upstream describes
staged-upload reruns, but the coordinator must not adopt them as blind recovery
from an uncertain write. Upstream reports offline coverage, not live Hex upload
qualification. The latest release,
[v1.8.2](https://github.com/tylerbutler/trellis/releases/tag/v1.8.2),
does not contain report support.

Open PR [#232](https://github.com/tylerbutler/acme/pull/232) at `79ef94a`
for [#231](https://github.com/tylerbutler/acme/issues/231), and
[tylerbutler/actions#68](https://github.com/tylerbutler/actions/pull/68) still
reflect the earlier `published`/one-attempt contract at this snapshot.
[tylerbutler/actions#69](https://github.com/tylerbutler/actions/issues/69)
tracks offline alignment with content matching and safe retries. Reconcile the
spec and prototype before accepting either as the selected contract.
[#217](https://github.com/tylerbutler/acme/issues/217) and draft
[#218](https://github.com/tylerbutler/acme/pull/218) remain separate coordinator
work; do not introduce a second publisher.

Activation still needs a released qualified Trellis version, trusted immutable
artifact transfer, real cryptographic verification and hosted publisher/signer/
finalizer recovery qualification. The Actions prototype keeps live opt-in
blocked and uses fixture adapters for those boundaries. Offline simulations
cannot establish hosted isolation or permission compatibility. Preserve opt-out
behavior and the incumbent writer until a separately approved handoff.
