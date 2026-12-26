# Library-only cargo-dist qualification

## Decision and scope

**Locally viable with bounded workarounds; not yet qualified for Acme adoption.**
A real Rust library can generate and plan an experimental, explicitly named
announcement without a dummy binary. Native configuration can skip unsupported
untagged PR planning and move GitHub Release creation after crate publication.
The remaining adapter and hosted-evidence gaps need separately approved work;
do not add a second Acme publisher or patch generated YAML.

**Correction:** the first revision misclassified `$/.github/workflows/...` as
invalid generated syntax. GitHub
[supports and recommends self-repository references](https://github.blog/changelog/2026-07-30-reference-same-repository-actions-with-self-repository-syntax/)
on github.com with runner 2.336.0 or newer. They resolve to the running
workflow's exact commit. Cargo-dist deliberately adopted them in
[axodotdev/cargo-dist#2456](https://github.com/axodotdev/cargo-dist/issues/2456).
The observed actionlint 1.7.12 failure is a
[known linter compatibility gap](https://github.com/rhysd/actionlint/issues/711),
not proof of a GitHub execution failure.

This is the local qualification record for
[#364](https://github.com/tylerbutler/acme/issues/364), performed on
2026-12-26 UTC against Acme
`48a3b1603973cd878f2433a5615ac2795eb7acd0`. It does not amend
[spec 0020](specs/0020-github-release-execution.md) or
[spec 0029](specs/0029-multi-target-release-execution.md), authorize implementation,
migrate tiny-update-check, activate workflows, provision credentials or publish.
The current cargo-dist adapter remains Rust-CLI-only.

## Inputs and reproduction

The disposable fixture has one package, one `lib` target, no dependencies,
no `src/main.rs`, no `[[bin]]`, and no C-library targets. Its repository URL is
an example, not a hosted qualification repository. Keep it outside any
production repository, or under an ignored local `target/qualification-364/`
directory. Never upload or dispatch this fixture as part of this reproduction.

Create these four files, plus the project-owned reusable workflow:

`Cargo.toml`:

```toml
[package]
name = "acme-library-qualification"
version = "0.1.0"
edition = "2024"
license = "MIT"
description = "Disposable non-publishing cargo-dist qualification"
repository = "https://github.com/example/acme-library-qualification"

[profile.dist]
inherits = "release"
```

`src/lib.rs`:

```rust
pub fn answer() -> u32 {
    42
}
```

`rust-toolchain.toml`:

```toml
[toolchain]
channel = "1.88"
profile = "minimal"
```

`dist-workspace.toml`:

```toml
[workspace]
members = ["cargo:."]

[dist]
cargo-dist-version = "0.34.0"
ci = ["github"]
dispatch-releases = true
github-release = "host"
targets = ["x86_64-unknown-linux-gnu"]
installers = []
publish-jobs = ["./publish-crate"]

[dist.github-custom-job-permissions.publish-crate]
contents = "read"

[dist.github-action-commits]
"actions/checkout" = "3d3c42e5aac5ba805825da76410c181273ba90b1 # ratchet:actions/checkout@v7"
"actions/upload-artifact" = "cf430e030ddbb5b0abf93d22962f4752f3646cd9 # ratchet:actions/upload-artifact@v7.0.2"
"actions/download-artifact" = "9000827ccba6bdab643e8b6fd33ac0654aef8333 # ratchet:actions/download-artifact@v8.0.2"
```

`.github/workflows/publish-crate.yml`:

```yaml
name: Publish crate
on:
  workflow_call:
    inputs:
      plan:
        required: true
        type: string
    secrets:
      CARGO_REGISTRY_TOKEN:
        required: true
permissions:
  contents: read
jobs:
  publish:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@3d3c42e5aac5ba805825da76410c181273ba90b1 # v7.0.1
        with:
          ref: ${{ github.sha }}
          persist-credentials: false
      - run: cargo publish --locked
        env:
          CARGO_REGISTRY_TOKEN: ${{ secrets.CARGO_REGISTRY_TOKEN }}
```

This workflow is an **unexecuted publisher input**, not a qualified publication
or retry implementation. It does not validate approval, inspect the supplied
plan, verify an existing registry version or recover partial success. The only
Action it uses is pinned. No token value was inspected or supplied.

From the fixture directory, initialize a local repository, then generate the
sixth input, `Cargo.lock`:

```sh
git init --quiet --initial-branch=main
git config user.name 'Acme qualification'
git config user.email qualification@example.invalid
git add Cargo.toml src/lib.rs dist-workspace.toml \
  rust-toolchain.toml .github/workflows/publish-crate.yml
git commit --quiet -m 'chore: prepare disposable library fixture'
cargo generate-lockfile
cargo metadata --locked --no-deps --format-version 1
```

Rust was `rustc 1.88.0 (6b00bc388 2025-06-23)`; Cargo was
`cargo 1.88.0 (873a06493 2025-05-10)`. Metadata showed only
`kind = ["lib"]`, `crate_types = ["lib"]`. Lockfile format was 4, with just
`acme-library-qualification` version `0.1.0`. No build or registry upload was
required. The first probe committed the unpinned input before Cargo generated
its lockfile; the subsequent pinned probes used the complete inputs above.
That local commit is not an approved release commit.

The exact executable used was:

```sh
DIST=/home/tylerbu/.local/share/mise/installs/cargo-dist/0.34.0/.mise-bins/dist
"$DIST" --version
"$DIST" generate --mode ci
"$DIST" generate --mode ci --check
"$DIST" plan --output-format=json
"$DIST" plan --output-format=json --tag v0.1.0
"$DIST" generate --mode ci --tag acme-library-qualification-v0.1.0
"$DIST" generate --mode ci --check --tag acme-library-qualification-v0.1.0
"$DIST" plan --output-format=json --tag acme-library-qualification-v0.1.0
actionlint -shellcheck= -pyflakes= \
  .github/workflows/release.yml .github/workflows/publish-crate.yml
```

Run each command separately and retain its exit status; expected failures must
not stop the later probes. A portable executable prefix is
`mise exec cargo-dist@0.34.0 -- dist`; the recorded run used the absolute path.
The first untagged generation used the same `[dist]` settings without the
permission and Action-pin tables. The pinned explicit probes repeated all
three successful commands, then repeated the untagged check and `v0.1.0` plan.
Adding pins and permissions did not fix the native failure.

For a second native ordering probe, change **only the project-owned input**
`github-release = "host"` to `github-release = "announce"`, then repeat the
three explicit-tag commands and actionlint. Let cargo-dist regenerate
`.github/workflows/release.yml`; do not edit that output.

## Local results

| Check | Observed result |
| --- | --- |
| `dist --version` | Exit 0, `cargo-dist 0.34.0`. |
| Untagged `generate --mode ci` | Exit 255; no distable binaries. Diagnostic explicitly calls library announcement experimental and requires a package-specific tag. |
| Untagged `generate --mode ci --check` and `plan --output-format=json` | Both exit 255, same selection failure. |
| `plan --output-format=json --tag v0.1.0` | Exit 255; a unified version tag does not select this library. |
| Explicit package-tag generation, generation-check and plan | All exit 0, including the pinned-input repeat. No dummy binary or generated-file edit. |
| Explicit plan content | One release, version `0.1.0`, tag `acme-library-qualification-v0.1.0`; `ci.github.artifacts_matrix = {}`, `pr_run_mode = "plan"`, and no `artifacts` field. No archive, binary, installer or checksum was planned. |
| Actionlint 1.7.12 on pinned host output and publisher | Exit 1 on generated line 290's valid self-repository reference, `uses: $/.github/workflows/publish-crate.yml`. This is a linter compatibility gap. Shellcheck and Pyflakes were explicitly disabled. |
| Announce-input generation, generation-check and plan | All exit 0; unmodified actionlint still exits 1 on the same unsupported syntax. GitHub Release creation moves to `announce`. |

The pinned host workflow's SHA-256 was
`ebbb6d78bb0e665a52b3ae6a109fa6ff2427d727f7f9b3dde2698616dfaaa1dd`;
the announce workflow's was
`5880993cc73bd0e3cd4710d372ad4c8d9c73669896f19a650c874c33a004dd4e`.
These are reproduction fingerprints, not Acme ownership or release snapshots.
Local logs and both generated outputs were retained under the qualification
worktree's ignored `target/qualification-364/`, including
`pinned-{generate,check,plan,unified-check,unified-plan,actionlint}.log`,
`pinned-{host,announce}-release.yml`, `announce-*.log`, `pinned-metadata.json`
and `pinned-hashes.txt`. They are not required to reproduce the result.

## Native source and generated-workflow evidence

Read-only GitHub API inspection resolved `v0.34.0` to commit
[`294c1b25d372d86e74cafead8469b9f36d02da29`](https://github.com/axodotdev/cargo-dist/tree/294c1b25d372d86e74cafead8469b9f36d02da29).
The following pinned sources corroborate, but do not replace, local results:

- [Custom-job documentation](https://github.com/axodotdev/cargo-dist/blob/294c1b25d372d86e74cafead8469b9f36d02da29/book/src/ci/customizing.md#custom-jobs)
  defines `publish-jobs = ["./publish-crate"]` and the JSON `plan` input.
- [Native workflow template](https://github.com/axodotdev/cargo-dist/blob/294c1b25d372d86e74cafead8469b9f36d02da29/cargo-dist/templates/ci/github/release.yml.j2#L692-L712)
  contains the supported `$/.github/workflows/...` reference. The fixture's
  `./publish-crate` setting is correct; no native template fix is needed.
  Actionlint's rejection affects these custom jobs generally, not libraries
  specifically.
- [Release computation](https://github.com/axodotdev/cargo-dist/blob/294c1b25d372d86e74cafead8469b9f36d02da29/cargo-dist/src/tasks.rs#L2945-L2968)
  creates a Rust-library release but skips build variants when there are no
  executable or C-library targets.
- [GitHub Release template](https://github.com/axodotdev/cargo-dist/blob/294c1b25d372d86e74cafead8469b9f36d02da29/cargo-dist/templates/ci/github/partials/publish_github.yml.j2)
  uses `github.sha` as `RELEASE_COMMIT` for same-repository releases.
- [Configuration reference](https://github.com/axodotdev/cargo-dist/blob/294c1b25d372d86e74cafead8469b9f36d02da29/book/src/reference/config.md)
  describes `github-release`, `publish-prereleases`,
  `github-custom-job-permissions` and `github-action-commits`.
- [Cargo-dist's own publisher](https://github.com/axodotdev/cargo-dist/blob/294c1b25d372d86e74cafead8469b9f36d02da29/.github/workflows/publish-crates.yml)
  receives `plan` and runs three sequential `cargo publish -p ...` commands
  with `CRATES_TOKEN`. It assumes lockstep versions and the current checkout.
  Cargo-dist itself has a binary; this example is not library-only execution
  evidence and supplies no already-published-version recovery.

### Ordering and commit association

Generated host-mode order is `plan` -> local/global builds -> `host` ->
`custom-publish-crate` -> `announce`. The local-artifact matrix is empty.
`host` permits skipped build jobs, runs native host/upload/release commands,
uploads a manifest and creates the GitHub Release/tag **before** the crate
publisher. The final announce job waits for the custom publisher to succeed
or skip. Multiple custom publishers would share dependencies, not necessarily
execute sequentially.

With `github-release = "announce"`, GitHub Release/tag creation instead occurs
after the publisher. Native documentation explicitly permits considering this
order for Cargo crates that do not reference hosted downloads. Acme currently
rejects `announce`; choosing it needs a concrete contract amendment, not a
silent adapter change. Neither variant was hosted or published.

For a non-dry-run dispatch, generated plan invokes
`dist host --steps=create --tag=<input>`; subsequent jobs receive the tag flag.
PR and `dry-run` paths invoke untagged `dist plan`, which fails for this fixture.
An explicit local plan succeeds but therefore does **not** qualify the
generated PR or dry-run path.

Acme's intended candidate ref at approved merge `M` can give the native run
`github.sha = M`; native jobs check out that run context, and this reusable
publisher explicitly checks out `github.sha`. However, the custom call passes
only `plan`, not Acme approval or a `commit_sha` input. Native manual dispatch
has no Acme release-PR authorization requirement. Local generation proves
neither authenticated candidate/run correlation nor execution at `M`.

### Credentials, failures and recovery

Generated root permissions are `contents: write`, including ordinary jobs.
Default custom-publish permissions are `id-token: write` and `packages: write`;
these do not constitute crates.io authorization. The explicit fixture override
replaces those defaults with `contents: read` for checkout. Registry publishing
would separately need a correctly scoped `CARGO_REGISTRY_TOKEN`; no OIDC or
trusted-publishing flow was tested.

The native caller emits `secrets: inherit`, even though the child declares one
named secret. This differs from an explicit minimal secret handoff: the child
declaration does not narrow the caller's inherited secrets. Effective hosted
permissions, environment protection and secret availability remain unverified.
Do not modify generated YAML to narrow them or imply Acme enforces them.

| Failure or partial success | Consequence and safe next step |
| --- | --- |
| Actionlint rejects valid self-repository syntax | Use a compatible linter or a narrowly scoped exception for the reviewed reference. Keep generated YAML unchanged and verify the runner requirement. |
| PR/dry-run has no explicit package tag | Plan fails before publication. Qualify a native non-publishing library path; do not add a dummy binary. |
| Plan/build/host fails | Dependent publisher cannot complete normally. Inspect the actual jobs and remote state; an overall failure does not prove no write occurred. |
| Host-mode crate publish fails | GitHub Release/tag may already exist. No rollback is implied. Inspect both destinations before deciding recovery. |
| Announce-mode release fails after crate succeeds | Crate may already be public without GitHub Release/tag. Do not blindly rerun publication. |
| Crate version already exists or upload response is lost | Sample publisher has no skip/verification logic. Check exact version and original commit/package evidence; a rerun is not a proven safe retry. |
| Publisher is skipped for a prerelease | Native condition permits final announce after a skipped publisher. A green run can mean GitHub-only success; it does not prove crates.io publication. |

The generated release command is `gh release create`, not an idempotent
create-or-update or tag-mismatch guard. It targets `github.sha`, but that alone
does not prove an existing tag points there. No duplicate-run, existing-release,
conflicting-tag or partial-publication recovery was executed. Registry
publication is not rolled back by a later failure. Retain the original run
and commit association; re-observation must not dispatch another publisher.

## Tested workarounds

In a separate copy of the same disposable fixture, change only these
project-owned `[dist]` inputs:

```toml
dispatch-releases = true
pr-run-mode = "skip"
github-release = "announce"
```

Generation, generation-check and non-publishing plan with
`--tag acme-library-qualification-v0.1.0` all exited 0. The plan reports
`pr_run_mode = "skip"` and the generated workflow has no `pull_request`
trigger. Its SHA-256 is
`bb9f3eddd223fa0558c61241da32f3195ed592de0f4f56f9ef32b64946483044`.
No generated output was edited.

Actionlint 1.7.12 also exited 0 with this exception for the exact reviewed
self-repository call:

```sh
actionlint -shellcheck= -pyflakes= \
  -ignore '^reusable workflow call "\$/\.github/workflows/publish-crate\.yml" at "uses" is not following the format ' \
  .github/workflows/release.yml .github/workflows/publish-crate.yml
```

This suppresses the known format diagnostic for that call, not all workflow
validation. It does not verify GitHub execution or the called workflow's
existence. Prefer a linter with native support when available. Do not rewrite
`$/` references to `./` in generated files.

Skipping native PR planning is an explicit loss of that native PR check, not
a claim that it works. A project-owned read-only CI check can instead run
`dist plan --output-format=json --tag <package>-v<version>` and the matching
generation-check at the candidate revision. The local commands above establish
this option, not a hosted CI implementation. The generated dispatch's default
`dry-run` still takes the unsupported untagged path; use explicit local planning
for non-publication checks and reserve actual dispatch for separately approved
publication with the explicit package tag.

Announce mode gives the desired crate-before-GitHub-Release ordering at the
source level. It does not solve inherited secrets, approval validation,
existing-tag conflicts, duplicate-release writes or registry retry safety.
Those remain publisher/adapter requirements and hosted qualification gaps.

## Exact follow-up boundary

The recommended path is a bounded native library adapter, using the tested
options above, rather than waiting for a cargo-dist template fix. Keep the
incumbent publisher until the contract, adapter and hosted qualification are
complete. If remaining native constraints cannot satisfy the accepted contract,
report that specific gap; do not infer a need for another Acme release engine.

A separately approved adapter task must address:

1. **Config and spec:** amend spec 0020's single-package Rust-CLI scope to a
   narrowly defined Rust library plus crates.io custom job. Define the singular
   package tag, announce order, skipped native PR/default-dry-run behavior,
   project-owned read-only replacement checks, prerelease behavior, publisher
   requirements, inherited-secret boundary and recovery assurance.
   Reconcile spec 0029 explicitly; do not silently switch `rust_coordinated`.
   Preserve manual-native versus automatic-Acme authorization boundaries.
2. **Validation:** update `ReleaseModuleConfig::validate_cargo_dist` in
   `src/config.rs`, not just its error text. Update Rust `src/release.rs` and
   Python `modules/github-release-execution/assets/release.py` preflight:
   admit a true library without requiring exactly one CLI binary; define
   library-specific target/installer/tap rules and publisher-path validation.
   Keep existing CLI rules, Action pins, safe paths and concrete toolchain checks.
3. **Generator checks and snapshots:** Acme's fixed
   `["generate", "--mode", "ci"]` options in `src/release.rs::EXTERNAL_TOOL`
   and its Python mirror cannot check this library without an explicit tag.
   Define validated package/version-derived options and their snapshot identity;
   update `src/external.rs`, release preparation/check helpers and guidance
   together. Explicitly inventory and bind the selected project-owned reusable
   publisher (currently absent from the six fixed inputs), including its absence,
   safe path and hash at `M`. Keep generated workflows cargo-dist-owned and
   external snapshots separate from managed ownership. Do not refresh installed
   records or broaden to arbitrary hooks.
4. **Handoff and observation:** replace hardcoded `"v" + version`,
   `candidate["tag"][1:]` and version-tag discovery assumptions with the approved
   singular-tag contract in the bundled Python helper. Keep exact `M`,
   current-and-approved handoff policy checks and duplicate/ambiguous dispatch
   handling. Library plans have no downloadable package artifacts; current
   `manifest_assets`/checksum verification fails that case. Report GitHub
   Release, crates.io and package verification separately rather than declaring
   an asset-free plan a verified binary download.
5. **Regression evidence:** add focused config, preflight, snapshot,
   release-preparation, handoff and observer cases in the existing Rust/Python
   suites. Test no binary, wrong/unified tag, changed publisher at `M`,
   rejected paths, missing credentials, conflicting tags, skipped publication
   and already-public/ambiguous outcomes. Repeat pinned real-generator checks
   and explicitly qualify hosted claims. Preserve existing CLI snapshots;
   change bundled sources first and adopt only through a later released upgrade.

[#365](https://github.com/tylerbutler/acme/issues/365) is separate: it concerns
the existing `rust_coordinated` authorization defect. Fixing that gate does not
qualify native libraries, add GitHub Release parity, or authorize migration.
Likewise, this research does not fix or relax that gate.

## Acceptance handoff

| Scenario | Claim and evidence | Gap |
| --- | --- | --- |
| 1. Real library generation/check/plan | The complete fixture and command/results above show explicit-tag success and untagged/unified-tag failures with 0.34.0; metadata proves one library and no binary. | Experimental announcement is not supported general library CI. Generated PR/dry-run planning fails. |
| 2. Native custom publisher and GitHub Release | Both input variants generate supported self-repository calls and native release ordering without edited outputs. Official GitHub documentation corrects the initial linter-based misclassification; the exact linter exception passes locally. | No hosted job or publication; runner compatibility, reusable invocation and release execution remain unqualified. |
| 3. Boundaries and recovery | Generated dependencies, `github.sha`, permissions, inherited secrets and native publisher source support the ordering/boundary analysis above. #365 remains distinct. | Credential effectiveness, approval propagation and recovery are source-based analysis, not hosted evidence; retries and partial success were not exercised. |
| 4. Recommendation and adapter delta | Tested skip/announce settings and explicit-tag commands establish a locally viable path; follow-up lists the exact config/spec, validation, snapshot, handoff and observer changes. | No production contract or implementation changed; adoption and hosted qualification still need separate approval. |

No live publication, `dist host`, hosted workflow dispatch, migration,
activation, secret-value access or installed managed-asset change occurred.
Repository validation is recorded separately from native qualification; green
Acme tests cannot qualify the unsupported native planning paths or hosted gaps.

### Repository validation

All commands ran in the isolated #364 worktree with its default `target/`;
no shared Cargo target or #365 worktree was used.

| Command | Result |
| --- | --- |
| `env -u CARGO_TARGET_DIR just check` | Exit 0: release snapshot, installed-release compatibility, formatting, Clippy, config/schema checks, 612 Rust tests passed (3 ignored), 249 Python tests ran (3 skips). Log: `target/qualification-364/just-check.log`. |
| `env -u CARGO_TARGET_DIR cargo test --locked --test release -- --ignored` | Exit 0: the one optional real pinned cargo-dist test passed. Log: `target/qualification-364/real-generator-rust.log`. This tests existing CLI behavior, not hosted library publishing. |
| `python3 -m unittest discover -s tests -p 'test_release_execution.py' -v` | Exit 0: 61 tests passed, including the real pinned generator/non-publishing-plan case. Log: `target/qualification-364/release-check-skips.log`. |
| `python3 -m unittest discover -s tests -p 'test_*.py' -v` | Exit 0: 249 tests ran, 3 skips. Log: `target/qualification-364/python-verbose.log`. |
| `git diff --check` | Exit 0. The five documented authored fixture inputs were also compared byte-for-byte with the exercised files; relative documentation links and the recorded plan/digest matched. |

The Python skips were the assignment proof (missing configured pinned compiler
and action checkout), the workflow-event proof (missing configured reviewed
action checkout), and the installed attestation SDK test (SDK not installed).
The two Rust compiler-integration tests remained ignored; they require the
pinned gh-aw/actionlint proof setup. No tools were installed to enable these
unrelated checks. Hosted library execution, credentials, publication, retry and
partial-success checks remain deliberately unperformed, as stated above.
