# GitHub release execution and binary assets

**Status: proposed for owner review. Specification only; no implementation,
activation or publication approval.**

## Goal and basis

Specify the bounded release-execution capability requested in
[#167](https://github.com/tylerbutler/acme/issues/167). A human merges a dedicated
release PR; execution then builds the selected revision, creates a GitHub Release
and attaches downloadable binaries. This path requires no crate publication,
`cargo publish`, crates.io token or publishing account.

Follow [ADR 0002](../adr/0002-modular-factory-composition.md), including the
capability map added in [#165](https://github.com/tylerbutler/acme/pull/165).
Release intent owns change tracking, version selection, notes and release-PR
preparation. Release execution validates that handoff and publishes it.
Changie and Trellis remain undecided intent implementations. Either tool, or a
human preparing the same handoff, can supply the inputs below; this spec claims
no existing adapter.

Acme currently rejects enabled `modules.release`, ships no release module or
workflow, and has `publish = false` in its own Cargo manifest. Its
[manual release procedure](../bootstrap.md#owner-only-m5-release-and-adoption)
records builds and immutable version tags; those records do not establish a
reusable GitHub Release/binary-upload implementation.

### Confirmed requirements and proposed choices

Confirmed requirements are the intent/execution separation, human release-PR
merge trigger, GitHub Release plus binaries, no crates.io dependency, explicit
activation, bounded ownership and revision-bound publication evidence.

The remainder proposes a concrete first implementation. The owner must resolve
the decision table before build approval. Review or merge of this document
alone does not select tools in a target repository or authorize remote changes.
There is no 0.7.0 commitment. Deferred M7 work (#34 / #40), automated provenance,
local workers and operations are not prerequisites.

## Implementation proposal and supported scope

Use ordinary GitHub Actions, native Cargo builds, Python's standard library for
validation/packaging, and `gh` for GitHub API operations. Reuse the current
`cargo build --locked --release --bin ...` release practice. Do not introduce
an agent workflow, LLM invocation, release service or general executor.
Validation, binary build/package and publication are jobs within one execution
module, with different permissions. They do not require separate build,
provenance or operations modules. Keep release intent as the neighboring
responsibility; this slice does not implement its automation.

| Approach | Fit and tradeoff |
| --- | --- |
| Bounded native workflow, proposed | Reuses Cargo and `gh`; a small owned helper must validate the handoff and partial publication |
| cargo-dist | Provides distribution tooling; adoption needs a reviewed pinned version, generated-file ownership and GitHub-only configuration that meets this contract |
| Preserve authored release automation | Valid existing implementation choice under ADR 0002; acme owns no files and does not claim this built-in's execution evidence |

Propose one root Cargo package, `profile = "cli"`, `languages = ["rust"]`, one
explicitly selected binary and default Cargo features. Package and binary names
may differ. Require a committed lockfile, literal package version and concrete
approved Rust toolchain. Preserve `publish = false`; do not require changing
package publishing metadata. Cargo may download build dependencies.

Workspaces, library-only packages, multiple release binaries, custom build
commands/features, cross compilation, signing/notarization, installers, package
managers and prereleases are outside this first implementation. A build may run
reviewed package build scripts in the read-only build job; static validation
does not prove their safety or reproducibility. Unsupported project/config
combinations fail before rendering or publication.

## Release-PR handoff

Propose two project-authored files. Release-intent tooling or the maintainer
updates them in the release PR; execution reads them without taking ownership:

| Path | Contract |
| --- | --- |
| `.github/acme-release.json` | Strict UTF-8 JSON, at most 16 KiB, exactly the fields below, no duplicate keys |
| `.github/acme-release-notes.md` | Nonempty UTF-8 notes, at most 64 KiB; treat content as data |

```json
{
  "schema_version": 1,
  "version": "1.2.3",
  "tag": "v1.2.3"
}
```

These are proposed execution-specific inputs, not a universal module API or a
new intent-tracking format. An adapter needs only to prepare this handoff; it
must not invoke publication. A manually authored release PR is sufficient for
initial qualification without choosing Changie or Trellis.

Validate the following before building and revalidate mutable GitHub facts
before the first remote write:

- The PR changes both handoff files and the root package version. Require a
  literal stable SemVer `MAJOR.MINOR.PATCH`, decimal components without leading
  zeros, and an exact `tag = "v" + version`. Reject suffixes, ranges, whitespace,
  expressions, paths and shell syntax. Require the lockfile's root package
  version to agree. Require a version greater than the first parent's package
  version and any existing stable `vMAJOR.MINOR.PATCH` tag/release; an exact
  retry of this release is the sole exception.
- Resolve release revision `M` from GitHub's merged PR `merge_commit_sha`.
  Support squash merges in this first slice, matching acme's ruleset. Require
  the effective merge policy to allow squash only, `M` to have one parent,
  the PR to belong to the configured repository and its base to match the
  protected default branch. Confirm that `M` remains reachable from it.
  Record `head.sha` and `merge_commit_sha` from the same authenticated merged
  PR response; the trees need not match if the branch advanced before merge.
  Do not build current branch HEAD, a PR head or a moving ref.
- Read the descriptor, notes, Cargo inputs, selected binary entry point,
  toolchain and owned workflow/helper at `M`, using safe relative paths and
  regular-file checks. Require the descriptor/version changes against `M`'s
  parent, not just a label on an ordinary code PR. The descriptor contains no
  self-referential merge SHA; derive `M` from authenticated GitHub observations.
- Resolve an existing tag to its peeled commit, including annotated tags.
  Accept only `M`; fail on a different commit. Never move or delete a tag.
  Permit unrelated historical tags, but reject malformed/conflicting release
  state rather than treating an API failure as absence.

Paginate required API collections. Treat only a confirmed not-found response
as absence; authentication, permission and transient API failures are errors.

Required status checks and human review remain the repository's merge policy.
The execution validator checks supported active PR-only/no-bypass branch
protection and required contexts, and requires their successful results for the
merged PR's reviewed head. Support GitHub Actions check runs with their expected
application identity in this slice, matching the current ruleset contract.
Record those SHAs separately from `M`; do not claim those checks tested the
squash revision or every release requirement.

## Trigger, authorization and activation

Propose `pull_request` with `types: [closed]` targeting the configured default
branch. Ordinary code-PR merges produce an explicit non-release skip, not a
publication success. A PR carrying the configured release label is a candidate:
missing or invalid handoff data must fail, rather than silently skip.

Require `merged = true`, a same-repository head, and GitHub API evidence that
`merged_by` has type `User` and an immutable numeric ID in the owner-approved
release-merger allowlist. Recheck the PR's release label through the API.
Titles, branch names, PR bodies, labels alone, current collaborator status and
the rerun actor do not authorize a release. This is the supported GitHub
human-account observation, not proof that no automation used that account.

Do not add `pull_request_target`, tag-push, ordinary push, `workflow_run`,
issue-comment, schedule or arbitrary `workflow_dispatch` publication paths.
Do not use a privileged follower to consume artifacts from untrusted PR runs.
An authorized maintainer may rerun the original release-merge workflow; it
must validate that same PR, revision and authorization again.

Selection generates assets only. Propose a separate rendered execution switch,
default off, plus repository variable `ACME_GITHUB_RELEASE_ENABLED` requiring
the exact value `true`; missing means off. Both gates must allow execution
before build jobs or remote writes. The owner must approve and perform
activation, create the release label and review repository Actions/token
policy. Rendering, sync, config approval and doctor do none of this. Reruns
must also read the current default-branch execution switch; an old workflow
snapshot must not override its revocation. Check both gates again before
the publication job starts. Record the current policy revision separately from
`M`. The repository variable uses GitHub's job/run context, not a continuously
polled revocation service; the owner must cancel an already running writer.

Use job-level permissions; unspecified permissions are `none`:

| Job | Token permissions and executable scope |
| --- | --- |
| Validate | `contents: read`, `pull-requests: read`, `checks: read`; inspect authenticated PR/ref/check data |
| Build/package | `contents: read`; checkout exactly `M`, no persisted credentials, no publishing token; run Cargo and native smoke checks |
| Publish/verify | `contents: write`, `pull-requests: read`, `checks: read`, `actions: read`; consume only this run's validated artifacts |

Pin third-party Actions by SHA with ratchet comments; pin selected tools and
record actual versions. Avoid shared caches with untrusted PR jobs. Keep the
writer separate from package compilation, build scripts and binary execution.
The writer may run the reviewed release helper, but must not execute downloaded
assets or shell fragments from build outputs or PR fields. Parse values as
typed data; pass arguments without shell evaluation, quote paths and use an
explicit repository on API/`gh` calls. Restrict writes to that repository's
release/tag endpoints. `contents: write` is broader GitHub authority than those
operations; do not describe it as a release-only token.

Use the run's `GITHUB_TOKEN` only. Require no PAT, crates.io secret, package
permission, OIDC token or credential provisioning. If repository policy denies
the required writes, fail with owner guidance; do not seek stronger credentials.

## Proposed targets and artifact contract

Propose this fixed initial matrix using native GitHub-hosted runners:

| Rust target | Runner label | Download |
| --- | --- | --- |
| `x86_64-unknown-linux-gnu` | `ubuntu-22.04` | `B-V-x86_64-unknown-linux-gnu.tar.gz` |
| `x86_64-apple-darwin` | `macos-15-intel` | `B-V-x86_64-apple-darwin.tar.gz` |
| `aarch64-apple-darwin` | `macos-15` | `B-V-aarch64-apple-darwin.tar.gz` |
| `x86_64-pc-windows-msvc` | `windows-2022` | `B-V-x86_64-pc-windows-msvc.zip` |

`B` is the approved binary name and `V` the validated version without `v`.
Restrict `B` to ASCII letters, digits, hyphens and underscores; it must match
the selected Cargo binary. Use versioned OS labels rather than `*-latest`;
GitHub still updates these images. Confirm runner availability and actual
builds during implementation qualification. This table establishes neither an
older-OS support promise nor portable GNU/Linux linkage.

Build `cargo build --locked --release --bin B --target TARGET` at `M` with
the approved toolchain. Each build job runs `B --version` on its native runner,
requires the selected version, and records the result. Fail the release if any
required target fails; do not publish a reduced target set.

Each archive contains the selected executable (`B.exe` on Windows),
`LICENSE-MIT` and `LICENSE-APACHE`, all from `M`, under one `B-V-TARGET/`
directory. Propose MIT/Apache dual-license projects for this first scope;
other license layouts need a reviewed inventory change. Exclude source trees,
tokens and intermediate files. Validate archive entries for path traversal,
symlinks and duplicate names before recording the archive.

Publish exactly four archives, `SHA256SUMS` and `release-evidence.json`.
`SHA256SUMS` lists only the four archives, with SHA-256, two spaces and the
filename, in filename order with LF endings. Evidence records those digests
and the checksum file's digest; it cannot contain its own digest. GitHub's
automatic source archives are not module-owned release assets.

Archive bytes may differ across clean rebuilds because of timestamps or runner
images. Bind evidence to the actual captured bytes; do not promise reproducible
binaries or substitute a fresh build for an already uploaded asset.

## Publication, failures and retries

Serialize publication jobs with one repository-scoped concurrency group and
`cancel-in-progress: false`. Enter it only after release-candidate validation;
ordinary code-PR merges must not compete for it. Recheck remote state after
acquiring it. GitHub may replace pending jobs and does not guarantee FIFO
execution. Report cancellation without claiming publication; use the original
run's authorized rerun path for recovery. This mechanism does not serialize
human or other-tool writers or introduce a release queue.

Only after all required builds, native smoke checks and local asset validation
succeed may the writer create the absent tag at exactly `M`, then create a
draft release with the reviewed notes. Use explicit tag/ref API operations and
`gh release create --draft --verify-tag`; do not let `gh` create a tag from
default-branch HEAD. Propose lightweight tags for new releases. Existing tags
at `M` may be annotated. Neither tag creation nor a draft proves publication.

Give the draft an execution identity containing repository ID, PR number,
`M`, version, tag, handoff hash, evidence-file hash and originating workflow
run ID. Keep it in a structured, delimited record separate from the notes;
duplicate or invalid identity records are conflicts. Upload
`release-evidence.json` first to fix the expected asset set and hashes before
uploading the checksum file/archives.
Use captured artifacts from this workflow run, identified by artifact IDs
and target metadata; never select artifacts by a broad name/latest-run search.

Before publishing, list the complete asset set, require uploaded states and
expected sizes, download the assets and compare their hashes with captured
bytes. Require the tag still at `M` and the draft identity unchanged. Publish
only that complete draft. Propose `latest = false`, no prerelease and no
automatic discussion; the owner can review a later latest-release policy.
Reread release visibility, tag target and asset inventory after publishing.

| Observed state | Required behavior |
| --- | --- |
| Build/check failure | Fail with target/check details; create no tag or release |
| Tag exists at another revision | Conflict; create/update nothing and retain the tag |
| Tag creation succeeds but draft creation fails | Report the orphan tag and failed step; retry may use that tag only at `M` |
| Matching draft without evidence after an interrupted create | Resume only for the same originating run/identity, with captured build artifacts available |
| Matching draft with some uploaded assets | Keep matching bytes; upload missing assets only after comparing against the evidence fixed by the first attempt |
| Wrong asset hash, duplicate name, unexpected asset or incomplete upload state | Stop for owner recovery; no `--clobber`, asset deletion, automatic rollback or overwrite |
| Another draft/release or conflicting identity | Stop; no adoption of a manually published or other-tool release |
| Matching published release with exact assets and hashes | Report verified existing publication; perform no writes |
| Published release with missing/different assets | Fail; do not silently repair a published release |
| Timeout or lost API response | Read remote state to reconcile the attempted mutation; if state remains unknown, stop without repeating it |

Reruns retain the original workflow run ID. Reuse the first persisted evidence
bytes unchanged; record later publication attempts and current gate observations
in the run summary. Reuse successful captured build artifacts; if a full rerun
rebuilds different bytes, fail rather than replacing earlier uploads.
Expired/missing build artifacts block completing a partial draft and require
owner recovery, not a new unbound build. An already published release can pass
a no-write retry using its identity-bound evidence and downloaded assets.
Do not create a replacement tag/version or delete a partial draft on the owner's
behalf.

There is no multi-request transaction or race-free guarantee against external
writers. A timeout after publication may leave a public release with an
unverified result; report that uncertainty with its IDs/URL. GitHub release
immutability, if enabled by the owner, strengthens protection after publication
but does not protect a draft. The module must not change that setting.

## Publication evidence and assurance limits

Require `release-evidence.json` format version 1 to contain repository identity,
release PR number/URL and merger ID, reviewed head and merge SHA `M`, version,
tag, hashes of handoff/notes/workflow/helper/Cargo.lock, resolved Rust and tool
versions, runner OS/image metadata, build run/attempt URLs and artifact IDs.
List each target's smoke-check result and archive name, size and SHA-256, plus
the checksum-file hash. Capture these fields before uploading; omit the
not-yet-known release ID rather than inventing it.

After publication, the run summary records release ID/URL, peeled tag commit,
asset IDs/names/sizes/hashes, evidence-file hash, current policy revision/gate
observations and final verification outcome.
On failure, record completed writes, known remote objects and unresolved state.
The release evidence and workflow record together bind publication to `M`
and the downloaded bytes. A later consumer must read the published release,
resolve its tag and verify the assets/evidence; a green workflow alone is
insufficient. Checksums prove byte identity, not independent review, signatures,
reproducible builds or isolated holdout assurance. Automated provenance is
separate optional work.

## Module ownership, config and doctor

Propose built-in owner `github-release-execution` with exactly two outputs:
`.github/workflows/acme-release.yml` and `.github/acme/release.py`. Extend the
existing catalog/manifest/render/sync mechanisms and their
[M3 ownership rules](0004-m3-render-sync-contract.md); do not add a plugin API.
The logical need is a validated human-merged release-PR handoff; the provided
outcome is a revision-bound GitHub publication. Provider selection establishes
neither an observed merge nor successful publication.

The module owns neither handoff files, changelog data, `Cargo.toml`, lockfile,
toolchain, licenses, authored CI/release workflows nor intent-tool config.
It must not edit another publisher to make room. Reject output collisions,
multiple declared publishers for the same repository/version scope and known
overlapping publication workflows. A maintainer must inventory authored
automation during activation; static detection cannot prove absence of a
hidden publisher. Existing cargo-dist/release-plz/manual publication requires
an owner-reviewed handoff before activating this owner for the same scope.

Removal deletes only recorded, unmodified module outputs after normal hash
preflight. Preserve authored handoff/intent data and all tags, releases and
assets. Disabling config or removing files does not cancel an in-flight run or
revoke its token; the owner must stop it and revoke operational activation
before ownership transfer. Do not add a force-adoption/removal option.

Proposed typed config responsibilities are:

| Input | Meaning |
| --- | --- |
| Selection, default absent/off | Select this built-in for release execution only |
| Execution switch, default off | Allow its rendered workflow to proceed, still subject to the remote gate |
| Repository/default branch | Bind observations and writes; no alternate upload repository |
| Package/binary and Rust pin | Select the bounded build; no free-form commands |
| Release label and merger IDs | Identify candidate PRs and authorized human mergers |
| Targets/artifact policy | Fixed initial matrix and naming above; reject unsupported choices |

These are proposed responsibilities, not accepted TOML keys. The implementation
must define typed Rust/schema fields and manifest bindings, retain unknown-field
rejection and preserve disabled legacy configs/output bytes. It must not
reinterpret the current rejected release stub as already supported.
[#166](https://github.com/tylerbutler/acme/issues/166) / reserved spec 0019
may determine namespacing; follow its approved representation if available.
This spec neither duplicates its migration policy nor makes it a prerequisite
for an independently approved bounded additive representation.

Render/sync/init stay local and deterministic. They do not execute Cargo,
contact GitHub, create tags/releases, set variables or provision credentials.
Do not equate the target package version with the running acme binary's
factory-version pin.

Propose read-only doctor checks for selected output bytes/action pins,
supported local handoff/project inputs, known ownership conflicts, configured
gates, repository identity and supported branch/Actions settings. Report off
gates as inactive, not as publication success. Report missing auth/API failures
for required checks as errors. Unsupported remote policy visibility remains
`UNVERIFIED` and blocks activation qualification when the policy is required.

Doctor must state that static checks do not prove build success, effective
token scopes, human identity beyond GitHub metadata, absence of other writers,
or a published release. Do not add publication to normal doctor or broaden
`doctor --fix`; unsupported release repairs/activation remain owner operations.

## Focused acceptance scenarios

These are requirements for a later approved implementation, not results from
this documentation change. Use shared validator/packaging/publication logic
with fake GitHub transport and captured fixtures; avoid a second copy of
workflow policy in tests.

1. **Authorized handoff.** A same-repository, labeled release PR squash-merged
   by an allowed human ID resolves to `M` even after later branch merges.
   The workflow uses `M` throughout. Ordinary merges skip. Closed-unmerged,
   fork, bot, unauthorized merger, disabled gate, malformed/stale descriptor,
   mismatched versions, missing checks, moved tag and unknown API state permit
   no publication. Distinguish invalid candidates from non-release skips.
2. **Complete GitHub-only assets.** Native jobs produce the four named archives,
   exact contents, successful version smoke checks, checksums and evidence.
   Missing targets, unsafe archive entries or mismatched hashes fail. Run with
   no crates.io credentials and `publish = false`; observe no `cargo publish`
   or crate-upload operation. Cargo dependency downloads/builds remain allowed.
3. **Ownership and inert selection.** Repeated rendering is byte-stable, sync
   twice is idempotent and check mode writes nothing. Conflicting files or
   publishers block adoption; removal preserves authored files and remote
   releases. Selection alone leaves both execution gates off and provisions
   no credentials. Existing disabled configs retain their prior behavior.
4. **Failure and retry.** Cover pending-job cancellation and inject failure
   after tag creation, draft creation,
   evidence upload, an archive upload and final publish, including lost
   responses. Reconcile matching state, reuse exact captured bytes and add
   only missing assets. A verified published retry writes nothing. Different
   hashes/identity, incomplete uploads, expired artifacts or unknown state stop
   with partial-write evidence and preserve existing objects.
5. **Evidence and limits.** A consumer verifies a published release's tag,
   `M`, complete asset inventory and downloaded hashes against the evidence.
   Stale/missing evidence or a green run with no verified publication does
   not pass. Doctor reports supported settings, inactive state and unverified
   assurance separately, with no writes or publication claims.

Run `just check`, focused helper/fake-API tests and actionlint on the owned
workflow during implementation. Native matrix execution and end-to-end GitHub
publication remain unverified until the owner approves a bounded qualification
run in an explicitly selected repository. That run must include a real human
release-PR merge, no crates.io credentials, a complete downloaded-byte check
and a no-write retry. It grants no approval for another repository or routine
production activation. Local mocks alone cannot establish those live claims.

## Owner decisions before build approval

| Decision | Proposal and consequence |
| --- | --- |
| Execution tooling | Native Actions/Cargo/Python/`gh`; choosing cargo-dist requires reconciling its pinned generated inventory and retry behavior with this contract |
| Initial platform scope | Four native targets, one binary, stable versions and MIT/Apache license layout; reducing or expanding this changes the promised download set |
| Handoff and merge policy | Strict JSON plus notes, configured release label, allowed human numeric IDs and squash-only; other merge/intent integrations need explicit support |
| Operational policy | Two off-by-default gates and `GITHUB_TOKEN`; owner confirms authorized mergers, branch protection, runner availability and Actions write policy at activation |
| Tags and presentation | Create lightweight immutable-by-policy `vVERSION` tags, preserve matching annotated tags, leave `latest` false; stronger repository protection/latest policy requires owner choice |
| Config representation | Approve exact additive fields or use approved #166 namespacing before implementation; neither choice selects an intent tool |

Crate publishing remains a later selectable responsibility with separate
ownership, permission and evidence requirements. It must not become a hidden
step, credential requirement or prerequisite of this GitHub-only path.
