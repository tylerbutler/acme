# Trellis native workflow qualification

This records task U of [spec 0032](specs/0032-trellis-release-execution.md).
Offline qualification is complete for the source below, including explicit
failed and unavailable checks. It does **not** qualify the complete Acme
publisher or a released production version pair.

## Source and environment

| Item | Observed value |
| --- | --- |
| Native source | [`757ab40be083347835562e8ec28bab058f4a8b70`](https://github.com/tylerbutler/trellis/commit/757ab40be083347835562e8ec28bab058f4a8b70), the merge of tylerbutler/trellis#248 |
| Actual `trellis --version` | `trellis 1.9.1 (v1.9.1-4-g757ab40)` |
| Acme interoperability source | `ae8e0b6d8c912d0945de9590a9a8739931fe6dd6` |
| Accepted development-order amendment | `b8520526e3108a1402d639f2beea3ba8e1ae5690` |
| Workflow linter | actionlint `1.7.12` |
| Transports | Local bare Git repositories and loopback HTTP fakes; no live publication or GitHub writes |

The native checkout was detached at the complete SHA. Its tracked production
source was unchanged. One additional finalization probe used the existing
native fixture helpers; it was removed from the checkout after execution.
Neither package-version text nor the qualification checkout identifies an
available supporting release. The released `v1.9.1` and an anticipated
`v1.10.0` must not be substituted for this source.

## Commands and observed results

These commands ran in the exact native checkout. Update checks were disabled;
the Cargo target was local to that checkout.

```sh
env -u CARGO_TARGET_DIR TRELLIS_NO_UPDATE_CHECK=1 \
  cargo test --locked --test ci_generate --test ci_artifact \
  --test release_finalize --test release_status
```

**Passed:** 20 generator, 6 artifact, 4 finalization and 6 completion tests;
36 total, no failures.

```sh
env -u CARGO_TARGET_DIR TRELLIS_NO_UPDATE_CHECK=1 \
  cargo test --locked --test release_continuation
```

**Passed:** 53 tests, no failures, including pre-commit preparation failure,
unchanged preparation, protected selected versions, leases and PR rechecks.

```sh
env -u CARGO_TARGET_DIR TRELLIS_NO_UPDATE_CHECK=1 \
  cargo test --locked --test tag \
  failed_asset_upload_cannot_finalize_an_incomplete_release_and_retry_recovers
env -u CARGO_TARGET_DIR TRELLIS_NO_UPDATE_CHECK=1 \
  cargo test --locked --test publish \
  publish_then_tag_recovers_partial_hex_and_github_success_on_the_same_commit
```

**Passed:** one test each. The native asset retry retains a successful first
upload, refuses incomplete finalization, and recovers after an interrupted
final publish. The native multi-package publication retry does not upload
previously published packages again and keeps tags at the approved commit.
These are controlled native CLI tests, not hosted workflow runs.

The additional `partial_finalization_retains_evidence_and_recovers_without_reupload`
probe passed against the actual `release handoff`, `release finalize` and
`release status` commands. It forced the finalization-record upload to fail
after a proof upload. Status stayed incomplete; retrying with the same
retained evidence completed both packages. A second successful retry was
idempotent. Exactly two `proof.json` uploads occurred for two packages.
The appendix provides the probe and its command.

Native Cargo emitted existing warnings about build metadata in the `toml`
and `toml_edit` dependency requirements. They did not fail the selected tests.

## Interface and behavior matrix

Source links below are fixed to the qualified SHA:
[generator tests][generate-tests], [preparation tests][preparation-tests],
[artifact implementation][artifact-source], [finalization implementation][finalize-source],
and [generated release template][release-template].

| Boundary | Executed evidence and observation | Acme disposition or remaining gap |
| --- | --- | --- |
| Native lifecycle selection | Actual `ci generate` and `ci generate --check` exited 0 for git-only, Hex and mixed/workspace fixtures. Git-only contained no Hex secret reference; Hex and mixed did. Mixed included Hex, git-only and workspace-only members. | Do not add an Acme release mode or infer lifecycle from secret absence. |
| Native tool ownership | All three fixtures used root `mise.toml` pins: Trellis `1.9.1`, Gleam `1.19.2`, Erlang `28.1`. Generated workflows omitted `TRELLIS_VERSION`. `a_trellis_pin_in_mise_is_the_only_one` passed. | Exact mise pin remains required. Validate a generated variable when present; its absence is intentional when mise owns Trellis. This fixture matrix does not prove that omitted Hex tools suffice for every git-only project. |
| Native generator drift | `generates_the_configured_workflows_and_detects_drift` and pin-preservation tests passed. Native `--check` accepts existing changed action/tool pins. | Native success alone cannot establish Acme's exact tool-pin/SHA baseline. Acme's stricter output validation remains necessary. |
| Qualification hook | Missing workflow or missing string `ref` was rejected. Artifact selection required `artifact_id` and `artifact_digest`; generated checksum validation preceded native unpack and publication. | The project-owned workflow must also perform Acme's read-only check at its requested revision. Declaring inputs/outputs alone does not demonstrate that behavior. |
| Finalization hook | Missing string `packages` or artifact outputs was rejected. Generated tag dependencies require successful finalization; preparation follows tagging. Exact package tags are required. | These are generated-YAML/CLI observations. GitHub scheduler execution and real artifact transfer remain unverified. |
| Permissions and preparation trust | Native tests placed Hex, tag, App and signing permissions in their respective jobs, with no inherited secrets. The actual generated preparation script passed its command literally and unset token environment variables before the hook. | The preparation checkout still has authenticated Git credentials in an App-bearing job. Environment removal is not isolation; trusted base-branch preparation is the accepted model. |
| Pre-commit recorder order | `prepare_command_includes_artifacts_in_first_push_and_validates_unchanged` and `prepare_command_failure_never_pushes_or_mutates_a_pr` passed in the 53-test suite. | Provision the fixed recorder on the base branch before Trellis invokes it. Verify Acme's protected-path and metadata-only rules separately. |
| Artifact content/revision | All six artifact tests passed: exact content/mode restoration, wrong revision, changed/missing/extra files, disallowed paths, symlinks, tracked output and dirty-tree refusal. | Use native pack/unpack, not a second Acme unpacker. File/revision equality is not workflow-run or target proof. |
| Finalization completion | Native tests refused empty/stale/duplicate handoffs and missing per-package evidence before tags. Tags alone did not satisfy configured finalization. Retained matching evidence recovered the interrupted probe. | Opaque nonempty evidence files are not proof that Acme's selected SBOM/signing policy ran. Native completion must follow successful policy verification, not replace it. |
| Workspace partial recovery | The selected publication/tag recovery tests and actual finalization probe passed. | Native decisions remain authoritative. Original-operation evidence and follow-up lockfile behavior need their own complete connection. |

The actual generation fixtures selected both native workflows, a local
qualification workflow with string `ref`, and a local finalization workflow
with string `ref`/`packages`. Their artifact outputs were fixed placeholders,
not produced hosted artifacts. No claim about artifact authenticity follows
from those fixture declarations.

## Named evidence-loss cases

### `same_sha_artifact_from_other_run`

An actual `trellis ci pack` ran with `GITHUB_RUN_ID=100`. After removal of the
ignored source file, actual `trellis ci unpack` ran at the same commit with
`GITHUB_RUN_ID=200`. Both exited 0 and the exact file bytes were restored.

The inventory contained only `schema`, `revision` and `files`. The file entry
contained `sha256` and `executable`. No workflow-run identity was recorded.
Changing only the supplied run ID therefore did not cause native rejection.

This is a native CLI characterization, **not** a claim that the generated
workflow downloads artifacts from arbitrary runs. Acme's selected policy must
validate producer/run/revision/target identity at the workflow boundary;
an archive digest or same-SHA inventory cannot supply that proof alone.

### `rerun_after_original_evidence_loss`

For a committed Hex fixture release `qual_hex@1.1.0`, loopback registry
metadata reported a fixed 64-character checksum. Actual `release handoff`
exited 0 before and after removal of the local report/SBOM fixtures, with
different supplied run IDs. Both results were:

```json
{
  "schema": "trellis.release_handoff/1",
  "packages": [{
    "name": "qual_hex",
    "version": "1.1.0",
    "tag": "qual_hex-v1.1.0",
    "sha256": "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"
  }]
}
```

The report fixture was opaque test data, **not** a real `matched`
publication report. This demonstrates that handoff does not consume those
files; it does not demonstrate original-publication authenticity. The native
implementation rereads registry metadata and emits package identity/digest,
without original report/SBOM bytes or artifact origin.

Actual finalization with an empty evidence directory then exited 3 with
`no evidence for 'qual_hex'` (the CLI uses backticks). No local tag was created.
The native report [preflight][report-source] also marks an already-public
version `skipped`, not `matched`. Recreating a registry handoff or rerunning
publication cannot replace Acme's retained successful original report.

## Workflow lint

For each actual generated git-only, Hex and mixed variant:

```sh
actionlint .github/workflows/trellis-pr.yml \
  .github/workflows/trellis-release.yml
```

**Failed, exit 1 for all three variants**, with the same sole diagnostic:

```text
.github/workflows/trellis-release.yml:35:3:
unexpected key "queue" for "concurrency" section.
expected one of "cancel-in-progress", "group" [syntax-check]
```

The generated source has `concurrency.queue: max`. No diagnostic was
suppressed and no passing full lint result is claimed. Its supported
GitHub behavior still needs suitable tooling or hosted evidence.

## Required follow-up and unverified checks

1. Connect the fixed metadata-only Acme recorder and read-only exact-ref
   qualification check. Validate required connections, producer identity,
   native output preservation and safe legacy/required-check handoff.
2. Preserve original successful publication report and original qualified
   SBOM through finalization. The qualified native handoff does not provide
   that contract. Missing or lost evidence must stop strict signing.
3. Implement and qualify the read-only published-package/SBOM verifier in
   [tylerbutler/trellis#241](https://github.com/tylerbutler/trellis/issues/241).
   Do not add an Acme Hex/archive verifier.
4. Supply a bounded App-authenticated post-publication lockfile-PR connection.
   The current extension hooks do not provide it. A justified thin driver may
   call native commands; do not put App secrets in finalization or duplicate
   native planning/completion.
5. Perform separately approved hosted qualification for credentials,
   permissions, event conditions, artifact downloads, retention and OIDC.
   Offline inspection cannot establish those platform behaviors.
6. Identify and qualify actual supporting releases before onboarding.
   No activation, consumer adoption, publication or merge occurred here.

## Appendix: interrupted finalization probe

In the exact native checkout, save the following as
`tests/acme_qualification_probe.rs`, run the command below, then remove only
that test file. It reuses that source's test fixtures without copying its
release implementation or test suite.

```sh
env -u CARGO_TARGET_DIR TRELLIS_NO_UPDATE_CHECK=1 \
  cargo test --locked --test acme_qualification_probe
```

**Passed:** 1 test, 0 failures.

```rust
mod common;

use common::*;
use serde_json::Value;
use std::fs;

#[test]
fn partial_finalization_retains_evidence_and_recovers_without_reupload() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let _origin = series_repo(root, "package_tags = [\"exact\"]");
    let config = fs::read_to_string(root.join("gleam.toml")).unwrap();
    write(
        &root.join("gleam.toml"),
        &format!(
            "{config}\n[tools.trellis.publish.lifecycle]\ndefault = \"git_only\"\n\
             [tools.trellis.ci]\nworkflows = [\"release\"]\n\
             [tools.trellis.ci.finalize]\nworkflow = \"./.github/workflows/sign.yml\"\n"
        ),
    );
    for (name, version) in [("lat_core", "1.3.0"), ("lat_mid", "0.5.0")] {
        set_version(root, name, version);
        write(
            &root.join(format!(".changes/{name}/v{version}.md")),
            &format!("## v{version}\n"),
        );
    }
    git(root, &["add", "."]);
    git(root, &["commit", "-q", "-m", "release fixture"]);
    let api = mock_github(root);
    let handoff = trellis_github(root, &api)
        .args(["release", "handoff"])
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let packages = serde_json::from_slice::<Value>(&handoff).unwrap()["packages"].to_string();
    let evidence = tempfile::tempdir().unwrap();
    for package in ["lat_core", "lat_mid"] {
        write(&evidence.path().join(package).join("proof.json"), "{}");
    }
    write(&root.join(".fake/fail-asset"), "trellis-finalization.json");
    let finalize = || {
        trellis_github(root, &api)
            .args(["release", "finalize", "--packages", &packages, "--evidence"])
            .arg(evidence.path())
            .assert()
    };
    finalize().failure();
    let status = trellis_github(root, &api)
        .args(["release", "status", "--github-release", "--json"])
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    assert_eq!(serde_json::from_slice::<Value>(&status).unwrap()["complete"], false);
    fs::remove_file(root.join(".fake/fail-asset")).unwrap();
    finalize().success();
    finalize().success();
    let status = trellis_github(root, &api)
        .args(["release", "status", "--github-release", "--json"])
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    assert_eq!(serde_json::from_slice::<Value>(&status).unwrap()["complete"], true);
    let log = fs::read_to_string(root.join(".fake/github-log")).unwrap();
    assert_eq!(log.matches("/assets?name=proof.json\n").count(), 2);
}
```

[generate-tests]: https://github.com/tylerbutler/trellis/blob/757ab40be083347835562e8ec28bab058f4a8b70/tests/ci_generate.rs
[preparation-tests]: https://github.com/tylerbutler/trellis/blob/757ab40be083347835562e8ec28bab058f4a8b70/tests/release_continuation.rs
[artifact-source]: https://github.com/tylerbutler/trellis/blob/757ab40be083347835562e8ec28bab058f4a8b70/src/commands/ci_artifact.rs
[finalize-source]: https://github.com/tylerbutler/trellis/blob/757ab40be083347835562e8ec28bab058f4a8b70/src/commands/release_finalize.rs
[release-template]: https://github.com/tylerbutler/trellis/blob/757ab40be083347835562e8ec28bab058f4a8b70/src/commands/ci_generate/release.yml
[report-source]: https://github.com/tylerbutler/trellis/blob/757ab40be083347835562e8ec28bab058f4a8b70/src/commands/publish/report.rs
