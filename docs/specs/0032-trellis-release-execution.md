# Trellis release execution for Gleam libraries

**Status: proposed contract for
[#217](https://github.com/tylerbutler/acme/issues/217). This document specifies
behavior only. It does not implement, activate, adopt or publish a release.
Implementation remains blocked by the reusable-workflow prerequisite below.**

## Goal and boundary

Add a `trellis` implementation of `[acme.modules.release]` for the supported
Gleam library preset. It executes a release after a human merges the release
pull request prepared by
[release intent](0026-release-intent-module.md). It uses the shared Trellis
reusable workflow in `tylerbutler/actions` for trusted selection and
publication. The release workflow never prepares a version or release pull
request.

Keep release execution separate from
[spec 0020](0020-github-release-execution.md)'s Rust `cargo-dist`
implementation and from spec 0026's `release_intent` owner. Preserve the
existing Rust configuration and its generated output. This specification
covers `git_only`, `hex` and `mixed` release modes, with optional CycloneDX
SBOM generation for a Hex package.

The CLI remains deterministic and local. Rendering, syncing, initialization
and doctor do not publish, change GitHub settings, read secret values or
activate the workflow. Workflow selection is not evidence that a release has
been published. Human review and merge, repository activation, credential
provisioning and target adoption remain separate decisions.

## Configuration and validation

The Trellis settings are self-contained in `[acme.modules.release]`. They do
not inherit values from `release_intent`; the explicit cross-check below
prevents the two modules from preparing and executing different release
branches or modes.

Accept this implementation only with `acme.profile = "library"` and
`acme.languages = ["gleam"]`. Apply the supported Gleam library and CI
constraints from [spec 0024](0024-gleam-library-existing-ci.md). This
implementation does not enable another profile, language combination or CI
mode.

```toml
[acme.modules.release]
enabled = true
implementation = "trellis"
release_mode = "hex"
base_branch = "main"
release_branch = "release/pending"
runs_on = "ubuntu-24.04"
app_id_secret = "RELEASE_APP_ID"
app_private_key_secret = "RELEASE_APP_PRIVATE_KEY"
hex_api_key_secret = "HEXPM_API_KEY"
# publication_token_secret = "RELEASE_PUBLICATION_TOKEN"
# adopt_legacy_tags = false
# sbom_package = "shelf"
```

`enabled` and `implementation` retain their existing meaning. For the enabled
Trellis implementation:

- `release_mode` is required and is exactly `git_only`, `hex` or `mixed`.
- `base_branch` defaults to `main`; `release_branch` defaults to
  `release/pending`. They must be distinct valid Git branch names.
- `runs_on` defaults to `ubuntu-24.04` and accepts only `ubuntu-26.04`,
  `ubuntu-24.04` or `ubuntu-22.04`, matching spec 0026. It selects the
  repository-owned trusted pin-resolution job only. The reusable workflow
  retains its fixed `ubuntu-latest` runner.
- `app_id_secret` and `app_private_key_secret` are secret names, defaulting to
  `RELEASE_APP_ID` and `RELEASE_APP_PRIVATE_KEY`. They are independent config
  fields, even when they name the same secrets as release intent.
- `hex_api_key_secret` is required for `hex` and `mixed`, and is not accepted
  for `git_only`.
- `publication_token_secret` is optional. When omitted, the reusable workflow
  uses its `github.token` fallback. When supplied, pass it only as the
  `publication_token` secret.
- `adopt_legacy_tags` defaults to `false` and is a boolean. Support it only
  when the pinned Trellis version supports legacy-tag adoption.
- `sbom_package` is optional. When set, require a valid root Hex package name,
  a non-`git_only` release mode and a pinned `licence_audit` tool. It requests
  CycloneDX SBOM generation; it does not select a native overlay or a custom
  publication phase.

Use Trellis' mode semantics without reinterpretation: all modes create release
tags and GitHub releases. `git_only` skips Hex publication; `hex` and `mixed`
publish Hex members, then tag all releasable members. Workspace-only members
are not released. Any Git-only release assets must use a separately scoped
workflow; this module does not add a custom artifact pipeline.

Secret fields contain names, never values. Require names to match
`^[A-Z][A-Z0-9_]*$` and reject the reserved `GITHUB_` prefix. Validate all
strings for UTF-8, control characters, newlines and the Actions expression
opener `${{`. Treat names as data, not workflow, shell or expression source.
Map the optional `publication_token_secret` and conditional
`hex_api_key_secret` only to the matching `publication_token` and `hex_api_key`
callee secrets in the publish call. The `app_id_secret` and
`app_private_key_secret` names remain required and doctor checks their
presence, but the reusable workflow consumes App credentials only in
`prepare`, which this module must not call. Do not pass their values to
`select` or `publish`; release intent retains its own independent App
credentials. Never print or read secret values.

When both release execution and `release_intent` are enabled, require
`release_intent.implementation = "trellis"` and compare the effective
`base_branch`, `release_branch` and `release_mode` values exactly. Apply
defaults before comparing. Reject any mismatch before writes. Do not compare
the modules' secret names or silently copy one module's values to the other.

Keep the existing `cargo-dist` fields and accepted configurations valid.
Select exactly one release implementation. Apply implementation-specific
validation: retain `release_label` for `cargo-dist`; require the Trellis fields
above for enabled Trellis; reject fields from the other implementation. For a
disabled Trellis configuration, validate supplied values but do not require
enabled-only fields or run local tool preflight. Keep the existing schema
version, strict unknown-field rejection and normalized configuration behavior.
Update the generated schema and Rust parser together so both accept the same
old `cargo-dist` documents and the new Trellis documents. A disabled or
omitted release module selects no outputs, checks or config binding,
consistent with the existing release contract.

## Owned workflow and execution

Use the stable owner `github-release-execution` from spec 0020. The Trellis
implementation owns exactly:

1. `.github/workflows/acme-release.yml`

Do not add a helper script, create a second release owner or own project
tooling/configuration. Render the workflow as deterministic UTF-8 with LF and
a final newline. Pin
`tylerbutler/actions/.github/workflows/trellis-release.yml` to a reviewed full
40-character commit SHA and include the matching `# ratchet:` comment. Keep
the pin in the existing action-pin source of truth; never use a branch or tag
as the rendered `uses:` reference.

Use the existing M3 render, init and sync ownership rules. The selected
inventory contains only this workflow. Sync adopts only exact rendered bytes,
checks recorded hashes before replacement or removal, recreates missing owned
outputs, and writes ownership metadata last. `sync --check` writes nothing.
Do not adopt or remove an authored publisher, tool file or unowned lookalike.
Init does not install tools, contact GitHub or activate this workflow.

The generated workflow has exactly these triggers. The example is schematic;
render the configured branch as a YAML-safe scalar:

```yaml
on:
  pull_request:
    types: [closed]
    branches: ['<configured base_branch>']
  workflow_dispatch:
    inputs:
      release_sha:
        description: Merged release pull request commit to publish
        required: true
        type: string
```

Do not add `pre`, `set` or `bump` inputs, or `push`, `pull_request_target`,
`workflow_run`, tag-push, schedule or issue-comment triggers. Do not treat
dispatch actor identity or the dispatch ref alone as authorization.

Use two sequential reusable-workflow calls. The first calls `phase: select`
and captures its `release_sha` and `publication_state` outputs. The second
calls `phase: publish` with the exact selected `release_sha`; it runs only
after selection validates the release and the activation gate. Pass the
configured `base`, `release_branch`, `release_mode`, legacy-tag setting, SBOM
package and exact tool versions as the corresponding reusable-workflow inputs.
Use the same immutable workflow SHA for both calls. Never use `phase: all`,
`phase: prepare` or `phase: complete`.

The pull-request path is eligible only for a same-repository release PR with
the configured `release_branch` as its head, `base_branch` as its base and a
trusted merged commit SHA. Re-fetch the PR through the API; require
`merged = true`, verify the event's merge SHA equals the API merge SHA, and
verify that commit is on the configured base branch. Reject a fork, unmerged
PR, mismatched branch, stale release or unknown API state. A regular code PR
must not publish.

The manual path requires a lowercase 40-character hexadecimal `release_sha`.
Require the dispatch ref to be `base_branch`; this context check does not
authorize publication. Before any checkout of the selected revision,
credential use or publication, verify through the GitHub API that it is the
merge commit of a same-repository PR
whose head and base match the configured release and base branches, and that
the commit is on the current configured base branch. Reject a SHA that is not
in the verified release-PR history, has been superseded by a newer release or
cannot be verified. Pass only this validated SHA to `phase:
publish`; never substitute the dispatch ref, branch head or a newly selected
SHA.

### Reusable-workflow compatibility prerequisite

At the authoring baseline,
[`tylerbutler/actions` commit
`b4980d28d8c7ad0044fc2d3fdff208cb5aa2a112`](https://github.com/tylerbutler/actions/blob/b4980d28d8c7ad0044fc2d3fdff208cb5aa2a112/.github/workflows/trellis-release.yml)
supports split `select` and `publish` phases, but its `publish` phase requires
a closed merged-PR event. Its `workflow_dispatch` path reserves the base for
preparation and rejects publication phases. The upstream
[coordinator guidance](https://github.com/tylerbutler/actions/blob/b4980d28d8c7ad0044fc2d3fdff208cb5aa2a112/README.md)
also recommends one coordinator trigger workflow per consumer.

Therefore this specification requires a reviewed, immutable reusable-workflow
revision that supports the dispatch behavior and the two caller workflows
(`release_intent` preparation and release execution) without overlapping
preparation or publication. In particular, it must resolve the upstream rule
to keep one coordinator trigger workflow per consumer while this contract
assigns distinct trigger files to release preparation and execution. Until an
approved composition and serialization contract exist, implementation is
blocked. The acme caller must not bypass the reusable workflow's event checks,
call `prepare` or `all`, publish with custom steps, or pin the incompatible
baseline to claim dispatch support. Any change to the shared workflow needs
its own scope and approval.

### Gate, permissions and conflicts

Use the repository variable `ACME_TRELLIS_RELEASE_ENABLED` as the only
operational gate. Require its value to equal the literal string `true` before
selection, obtaining credentials, checkout of a release SHA or publication.
Missing or any other value means off. Rendering and sync never set it. Do not
change it as part of this spec.

Grant only the permissions required by the pinned reusable workflow:
`contents: write`, `pull-requests: read` and `statuses: write` for its caller.
Do not grant write permissions to the local pin-resolution job. Pass the
optional publication token and conditional Hex key only to the publish call.
Do not pass either secret to the selection or local pin-resolution jobs. Never
pass `HEXPM_API_KEY` under a different name or use it for `git_only`. Do not
pass App credentials to the selected phases or invoke preparation to use them.

Reject render/sync plans that conflict with another selected owner of the
workflow path or another configured release executor. Before adoption or
activation, reject detected repository-owned workflows that publish the same
Git tag/version or Hex package, including known `release`, `auto-tag`,
`publish` and `release-plz` workflows. Do not rewrite or disable another
publisher to make this module fit. A static scan cannot prove that no hidden
publisher exists; doctor reports that assurance limit as `UNVERIFIED`.
`release_intent` is a distinct preparation owner, not a second publisher, and
may coexist only under the branch/mode cross-check and upstream compatibility
prerequisite above.

## Tool pins and preflight

The repository root must contain exactly one regular `mise.toml` or
`.mise.toml`. Reject a missing or dual file, symlink, non-regular file,
non-directory ancestor, unreadable file or invalid UTF-8/TOML. Use the safe
regular-file read contract used by render preflights. Do not resolve the config
path relative to the config file, output directory or workflow working
directory.

In `[tools]`, accept exactly one Trellis identifier:
`trellis` or `"github:tylerbutler/trellis"`. Reject both identifiers together.
Accept the `gleam` and `erlang` entries when `release_mode` is `hex` or
`mixed`. When `sbom_package` is set, accept exactly one licence-audit
identifier: `licence_audit` or `"github:tylerbutler/licence_audit"`. Each
entry may be an exact version string or a table with a literal string
`version` field. Reject absent required entries, malformed values, extra
version sources, aliases and moving pins such as `latest`, branches, tags,
ranges, paths or environment expressions. Never run mise or execute a
project tool to find a pin.

For `render`, `sync`, `sync --check` and read-only `doctor`, perform this
static preflight before writing or contacting GitHub. Safely read and parse
the mise file and require the pins for the selected mode. Safely verify the
root `gleam.toml` and the selected rendered workflow when enabled. Reject
preflight errors before writes. Preflight does not run Gleam, Trellis,
`licence_audit`, hooks, build scripts or project tasks.

At runtime, resolve tool versions only from a trusted checkout: the configured
base branch for selection inputs, and the already validated `release_sha` for
publication inputs. Recheck that the selected SHA is the verified merge
commit before reading its mise file. Parse the trusted file before installing
project-declared tools; do not inspect a release PR head or dispatch-supplied
path. Pass exact versions explicitly as `trellis_version`,
`gleam_version`, `erlang_version` and, when selected,
`licence_audit_version`. Hex and mixed modes require Gleam and Erlang pins.
`git_only` does not. SBOM generation requires the exact pinned
licence-audit version.

The `runs_on` allowlist controls only the local trusted pin-resolution job.
The reusable workflow's execution runner remains its fixed
`ubuntu-latest`; do not render a configurable `runs-on` into or otherwise
claim control over the reusable workflow's internal runner.

## Doctor, retries and assurance

Enabled `doctor` performs read-only checks for:

- The owned workflow's exact rendered bytes and its full SHA pin and ratchet
  comment.
- The safe local mise file, required exact pins and Gleam project file.
- The repository variable `ACME_TRELLIS_RELEASE_ENABLED`.
- The names of all required configured repository secrets, including the
  App ID and private key, the conditional Hex key and any configured
  publication token.

Use read-only `GET /repos/{owner}/{repo}/actions/variables/ACME_TRELLIS_RELEASE_ENABLED`
and paginated `GET /repos/{owner}/{repo}/actions/secrets?per_page=100` calls.
Check secret names only. A missing or non-`true` gate is reported as inactive,
not as release success. A missing required secret name is a failed check. An
API error or denied read returns `UNVERIFIED`, not a false pass or an assertion
that the name is absent. Never read secret values, and do not claim that a
present name proves token scopes, App permissions or successful
authentication. Doctor does not set variables, provision secrets, invoke the
release workflow, repair remote state or publish.

Use the reusable workflow's `publication_state` together with its remote
publication checks for idempotent retry handling. The supported states are
`none`, `untracked`, `pending`, `failed` and `completed`. Revalidate the same
release PR, merge SHA, base ancestry, configured gate and current remote state
on every run. Do not use a rerun or dispatch as new release authorization.

- A completed state is a no-write result; do not publish or retag again.
- An incomplete, pending or failed state may be recovered only for the same
  validated release SHA, using the reusable workflow's publication
  reconciliation. Do not overwrite conflicting tags, releases or assets.
- Unknown or conflicting state stops without another write. Report partial
  work for owner recovery; do not roll it back automatically.
- Rerun the original merged-PR workflow for recovery where required by the
  pinned workflow. A manual dispatch retry must carry the same explicit
  `release_sha` and be supported by the approved reusable-workflow revision.
  Never retry on a newer base SHA or turn dispatch into a preparation run.

The workflow and doctor do not prove that the configured secret values work,
that a human reviewed the release contents, that other publishers are absent,
or that a release exists. They do not activate or revoke an already-running
workflow. The owner separately approves credential provisioning, target
adoption, operational activation and any live publication.

## Bounded implementation and acceptance

This specification defines one bounded future implementation task. The
authoring and approval of this document do not implement that task. Before
implementation, the owner must approve a compatible immutable Trellis
reusable-workflow revision for manual selection/publication and for coexistence
with release-intent preparation. If that prerequisite is unavailable, stop
without implementing a workaround.

The later implementation task must:

1. Add typed configuration and matching generated schema for the Trellis
   fields. Test valid modes, conditional Hex/SBOM fields, invalid names and
   types, branch validation, both disabled and enabled configs, the
   `release_intent` cross-check and backward-compatible `cargo-dist`
   documents.
2. Render only `.github/workflows/acme-release.yml` for Trellis. Test
   deterministic bytes, full SHA and ratchet, triggers, required dispatch
   SHA, exact `select` then `publish` calls, secret-name mappings, no
   preparation inputs or phases, gate-before-credentials order, permissions
   and conflicts with existing release owners.
3. Test the pull-request and manual paths against fake GitHub state. Reject
   forks, unmerged/mismatched/superseded PRs, invalid or non-ancestor SHAs,
   missing gate, incompatible reusable-workflow contracts and unknown state
   before publication. Prove that the caller uses only trusted-ref mise
   pins, and never executes project tools during local preflight.
4. Test mise files with missing, duplicate, symlinked, non-regular,
   unreadable, invalid TOML, duplicate tool identities, absent conditional
   tools, invalid version types and moving pins. Cover exact Trellis,
   Gleam, Erlang and conditional licence-audit versions.
5. Test doctor with fake remote variable and secret-name APIs. Verify
   pagination, missing names, inactive gates and `UNVERIFIED` API errors;
   verify that it never reads secret values or writes remote state.
6. Exercise `publication_state` for completed no-write retries, recovery of
   the same SHA after partial or failed work, conflicting remote objects and
   unknown state. Verify no release publication, tag move or overwrite can
   occur through another workflow phase.
7. Run focused tests and `just check`, plus actionlint for the rendered
   workflow when available. Record unavailable checks as gaps. These checks
   do not authorize a live target run.

## Non-goals and human gates

Do not implement the module, alter schemas, workflows or application code,
change the shared `tylerbutler/actions` repository, adopt `tylerbutler/shelf`,
or run a live release as part of this task. This document does not authorize
release activation, credential provisioning, repository setting changes or
publication.

Exclude Rust `cargo publish` and crates.io publication; Trellis native
overlays, `package_artifact`, `required_targets` and `complete`; custom
qualification; version selection or preparation inputs; alternate
publication providers; workflow migration; and automatic activation. These
require separate scope and approval.

Implementation remains human-reviewed and human-merged. Spec review and
merge, a separately authorized implementation, separate credentials,
target adoption and live activation/publication approval remain required.
