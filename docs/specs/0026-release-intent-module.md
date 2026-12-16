# Built-in release intent: Changie and Trellis

**Status: proposed for human review. Specification only; no implementation,
workflow activation, target adoption or publication approval.**

## Goal and boundary

Define one optional built-in `release_intent` owner with two interchangeable
definitions. Each reports a release-intent preview; neither prepares or opens
a release PR. A human or separately approved process prepares and merges that
PR. Release execution is separate ([ADR 0002](../adr/0002-modular-factory-composition.md)
and [spec 0020](0020-github-release-execution.md)). A successful preview is
not evidence of a reviewed release, a merged PR or publication.

This contract addresses [#199](https://github.com/tylerbutler/acme/issues/199).
Spec 0019's namespaced configuration is implemented in
[#184](https://github.com/tylerbutler/acme/pull/184), human-merged into `main`.
The existing-CLI work [#180](https://github.com/tylerbutler/acme/issues/180)
and prospective specs 0024 and 0025 are coordination points, not prerequisites
for this module. This spec does not expand any preset or authorize changes to
the Trellis repository. Trellis here means the Gleam workspace tool, not the
Rust CLI project that happens to be named trellis.

## Configuration

The optional table is absent by default. For a project that has never enabled
the module, omission has exactly the old meaning: no new outputs, requirements
or checks, and existing rendered bytes remain identical. Removing the table
after it was enabled selects no outputs and follows the owned-file removal
rules below. An explicitly disabled table also selects no outputs. Preserve the
schema version, strict unknown-field rejection under `acme`, and foreign root
content under [spec 0019](0019-namespaced-factory-config.md).

```toml
[acme.modules.release_intent]
enabled = true
definition = "changie"

[acme.modules.release_intent.changie]
version = "1.27.0"
```

For Trellis, use `definition = "trellis"` and exactly
`[acme.modules.release_intent.trellis]` with `version = "1.8.2"`. `enabled`
is a required boolean when the table is present. When enabled, `definition`
and its matching per-definition table and version are required. When disabled,
`definition` and either definition table must be absent. Reject unknown
definitions, versions other than the two qualified versions below, extra
keys, wrong types, missing inputs and an inactive definition's table. No
default selects a definition or installs a tool.

The version is an exact string without `v`; it selects only the corresponding
bundled archive, digest and command below. It is not a URL, shell argument or
user-provided executable. The schema and runtime must agree on valid inputs.
Preserve normalized-config serialization for an omitted table, including the
binding of existing compiled-agent review records. An explicit configuration
change remains subject to existing compiled-input binding rules.

The module is selectable with the existing supported Rust CLI and library
presets and their currently supported CI modes; it does not make an otherwise
unsupported project valid. Selecting Trellis does not add a Gleam preset.
The target must separately maintain valid tool inputs: Changie needs its
project-owned `.changie.yaml` and configured change files; Trellis needs a
valid Gleam workspace at the checkout root and its native changelog
configuration and fragments. A supported Rust project may contain this
separately maintained workspace; selecting Trellis does not guarantee one exists.
These inputs are not owned, created, migrated or validated by acme. Their
absence or invalidity makes the workflow fail, not produce a success-shaped
preview. In particular, changing definitions does not convert change formats.

## Owned outputs and workflow contract

One stable ownership identity, `release_intent`, owns exactly:

1. `.github/workflows/release-intent.yml`
2. `docs/release-intent.md`

Both definitions use this same owner and path set; the record must not name
the definition as the owner. No other module may own either path. Acme never
owns or changes project inputs, `.github/workflows/changie-release.yml`,
`.github/workflows/release.yml`, other authored workflows or bespoke release
steps. A separately managed publisher remains independent.

The selected definition determines both files' bytes. Bundle templates and
render UTF-8 with LF and a final newline, deterministic ordering and no
timestamps, environment-dependent values or network access during rendering.
The generated guide names the selected version, required project-owned
configuration, workflow triggers, preview command and failure behavior. It
explains how a human reviews the log and prepares a release PR with their
existing process, and explicitly says the workflow neither opens nor merges a
PR nor publishes. It warns that switching tools does not migrate fragments.

Each workflow has the following fixed behavior:

- Trigger on `workflow_dispatch` and `pull_request`; do not use
  `pull_request_target`, `push`, schedules or a write-capable reusable workflow.
  Run on `ubuntu-24.04` with one job and `permissions: contents: read`.
  Declare no other permissions, secrets, environments or write tokens.
- Use `actions/checkout@3d3c42e5aac5ba805825da76410c181273ba90b1`
  with `# ratchet:actions/checkout@v7.0.1`, `persist-credentials: false` and
  `fetch-depth: 0`. On a PR, use the normal `pull_request` merge revision;
  on dispatch, use the selected ref. Never interpolate event data into shell
  source or execute a script from the checkout.
- Download only the selected fixed HTTPS GitHub release archive below to
  runner temporary storage. Verify its complete SHA-256 before extraction or
  execution. Fail closed on download, digest, archive or executable errors.
  Extract only the expected regular executable into temporary storage; reject
  links, path traversal and unexpected executable matches. Do not pipe an
  installer to a shell, resolve `latest`, or trust a downloaded checksum as
  the expected digest.
- For Changie, execute the verified binary with the fixed arguments
  `next auto` at the checkout root and print its result to the job log.
  For Trellis, execute `version plan --json --no-update-check` at the
  checkout root and print its JSON result to the job log. A nonzero exit
  fails the job. Do not invoke `batch`, `merge`, `version apply`, `release pr`,
  tagging or publication commands. Do not post comments or create artifacts.
  For an empty change set, retain the pinned tool's output and exit status:
  zero succeeds and nonzero fails. The guide must not treat a printed version
  or a successful job as proof that unreleased changes exist.

| Definition | Fixed archive URL | Executable member | SHA-256 |
| --- | --- | --- | --- |
| Changie 1.27.0 | `https://github.com/miniscruff/changie/releases/download/v1.27.0/changie_1.27.0_linux_amd64.tar.gz` | `changie` | `c913a4147606a1a4e692ae232b99af5b8c539416f5110d7e94cff431d0b3d685` |
| Trellis 1.8.2 | `https://github.com/tylerbutler/trellis/releases/download/v1.8.2/trellis-gleam-x86_64-unknown-linux-gnu.tar.xz` | `trellis-gleam-x86_64-unknown-linux-gnu/trellis` | `c1558472913d472ffcbcf3de4ff7155873cfc0a40fd8d3bc44f9d81909d8c2ce` |

These are executable supply-chain inputs, not an assertion of upstream
authenticity. The implementation must verify the archive layouts and digest
against the named releases and exercise each binary with a representative
fixture before claiming support. A future version needs a reviewed bundled
version/digest/command mapping and new fixtures; never silently accept an
arbitrary version. Running repository-controlled configuration on a PR is
untrusted: the job has no secrets or persisted credentials and must not run
project-defined hooks or commands. If either selected tool cannot meet this
condition with its fixture, stop and resolve the contract before shipping.

## Command lifecycle

Apply the existing [M3 safety and version contract](0004-m3-render-sync-contract.md)
and [init contract](0005-m4-init-template-contract.md), including exact-byte
adoption, finite shipped-inventory validation, safe ancestors and targets,
preflight before mutation, staged replacements and record-last behavior.
No rollback or protection against concurrent checkout writers is promised.

- **Render:** validate the complete plan before writing to a new or empty
  destination. Enabled selects exactly the two definition-specific outputs;
  absent or disabled selects neither. Do not require local tools, downloads or
  project-owned release inputs merely to render.
- **Init:** use the approved config and the same plan and ownership checks;
  include the two files and record when enabled. Preserve approved config bytes
  and project files, reject configured projects as before, and do not install
  tools, contact GitHub or activate workflows.
- **Sync:** retain record format 1 and stable owner `release_intent`. A swap
  verifies the recorded hash of each present owned file, updates the same two
  paths in place and updates their hashes. A missing owned output is recreated.
  An edited owned output, conflicting unowned destination, invalid record,
  unsafe target or overlap blocks the entire preflight before writes. An
  unowned existing file is adopted only if it matches the desired bytes.
  Disabling or omitting the module removes only its recorded, unedited files;
  an edited owned file blocks removal before writes, and an absent obsolete
  file needs no deletion. Never delete unowned lookalikes.
  `sync --check` reports creates, updates, removals and metadata drift without
  writing; a repeat sync is clean.
- **Doctor:** read-only doctor validates config and compares the two selected
  local assets to their planned bytes using existing safe file checks. Missing,
  modified or unsafe selected files fail the applicable local check. With the
  module absent or disabled, add no release-intent check. Report workflow
  execution, tool inputs and release-PR/publication semantics as `UNVERIFIED`;
  matching files do not establish any of them. Do not add a remote release
  check or release-intent repair. Preserve existing `doctor --fix` restrictions
  and behavior; it must not repair or activate this module.

For a Release N to N+1 upgrade, a human approves the new config pin and
explicitly installs the matching acme binary before sync. Starting with an N
checkout that uses the spec 0019 namespace and has never enabled the module,
N+1 must preserve every prior rendered byte;
enabling this module adds only its two outputs and corresponding ownership
entries. A later definition swap follows the same hash-checked path. Test this
with controlled versioned fixture pins, without requiring an actual published
binary or live stage0 adoption. Pre-0019 root-only configs remain rejected,
not preserved. Do not imply that either fixture release exists or perform a
live adoption.

## Bounded implementation and acceptance

The intended implementation is **one bounded task**: extend typed config and
schema, the built-in inventory and deterministic templates, planning, init,
sync, read-only doctor, focused tests and directly related user guidance for
this contract. Its acceptance scenarios are:

1. Parse and schema-check omission, both enabled definitions and the invalid
   combinations above. Compare never-enabled namespaced N and N+1 golden
   output bytes and existing compiled-review binding; preserve all other
   supported behavior.
2. Render both definitions twice and compare exact golden bytes. Run
   `actionlint` on both rendered workflows. Verify pins, fixed archive digests,
   triggers, read-only permissions, no credentials and no publication or
   checkout-owned executable; exercise each pinned binary against a matching
   local fixture and test failure on missing or invalid tool inputs. Exercise
   an empty change set and verify the actual output and exit status. Use a
   hostile project hook fixture and prove the preview does not execute it.
3. Exercise init and sync for each definition, both swap directions, disable,
   re-enable, missing owned files, exact adoption, edited files, unowned
   conflicts, unsafe records and symlinks. Assert unchanged authored workflows
   and unrelated files, all-preflight-before-write behavior, no-write check
   mode and a clean repeat sync.
4. With fake remote state, verify selected local doctor checks and explicit
   `UNVERIFIED` results, absence behavior and unchanged repair boundaries.
   Run `just check` and the focused cases. Record unavailable actionlint,
   tool-download or execution checks as gaps, not passes.
5. Test the controlled N-to-N+1 upgrade and a later swap with a matching
   non-bootstrap fixture pin; reject mismatched pins before writes. Inspect
   the diff and ownership record, not only command exit codes. A real release
   and live adoption remain separate owner-approved work, not test prerequisites.

Before building, a maintainer must create and link the bounded implementation
issue, with this spec and its prerequisites; no such issue is identified by
#199. Human merge of this implementation-ready spec can authorize that named
issue only after the issue is linked in the merged spec and prerequisites are
verified under the repository's build-authorization policy. Until then this
proposal authorizes no implementation. Human review and merge of any code
remain required; target onboarding, workflow activation, remote writes and
paid or live tests retain separate owner approval.

## Non-goals

No crate or Hex publication, tags, GitHub Releases, release-PR creation or
merge, changes to existing release workflows or bespoke steps, conversion of
tool configuration or fragments, remote module registry, arbitrary templates
or user-provided executable commands, new preset, dispatch changes or automatic
activation. This spec does not implement [spec 0020](0020-github-release-execution.md)
or claim that a preview verifies publication.
