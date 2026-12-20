# GitHub release execution and binary assets

**Status: existing release contract, with the owner-approved factory-settings
amendment tracked in [#281](https://github.com/tylerbutler/acme/issues/281).
The amendment does not activate or publish releases.**

The [proposed native cargo-dist amendment](#proposed-native-cargo-dist-amendment-review-only)
below is a separate, documentation-only proposal. It is not implemented and
does not authorize implementation or change the current contract.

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
Use Changie as the selectable intent default for the current Rust projects,
including acme and the trellis repository. Use the trellis tool as the
selectable intent default for Gleam projects. These defaults do not require
either tool as part of this execution module or grant it asset ownership.
This spec defines Rust execution only; it adds no Gleam execution support or
implemented intent adapter.

The original baseline rejected enabled `modules.release` and shipped no release
module or workflow. Acme now supplies the cargo-dist implementation and retains
`publish = false` in its own Cargo manifest. Its
[manual release procedure](../bootstrap.md#owner-only-m5-release-and-adoption)
records builds and immutable version tags; those records do not establish a
reusable GitHub Release/binary-upload implementation.

### Qualification order and target compatibility

Qualify the implementation on `tylerbutler/acme` first, then adopt it in
[tylerbutler/trellis](https://github.com/tylerbutler/trellis). The owner clarified
this order after identifying trellis as the external target. Each activation
and publication still requires separate approval. Fresh repositories such as
`tylerbutler/acme` may use `dist_config = "generated"` so acme deterministically
renders and owns `dist-workspace.toml`, while repositories with bespoke
cargo-dist setups such as `tylerbutler/trellis` use `dist_config = "existing"`.
This spec and implementation add that capability without installing or activating
release execution on `tylerbutler/acme`.

Trellis supplies the second-target compatibility case. Read-only inspection at
[`cf42d60eaa45aca66a5ab6e8986a6d3532a52b9c`](https://github.com/tylerbutler/trellis/tree/cf42d60eaa45aca66a5ab6e8986a6d3532a52b9c)
found a single `trellis-gleam` package at `1.8.2`, binary `trellis`, MIT
`LICENSE`, and authored cargo-dist configuration pinned to `0.32.0`.
Its current configuration includes the five selected platforms,
shell/PowerShell/Homebrew installers, man pages, attestations and a
custom Homebrew publisher. Its published `v1.8.2` assets use cargo-dist's
package-based names, such as `trellis-gleam-x86_64-unknown-linux-gnu.tar.xz`.
Do not assume archive names equal the binary name.

The authored workflow chain prepares a release PR with Changie, then uses
release-plz after merge to create a tag and publish the crate. A separate
tag-triggered cargo-dist workflow publishes binary assets and invokes the
Homebrew publisher. Those target workflows do not authorize acme to adopt them.

The owner selected preservation of these downloadable assets, a separate
optional Homebrew publisher and optional attestations. Do not remove platforms
or ancillary outputs to claim successful onboarding. Keep all target files and
operational settings unchanged until a separately approved adoption. The
target's build script uses Git description metadata, so qualification must also
check release-tag context and the actual `trellis --version` output.

Support trellis's configured extra downloads without making them mandatory
for acme's first release. Do not require Homebrew credentials or create new
installers merely to qualify the core GitHub release path.

### Requirements and recorded design choices

Confirmed requirements are the intent/execution separation, human release-PR
merge trigger, GitHub Release plus binaries, no crates.io dependency, explicit
activation, bounded ownership and revision-bound publication evidence.

The recorded owner decisions below define the design direction. Exact tool
qualification and operational approvals remain separate. Review or merge of
this document alone does not install tools in a target repository or authorize
remote changes. There is no 0.7.0 commitment. Deferred M7 work (#34 / #40),
broader automated provenance, local workers and operations are not prerequisites.

## Selected tooling and scope

Use cargo-dist for binary builds and packaging, with minimal acme glue for
release-PR authorization and GitHub publication. Keep ordinary GitHub Actions
and `gh`; the bounded Python helper validates the handoff and publication
state rather than implementing a second archive builder. Do not introduce an
agent workflow, LLM invocation, release service or general executor.
Validation, binary build/package and publication are jobs within one execution
module, with different permissions. They do not require separate build,
provenance or operations modules. Keep release intent as the neighboring
responsibility; this slice does not implement its automation.

| Approach | Fit and tradeoff |
| --- | --- |
| cargo-dist, selected | Reuses binary-build and packaging tooling; acme keeps the release-merge trigger, authorization and publication boundary |
| Custom Cargo/Python packaging, not selected | Avoids cargo-dist integration constraints but requires acme to maintain cross-platform archive code |
| Preserve authored release automation | Valid existing implementation choice under ADR 0002; acme owns no files and does not claim this built-in's execution evidence |

Use cargo-dist's standalone build functionality, not its default tag-push
publication workflow. The [cargo-dist introduction](https://axodotdev.github.io/cargo-dist/book/)
documents that separation. Pin a reviewed cargo-dist release and validate its
machine-readable build manifest against the expected version, targets and
artifacts. Implementation must select the exact supported invocation and
configuration for that pin; do not install an unpinned latest version.
If cargo-dist would skip a package with `publish = false`, select it through
its distribution configuration without enabling crate publication. Build the
selected installer and formula files without invoking package-manager
publishers; artifact generation grants no remote publication authority.

Support one root Cargo package, `profile = "cli"`, `languages = ["rust"]`, one
explicitly selected binary and default Cargo features. Package and binary names
may differ; an ordinary companion library is allowed. Require a committed
lockfile, literal package version and concrete approved Rust toolchain.
Preserve `publish = false`; do not require changing package publishing metadata.
Cargo may download build dependencies.

Repository-local `.cargo/config.toml` may be absent or contain only
[Spec 0014's supported Cargo settings](0014-rust-library-preset.md#bounded-cargo-config):
the five standard aliases, nonzero integer `build.jobs`, nonnegative integer
`net.retry`, and an empty `target.x86_64-unknown-linux-gnu` table. Apply this
allowlist in both cargo-dist modes, including release-enabled init with
generated CI. Preserve the authored file without adding it to module ownership.
Reject legacy `.cargo/config`, symlinks, non-regular files and unlisted settings,
including runners, linkers, rustflags, wrappers, environment entries and source
replacement. Other release requirements remain unchanged.

Release-time validation applies the same allowlist to the authenticated
release revision. Include a present Cargo config in the captured source hashes
and check those bytes before building. Reject an unreviewed local Cargo config
in the build checkout, including a legacy config that would shadow the reviewed
file. These checks cover repository-local inputs, not ambient Cargo config or
environment variables, and do not provide a Cargo sandbox.

Cargo workspaces, library-only packages, multiple release binaries, custom build
commands/features, cross compilation, application signing/notarization, remote
package publication and prereleases are outside this first implementation.
A build may run reviewed package build scripts in the read-only build job;
static validation does not prove their safety or reproducibility. Unsupported
project/config combinations fail before rendering or publication.

## Release-PR handoff

Use the configured release label, the root Cargo package version bump and the
matching reviewed version entry in the project changelog. Cargo.toml supplies
the version, `vVERSION` supplies the tag, and GitHub's authenticated merged-PR
response supplies the revision. Do not require a separate acme JSON descriptor
or notes file. Execution reads these authored inputs without owning them.

Use cargo-dist's planned release notes from the matching changelog entry, and
capture the source bytes and resulting notes. Require a nonempty entry for the
selected version; missing or ambiguous notes fail rather than falling back to
unreviewed generated release notes. The implementation must qualify changelog
recognition for its pinned cargo-dist version against acme and trellis fixtures.
Treat notes and manifest data as data, not commands.

Release-intent tooling or a maintainer prepares these inputs without invoking
publication. This handoff needs no universal module API or new tracking format.
A manually authored release PR can qualify acme first without requiring the
selected Changie intent automation to be implemented or activated.

Validate the following before building and revalidate mutable GitHub facts
before the first remote write:

- The PR changes the root package version and its matching changelog entry.
  Require a literal stable SemVer `MAJOR.MINOR.PATCH`, decimal components without leading
  zeros, and an exact `tag = "v" + version`. Reject suffixes, ranges, whitespace,
  expressions, paths and shell syntax. Require the lockfile's root package
  version to agree. Require a version greater than the first parent's package
  version and any existing stable `vMAJOR.MINOR.PATCH` tag/release; an exact
  retry of this release is the sole exception.
- Resolve release revision `M` from GitHub's merged PR `merge_commit_sha`.
  Support squash merges in this first slice, matching acme and trellis. Require
  the effective merge policy to allow squash only, `M` to have one parent,
  the PR to belong to the configured repository and its base to match the
  protected default branch. Confirm that `M` remains reachable from it.
  Record `head.sha` and `merge_commit_sha` from the same authenticated merged
  PR response; the trees need not match if the branch advanced before merge.
  Do not build current branch HEAD, a PR head or a moving ref.
- Read the changelog, Cargo inputs, cargo-dist config, selected binary entry
  point, toolchain and owned workflow/helper at `M`, using safe relative paths and
  regular-file checks. Require the version/changelog changes against `M`'s
  parent, not just a label on an ordinary code PR. Derive `M` from authenticated
  GitHub observations rather than accepting a project-supplied revision.
- Resolve an existing tag to its peeled commit, including annotated tags.
  Accept only `M`; fail on a different commit. Never move or delete a tag.
  Permit unrelated historical tags, but reject malformed/conflicting release
  state rather than treating an API failure as absence.

Paginate required API collections. Treat only a confirmed not-found response
as absence; authentication, permission and transient API failures are errors.

Required status checks and human review remain the repository's merge policy.
Under the owner-approved Option A boundary, ruleset verification is split
between runtime execution and admin-authenticated `acme doctor`:

- Runtime `.github/acme/release.py` (using `GITHUB_TOKEN` only) verifies
  active branch rulesets protecting the default branch for PR-only squash
  protection (`pull_request` allowing only `squash`), required status checks
  (GitHub Actions check runs with application ID `15368`), `non_fast_forward`,
  and `deletion`, alongside repository squash-only merge settings, and requires
  successful required check runs for the merged PR's reviewed head. Because
  GitHub omits ruleset `bypass_actors` metadata for `GITHUB_TOKEN`, `release.py`
  does not fail closed merely because `bypass_actors` is absent or null; it
  records `policy.bypass_actors_visibility = "unverified_by_github_token"` in
  candidate and publication evidence. When `bypass_actors` is present as `[]`,
  it records `"verified_empty"`. If `bypass_actors` is present and non-empty
  (or not a list), `release.py` still fails closed. It never probes classic
  branch protection or seeks stronger credentials.
- `acme doctor` (running with authenticated repository-administration `gh`
  access) is the authoritative enforcement point for ruleset `bypass_actors`.
  When `acme.modules.release.enabled = true`, config/schema validation requires
  empty `acme.github.ruleset.bypass_actors`, and `acme doctor` verifies via
  `github.release.ruleset-bypass` that every active default-branch ruleset
  reports an explicit empty `bypass_actors: []`.

Under the proposed [spec 0025 ownership amendment](0025-configurable-repo-and-ruleset-settings.md#module-prerequisites-override-ownership),
these release prerequisites do not depend on Acme owning repository settings
or a ruleset file. Verify-only or unmanaged policy must not suppress squash-only
merge checks or active default-branch protection and administrative bypass
evidence. A nonempty declared bypass list remains invalid; an unmanaged policy
without an expectation still requires explicit empty remote evidence in doctor.
Missing or unreadable administrative evidence fails. The runtime token-visibility
exception above is unchanged. This documentation reconciliation authorizes no
implementation, repairs, activation or live changes.

Record reviewed-head check SHAs separately from `M`; do not claim those checks
tested the squash revision or every release requirement.

## Trigger, authorization and activation

Use `pull_request` with `types: [closed]`. The validator binds the base to the
configured repository's authenticated default branch. Ordinary code-PR merges
produce an explicit non-release skip, not a publication success. A PR carrying
the configured release label is a candidate: missing or invalid version/changelog
data must fail, rather than silently skip.

Require `merged = true`, a same-repository head, and GitHub API evidence that
`merged_by` has type `User`. Rely on the repository's supported protected-branch
merge policy for authority; do not require a separate release-merger allowlist.
Record the merger's immutable numeric ID for evidence, not as a second
authorization configuration. Recheck the PR's release label through the API.
Titles, branch names, PR bodies, labels alone, current collaborator status and
the rerun actor do not authorize a release. This is the supported GitHub
human-account observation, not proof that no automation used that account.

Do not add `pull_request_target`, tag-push, ordinary push, `workflow_run`,
issue-comment, schedule or arbitrary `workflow_dispatch` publication paths.
Do not use a privileged follower to consume artifacts from untrusted PR runs.
An authorized maintainer may rerun the original release-merge workflow; it
must validate that same PR, revision and authorization again.

Use one operational activation control:
`acme.modules.release.publication_enabled`, default `false`. A reviewed `true`
setting enables future eligible human-merged release PRs without a second
repository-variable switch. `enabled` still selects assets only.
`ACME_GITHUB_RELEASE_ENABLED` is no longer read; neither a true nor false value
overrides factory configuration. Existing users must explicitly adopt the new
setting, even if the old variable was true.

Require publication enabled in the checkout, the authenticated current
default-branch config and the approved release merge's config. Validate the
current provider, label, dist mode and canonical target selection against the
approved merge. Repeat these checks immediately before the first publication
write and on reruns. Enabling publication later must not authorize an older
release merge whose config did not enable it. A current disable blocks stale
publication; after writes start, the owner must cancel a running writer.

The owner reviews the true setting, publisher handoff, remote release label and
Actions/token policy during adoption. When the labels module is selected, its
rendered fixture includes the configured release label without a duplicate
case-insensitive name. When Changie intent and cargo-dist execution are both
selected, preparation applies that label. Intent alone still applies no label.
Reject commas in `release_label` for this composition because the pinned
Changie action accepts a comma-separated label list. Match authenticated PR
label names case-insensitively, including labels that retain an existing name.
Rendering and sync neither provision the remote label nor publish a release.
Installing workflows with an already-true setting can make future release
merges operational, so adoption must review that effect. Doctor reports config
activation, not a remote variable or publication success.

Use job-level permissions; unspecified permissions are `none`:

| Job | Token permissions and executable scope |
| --- | --- |
| Validate | `contents: read`, `pull-requests: read`, `checks: read`; inspect authenticated PR/ref/check data |
| Build/package | `contents: read`; checkout exactly `M`, no persisted credentials, no publishing token; run Cargo and native smoke checks |
| Attest, when selected | `contents: read`, `id-token: write`, `attestations: write`; attest captured artifacts without release-write permission or package execution |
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

Use the run's `GITHUB_TOKEN` for GitHub publication. Require no PAT, crates.io
secret, package permission or credential provisioning. Optional attestations
use GitHub's short-lived OIDC identity in their dedicated job only.
If repository policy denies the required writes, fail with owner guidance;
do not seek stronger credentials.

### Optional artifact attestations

Support the project-owned cargo-dist attestation setting without requiring
attestations for the core GitHub-only path. When enabled, attest the captured
release files and verify their subject digests and producing revision/run
before publication. Exclude the final publication-evidence file from this
attestation set so it can record the attestation results without a hash cycle.
An attestation failure blocks publication for that selected configuration;
do not drop the requirement or rebuild different files.
Record attestation identity, subjects and verification outcome in publication
evidence. The attestation job must not compile code or execute captured binaries.

These attestations associate artifacts with their GitHub production context.
They do not prove independent review, reproducible builds, isolated holdout
results or platform application signing. This bounded integration does not
activate a broader M7 provenance system.

## Selected targets and artifact contract

Support the five targets below. Optional `acme.modules.release.targets` selects
a nonempty, unique subset; omission retains all five. Reject unknown targets,
duplicates, empty lists and wrong types in Rust and JSON Schema. Use the table's
order for deterministic output regardless of input order. Require every
selected target to pass before publication; do not publish a partial matrix.
Use cargo-dist's standard archive names and layout. Runner labels remain
proposals:

| Rust target | Runner label | Download |
| --- | --- | --- |
| `x86_64-unknown-linux-gnu` | `ubuntu-22.04` | cargo-dist `.tar.xz` archive |
| `aarch64-unknown-linux-gnu` | `ubuntu-22.04-arm` | cargo-dist `.tar.xz` archive |
| `x86_64-apple-darwin` | `macos-15-intel` | cargo-dist `.tar.xz` archive |
| `aarch64-apple-darwin` | `macos-15` | cargo-dist `.tar.xz` archive |
| `x86_64-pc-windows-msvc` | `windows-2022` | cargo-dist `.zip` archive |

`B` is the approved binary name. Restrict it to ASCII letters, digits, hyphens
and underscores; it must match
the selected Cargo binary. Use versioned OS labels rather than `*-latest`;
GitHub still updates these images. Confirm runner availability and actual
builds during implementation qualification. This table establishes neither an
older-OS support promise nor portable GNU/Linux linkage.

Use cargo-dist to build/package `B` for each selected target at `M` with the
approved Rust toolchain. Require locked dependency resolution and record the
Cargo profile used by cargo-dist. Each build job runs `B --version` on its
native runner, requires the selected version, and records the result. Fail the
release if any required target fails; do not publish a reduced target set.

For build scripts that use `git describe`, a disposable build checkout may
create a local-only `vVERSION` tag at validated `M` before compilation.
Check any existing tag first and fail on another target; do not replace it.
Record this local tag context without claiming the remote tag exists.
The read-only build job may upload internal Actions artifacts, but must not
publish a remote tag or GitHub Release asset.

Each archive contains the selected executable (`B.exe` on Windows), explicit
owner-reviewed project license files and reviewed included files from `M`.
Preserve trellis's configured man-page includes. Support safe regular-file
license paths without restricting the project to MIT/Apache. Do not rely on
cargo-dist choosing one arbitrary match when several license files exist.
Use its standard tarball directory and zip-root layout rather than repackaging.
Exclude source trees from binary archives; exclude tokens and intermediate
files from all downloads. Validate archive entries
for path traversal, symlinks and duplicate names before recording the archive.

Publish one binary archive per selected target and the selected cargo-dist-generated
shell/PowerShell installers, Homebrew formula and source archive. Include
cargo-dist's SHA-256 checksum artifacts, `dist-manifest.json` and the
`release-evidence.json` publication record. Do not add application signing, a
custom `SHA256SUMS` format or renamed copies. The captured cargo-dist plan must
enumerate the exact filenames, formats and
target associations before upload; qualify that inventory for the pinned
version. Preserve the final captured build manifest bytes and checksum files.
Publication evidence records their hashes and the archive hashes; it cannot
contain its own digest. GitHub's automatic source archives are not module-owned
release assets.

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

Only after all required builds, global artifact generation, native smoke checks,
local asset validation and selected attestation verification succeed may the
writer create the absent tag at exactly `M`, then create a draft release with
the reviewed notes. Use explicit tag/ref API operations and
`gh release create --draft --verify-tag`; do not let `gh` create a tag from
default-branch HEAD. Create an annotated tag for a new release, without requiring
signing credentials. Existing annotated or lightweight tags are acceptable only
when they peel to `M`. Neither tag creation nor a draft proves publication.

Give the draft an execution identity containing repository ID, PR number,
`M`, version, tag, Cargo/changelog hashes, evidence-file hash and originating
workflow run ID. Keep it in a structured, delimited record separate from the notes;
duplicate or invalid identity records are conflicts. Upload
`release-evidence.json` first to fix the expected asset set and hashes before
uploading the distribution files. Use captured artifacts from this workflow
run, identified by artifact IDs
and target metadata; never select artifacts by a broad name/latest-run search.

Before publishing, list the complete asset set, require uploaded states and
expected sizes, download the assets and compare their hashes with captured
bytes. Require the tag still at `M` and the draft identity unchanged. Publish
only that complete draft. Mark a newly published stable version as Latest.
Do not change Latest during a no-write retry of an older published release.
Create no automatic discussion. Reread release visibility, Latest state,
tag target and asset inventory after publishing.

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

### Optional Homebrew publication

Keep remote tap updates separately owned and optional. A project may use its
existing Homebrew publisher after verified GitHub publication, with its own
approved invocation and credential access. Do not adopt that workflow or
provision its credentials as part of this module.

The GitHub release must work without tap credentials. Report a Homebrew failure
as a separate integration failure; do not roll back the GitHub release, claim
the tap update succeeded or hide it behind the core publication result.
Preserve the released version, artifact URLs and hashes at that handoff.
This boundary does not require another acme module or a generic callback API.

## Publication evidence and assurance limits

Require `release-evidence.json` format version 1 to contain repository identity,
release PR number/URL and merger ID, reviewed head and merge SHA `M`, version,
tag, hashes of Cargo.toml/changelog/notes/workflow/helper/Cargo.lock/cargo-dist
config, resolved Rust and tool versions, runner OS/image metadata, build
run/attempt URLs and artifact IDs.
List each target's smoke-check result and archive name, size and SHA-256, plus
the cargo-dist manifest and checksum-file hashes. Capture these fields before
uploading; omit the not-yet-known release ID rather than inventing it.

After publication, the run summary records release ID/URL, peeled tag commit,
asset IDs/names/sizes/hashes, evidence-file hash, current policy revision/gate
observations and final verification outcome. On failure, record completed writes,
known remote objects and unresolved state.
The release evidence and workflow record together bind publication to `M`
and the downloaded bytes. A later consumer must read the published release,
resolve its tag and verify the assets/evidence; a green workflow alone is
insufficient. Checksums prove byte identity, not independent review, signatures,
reproducible builds or isolated holdout assurance. Verify selected GitHub
attestations as a separate observation; broader provenance work remains optional.

## Module ownership, config and doctor

Use built-in owner `github-release-execution`, extending the existing
catalog/manifest/render/sync mechanisms and their
[M3 ownership rules](0004-m3-render-sync-contract.md); do not add a plugin API.
Support two explicit cargo-dist configuration modes via
`acme.modules.release.dist_config` (mirroring
`acme.ci.management = "generated" | "existing"`):

- **`dist_config = "existing"`**: `github-release-execution` owns exactly two
  outputs: `.github/workflows/acme-release.yml` and `.github/acme/release.py`.
  Cargo-dist configuration (`dist-workspace.toml` or `[package.metadata.dist]`)
  remains project-owned and independently maintainable (used by repositories
  such as `trellis` with custom installers, Homebrew formulas, man pages or
  attestations). Acme reads and validates compatibility before writes without
  generating, rewriting, adopting or deleting project-owned cargo-dist files.
  Setting `binary` or `include` in `[acme.modules.release]` is rejected in
  `existing` mode.
- **`dist_config = "generated"`**: `github-release-execution` owns three
  outputs: `.github/workflows/acme-release.yml`, `.github/acme/release.py` and
  `dist-workspace.toml` (tracked in `factory/managed-files.json`, rendered
  deterministically, adopted only on exact rendered bytes, verified locally by
  `acme doctor`, and removed cleanly when disabling the module). The generated
  `dist-workspace.toml` pins `cargo-dist-version = "0.32.0"`, `ci = "github"`,
  `dist = true` (which enables packaging for `publish = false` crates without
  requiring `[package.metadata.dist]`), `[workspace] members = ["cargo:."]`,
  the configured targets (all five by default), `unix-archive = ".tar.xz"`,
  `windows-archive = ".zip"`, `checksum = "sha256"`, `auto-includes = false`,
  `installers = []`, `source-tarball = false`, explicit reviewed `include`
  paths, and `[dist.binaries]` mapping every target to `[binary]`. This mode
  requires a literal `binary` name and a nonempty list of unique safe relative
  non-hidden `include` paths in `[acme.modules.release]`, and forbids
  `[package.metadata.dist]` in `Cargo.toml`.

Both modes require `[profile.dist]` with `inherits = "release"` in `Cargo.toml`
(required by `cargo-dist 0.32.0` during native `dist build`), and reject
incompatible settings before writes rather than repairing them. Do not run
`dist init`, claim its generated workflow or expand the owned inventory as a
side effect of selection. Switching `dist_config` from `generated` to
`existing` while `factory/managed-files.json` still owns `dist-workspace.toml`
fails closed and requires an explicit manual handoff so acme never silently
deletes or overwrites an authored configuration.
The logical need is a validated human-merged release-PR handoff; the provided
outcome is a revision-bound GitHub publication. Provider selection establishes
neither an observed merge nor successful publication.

The module owns neither changelog data, `Cargo.toml`, lockfile, toolchain,
licenses, authored CI/release workflows nor intent-tool config (nor
`dist-workspace.toml` in `existing` mode).
It must not edit another publisher to make room. Reject output collisions,
multiple declared publishers for the same repository/version scope and known
overlapping publication workflows. A maintainer must inventory authored
automation during activation; static detection cannot prove absence of a
hidden publisher. Existing cargo-dist/release-plz/manual publication requires
an owner-reviewed handoff before activating this owner for the same scope.

Removal deletes only recorded, unmodified module outputs after normal hash
preflight (including `dist-workspace.toml` only when owned in `generated` mode).
Preserve authored handoff/intent data and all tags, releases and
assets. Disabling config or removing files does not cancel an in-flight run or
revoke its token; the owner must stop it and revoke operational activation
before ownership transfer. Do not add a force-adoption/removal option.

Use the existing release-module section for selection (`acme.modules.release`).
Choose `dist_config = "existing"` for project-owned cargo-dist configuration or
`dist_config = "generated"` for acme-managed `dist-workspace.toml`:

```toml
# Project-owned cargo-dist configuration (e.g., trellis)
[acme.modules.release]
enabled = true
publication_enabled = false
implementation = "cargo-dist"
release_label = "release"
dist_config = "existing"
```

```toml
# Acme-managed dist-workspace.toml (e.g., fresh CLI repos)
[acme.modules.release]
enabled = true
publication_enabled = false
implementation = "cargo-dist"
release_label = "release"
dist_config = "generated"
binary = "acme"
include = ["LICENSE"]
targets = ["x86_64-unknown-linux-gnu", "aarch64-apple-darwin", "x86_64-pc-windows-msvc"]
```

`enabled` selects rendered assets, not operational activation. Keep the existing
disabled stub valid with `enabled = false`; require the supported implementation,
a nonempty literal release label, `dist_config`, and empty
`acme.github.ruleset.bypass_actors` for selection. Treat labels as API data,
not expressions or shell input. Define matching typed Rust/schema fields and
manifest bindings, retain unknown-field rejection and preserve unselected
outputs. `publication_enabled` and `targets` apply only to `cargo-dist`; do not
change other release implementations through these fields.

Reuse the existing configured repository identity and resolve its default
branch during authenticated execution. Do not add an alternate upload
repository. In `existing` mode, the project-owned cargo-dist targets and
per-target binary map must match the canonical factory target selection.
Reject disagreement without rewriting those files. Keep installers, features
and cargo-dist/Rust toolchain settings project-owned. In `generated` mode,
render the target list and binary map from factory `targets`, `binary` and
explicit `include` paths; `Cargo.toml`, lockfile,
`[profile.dist]` and Rust toolchain stay project-owned. Validate the resolved
plan against this supported scope, including the one selected release binary. A
developer-only binary such as acme's `generate-schema` must not become an
accidental release binary.

Follow [Spec 0019](https://github.com/tylerbutler/acme/blob/main/docs/specs/0019-namespaced-factory-config.md)
for namespacing and migration policy; this spec adds no second compatibility
policy or general composition framework. Keep the logical release-section
extension separable from that document-wide change rather than making #166 an
unjustified implementation prerequisite.

An authored cargo-dist configuration in `existing` mode may contain settings
for integrations outside core GitHub publication, such as trellis's Homebrew
publisher. Accept supported settings without rewriting them, but invoke only
the selected planning/build/artifact stages. Do not execute `dist init`,
`generate`, `host` or external publish jobs as a side effect of reading that
configuration. Only the separately approved Homebrew handoff may invoke its
existing publisher.

Render/sync/init stay local and deterministic. They do not execute Cargo,
contact GitHub, create tags/releases, set variables or provision credentials.
Do not equate the target package version with the running acme binary's
factory-version pin.

Add read-only doctor checks for selected output bytes (including
`dist-workspace.toml` in `generated` mode) and action pins, supported local
handoff/project inputs, known ownership conflicts, configured publication
activation and canonical selected targets, repository
identity and authoritative active default-branch ruleset `bypass_actors`
verification (`github.release.ruleset-bypass`, requiring admin `gh` access and
explicit empty `bypass_actors: []`). Report false or omitted publication as
inactive, not as publication success. Do not query activation variables.
Report missing auth/API failures or omitted `bypass_actors`
for required checks as errors. Unsupported remote policy visibility remains
`UNVERIFIED` and blocks activation qualification when the policy is required.

Doctor must state that static checks do not prove build success, effective
token scopes, human identity beyond GitHub metadata, absence of other writers,
or a published release. Do not add publication to normal doctor or broaden
`doctor --fix`; unsupported release repairs/activation remain owner operations.

## Focused acceptance scenarios

These are contract requirements, not claims of live publication evidence.
Use shared validator/packaging/publication logic
with fake GitHub transport and captured fixtures; avoid a second copy of
workflow policy in tests.

1. **Authorized handoff.** A same-repository, labeled release PR squash-merged
   by a human under the supported repository merge policy resolves to `M`
   even after later branch merges. The workflow uses `M` throughout. Ordinary
   merges skip. Closed-unmerged, fork, bot, unsupported merge policy, disabled
   gate, missing/stale changelog entry, mismatched versions, missing checks,
   moved tag and unknown API state permit no publication. Distinguish invalid
   candidates from non-release skips.
   A missing or false factory publication setting skips without writes even
   when the old repository variable is true. Current or merged config disable
   blocks stale activation.
2. **Complete GitHub-only assets.** Native jobs produce exactly the selected archives,
   selected installer/formula/source files, exact included contents, successful
   version smoke checks, checksums and evidence. Use acme/trellis-shaped inputs,
   including different package/binary names and developer-only binaries that
   must not ship. Missing targets, unsafe archive entries or mismatched hashes
   fail. Run with no crates.io credentials and `publish = false`; observe no
   `cargo publish` or crate-upload operation. Cargo dependency downloads/builds
   remain allowed.
   Exercise both omitted-target full-matrix behavior and a configured subset.
   Bind the selected targets to the candidate and evidence; reject missing,
   extra or conflicting captures and target drift before publication writes.
3. **Ownership and inert selection.** Repeated rendering is byte-stable, sync
   twice is idempotent and check mode writes nothing. Conflicting files or
   publishers block adoption; removal preserves authored files and remote
   releases. Preserve project-owned cargo-dist bytes without duplicate acme
   build settings except the explicit approved target selection. Selection
   provisions no credentials. Omitted `publication_enabled` leaves execution
   off, and the old remote variable has no effect. Existing
   disabled configs retain their prior behavior.
   Selected label fixtures contain the configured release label once, and
   Changie applies it only when the cargo-dist publisher is selected.
4. **Failure and retry.** Cover pending-job cancellation and inject failure
   after tag creation, draft creation, evidence upload, an archive upload and
   final publish, including lost
   responses. Reconcile matching state, reuse exact captured bytes and add
   only missing assets. A verified published retry writes nothing. Different
   hashes/identity, incomplete uploads, expired artifacts or unknown state stop
   with partial-write evidence and preserve existing objects.
5. **Evidence and limits.** A consumer verifies a published release's tag,
   `M`, complete asset inventory and downloaded hashes against the evidence.
   Stale/missing evidence or a green run with no verified publication does
   not pass. Doctor reports supported settings, inactive state and unverified
   assurance separately, with no writes or publication claims. Enabled
   attestation failure blocks publication; disabling the optional integration
   requires an explicit config change, not a failure fallback. A Homebrew
   update failure remains separate from verified GitHub publication.

Run `just check`, focused helper/fake-API tests, cargo-dist plan/build integration
checks and actionlint on the owned workflow during implementation. Native
matrix execution and end-to-end GitHub publication remain unverified until
the owner approves a bounded qualification
run in an explicitly selected repository. That run must include a real human
release-PR merge, no crates.io credentials, a complete downloaded-byte check
and a no-write retry. It grants no approval for another repository or routine
production activation. Local mocks alone cannot establish those live claims.

## Recorded owner decisions

| Decision | Owner choice and consequence |
| --- | --- |
| Execution tooling | Use cargo-dist for builds and packaging with minimal acme release glue. Avoid custom cross-platform packaging; retain the human release-PR merge trigger and no-crates.io boundary. Exact cargo-dist version/configuration still needs implementation qualification. |
| Initial platforms | Support Linux x64 GNU, Linux ARM64 GNU, macOS Intel, macOS Apple Silicon and Windows x64 MSVC. Factory `targets` selects a nonempty unique subset; omission retains all five. Every selected target must pass before publication. Other architectures remain later work. |
| Download format | Use cargo-dist's standard archive names/layout, Unix `.tar.xz`, Windows `.zip`, checksums and build manifest. Include explicit reviewed project license files without an MIT/Apache restriction. After selecting trellis, the owner expanded the initial archive-only choice to preserve its shell/PowerShell installers, Homebrew formula, source archive and included man pages. Application signing remains excluded. |
| Cargo-dist configuration ownership | Amended (owner-approved): support explicit `dist_config = "existing" \| "generated"`. `existing` keeps cargo-dist config project-owned (e.g., trellis); `generated` renders and owns `dist-workspace.toml` for fresh CLI repos (e.g., acme), adopting only exact bytes and requiring manual handoff when switching from `generated` to `existing`. Existing publishing workflows remain unowned and require an explicit publication-responsibility handoff before acme activation. |
| Ruleset `bypass_actors` verification (Option A) | Amended (owner-approved): runtime `.github/acme/release.py` under `GITHUB_TOKEN` verifies active branch ruleset PR-only squash protection, required status checks (Actions app `15368`), `non_fast_forward`, and `deletion`, rejects any explicitly non-empty `bypass_actors`, and records `bypass_actors_visibility = "unverified_by_github_token"` when GitHub omits `bypass_actors` for `GITHUB_TOKEN`. Admin-authenticated `acme doctor` (`github.release.ruleset-bypass`) is the authoritative enforcement point for explicit empty `bypass_actors: []`, backed by empty `acme.github.ruleset.bypass_actors` config validation. |
| Package scope | Support a single-package Rust CLI, one selected release binary and default Cargo features. Allow an ordinary companion library. Defer workspaces, multi-binary releases and custom feature combinations. |
| Qualification order | Qualify on `tylerbutler/acme` first, then adopt in `tylerbutler/trellis`. Preserve trellis compatibility without requiring its optional integrations for acme's first release. Target adoption and publication retain separate approval. |
| Homebrew tap publication | Keep the existing publisher optional and separately owned. Invoke it only after verified GitHub publication with separately approved credentials/wiring; report its result independently and do not roll back a successful GitHub release on tap failure. |
| Artifact attestations | Support optional GitHub attestations, enforced before publication when enabled. Use a dedicated short-lived-identity job; preserve build/publish permission separation. They are optional for acme and distinct from application signing. |
| Release-PR inputs | Use the configured release label, Cargo version bump and matching reviewed changelog entry. Consume cargo-dist's planned notes; derive the tag and merged revision. Do not add duplicate descriptor/notes files; keep intent automation separate. |
| Human merge authority | Use the repository's supported protected-branch merge authority. Reject bot merges; record the human merger ID as evidence without a second release-merger allowlist. |
| Intent defaults | Use Changie for current Rust projects, including acme and the trellis repository; use the trellis tool for Gleam projects. Keep these selectable defaults separate from execution and ownership. This Rust execution spec does not implement intent automation or Gleam execution. |
| Merge method | Support squash merges first and build GitHub's exact resulting merge commit. Match current acme/trellis merge settings without changing them. |
| Activation | Amended in #281: use factory `publication_enabled`, default false, as the sole activation control. Require true in current and approved merged config. The old repository variable is ignored. Human release-PR merge and policy validation remain required; rendering does not publish. |
| Version tags | Create annotated `vVERSION` tags at the exact release-PR merge commit, without requiring signing credentials. Preserve matching existing annotated or lightweight tags; do not move tags. |
| Latest release | Mark each newly published stable release as GitHub Latest after complete asset verification. A no-write retry of an older publication must not change Latest. |
| Prereleases | Support stable SemVer releases only initially. Defer prerelease execution without limiting the independent intent tools' capabilities. |
| Acme configuration | Use `acme.modules.release` for selection, default-off `publication_enabled`, optional supported `targets`, release label and explicit `dist_config` (`"existing"` or `"generated"`, plus `binary` and `include` in `"generated"` mode). Existing dist targets must match without ownership transfer. Keep custom installers/features project-owned and preserve Spec 0019 namespacing. |

## Implementation and rollout gates

The factory-settings amendment and its bounded implementation use the
direct-owner approved-amendment route in
[AGENTS.md](../../AGENTS.md#approved-amendments-to-existing-specs), tracked in
#281 against base `85b9e25c63a440f01cd7774efc72a2167bc2bb14`. They may share one
PR; human merge remains required. This does not authorize unrelated scope.
Qualify the exact cargo-dist version, manifest fields,
toolchain and runner mapping using the selected acme and trellis inputs.
Document unsupported settings rather than silently broadening scope.

Before each target activation, obtain separate approval for its authored config,
publisher ownership handoff, `publication_enabled = true` and required job permissions.
Run the approved live qualification on acme first. Trellis adoption must preserve
its selected downloads and optional integration boundaries. Do not enable both
its existing release-plz/tag-triggered publisher and acme publication for the
same version scope. Crate publishing must not supply a prerequisite tag or
credential to the GitHub-only path.

Crate publishing remains a later selectable responsibility with separate
ownership, permission and evidence requirements. It must not become a hidden
step, credential requirement or prerequisite of this GitHub-only path.

## Proposed native cargo-dist amendment (review only)

**Status: proposed for review, 2026-12-20. Authoring only; no implementation,
activation, credential provisioning or publication approval.**

### Basis, goal and approaches

The default-branch spec base is
`85b9e25c63a440f01cd7774efc72a2167bc2bb14`. This proposal revises the approach
in [#281](https://github.com/tylerbutler/acme/issues/281) and draft
[#283](https://github.com/tylerbutler/acme/pull/283), reviewed here at
`8aa5a0c0e80ac578f5711ef10c6dcb6e66ba4b6e`. Those implementation changes do
not implement this proposal. The existing contract above remains the baseline;
this section describes a proposed replacement, not an additional active mode.

Keep cargo-dist settings in their native configuration and use cargo-dist's
generated release pipeline. Acme supplies release authorization and handoff,
not another build matrix, packager or release uploader.

The owner selected these design directions for this authoring task:

| Choice | Selected approach | Alternative and tradeoff |
| --- | --- | --- |
| Configuration | `init` can create a starter; the project maintains it afterward | Read-only integration without scaffolding requires all setup before init |
| Ownership | Retire generated/existing dist modes with an explicit handoff | Legacy generated-mode support retains mirrored settings and two ownership models |
| Trigger | Dispatch cargo-dist, build first, then create the version tag/release | Tag-push is simpler but creates the version tag before builds |

This proposal retains the supported single-package Rust CLI scope and five
supported target triples. It does not authorize new presets, architectures,
crates.io/Hex publication, remote provisioning or a competing publisher.
Native Homebrew publication is optional and must compose with this integration
without an Acme-specific Homebrew configuration or publisher.

### Native settings and file ownership

The release section retains only Acme's module selection and release policy:

```toml
[acme.modules.release]
enabled = true
implementation = "cargo-dist"
publication_enabled = false
release_label = "release"
```

Remove `dist_config`, `targets`, `binary` and `include` from this factory
contract. Reject legacy fields with an actionable migration error before
writes; do not silently ignore or reinterpret them.

Targets, binary selections, includes, archives, checksums, installers, cargo-dist
version, runner mappings, native dispatch settings and native hook references
belong in cargo-dist configuration. Do not copy them into factory settings.
Read and validate the supported native configuration before planning changes or
authorizing a release. Retain the current supported-target restriction without
requiring a second, matching target list.

| File class | Owner after setup | Acme behavior |
| --- | --- | --- |
| Native cargo-dist configuration, normally `dist-workspace.toml` | Project | Read and validate; never reconcile it through sync |
| Cargo-dist-generated files, including its native release workflow | cargo-dist | Never render, adopt, rewrite or delete them |
| Acme release handoff, reusable policy workflow and helper | Acme | Render and synchronize only these integration assets |

Acme's managed-file record must not claim either native configuration or
cargo-dist-generated paths. Disabling the Acme module must not delete them.
Project-owned references to Acme hooks require an explicit handoff before
removing the referenced integration assets.

`init` may seed a starter `dist-workspace.toml` only when no supported native
configuration exists. Seed the current five targets and compatible native
defaults; subsequent edits belong to the project. Preserve existing
configuration byte-for-byte, rejecting incompatible inputs without rewriting
them. Keep the starter outside the recurring managed inventory.
For a supported package with Cargo `publish = false`, set native `dist = true`
so binary distribution remains enabled without enabling crate publication.

Init remains local and deterministic. It does not invoke Cargo, `dist init`,
`dist generate` or GitHub. The owner separately runs the pinned cargo-dist
generator and reviews its files. Editing native settings may require native
workflow regeneration; Acme must not perform that regeneration during sync.

### Dispatch and authorization

The intended flow is:

1. A human squash-merges the eligible, labeled release PR. Acme validates the
   authenticated PR, merge SHA `M`, stable version, required checks and policy.
2. Acme requires publication enabled in both the approved merge's config and
   authenticated current default-branch config. It creates a uniquely named
   candidate branch pointing exactly at `M`, then dispatches the native
   cargo-dist workflow against that branch with the intended version tag.
3. Cargo-dist builds the configured native and global artifacts. Acme's native
   policy hook revalidates authorization before the first publication write.
4. Cargo-dist creates the version tag and GitHub Release, uploads assets, and,
   when selected, publishes the Homebrew formula afterward.

The candidate branch is transport for a pinned workflow run, not the version
tag or an independent approval. Record its ref, `M`, release PR and originating
handoff run in evidence. Never dispatch against moving `main`, retarget an
existing candidate ref, or accept a native run whose revision differs from
`M`. Later main-branch merges must not change the release revision.
Candidate naming, duplicate/rerun handling and lifecycle need qualification;
this proposal does not add automatic abandoned-ref cleanup.

Use cargo-dist's native `dispatch-releases = true` support. GitHub permits
`GITHUB_TOKEN` to initiate `workflow_dispatch`, unlike ordinary tag-push
chaining. Qualify narrowly scoped handoff permissions for candidate-ref
creation and workflow dispatch; do not reuse release-App or tap credentials
implicitly. This release-workflow invocation does not enable the paused
coordinator or task-dispatch modules.

The reusable Acme policy check must reject disabled publication, invalid
handoffs, unsupported native configuration and revision drift. It must guard
manual starts and reruns as well as Acme-initiated starts. Register it through
supported native custom-job settings, never edits to generated YAML.
An early plan hook alone is not proof of authorization at publication time.
Required gate behavior must be qualified before choosing the exact hook and
recording its required native settings in the final contract.
After writes start, the owner must cancel a running writer when needed;
configuration revocation is not rollback or continuous cancellation.

Keep `publication_enabled` default-off, preserve the release-label handoff,
and do not restore the old repository activation variable. Doctor reads native
configuration and checks integration compatibility without claiming native
workflow ownership or repairing either tool's files.

### Homebrew must compose natively

The standard native settings enable formula generation and tap publication:

```toml
[dist]
installers = ["homebrew"]
tap = "OWNER/homebrew-tap"
publish-jobs = ["homebrew"]
```

These are relevant entries, not a complete config. Add Homebrew to existing
arrays without replacing other selected installers, publishers or required
Acme hook references. Regenerate the cargo-dist-owned workflow after changing
settings that affect generated CI.

Prerequisites remain an existing tap repository and `HOMEBREW_TAP_TOKEN` in
the releasing repository, with permission to push to the tap's target branch.
Tap rules must permit the native publisher's commit/push behavior. Acme neither
creates the tap nor provisions, reads or substitutes the token value.
With Homebrew unselected, GitHub publication needs no tap credential.

Create the GitHub Release during native `host`, after successful builds and
the qualified policy check, before Homebrew publication. Use compatible
`github-release = "host"` or native automatic behavior; do not force
`github-release = "announce"` for this GitHub-hosted Homebrew flow. Native
announce-stage creation can expose a formula whose release downloads do not
exist yet. Build-before-version-tag does not require waiting until announce:
the host stage already follows artifact builds.

Cargo-dist owns formula generation, URLs, hashes and tap updates. Acme adds no
Homebrew renderer, uploader, workflow patch or second settings block. A tap
failure after GitHub publication is a separate integration failure; do not
roll back the GitHub release or claim both operations succeeded.
Rerun behavior for that partial success must be qualified rather than assumed.
An existing project-owned Homebrew publisher is not silently replaced or
activated by this proposal; its migration retains separate owner approval.

### Migration and superseded boundaries

This proposal replaces the earlier generated/existing ownership modes and
mirrored factory fields. It replaces Acme's custom packaging, capture and upload
pipeline with native cargo-dist behavior. The earlier prohibition on arbitrary
dispatch remains an authorization requirement: only the qualified, guarded
native dispatch route is proposed, not unrestricted publication.

Do not assume the custom publisher's exact-retry, per-target smoke-check or
`release-evidence.json` guarantees carry over. Document native runner,
artifact/evidence/retry behavior and differences for owner review before
replacement implementation is approved.
Preserve the binding between the approved PR, `M`, candidate ref, native run
and published version; a green native workflow alone is not proof of that
binding or successful installation.

Migration requires an explicit owner-reviewed ownership handoff. Preserve
native config bytes while removing their Acme ownership, reconcile retired
factory fields, generate/review the native workflow, and review the Acme
handoff/hooks. Do not let a normal sync delete an old owned dist config,
overwrite a competing workflow or silently transfer ownership. Fail before
writes while an unsafe or ambiguous ownership record remains.

Acme's installed release assets and managed record stay unchanged during this
authoring task. Keep publication false. Adoption, credential use, any hosted
release/tap proof and live activation require separate approval.

### Qualification evidence and remaining blockers

Source inspection used cargo-dist `v0.32.0`:
[native customization](https://github.com/axodotdev/cargo-dist/blob/v0.32.0/book/src/ci/customizing.md#custom-jobs),
[dispatch and release phases](https://github.com/axodotdev/cargo-dist/blob/v0.32.0/book/src/reference/config.md#github-release),
and [Homebrew setup](https://github.com/axodotdev/cargo-dist/blob/v0.32.0/book/src/installers/homebrew.md).
[GitHub documents the token-trigger exception](https://docs.github.com/en/actions/how-tos/write-workflows/choose-when-workflows-run/trigger-a-workflow).

Local qualification on 2026-12-20 used a disposable project outside the
checkout, five targets, native dispatch, host-phase GitHub publication and
standard Homebrew settings. These commands passed under cargo-dist `0.32.0`:

- `mise exec cargo-dist@0.32.0 -- dist generate --mode ci`
- `mise exec cargo-dist@0.32.0 -- dist generate --mode ci --check`
- `mise exec cargo-dist@0.32.0 -- dist plan --tag v1.0.0 --output-format=json`
- `actionlint -oneline .github/workflows/release.yml`

The generated plan included the formula. Inspection of the actual generated
workflow confirmed GitHub release creation in `host`, a Homebrew job depending
on `host`, the configured tap, and `HOMEBREW_TAP_TOKEN` usage. This verifies
native wiring, not a remote release, tap push or working `brew install`.

The existing real native formula/checksum integration also passed:
`mise exec cargo-dist@0.32.0 -- python3 -m unittest discover -s tests -p test_release_execution.py -k real_global_installers_source_and_checksums_with_synthetic_native_captures`
(one test). Its native captures are synthetic; it does not prove the proposed
Acme hooks or live Homebrew publication.

Replacement implementation remains blocked on qualification and review of:

- Exact-ref dispatch, authenticated handoff linkage, current/merged config
  checks, later main merges, duplicate runs and reruns.
- A mandatory pre-host policy gate that cannot be bypassed by failed, skipped
  or cancelled hooks, dry-run/prerelease branches or manual starts. Confirm
  ordering against both GitHub release writes and tap publication. Do not move
  GitHub creation to announce merely to accommodate a late guard.
- Native runner, smoke-check, retry, partial-success, artifact and evidence
  semantics, including a failed tap push after a successful GitHub Release.
- Job permissions. Ordinary native plan/build jobs inherit root
  `contents: write`, unlike this spec's read-only build jobs. Resolve that
  difference through supported upstream settings or an explicitly reviewed
  contract change, not patched generated files or an implicit waiver.
  Native Action pins can use `github-action-commits`, as verified below.

Hosted cross-platform builds, exact-ref dispatch, gate execution, tap writes
and installation have not been tested. Source inspection and local generation
do not establish those outcomes. Stop and report an unsupported boundary
instead of silently falling back to Acme-owned native files.

#### Follow-up native-workflow qualification

A second disposable project used the same five targets, dispatch and Homebrew
settings, with custom jobs at every extension phase. It also supplied native
Action commit overrides and attempted read-only permissions for both custom
and built-in job names. The same generate, consistency-check and plan commands
above passed; `actionlint -oneline .github/workflows/*.yml` also passed.
This exercised generation and local planning, not hosted execution.

The generated workflow and pinned upstream sources establish these boundaries:

| Requirement | Finding | Result |
| --- | --- | --- |
| SHA-pinned Actions without generated-file edits | `[dist.github-action-commits]` overrides checkout/upload/download references. The probe also preserved ratchet comments supplied in those values, and the native consistency check passed. | Supported through native config for the Actions in this probe; other selected native features need complete pin coverage. |
| Mandatory successful policy check before GitHub publication | Native `host` accepts `skipped` custom local/global jobs as well as `success`. Global hooks run alongside native global builds. Host hooks run alongside native host rather than before it; publish hooks run afterward. | No qualified success-only pre-host gate. Registering a hook alone does not meet the proposed authorization contract. |
| Read-only native plan/build jobs | The generator hard-codes root `contents: write`. `github-custom-job-permissions` changes custom jobs, not ordinary built-in plan/local/global jobs; the attempted built-in overrides did not change their inherited permissions. | No supported permission configuration found that meets the proposed ordinary build-job contract. |

The gate finding follows from the generated job dependencies and conditions;
it is not a claim that a hosted failure or skipped-job scenario was executed.
The relevant pinned sources are the
[workflow template](https://github.com/axodotdev/cargo-dist/blob/v0.32.0/cargo-dist/templates/ci/github/release.yml.j2)
and [workflow generator](https://github.com/axodotdev/cargo-dist/blob/v0.32.0/cargo-dist/src/backend/ci/github.rs).

Read-only inspection also checked the latest stable release reported by GitHub
on 2026-12-20, `v0.34.0`. Its
[template](https://github.com/axodotdev/cargo-dist/blob/v0.34.0/cargo-dist/templates/ci/github/release.yml.j2)
still admits skipped local/global hooks before host, and its
[generator](https://github.com/axodotdev/cargo-dist/blob/v0.34.0/cargo-dist/src/backend/ci/github.rs)
still sets root `contents: write`. This is source evidence only; that version
was not installed or generated in the probe.

The proposed native-workflow replacement therefore remains blocked. Preserving
this design needs upstream support for the required gate and permissions, or
a separately reviewed design change. Do not waive these requirements, transfer
generated-file ownership or begin replacement implementation to work around
the findings.

#### Workaround options for review

Two alternatives can preserve native settings without patching generated YAML:

1. **Fix the cargo-dist generator.** Add a success-required policy stage after
   artifact builds and before host, and emit read-only plan/build permissions
   with write permissions limited to publishing jobs. An upstream fix, or a
   temporarily pinned fork while that fix is reviewed, preserves cargo-dist
   ownership of generated files and its native Homebrew publisher. A fork adds
   maintenance and requires separate qualification of its version, installation
   source and update path; a native version setting alone does not establish
   that a forked binary will be installed.
2. **Keep Acme-owned orchestration.** Read project-owned native config, use
   cargo-dist for planning and packaging, and retain an Acme-owned workflow
   with explicit build permissions and a guarded publisher. Do not edit or
   adopt cargo-dist-generated files, or leave a competing native publisher
   active. This requires a revised orchestration contract and qualification of
   Homebrew publishing; native formula generation alone does not supply the
   native tap-publishing job in an Acme workflow.

The generator-first route best preserves the selected native-pipeline design.
These are options for owner review, not approved implementation or permission
to start work in another repository.

### Proposed acceptance scenarios

1. **One configuration source.** Init seeds only an absent native config and
   preserves an existing compatible one. Subsequent target/installer edits use
   native settings and the native generator without mirrored factory fields.
2. **Ownership and migration.** Render/sync/disable never claim, modify or
   delete native config/generated files. Legacy settings or unsafe existing
   ownership block writes and identify the required manual handoff.
3. **Authorized native publication.** An eligible merged PR dispatches exactly
   `M`; all selected builds and the mandatory fresh policy check precede
   publication. Disabled, stale, skipped-gate and unauthorized manual/rerun
   cases produce no release or tap writes.
4. **Composable optional Homebrew.** Standard native settings, regenerated
   files and separately provisioned tap access publish a formula only after
   its GitHub downloads exist. No Acme-specific Homebrew setting or publisher
   is needed; an unselected tap adds no credential requirement, and a tap
   failure reports partial success accurately.

These scenarios define the proposed outcome, not observed implementation
results or build approval. Review this amendment and resolve the qualification
blockers before separately approving replacement implementation.
