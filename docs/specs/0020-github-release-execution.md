# GitHub release execution and binary assets

Implementation issue: https://github.com/tylerbutler/acme/issues/445

## Schema 2 amendment

The owner approved [#374](https://github.com/tylerbutler/acme/issues/374)
against `430ed943f22c5f8ca967cb2631aa2b99f15ec58f`; the concrete delta is in
[spec 0035](0035-factory-config-v1.md#schema-2-amendment).
Cargo-dist selection has no empty backend table, configurable release label
or automatic-handoff flag. The fixed `release` label coordinates validated
human-merged release PRs with the native publisher. Preserve authenticated
current-revision/config checks, external snapshots, protected preparation,
native publishing settings and all qualification prerequisites.
Tool-provisioning Mise pins belong to optional toolchain management;
release retains publishing-setting ownership. Other release variants remain.
This changes bundled sources only, not installed activation or publication.

## Custom job amendment for binary releases

If cargo-dist supports a custom job, Acme must not prevent its use. This
amendment applies to binary releases. Library releases keep their contract of
exactly one custom publish job.

- Read `./NAME` entries from `plan-jobs`, `global-artifacts-jobs`, `host-jobs`,
  `publish-jobs` and `post-announce-jobs`. `NAME` contains only ASCII letters,
  digits, underscores and hyphens, and must not be an integration workflow name.
- Exempt only the selected `.github/workflows/NAME.yml` files from the
  overlapping-publisher check. Other known publishers still need a handoff.
- The generated-Action checks accept the exact call
  `$/.github/workflows/NAME.yml` for each selected job. With
  `macos_builder = "zigbuild"`, doctor also accepts the build workflow call.
- The project owns each workflow, its credentials, permissions and retry policy.
  Acme does not render, hash or certify it. The external snapshot format does
  not change.
- Status adds `custom_publish_jobs`, with the job conclusion for each custom
  publish job. A successful conclusion does not prove registry or tap contents.
- `local-artifacts-jobs` remains reserved for `macos_builder = "zigbuild"`.

## Approved zigbuild macOS builder amendment

The owner approved this concrete amendment and its bounded implementation for
[#397](https://github.com/tylerbutler/acme/issues/397) through a verified
coordinator relay on 2026-12-28. The accepted proposal is recorded in that
issue. Its base is `f6fc313e0deb0595bb4505cfb3bba742aef41bc2`. This amendment
changes bundled sources only. It does not authorize installed-asset upgrades,
target adoption, activation, credentials or publication.

`[acme.modules.release.cargo_dist]` takes one optional field, `macos_builder`.
Its values are `"cargo-dist"` and `"zigbuild"`. Omission means
`"cargo-dist"`, and then render, sync and the managed settings stay exactly as
before. An empty `cargo_dist` table, other fields and use with other release
implementations are rejected.

With `macos_builder = "zigbuild"`:

- The "cross compilation" and "custom build commands" exclusions in
  [Selected tooling and scope](#selected-tooling-and-scope) do not apply to the
  Acme build job below. Workspaces, libraries and the other exclusions stay.
- Acme owns `.github/workflows/acme-release-build.yml`. Cargo-dist calls it as
  its only local-artifacts job, with the plan manifest as the `plan` input.
  It builds every selected target and uploads `artifacts-build-local-*`
  artifacts. It never creates, edits or uploads to a GitHub Release.
  Cargo-dist's global and host jobs still make the checksums, manifest,
  installers and release.
- macOS targets build on `ubuntu-24.04` with `cargo zigbuild --locked
  --profile dist`. `.github/acme/release.py package-zigbuild` writes the
  archive, `.sha256` file and local manifest with the names, layout and
  contents that the plan lists. It rejects an executable that is not a
  64-bit Mach-O file. Other targets run the pinned `dist build` with the plan's
  runner and arguments.
- Acme manages two more settings in `dist-workspace.toml`, as in
  [spec 0033](0033-managed-config-settings.md): `build-local-artifacts = false`
  and `local-artifacts-jobs = ["./acme-release-build"]`. The owner regenerates
  `release.yml` with the pinned generator. Cargo-dist emits the
  self-repository call `$/.github/workflows/acme-release-build.yml`, and the
  Action check accepts only that exact path. Without zigbuild, both settings
  are rejected in project config.
- `modules/github-release-execution/module.toml` declares `zig = "=0.17.1"` and
  `cargo-zigbuild = "=0.25.1"`. They resolve only with zigbuild. With Mise toolchain
  management enabled, Acme also manages `tools.cargo-zigbuild` and `tools.zig`, as in
  [spec 0034](0034-exact-tool-dependencies.md#selection-and-conflicts).
- The pinned mise setup action installs prebuilt cargo-dist, cargo-zigbuild and Zig
  for the integration check and this workflow. Each command names its exact versions
  with `mise exec TOOL@VERSION`, so it does not depend on the project's mise config.
  mise checks the Zig download against the Zig Software Foundation's minisign key.
  This replaces the PyPI `ziglang` wheel and its hash in the renderer, by owner decision.
- On `pull_request`, the build workflow makes its own plan with the pinned cargo-dist.
  All later steps are the same as in a release: it builds and packages every selected
  target. It keeps workflow artifacts for three days and publishes nothing. The owner
  approved this rule on 2026-12-30. It replaces the macOS-only pull request check.
- The macOS binaries support the same macOS versions as native cargo-dist builds:
  11.0 for `aarch64-apple-darwin` and 10.12 for `x86_64-apple-darwin`. The build job
  sets `MACOSX_DEPLOYMENT_TARGET`, because Zig has a newer default. `package-zigbuild`
  rejects a binary that needs a newer version or names no version. There is no setting
  for these values. The owner approved this rule for [#445](https://github.com/tylerbutler/acme/issues/445) on 2026-12-30.
- When a project turns on zigbuild, `sync` stops until `release.yml` is regenerated, and
  writes no files. Its error names the settings that the generator needs first.
- No Developer ID signing or notarization is added. Zig applies an ad-hoc
  signature to `aarch64-apple-darwin`; `x86_64-apple-darwin` stays unsigned,
  as before.

Switching back to `"cargo-dist"` removes the owned build workflow only after
project files stop referencing it. Relinquished hook settings stay in
project config until the owner removes them and regenerates `release.yml`.

## Proposed Homebrew GitHub App publisher amendment

**Status: proposed for [#401](https://github.com/tylerbutler/acme/issues/401).
Merging this amendment authorizes the one task under
[Bounded task and acceptance](#bounded-task-and-acceptance). It does not cover
activation, credentials or publication.** Its base is `5aa56971764117a7a1fb7b6040eba1d20887bc66`.
It builds on the project-owned custom job support merged in
[#400](https://github.com/tylerbutler/acme/pull/400).

Cargo-dist's built-in Homebrew job needs a `HOMEBREW_TAP_TOKEN` secret. This
amendment adds an Acme-owned job that uses a GitHub App instead. It applies only
to binary releases with `implementation = "cargo_dist"`.

### Settings

```toml
[acme.modules.release.cargo_dist]
homebrew_publisher = "github-app"
app_id_secret = "RELEASE_APP_ID"
app_private_key_secret = "RELEASE_APP_PRIVATE_KEY"
```

- `homebrew_publisher` accepts `"cargo-dist"` (the default) or `"github-app"`.
  With the default, render, sync and doctor do not change.
- `homebrew_publisher = "github-app"` requires both `app_id_secret` and
  `app_private_key_secret`. They have no defaults: reject the config if either
  is missing. Their name rules match `release_intent`. Reject them without
  `homebrew_publisher = "github-app"`.
- `macos_builder` becomes optional when `homebrew_publisher` is present. The two
  settings are independent. An empty `cargo_dist` table is still rejected.
- The tap stays in `dist-workspace.toml`. Acme adds no tap setting.

### Project configuration

The project selects the job in its own cargo-dist config, then regenerates
`release.yml` with the pinned generator:

```toml
[dist]
installers = ["homebrew"]
tap = "OWNER/homebrew-tap"
publish-jobs = ["./acme-publish-homebrew"]
```

These are relevant entries, not a complete config. Acme verifies the
`publish-jobs` entry but does not manage it. Under
[spec 0033](0033-managed-config-settings.md), a claim owns a whole array, so a
managed claim would remove the project's other publish jobs.

Before any write, preflight requires all of these conditions:

- `publish-jobs` contains `./acme-publish-homebrew` exactly once.
- `publish-jobs` does not contain the built-in `homebrew` job.
- `installers` contains `homebrew`, and `tap` is a valid `OWNER/REPOSITORY`.

Without the setting, reject the `./acme-publish-homebrew` entry. Cargo-dist
warns that its built-in Homebrew job is disabled. That warning is expected.

### Workflow

Acme owns `.github/workflows/acme-publish-homebrew.yml`. The name is reserved for
this integration. Cargo-dist calls the workflow with the `plan` input after the
host job, so GitHub downloads exist before the tap changes.

- Render the tap from `dist-workspace.toml` and the two secret names from the
  factory config. Pin all Actions through `action-pins.toml`.
- Use the `publish-homebrew-formula` action from `tylerbutler/actions`, as the
  existing `tylerbutler/trellis` publisher does.
- Give the job's `GITHUB_TOKEN` no permissions. Limit the App token to the tap
  repository and to `contents: write`.
- Skip a prerelease unless the plan sets `publish_prereleases`.
- Do not create or edit a GitHub Release. Do not create the tap.
- If the tap already contains the same formula, succeed without a commit. A
  selective rerun of this job must not fail for that reason.

[tylerbutler/actions#73](https://github.com/tylerbutler/actions/pull/73) limits
the App token to `contents: write` and lets a rerun succeed when the formula is
unchanged. Pin the action at `0a6a3f62c3e5e85178bc431933464a1421e00b82` or a later
reviewed revision.

### Doctor and status

- Doctor checks that the tap exists and that both secret names are present. It
  never reads a secret value. It reports App installation, App permissions and
  tap branch rules as `UNVERIFIED`. It does not check `HOMEBREW_TAP_TOKEN`.
- Status reports this job's conclusion as `tap_publication`, not in
  `custom_publish_jobs`. The recovery guidance for a failed tap applies: do not
  roll back the GitHub Release.

### Turning it off

To take over the workflow, copy it to a project-owned name, change the
`publish-jobs` entry to that name and regenerate `release.yml`. Then set
`homebrew_publisher = "cargo-dist"` or remove the setting. Sync removes the owned
workflow only after project files stop referencing it.

### Bounded task and acceptance

Implement this amendment as one task. Its prerequisites are merged, and no
further owner approval is needed to start it. Tests must show that:

1. Default output is unchanged, and the schema rejects each invalid combination
   under "Settings".
2. Sync renders the workflow with the configured tap and secret names. Each
   preflight condition fails before any write.
3. The pinned cargo-dist generates the expected job, with and without
   `macos_builder = "zigbuild"` and with another project publish job.
4. Doctor and status report the results above, including a failed tap job after
   a published GitHub Release.
5. Turning the option off follows the ownership rules above.

A hosted publication to a real tap needs separate owner approval. Until then,
report it as unverified.

Non-goals are an Acme-owned crates.io publisher, settings for formula content,
commit identity or `brew style`, and provisioning the tap, App or secrets. A
project that needs those settings must own its job.

**Status: existing release contract, with the owner-approved factory-settings
amendment tracked in [#281](https://github.com/tylerbutler/acme/issues/281).
The amendment does not activate or publish releases.**

The [cargo-dist ownership and Acme integration amendment](#proposed-cargo-dist-ownership-and-acme-integration-amendment-review-only)
below supersedes the earlier cargo-dist publisher and factory-settings
contracts. The owner approved its bounded replacement implementation in
[#284](https://github.com/tylerbutler/acme/issues/284), accepting this document
at `4b508adb3a73eccb91c5bf5e808063d30cd96555`. Earlier sections remain historical
basis where the amendment changes them. Other release implementations retain
their contracts. Adoption, activation and live publication remain separate.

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

## Proposed cargo-dist ownership and Acme integration amendment (review only)

**Status: owner-approved for bounded implementation in
[#284](https://github.com/tylerbutler/acme/issues/284), 2026-12-21.
The accepted proposal is revision `4b508adb3a73eccb91c5bf5e808063d30cd96555`.
No activation, credential provisioning or publication approval.**

The proposal text below records the accepted delta. References to proposed
status and the earlier #281/#283 task identify its authoring history, not a
second implementation task. #284 replaces that earlier implementation.

### Basis, goal and approaches

The default-branch spec base is
`85b9e25c63a440f01cd7774efc72a2167bc2bb14`. This proposal revises the approach
in [#281](https://github.com/tylerbutler/acme/issues/281) and draft
[#283](https://github.com/tylerbutler/acme/pull/283). Their earlier implementation,
`8aa5a0c0e80ac578f5711ef10c6dcb6e66ba4b6e`, does not implement this proposal.
The existing contract above remains the baseline until the replacement is
approved and implemented.

Cargo-dist owns release mechanics. Acme owns the integrated setup, release
handoff, status and recovery experience. Users should not have to assemble that
integration themselves, but Acme must not become a second packager or publisher.

The owner selected these directions for the proposed contract:

| Choice | Selected approach | Alternative and tradeoff |
| --- | --- | --- |
| Configuration | `init` can seed standard cargo-dist config; the project maintains it afterward | Mirrored factory settings create two configuration sources |
| Ownership | Cargo-dist keeps its generated files; Acme owns separate integration workflows | Acme-owned packaging/orchestration retains more publisher maintenance |
| Trigger | Acme dispatches cargo-dist for the approved merge; builds precede the version tag/release | Tag-push creates the version tag before builds |
| Control boundary | Factory settings control Acme's automatic handoff; direct manual cargo-dist releases remain available | A universal Acme publication gate needs a different publisher contract or upstream changes |
| User experience | Acme supplies setup checks, linked runs/results, recovery guidance and download checks | Delegating everything without integration leaves users to assemble the experience |

A cargo-dist fork and edits to its generated workflow are not part of this
approach. The current single-package Rust CLI scope, five supported target
triples and qualified cargo-dist `0.32.0` remain the initial compatibility
boundary. This proposal does not add other presets, platforms, publishers,
crates.io/Hex publication, provisioning or automatic abandoned-ref cleanup.
Other release implementations keep their existing contracts.

### Factory settings and file ownership

For the cargo-dist implementation, the proposed factory settings are:

```toml
[acme.modules.release]
enabled = true
implementation = "cargo-dist"
automatic_handoff_enabled = false
release_label = "release"
```

`automatic_handoff_enabled` defaults to false. It controls Acme-initiated
dispatch, including retries of the Acme handoff workflow. It does not control
direct manual cargo-dist runs, cancel an already dispatched run, or revoke a
writer's credentials. Doctor and workflow summaries must use that meaning.

Retire `publication_enabled`, `dist_config`, `targets`, `binary` and `include`
from this implementation's factory contract. Reject their use with an
actionable migration error before writes; do not silently reinterpret the old
publication switch as the narrower handoff switch.

Targets, binaries, includes, archives, checksums, installers,
runner mappings and publishing settings belong in project-owned cargo-dist
configuration. Require `dist-workspace.toml` for workspace settings. Root
`[package.metadata.dist]` may contain only supported package overrides.
Reject metadata-only configuration before generation or writes. Do not
migrate settings automatically.
Read the effective settings without requiring a second factory target list.
Validate integration requirements; let cargo-dist validate its packaging
settings instead of copying its entire configuration schema into Acme.

| File class | Owner after setup | Acme behavior |
| --- | --- | --- |
| Cargo-dist configuration | Project except for two fixed settings | Manage only `cargo-dist-version` and `dispatch-releases` under [spec 0033](0033-managed-config-settings.md#fixed-cargo-dist-settings-301) |
| Existing root mise file | Project except for managed pins | Manage `tools.cargo-dist` at the same version as `cargo-dist-version` |
| Cargo-dist-generated files, including `.github/workflows/release.yml` | cargo-dist | Never render, adopt, rewrite or delete |
| `.github/workflows/acme-release.yml` | Acme | Validate and dispatch the automatic handoff; do not package or publish |
| `.github/workflows/acme-release-check.yml` | Acme | Check cargo-dist generation/plan and integration prerequisites |
| `.github/workflows/acme-release-status.yml` | Acme | Observe correlated runs, verify downloads and report results |
| `.github/acme/release.py` | Acme | Support those integration workflows, not a second release uploader |

Under the owner-approved #301 amendment at `be8f32e`, the managed-file record
records the two workspace settings and the mise pin when applicable, never
whole cargo-dist config or generated paths.
Disabling the module removes only Acme-owned integration assets, not cargo-dist
settings or its publisher. Project-owned references to an Acme asset require an
explicit handoff before removing that asset.

### Setup and checks

`init` may seed `dist-workspace.toml` only when neither that file nor root
`[package.metadata.dist]` exists. Seed the current five targets, supported version, dispatch-based
release settings and host-phase GitHub publication. A package with Cargo
`publish = false` needs cargo-dist `dist = true`; binary distribution must not
enable crate publication. Keep the starter outside recurring managed ownership.

`init` and ordinary `sync` insert or restore `cargo-dist-version = "0.32.0"`
and `dispatch-releases = true` with their guidance markers. In an existing
root `mise.toml` or `.mise.toml`, also restore `tools.cargo-dist = "0.32.0"`.
Reject both files together. Cargo-dist alone does not require mise. Preserve all
unrelated bytes. Report other incompatible inputs with the failed requirement
and the project-owned file to change; do not rewrite them. Validate the
planned config before writing. `doctor` and `sync --check` report drift
without edits. Missing Cargo/profile prerequisites need clear setup steps,
not unrelated source or toolchain edits.

Init remains local and deterministic. It does not invoke Cargo, `dist init`,
`dist generate` or GitHub. Explain the next generator command and which files
the user must review. The owner runs the pinned generator; neither render nor
sync regenerates cargo-dist files.

The Acme release-check workflow runs the pinned cargo-dist generation
consistency check and a non-publishing release plan. It reports stale generated
files and the regeneration command. Acme-authored workflows use SHA-pinned
Actions with ratchet comments; cargo-dist's `github-action-commits` setting
provides pins for its generated Actions without editing generated YAML.
Selected cargo-dist features need complete pin coverage.

Doctor stays read-only and static for local project inputs. It reports the
effective cargo-dist source/version/targets, Acme handoff state, expected
workflow integration and optional Homebrew prerequisites. It does not run
Cargo or cargo-dist, repair either tool's files, or claim a static read proves
generation consistency. The release-check workflow supplies that executable
check.

Unavailable remote visibility must be `UNVERIFIED`, not a passing prerequisite.
A tap secret name's presence is not proof of its permissions or branch-rule
compatibility. Never read or expose its value.

### Approved external-output snapshot amendment

The owner approved this bounded amendment and its implementation in #284/#285
through an authenticated direct conversation on 2026-12-21 (UTC). Its
default-branch spec base is `4b508adb3a73eccb91c5bf5e808063d30cd96555`.
The approval covers the contract and acceptance scenarios below together in
that PR. It grants no activation, adoption, provisioning or publication consent.

Track external-tool outputs without extending Acme file ownership. Each
supported module declares its tool identity, qualified version, fixed
generation options and fixed input/output inventory. The initial provider is
`github-release-execution` with cargo-dist `0.32.0`; this does not add generic
command hooks or support for other external tools.

Integrate ordinary recording and verification into existing commands. The
approved Changie preparation amendment below permits one narrow additional
entry point; do not add a generic recording command or refresh flag:

- Ordinary `sync` requires the declared tool on `PATH`, checks its actual
  version with `dist --version`, then runs
  `dist generate --mode ci --check`. After successful validation, record the
  captured input/output hashes automatically. Do not install tools or run
  generation without `--check`. Capture paths before the check and reject
  changes observed when reading them again afterward.
- `sync --check` and `doctor` verify the snapshot without invoking tools or
  updating metadata. Missing records, incompatible tool identity/options and
  changed, missing, unsafe or extra recorded paths fail verification. Doctor
  does not claim that a matching snapshot proves current generator execution
  or authenticity.
- `init` remains deterministic and tool-free. Do not create an unvalidated
  snapshot. Explain the external generation and ordinary sync steps.
- The release integration check verifies the snapshot and retains its existing
  pinned generation-consistency check and non-publishing plan.
- Release validation verifies the snapshot using tracked regular-file bytes at
  the authenticated approved release `merge_commit_sha`, before any handoff
  write. Do not substitute current branch or checkout bytes.

Use `factory/external-files.json`, separate from `factory/managed-files.json`.
Record format version 1 has a `tools` array. The cargo-dist entry contains
`module`, `tool`, `version`, `generation_options`, `inputs` and `outputs`.
Set `module = "github-release-execution"`, `tool = "cargo-dist"`,
`version = "0.32.0"` and
`generation_options = ["generate", "--mode", "ci"]`.

The fixed input map contains `.cargo/config`, `.cargo/config.toml`,
`Cargo.lock`, `Cargo.toml`, `dist-workspace.toml` and `rust-toolchain.toml`.
Each value is the lowercase SHA-256 of the file, or `null` for an absent
optional input. Binding absence detects a newly added input. Existing project
preflight still requires Cargo.toml, Cargo.lock and rust-toolchain.toml.
The output map contains `.github/workflows/release.yml` with its nonempty
regular-file SHA-256. These paths cover the initial supported CI-generation
integration, not every packaging or build input.

Require LF line endings in recorded text inputs and outputs. Reject CRLF before
recording, with the path and instructions to use `text eol=lf` attributes and
convert existing files. This prevents Git's CRLF-to-LF conversion from creating
a locally valid snapshot that fails exact-commit verification. Project-owned
Git attributes must preserve the recorded bytes; content-changing clean filters
are outside this initial contract. Acme does not rewrite files or attributes.

Keep JSON output deterministic, path-sorted and newline-terminated. Reject
unknown fields, unsupported formats and invalid inventories or hashes.
Validate supported paths before writes. Do not derive read/write paths or
commands from the record. A valid stale baseline may advance only after
the qualified checker succeeds; malformed records require explicit repair.
Use normal staged replacement for the external record and keep the ownership
record last. Existing partial-I/O and concurrent-writer limits still apply.

Neither the external files nor this snapshot becomes managed-file ownership.
Render does not emit a snapshot. Sync never regenerates, adopts, replaces or
deletes cargo-dist files. Disabling or switching away from this provider
preserves its external files and snapshot. Do not silently refresh hashes in
verification jobs or release handoff. The fixed, pre-commit preparation path
below is the only workflow recording exception. Hashes establish consistency with a
validated baseline, not compiler provenance or a universal publication gate.
Changes to recorded inputs require a normal validated sync unless the bounded
Changie preparation path below accepts their native version/lockfile changes.

Acceptance scenarios:

1. Repeated successful sync produces identical snapshot bytes and a clean
   check, without adding external paths or the snapshot to managed ownership.
2. Missing records and changed input/output hashes, tool versions/options,
   optional-input presence or unsafe paths fail read-only checks without
   invoking tools or changing either record.
3. Missing/wrong-version tools, failed consistency checks and files changed
   during validation stop sync before Acme writes or accepts a new baseline.
   Reject CRLF inputs/outputs before accepting a Git-incompatible snapshot.
4. Init creates no unvalidated baseline. Render, disable and ownership handoff
   preserve externally owned files and snapshot metadata.
5. A stale or missing snapshot at the approved merge blocks all handoff writes.
   Unrelated changes in the current checkout do not replace exact-commit
   evidence. Retain the real pinned generator check and non-publishing plan.

### Approved Changie snapshot-preparation amendment

The owner approved this concrete amendment and its bounded implementation
through an authenticated direct conversation for
[#296](https://github.com/tylerbutler/acme/issues/296).
The [accepted proposal](https://github.com/tylerbutler/acme/issues/296#issuecomment-7932101994)
uses default-branch base `3076d0c44a6a3254ab76ff3c528e9f6f63c73575`
for this spec and spec 0026. This approval covers the amendment and matching
implementation in one PR, not tagging, publication, activation, provisioning
or later adoption.

When enabled Changie release intent is combined with this cargo-dist executor,
include the validated external snapshot in the same release PR as the native
version and lockfile changes. Apply this integration regardless of
`automatic_handoff_enabled`; other module combinations keep their existing
behavior. No new config setting or snapshot format is introduced.

Provide `acme prepare-release [--check] [--config PATH]` as a fixed preparation
entry point. Default to `factory/factory.toml` and require the Git checkout
root, selected module combination, and concrete non-bootstrap Acme pin matching
the running binary. This is not a generic hash refresh or a substitute for
reviewed ordinary sync after packaging/config changes.

Use the trusted checked-out HEAD as the preparation base. Require its external
record to match its regular-file Git blobs, fixed tool identity/options and
input/output inventory. Reject unsafe paths, symlinks, malformed/missing
records, untracked protected inputs and changed config. Validate the existing
managed record with the ordinary ownership parser and require its recorded
assets to match both their hashes and trusted HEAD bytes. Also protect the
root mise configuration and `.changie.yaml`. These checks do not compile
agent workflows or claim fresh generation of managed assets.

Permit only configured string-valued Cargo.toml version fields and the matching
root-package Cargo.lock version to advance recorded native inputs. Reject
unrelated dependency, checksum or lockfile metadata changes. Normalize the permitted
version fields and compare the remaining TOML data; native-editor formatting
changes do not authorize changes to other values. Preserve the existing
single-root-package restriction. Other external inputs, optional-input
presence and the generated publisher must remain unchanged from the base.
Project preparation retains its project-owned outputs.

Reuse ordinary sync's external provider validation and deterministic recorder.
Require actual cargo-dist `0.32.0`, `dist generate --mode ci --check`, and a
successful non-publishing `dist plan --tag vVERSION --output-format=json`
matching the prepared package version. Capture files before tool execution
and reject changes during validation, including changes to protected managed
assets, HEAD or the record. Replace only `factory/external-files.json`, with
the normal staged writer, after all checks succeed. An already prepared,
matching snapshot may be validated again without changing its bytes.

Check mode does not invoke cargo-dist and writes nothing. It verifies the
current snapshot as well as the trusted-base constraints; a stale version/lock
snapshot fails instead of being refreshed. Ordinary sync, `sync --check`,
doctor, integration verification and exact-approved-merge handoff retain their
existing semantics.

[spec 0036](0036-simpler-changie-release-intent.md) defines workflow
ordering and pinned tool provisioning. Validation
failures leave the old record intact and stop the action before it commits or
pushes a successful release-PR update. Native/project tool changes can remain
in a failed workspace. Existing staged-I/O and concurrent-writer limits apply;
do not promise rollback.

Acceptance scenarios:

1. A normal version/lock bump with real cargo-dist `0.32.0` produces a snapshot
   that passes the existing integration check without manual sync. Repeating
   preparation is deterministic, including with enabled agent modules and no
   compiled-input argument.
2. Wrong tools, stale generation, unsafe paths, protected drift, optional-input
   changes and tool-induced mutations fail before record replacement or a
   successful release-PR update.
3. Focused checks establish metadata-only Acme writes, unchanged managed
   ownership, read-only verification and nonselected behavior. Run the required
   full checks and actionlint on affected rendered workflows.

### Approved native Rust-library adapter amendment

The owner approved this concrete amendment and its bounded implementation for
[#369](https://github.com/tylerbutler/acme/issues/369) through an authenticated
direct conversation on 2026-12-26. The accepted proposal is recorded in that
issue. Its base is `48a3b1603973cd878f2433a5615ac2795eb7acd0`, with spec blob
`a4d0535ec971ed0b6b443abdaf135de51769edb7`. This combined amendment does not
authorize target migration, installed-asset upgrades, activation, credentials
or publication. The local qualification is recorded in #367 at
`d851881c7fc5cc6abfa93431cf0904098863c043`; that documentation PR is not an
implementation prerequisite.

Extend `cargo_dist` to `profile = "library"`, `languages = ["rust"]` without
adding config fields. This supersedes this spec's library-only and crates.io
exclusions only for the following bounded adapter. Preserve the existing CLI
contract, including its unqualified generation options and `vVERSION` tags.

Require one publishable root package with the supported ordinary `src/lib.rs`
target, no binary or workspace, and existing project-owned cargo-dist settings.
Use the module's qualified cargo-dist `0.34.0`. Retain the supported target
selection and Action pins; those targets do not imply library binary builds.
Require `pr-run-mode = "skip"`, `github-release = "announce"`, release creation,
no installers or tap, and exactly one custom publish job `./NAME`. `NAME` may
contain only ASCII letters, digits, underscores and hyphens. Reject integration
workflow name collisions and additional custom phase hooks. The corresponding
`.github/workflows/NAME.yml` must be a nonempty regular file.

The project owns that reusable crates.io publisher, its `workflow_call` plan
input, credentials, permissions, publication behavior and retry policy. Acme
does not generate a second publisher or certify the authored job's semantics.
Cargo-dist calls it with `plan` and inherited secrets. Announce mode orders the
GitHub Release after the custom publisher; a successful job is not proof of
registry contents. Native publishing and manual runs remain independent of
Acme's default-off automatic handoff switch.

Generate and check with an explicit `<package>-v<version>` tag:

```sh
dist generate --mode ci --tag PACKAGE-vVERSION
dist generate --mode ci --tag PACKAGE-vVERSION --check
dist plan --tag PACKAGE-vVERSION --output-format=json
```

Untagged and unified `vVERSION` library plans are unsupported. Native PR
planning is therefore disabled; the Acme integration check supplies the
explicit-tag, read-only replacement. The native manual dispatch default
`dry-run` also remains unsupported for this library shape. Do not select a
real publishing tag just to test a dispatch.

The native self-repository call `$/.github/workflows/NAME.yml` is valid GitHub
syntax on github.com with runner 2.336.0 or later. Do not rewrite generated
YAML. Acme's Action check accepts only the configured publisher's exact
self-repository path in addition to the existing pinned/local forms.
Actionlint 1.7.12 predates this syntax. During qualification, ignore only its
unsupported-format diagnostic for that exact publisher path; lint all other
diagnostics and the authored reusable workflow normally. Do not disable the
whole `uses` rule or ignore arbitrary reusable workflow paths.

Keep external record format 1. For a library, append `--tag` and the derived
package-version tag to `generation_options`, and bind the publisher's LF-only
bytes as one additional, path-sorted input. The publisher never becomes an
Acme-owned output. Verification and exact-merge handoff require the current
derived tag and the publisher hash to match. An intentionally reviewed
publisher/config change requires ordinary validated sync, not preparation or
handoff hash refresh.

For Changie preparation, derive the trusted base definition from its own Cargo
version and the prepared definition from the prepared version. Permit the
version-derived tag to advance with the existing allowed Cargo/lock changes.
Keep the publisher path and bytes protected against trusted HEAD. Retain all
other preparation constraints and metadata-only writes.

Handoff uses the package-version tag and retains the exact approved merge
after the default branch advances. Keep all existing label, human squash
merge, repository, policy, successful required-check, current/merged
enablement, immutable-candidate and retry checks. The merged config's library
profile must agree with the merged Cargo targets. Ordinary changes cannot
dispatch. Candidate parsing and observation must accept the bounded
package-version form without weakening CLI correlation.

For library plans, require one release with the intended package, version and
tag, and no downloadable artifacts. Status validates the correlated plan,
repository, public GitHub Release and exact tag target. An asset-free public
library release is not incomplete merely because it has no binary downloads.
Report the custom publisher job conclusion separately from crates.io
publication, which remains `unverified`. Binary downloads are `not_selected`;
installation and platform execution remain unverified. A green run or empty
manifest must never become successful registry/download verification.

Acceptance scenarios:

1. A real pinned library passes generation, generation-check and nonpublishing
   plan without a dummy binary. Unsafe and incompatible settings fail before
   Acme writes. Apply the narrow actionlint exception above.
2. Verification, preparation and handoff reject unsafe/drifted publisher inputs
   and wrong derived tags. Snapshots bind publisher bytes without ownership;
   preparation advances only permitted version-derived metadata.
3. Handoff keeps the approved merge after main advances, while ordinary PRs
   cannot dispatch. Existing CLI snapshots and checks remain compatible.
4. Status distinguishes public GitHub Release and custom-job evidence from
   unverified registry contents and unselected binary downloads.

Local generation does not qualify hosted permissions, inherited credentials,
native publishing retries or partial-failure recovery. Those remain explicitly
unverified and need separate owner-approved operational qualification. No
target onboarding, release-intent redesign, workspace support or installed
factory changes are part of this amendment.

### Automatic handoff

The intended path is:

```text
reviewed release PR -> Acme handoff -> cargo-dist run -> release and tap results
                                           |
                                 Acme status/download checks
```

Preserve Changie release preparation and the selected `release_label`. For an
Acme-initiated handoff:

1. Validate the authenticated, eligible human squash-merged release PR, required
   checks, stable version and merge SHA `M`, using the existing release-intent
   eligibility rules. Do not treat PR text or labels alone as approval evidence.
2. Require `automatic_handoff_enabled` in both the approved merge's config and
   authenticated current default-branch config. Recheck before Acme creates a
   candidate ref or dispatches. False, unavailable policy or invalid inputs
   block those Acme writes.
3. Create a uniquely named candidate branch pointing exactly at `M`, then use
   cargo-dist's `dispatch-releases = true` workflow with the intended version
   tag. Never dispatch against moving `main` or retarget an existing ref.
4. Link the release PR, Acme run and correlated cargo-dist run. Cargo-dist then
   owns builds, version-tag/release creation, uploads and optional tap updates.

The candidate branch is transport, not the version tag or an independent
approval. Record the repository, PR, `M`, intended tag, candidate ref, Acme
originating run/attempt and cargo-dist workflow identity in handoff evidence.
Bind the observed run to authenticated GitHub metadata and exactly `M`; later
main-branch merges must not change that association.

Rerunning the handoff must first resolve any existing correlated run or release.
Do not blindly dispatch again after a timeout or ambiguous API response. Report
an ambiguous handoff with the known links and required inspection. Do not
overwrite an existing version or silently turn a failed observer into another
publisher. Candidate-ref lifecycle and duplicate handling need focused evidence;
automatic abandoned-ref cleanup remains outside this task.

Acme's check jobs are read-only. Candidate-ref creation and dispatch get only
the required contents/actions permissions in the handoff writer. Any PR-comment
writer gets its separate required permission. Neither helper uses tap or release
App credentials implicitly.
[GitHub permits `GITHUB_TOKEN` to dispatch a workflow](https://docs.github.com/en/actions/how-tos/write-workflows/choose-when-workflows-run/trigger-a-workflow);
ordinary token-created tag pushes do not provide equivalent chaining.
This does not restore the retired coordinator or task-dispatch modules.

### Publication boundary and permissions

This amendment deliberately replaces universal Acme publication enforcement
with validation at the Acme handoff boundary. It does not install a mandatory
Acme hook inside cargo-dist's publisher.

Direct manual cargo-dist runs and reruns remain governed by GitHub permissions
and project-owned release configuration. They need no Acme-originating PR or
handoff. Turning the factory handoff switch off, or removing the Acme module,
does not disable those paths or cancel runs already dispatched.

Cargo-dist-generated jobs retain cargo-dist's permission model. The qualified
generator sets root `contents: write`, inherited by ordinary plan/build jobs.
This proposal replaces the earlier read-only-build-job guarantee for that
generated workflow, not for Acme-authored workflows. Keep that difference
explicit in setup, review and doctor output; do not claim Acme limits those
tokens or silently patch the generated permissions.

The earlier custom publisher's fresh policy check before publication, exact
read-only retry, capture format and `release-evidence.json` guarantees do not
carry over. Acme supplies handoff evidence and observed results instead.
Neither preflight nor post-release checks prevent independent concurrent
writers, establish reproducibility, roll back publication or continuously
enforce revocation.

### Status, verification and recovery

Acme must provide the integration workflows and helper, not just instructions
to assemble them. Show users the next useful action for each failure.

The status workflow observes the cargo-dist run and reports back to the
associated release PR and workflow summaries only after verifying the handoff
association against GitHub metadata. Do not trust an artifact's claimed PR,
revision or workflow identity alone. Do not attach unrelated manual runs to an
Acme-approved release PR. Reporting writers must not execute code supplied by
run artifacts or downloaded releases.

Report handoff, build, GitHub publication, selected tap publication and
post-release verification separately. A failed overall run does not prove
nothing was published; a green run does not prove installation. Query the
observed release/tag/assets before making a publication claim. Unavailable or
ambiguous evidence stays unknown, with links for inspection.

Download verification uses the cargo-dist plan, manifest and checksums for the
selected assets, not a second Acme packaging inventory. Report commit/tag
mismatches, missing downloads and checksum failures. Execution/install checks
must state their tested platform and scope; unavailable platform checks remain
unverified. Execute release binaries only in separate read-only verification
jobs without publishing or PR-write credentials. These checks occur after
publication and cannot be described as a pre-publication gate.

Recovery guidance distinguishes retrying a failed handoff, rerunning selected
cargo-dist jobs, and rerunning Acme's observation/download checks. Re-observing
a completed run must not publish again. Qualify cargo-dist's retry behavior
before recommending a publishing rerun, especially after partial success.

### Homebrew publishing

Standard cargo-dist settings select formula generation and tap publication:

```toml
[dist]
installers = ["homebrew"]
tap = "OWNER/homebrew-tap"
publish-jobs = ["homebrew"]
```

These are relevant entries, not a complete config. Preserve existing selected
entries and project-owned hooks rather than replacing their arrays. Changing
settings that affect generated CI requires running cargo-dist's generator.
Acme adds no Homebrew setting, formula renderer, uploader or competing tap job.

Prerequisites are an existing tap, `HOMEBREW_TAP_TOKEN` in the releasing repo
with push access, and tap branch rules that permit the publisher's commit/push.
Acme explains these requirements without creating the tap or provisioning,
reading or substituting the credential. An unselected tap adds no credential
requirement.

GitHub downloads must exist before the tap updates. Use compatible
`github-release = "host"` or cargo-dist's automatic phase selection, not
`github-release = "announce"` for this GitHub-hosted Homebrew flow. The host
phase already follows builds, so it preserves build-before-version-tag.

If GitHub publication succeeds but Homebrew fails, report that partial success
and link both outcomes. Do not roll back the GitHub release or imply that
retrying everything is safe. Existing project-owned Homebrew publishers need
an explicit migration; do not silently replace or activate them.

### Migration and bounded replacement task

The proposed task remains #281 in this repository and #283, replacing the
earlier implementation rather than adding a second active mode. It covers the
factory contract/schema, one-time init starter, ownership migration preflight,
Acme integration workflows/helper, doctor, focused tests and directly dependent
documentation. It does not start work in cargo-dist or require a fork.

Migration needs an owner-reviewed ownership handoff. Preserve cargo-dist config
bytes while removing their Acme ownership, replace retired factory fields, and
generate/review cargo-dist's workflow and the separate Acme integration.
Normal sync must not delete an old owned config, overwrite a competing
workflow or silently transfer ownership. Unsafe or ambiguous records fail
before writes with the required manual handoff.

This authoring task changes no implementation, approved factory config,
installed release assets or managed record. Keep the installed publication
setting false. Adoption, credential provisioning, hosted release/tap proofs
and live activation retain their separate approvals.

### Qualification evidence and remaining checks

On 2026-12-20, a disposable project outside the checkout used cargo-dist
`0.32.0`, five targets, workflow dispatch, host-phase GitHub publication and
Homebrew settings. These commands passed:

- `mise exec cargo-dist@0.32.0 -- dist generate --mode ci`
- `mise exec cargo-dist@0.32.0 -- dist generate --mode ci --check`
- `mise exec cargo-dist@0.32.0 -- dist plan --tag v1.0.0 --output-format=json`
- `actionlint -oneline .github/workflows/release.yml`

The plan included the formula. The generated workflow places GitHub Release
creation in host; Homebrew depends on host and uses the selected tap and
`HOMEBREW_TAP_TOKEN`. This establishes generated wiring, not a remote release,
tap push or working installation.

The existing formula/checksum integration also passed:
`mise exec cargo-dist@0.32.0 -- python3 -m unittest discover -s tests -p test_release_execution.py -k real_global_installers_source_and_checksums_with_synthetic_native_captures`
(one test). Its build captures are synthetic; it does not prove the proposed
Acme handoff, observer or live tap publication.

A second generated project added custom jobs, permission overrides and Action
pins. The same generation/check/plan commands and
`actionlint -oneline .github/workflows/*.yml` passed. The generated output
confirmed that `github-action-commits` preserves SHA pins and ratchet comments.
It also confirmed that host admits skipped local/global custom jobs, host hooks
run alongside host, and custom-job permission overrides do not make ordinary
generated plan/build jobs read-only.

Those observations are why this proposal defines a handoff boundary, not a
universal Acme publication gate. They are source/generated-file evidence, not
executed hosted failure scenarios. Relevant pinned sources are the
[workflow template](https://github.com/axodotdev/cargo-dist/blob/v0.32.0/cargo-dist/templates/ci/github/release.yml.j2),
[generator](https://github.com/axodotdev/cargo-dist/blob/v0.32.0/cargo-dist/src/backend/ci/github.rs),
[configuration reference](https://github.com/axodotdev/cargo-dist/blob/v0.32.0/book/src/reference/config.md),
and [Homebrew guide](https://github.com/axodotdev/cargo-dist/blob/v0.32.0/book/src/installers/homebrew.md).
Read-only inspection of stable `0.34.0` found the same hook/permission limits;
that version was not installed or qualified for this integration.

Before handoff, map the scenarios below to focused checks and refresh evidence
for the replacement revision. Exact-ref dispatch/run correlation, duplicates,
read-only observation, authentic PR reporting, partial-success recovery and
post-release download verification remain unimplemented and unverified.
Hosted cross-platform builds, publication, tap writes and installation need
their separately approved proofs; local generation is not that evidence.

### Proposed acceptance scenarios

1. **One configuration source.** Rust/schema agree on the default-off Acme
   handoff setting and retired-field errors. Init seeds only absent cargo-dist
   config and preserves existing compatible settings; target/installer edits
   use that config and cargo-dist's generator without factory mirrors.
2. **Ownership and migration.** Render/sync/disable leave project-owned
   settings and generated files untouched. Sync manages the two fixed keys
   and the cargo-dist pin in an existing root mise file;
   disabling drops their markers and records, not their values. Old whole-file
   ownership blocks writes until the explicit handoff.
3. **Bounded automatic handoff.** An eligible release PR dispatches exactly
   `M`, despite later main merges. Disabled current or merged config, invalid
   eligibility and ambiguous duplicates produce no new Acme dispatch/ref
   writes. Direct manual cargo-dist releases remain independent of that switch.
4. **Integrated checks and recovery.** Setup diagnostics and generation checks
   identify the needed fix. Authenticated handoff evidence links PR/run/release;
   reporting and download checks distinguish observed outcomes from unknown
   or untested ones. Re-observation never republishes, and post-publication
   failures are not reported as prevented releases.
5. **Optional Homebrew.** Standard cargo-dist settings and separately provided
   tap access select publishing after GitHub downloads exist. No Acme-specific
   Homebrew setting/publisher is needed. A tap failure reports GitHub success
   separately, and an unselected tap adds no credential requirement.

These scenarios define the proposed replacement, not observed implementation
results. The selected ownership and handoff direction does not by itself
approve the complete amendment or implementation. Review this concrete delta
before approving its bounded implementation under the existing-spec amendment
route.
