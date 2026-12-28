# Trellis native workflow integration implementation plan

> **For agentic workers:** The owner approved this native-first boundary on
> 2026-12-28. Use `subagent-driven-development` or `executing-plans` within the
> approved bounded tasks. Unchecked steps are not evidence of completion;
> existing task prerequisites and separate operational approvals still apply.

**Goal:** Integrate Trellis-generated release workflows without maintaining
another coordinator, duplicating native settings, or weakening Acme's
release-evidence requirements.

**Architecture:** Trellis owns native configuration, generated PR/release
workflows, lifecycle resolution, publication, tagging and completion state.
Acme validates the supported connection, records external inputs/outputs,
provides its fixed snapshot recorder and checks, and performs a safe handoff
from its legacy callers. Native extension points carry qualification and
finalization; Acme does not patch generated YAML. Thin Acme adapters are
allowed where the native interfaces need integration glue.

**Tech Stack:** Rust 2024, the repository's pinned toolchain, TOML,
serde/schemars, GitHub Actions, mise, native Trellis commands and existing
Acme external-tool/snapshot infrastructure.

**Spec:** Proposed amendments to
[0032](../../specs/0032-trellis-release-execution.md),
[0026](../../specs/0026-release-intent-module.md) and
[0029](../../specs/0029-multi-target-release-execution.md), reusing
[0020's external-output boundary](../../specs/0020-github-release-execution.md#approved-external-output-snapshot-amendment).
The checked-in contracts still describe Acme-owned Trellis orchestration.
Task 1 must apply the approved replacement contract to those specs before
the corresponding implementation.

## Approved native-first boundary

The owner approved the following replacement for the stricter activation,
authorization and preparation-isolation assumptions in the original plan:

- Trellis owns release behavior and native settings. Acme may supply thin
  adapters through `prepare_command`, `ci.qualify` and `ci.finalize`.
- A small Acme-owned workflow is acceptable when hooks cannot express a
  necessary integration step. It calls native commands; it does not duplicate
  lifecycle resolution, version planning, publication or completion state.
- Do not add an install-time activation variable. Use normal native workflow
  enablement, merged-release-PR handling and repository protections. Acme
  does not require a separate live-PR reread or superseding-release ban.
- Accept the documented native preparation trust model: the hook is trusted
  base-branch code in an App-bearing job, not a secretless sandbox. Do not
  require a separate bundle/submit protocol solely for stronger isolation.
- Preserve exact-revision checks, snapshot validation and selected
  SBOM/signing evidence requirements. Add a bounded upstream primitive only
  for a demonstrated capability gap.

The selected approach is native workflows with thin Acme adapters. A thin
Acme workflow driver is a fallback when a required step cannot use the hooks;
it costs additional orchestration maintenance. A second release coordinator
and mandatory upstream Acme-specific policy are rejected.

[tylerbutler/trellis#250](https://github.com/tylerbutler/trellis/pull/250)
is withdrawn as unnecessary for this integration. Its activation variable,
live-event revalidation and superseding-release checks are not prerequisites.
Independently useful Trellis hardening can be considered separately.

This decision does not waive evidence requirements, authorize live operations,
or remove interface dependencies. Task 1 must bring the affected specs
and issue scopes into agreement with this approved boundary.

### Approved development-order amendment

The owner approved this exact amendment against plan revision
`ae8e0b6d8c912d0945de9590a9a8739931fe6dd6`, with original spec base
`f6fc313e0deb0595bb4505cfb3bba742aef41bc2`: develop the approved recorder,
#379 integration and strict-evidence tasks on dependent branches before
their prerequisite PRs merge, and remove #379's development-blocking label.
Scope and acceptance do not change. Required native contracts must be
qualified before the affected execution becomes available. Human merge,
supporting releases, activation and live operations retain their gates.
This supersedes only merge-before-development ordering below.

## Global Constraints

- This records the approved design. It does not itself edit the governing
  specs, assign additional work, complete prerequisites or approve operational
  actions.
- Keep `schema_version = 2`, strict Acme unknown-field rejection and the
  existing Rust/cargo-dist configuration, bytes and format-1 records.
- Never render, adopt, patch, delete or claim ownership of Trellis-generated
  workflows or project-owned native configuration.
- Keep `factory/external-files.json` separate from managed-file ownership.
  Hashes detect drift; they do not prove tool authenticity or publication.
- Keep canonical Trellis execution fail-closed until its prerequisites pass.
  Preserve legacy Trellis intent and `trellis_hex` until a complete,
  separately approved replacement and ownership handoff.
- Do not infer native lifecycles from an absent key, an Acme mode or a secret.
  Use the qualified native interfaces.
- Preserve the approved release revision, qualification, required signing
  and original-evidence rules. Missing primitives are blockers.
- Fix bundled sources first. Installed factory assets change only through
  a separate upgrade to a released Acme version.
- No live adoption, enablement changes, publication, credential provisioning,
  paid/hosted qualification or merge is authorized here.

## Review Focus

1. A successful native generation check with a mismatched workflow tool pin
   must not establish a valid Acme baseline. Cover in Task 3.
2. Newly introduced `.tool-versions` or `trellis.toml` must not silently
   change which configuration/toolchain the native generator uses. Cover in
   Task 3.
3. Unsafe paths, incompatible records and changes during validation must
   stop before metadata or managed outputs change. Cover in Tasks 3 and 4.
4. Migration must not leave two preparation/publishing workflows active or
   silently remove a required check. Cover in Task 5.
5. Same-revision artifacts, a registry checksum or existing tags must not
   substitute for qualified origin, original SBOM evidence and successful
   required finalization. Cover in Tasks 2 and 6.

---

## Pinned baseline and source contracts

| Component | Planning base |
| --- | --- |
| Acme default-branch specs | `f6fc313e0deb0595bb4505cfb3bba742aef41bc2` |
| Acme #381 | `cee3beeaec47d8a2e847b3bf186293da91c394f8`, open |
| Trellis PR | [tylerbutler/trellis#248](https://github.com/tylerbutler/trellis/pull/248), human-merged |
| Native qualification baseline | `757ab40be083347835562e8ec28bab058f4a8b70`, the #248 merge |
| Latest released Trellis observed | `v1.9.1`; it lacks these new interfaces |

Use the complete Trellis SHA above for offline qualification. The expected
`1.10.0` release is not a qualified release floor or an available production
dependency. A build's package version alone does not identify the native
implementation. If upstream moves, review the delta and refresh affected
evidence; do not silently substitute the new head.

The original reviewed source was
`50ae38f87ce36afd1d7c4f8f6e4bbda01faa2466`. The intervening changes include
mise-owned tool installation and recovery documentation. Refresh qualification
against the merged baseline; do not reuse old results as current evidence.

The relevant immutable upstream sources are:

- [Generator and extension wiring](https://github.com/tylerbutler/trellis/blob/757ab40be083347835562e8ec28bab058f4a8b70/src/commands/ci_generate.rs).
- [Release workflow](https://github.com/tylerbutler/trellis/blob/757ab40be083347835562e8ec28bab058f4a8b70/src/commands/ci_generate/release.yml).
- [Artifact inventory and overlay](https://github.com/tylerbutler/trellis/blob/757ab40be083347835562e8ec28bab058f4a8b70/src/commands/ci_artifact.rs).
- [Published-package handoff and finalization](https://github.com/tylerbutler/trellis/blob/757ab40be083347835562e8ec28bab058f4a8b70/src/commands/release_finalize.rs).
- [Extension, trust and recovery documentation](https://github.com/tylerbutler/trellis/blob/757ab40be083347835562e8ec28bab058f4a8b70/website/src/content/docs/docs/ci.mdx).

| Native interface | Meaning for Acme |
| --- | --- |
| `ci generate`, `ci generate --check` | Project runs generation; ordinary Acme sync runs only the qualified check before recording bytes |
| `ci.workflows`, `ci.base` | Native choices, not duplicate Acme settings |
| `ci.prepare_command` | Existing native pre-commit preparation; use a fixed Acme recorder connection, not a configurable factory hook |
| `ci.qualify.workflow` | Local reusable workflow with string input `ref`; optional artifact outputs `artifact_id`, `artifact_digest` |
| `ci.qualify.artifact_paths`, `ci pack/unpack` | Native revision/inventory/digest-checked file overlay; no Acme artifact unpacker |
| `ci.finalize.workflow` | Local reusable workflow with string inputs `ref`, `packages` and artifact outputs `artifact_id`, `artifact_digest` |
| `release handoff` | Packages with name/version/tag and, for Hex, a registry-reported tarball digest; not original-operation publication evidence |
| `release finalize` | Required per-package evidence and native tagging/finalization |
| `release status --github-release --json` | Native completion including configured finalization evidence; no Acme completion store |

Called workflows receive no inherited secrets. Their additional permissions
are limited to requested `id-token: write`, `attestations: write` and
`actions: read`. Publishing and tagging have separate credentials/jobs.

## Contract amendment decisions

These are the approved decisions to apply in Task 1's amendment, replacing
the earlier module-template and stricter native-integration assumptions.

1. Use the native combined release workflow. Keep preparation and publication
   as distinct responsibilities/jobs, not a requirement for separate files.
   Do not generate a second release coordinator. Thin Acme adapters or a
   necessary thin workflow driver are allowed.
2. Make the canonical `release` provider select the full native pipeline.
   Reject an enabled legacy `release_intent` alongside it rather than emitting
   a second preparation workflow. Preserve standalone legacy Trellis intent
   when canonical execution is not selected. Preparation-only generation
   remains unsupported at this native head.
3. Reduce the canonical factory table to Acme policy that is not native
   configuration: retain `sbom_package` as the optional strict pilot selector.
   Remove duplicate branch/qualification settings and execution overrides
   that the native generator does not expose. Give explicit migration errors;
   never translate them by editing native files.
4. Native configuration owns workflow selection, base branch and extension
   connections. The current generator fixes `release/pending`, secret names
   and runners. Existing custom values need an explicit migration or remain
   unsupported; do not pretend they can be passed through.
5. Record native generated outputs as external files. Keep the existing
   root-Gleam/root-mise preset boundary; do not add native manifest-adapter,
   subdirectory or `.tool-versions` support incidentally.
6. Use native workflow enablement, event handling and the documented
   preparation trust model. Do not require an activation flag, additional
   live-PR authorization layer or separate preparation-isolation protocol.
   Preserve selected evidence and signing requirements.
7. Require a qualified native `ci.qualify` connection for canonical execution.
   The project-owned reusable workflow must run Acme's read-only integration
   check at its `ref` before publication, alongside its own required CI and
   optional artifact production. Native configuration remains the only
   workflow-path setting. A PR-only check does not establish exact-merge
   validation.

## Blockers that must remain visible

| Boundary | Current-head limitation | Required disposition |
| --- | --- | --- |
| Native event handling | Native generation already publishes the exact merge of a same-repository release PR | Accepted baseline; no extra activation variable, live-PR reread or superseding-release prerequisite |
| Preparation credentials | The trusted base-branch hook shares the App-bearing job and authenticated Git checkout | Accepted native trust model; document it accurately without claiming secretless isolation |
| Original publication/SBOM evidence | `release handoff` rereads Hex metadata; it does not export the original `matched` report or original SBOM | Qualify a complete producer-to-finalizer contract; absent evidence blocks strict SBOM availability |
| Verification primitive | [tylerbutler/trellis#241](https://github.com/tylerbutler/trellis/issues/241) requests read-only package/SBOM verification | Qualify the actual interface; if missing, use a bounded upstream primitive rather than an Acme archive parser |
| Lockfile follow-up | No bounded App-authenticated post-publication lockfile-PR interface is supplied by these extensions | Preserve the baseline requirement and keep affected execution unavailable until qualified; do not place App secrets in `ci.finalize` |
| Hosted behavior | No reported run of generated workflows, including artifact downloads | Separate approved hosted qualification is required; offline tests are not hosted evidence |

Do not silently reduce the approved workspace/native baseline to unblock the
git-only adopter. Any narrower first release requires an explicit scope
amendment with its unsupported combinations and migration limits.

## File responsibilities

| Files | Responsibility |
| --- | --- |
| `docs/specs/0026-release-intent-module.md`, `0029-multi-target-release-execution.md`, `0032-trellis-release-execution.md` | Contract amendment, staged availability and ownership |
| `src/config/trellis.rs`, `src/config.rs`, `schema/factory.schema.json` | Minimal canonical configuration, legacy diagnostics and module conflicts |
| `src/release/trellis.rs` | Supported native input/connection inventory and static pin checks |
| `src/external/trellis.rs`, `src/external.rs` | Qualified native generation check and external input/output snapshots |
| `src/preparation.rs`, new `src/preparation/trellis.rs` | Fixed recorder dispatch and metadata-only Trellis preparation |
| `src/release.rs`, `src/release_intent.rs`, `src/render.rs`, `src/render/sync.rs` | Provider selection, legacy handoff and external-file preservation |
| `src/catalog.rs`, module manifests | Acme-owned integration assets only; never native generated workflows |
| `src/doctor/release.rs`, `src/doctor/release_intent.rs` | Static provider-specific checks and accurate assurance limits |
| `tests/trellis_release.rs`, `tests/release.rs`, `tests/release_preparation.rs`, `tests/release_intent.rs` | Provider behavior and regression coverage |
| `docs/adoption.md`, `.changes/unreleased/` | Supported migration/release documentation and user-facing fragments |

### Task 1: Amend the contract and task scopes

**Files:** The three specs above, `docs/adoption.md`, and this plan if review
changes a decision. No product code or workflow changes in this task.

**Interfaces:** Consumes the pinned source contracts and blocker table.
Produces an accepted, bounded amendment naming the exact spec base, #381
revision, proposed configuration, snapshot identity, migration and gates.

- [ ] Compare the current spec/PR heads with the pinned bases and record any
  intervening changes before presenting the amendment for approval.
- [ ] Replace the module-template/no-generator assumptions with the proposed
  decisions above. Preserve native merged-release-PR handling and exact
  release-revision checks; do not add manual publication authority.
- [ ] Remove the extra activation and live-authorization requirements and
  document the accepted native preparation trust model. Do not retain the
  superseded bundle/submit protocol as an implementation prerequisite.
- [ ] Propose revised scopes for #377, #378, #379 and #380. Keep #381 as the
  local-foundations PR, not the full publisher implementation. Split the fixed
  recorder into its own bounded task if it exceeds #379's approved scope.
  Check existing issues before creating any new task.
- [ ] Carry the approved native-first amendment into the bounded build scopes
  and handoff. Preserve prerequisites; do not seek another general architecture
  approval or infer new operational consent.
- [ ] Verify dispatch eligibility with `just check-build-approval` for each
  issue before assignment. Preserve blockers and existing assignments.

**Acceptance:** Every changed contract is identified; every remaining blocker
has a disposition; no current issue/PR claims qualification from this plan.
Commit only approved documentation with a Conventional Commit.

### Task 2: Qualify the exact native interfaces (#378, revised U)

**Files:** Create `docs/trellis-native-workflow-qualification.md` for the
evidence matrix. Do not copy upstream coordinator code or its test suite.

**Interfaces:** Consumes Trellis SHA `757ab40be083347835562e8ec28bab058f4a8b70`.
Produces source-addressed command/output evidence, supported input boundaries
and explicit gaps for Tasks 3-6. A package version is not source identity.

- [ ] Build an isolated, exact-SHA Trellis checkout and record the source
  revision plus actual `trellis --version`. Do not change the installed tool
  or target repositories.
- [ ] Run `cargo test --locked --test ci_generate --test ci_artifact --test release_finalize --test release_status`
  in that checkout. Record observed results, not just test names.
- [ ] Exercise actual generated script blocks and native commands with
  controlled transports/fixtures. Cover git-only, Hex and mixed/workspace
  generation, pre-commit failure, unchanged preparation, artifact mismatch,
  missing finalization evidence and partial finalization recovery.
- [ ] Add cases `same_sha_artifact_from_other_run` and
  `rerun_after_original_evidence_loss`. Record what native code actually
  enforces versus what depends on trusted producer workflow behavior.
  Native inventory currently binds revision/files, not workflow-run identity.
- [ ] Verify the declared input/output contracts of both reusable workflow
  types, action/artifact pin behavior and exact-version consistency. Run
  actionlint on real generated variants; report any `queue: max` tooling
  limitation explicitly rather than calling an ignored diagnostic a pass.
- [ ] Record that hosted credentials, job conditions, artifact download and
  OIDC behavior remain unverified until separately approved hosted runs.

**Acceptance:** The evidence matrix distinguishes native guarantees,
Acme-required guarantees and blockers. A partial matrix does not complete U.
Use `docs: qualify native Trellis workflow interfaces` only when the recorded
claims are accurate, including explicit failed/unavailable checks.

### Task 3: Revise local foundations (#377 / #381, revised A)

**Files:** Configuration/schema, `src/release/trellis.rs`,
`src/external/trellis.rs`, necessary dispatch in `src/external.rs`,
`tests/trellis_release.rs`, and the existing #381 changelog fragment.

**Interfaces:**

- Retain `capture(config: &TrellisReleaseConfig, read: impl FnMut(&str) ->
  Result<Option<Vec<u8>>, SyncError>) -> Result<Inputs, SyncError>`.
- Extend `Inputs` with `workflow_paths: BTreeSet<String>` in addition to
  `version` and `files`. Derive paths from the supported native
  `ci.workflows` values and a fixed two-path allowlist, never from the record.
- Reuse `ExternalToolRunner::run(root, executable, arguments)` and the existing
  `external::prepare`/`verify` dispatch. Do not change cargo-dist behavior.
- Keep canonical public execution unavailable through this task.

- [ ] Add failing Rust/schema cases using the existing `document` and
  `schema_accepts` helpers. Empty canonical settings and disabled
  `sbom_package = "demo"` are valid; removed canonical overrides get
  field-specific native/migration guidance. Legacy intent stays compatible
  when the new provider is not enabled.
- [ ] Add capture cases for native `ci.workflows`, selected
  `.github/workflows/trellis-pr.yml`/`trellis-release.yml`, and local
  qualification/finalization workflow inputs. Require `release` when the
  canonical provider is enabled. Do not copy the full Trellis schema.
- [ ] Bind absence of root `trellis.toml` and `.tool-versions`, rejecting
  their presence for this initial root-Gleam/root-mise contract. Preserve
  the four existing native inputs and add selected local workflow files to
  the validated input inventory. Keep native graph semantics in Trellis.
- [ ] Add external-provider cases
  `generator_success_does_not_allow_mismatched_workflow_pin`,
  `external_outputs_never_become_managed`,
  `failed_checker_does_not_record` and
  `changed_inputs_or_outputs_during_check_do_not_record`.
  Cover malformed/provider-incompatible records, CRLF and unsafe paths.
- [ ] Run `cargo test --locked --test trellis_release` and
  `cargo test --locked --lib trellis`; confirm the new cases fail before
  implementing their behavior.
- [ ] Implement the minimal schema/config delta and provider. Ordinary
  recording checks the actual pinned executable, runs only
  `trellis ci generate --check`, validates any present workflow
  `TRELLIS_VERSION` against the mise pin and full-SHA remote action references,
  then rereads captured bytes. The reviewed generator omits that duplicate
  variable when mise owns Trellis; do not require it to be present.
  It does not install tools or generate workflows.
- [ ] Use format 2 with fixed `validation_kind = "trellis-ci-generate-v1"`
  and the selected generated-output hashes. Retain the existing
  `module`, `tool`, `version`, `validation_kind`, `inputs` and `outputs`
  fields; the code-selected checker needs no record-defined command field.
  Reject the old input-only
  `acme-trellis-integration-v1` identity with migration guidance; do not
  reinterpret it or silently overwrite an incompatible baseline. Paths and
  checker commands come from code/native configuration, never record data.
- [ ] Keep `sync --check` and doctor tool-free and non-refreshing. Static
  capture/render/init must not run a native tool or create an unvalidated
  record. Preserve read/reread, staged replacement and record-last limits.
- [ ] Run the focused commands again, `just generate-schema`, and
  `env -u CARGO_TARGET_DIR mise exec cargo-dist@0.32.0 -- just check`.
  Confirm Rust/cargo-dist fixtures and legacy intent are unchanged.
- [ ] Update #381's existing fragment and handoff evidence; commit as
  `refactor(release): track native Trellis outputs`. Do not amend old commits.

**Acceptance:** Local foundations describe the actual native generator and
detect drift without owning its files; they do not supply execution.

### Task 4: Add the fixed metadata-only preparation recorder

**Files:** `src/preparation.rs`, new `src/preparation/trellis.rs`,
`tests/release_preparation.rs`, and the corresponding approved spec text.

**Interfaces:** Preserve public
`prepare_release(root: &Path, config_path: &Path, check: bool) ->
Result<(), SyncError>`. Dispatch canonical Trellis to
`preparation::trellis::prepare_release(root: &Path, config_path: &Path,
check: bool, tools: &impl ExternalToolRunner) -> Result<(), SyncError>`.
Keep Changie/cargo-dist dispatch and its behavior unchanged.

- [ ] Add failing cases `trellis_preparation_records_only_external_metadata`,
  `trellis_preparation_rejects_protected_drift`,
  `trellis_preparation_failure_preserves_baseline` and
  `trellis_preparation_is_repeatable_on_unchanged_pr`.
  Use a real local Git checkout and the existing fake-tool runner pattern.
- [ ] Run `cargo test --locked --test release_preparation`; confirm failures
  reflect missing Trellis support.
- [ ] Reuse trusted-HEAD/config/managed-file checks and Task 3's provider.
  Permit expected native release changes without reimplementing native
  planning; protect native CI/lifecycle configuration, tool pins, generated
  workflow bytes, the approved factory config and managed metadata.
  Write only `factory/external-files.json`, after successful validation.
- [ ] Qualify the fixed `ci.prepare_command` connection with actual native
  `release pr` preparation. Test failure before PR/branch update, unchanged
  preparation and non-default config paths. Establish pinned Acme
  provisioning before claiming the generated job can run the recorder.
- [ ] Apply Task 1's accepted credential boundary. Unsetting environment
  variables is not a sandbox and must not be reported as one.
- [ ] Run `cargo test --locked --test release_preparation --test release_intent`
  and `just check`; record results and commit as
  `feat(release): record Trellis preparation snapshots`.

**Acceptance:** The native release PR includes the validated snapshot in the
same commit, with no full sync, workflow rewrite or unrelated adoption.

### Task 5: Connect the provider and perform safe legacy handoff (#379)

**Files:** `src/release.rs`, `src/release_intent.rs`, `src/render.rs`,
`src/render/sync.rs`, `src/catalog.rs`, both module manifests, doctor modules,
and release/intent integration tests. Create
`modules/github-release-execution/assets/acme-trellis-check.yml.tmpl` for the
Acme integration check; no native release template belongs in that directory.

**Interfaces:** Consume Tasks 2-4 through existing render/sync/doctor and
`prepare-release` entry points. Native reusable-workflow contracts stay those
in the pinned baseline. Add no alternate publisher, completion store,
artifact unpacker or generic configurable hook.

- [ ] Add failing cases `native_pipeline_rejects_duplicate_intent`,
  `native_workflow_handoff_preserves_authored_files`,
  `edited_legacy_helper_blocks_handoff`,
  `disable_preserves_native_generated_files` and
  `required_context_handoff_is_not_implicit`.
  Add `trellis_integration_check_uses_trusted_tools_and_never_refreshes`;
  exercise its executable script with the existing fake-tool pattern,
  rather than adding a second interpreter of GitHub job policy.
- [ ] Run `cargo test --locked --test trellis_release --test release --test release_intent`.
- [ ] Select the native provider without emitting a duplicate preparation or
  publishing pipeline. The default Acme adapter is
  `.github/workflows/acme-release-check.yml`, preserving the `github-release-execution`
  owner. Support PR checks and `workflow_call` with a string `ref` input.
  Use contents-read permission, no secrets and trusted-base pinned tools to
  run `acme prepare-release --check` plus `trellis ci generate --check`
  against the proposed or approved-merge tree, respectively.
  Carry a non-default config path consistently. This workflow never records,
  prepares or publishes a release. Keep native generated paths out of
  `ModuleAsset` and managed ownership.
- [ ] If a necessary step cannot use the native hooks, keep any additional
  Acme-owned workflow a thin driver of native commands. Identify the concrete
  gap; do not replace native release decisions or patch generated YAML.
- [ ] Qualify the project-owned `ci.qualify.workflow` composition that calls
  this check with its exact `ref`, retains required project CI and returns
  any native artifact outputs. Validate the declared interface locally and
  distinguish that from evidence that the actual jobs use it. Do not invent
  another factory qualification-path field or claim static workflow reads
  prove runtime enforcement.
- [ ] Remove only unedited, genuinely owned obsolete Trellis assets during
  the approved migration. Do not retire shared Rust assets globally or
  delete authored publishers. Reject the duplicate legacy intent selection
  before any writes. Preserve the existing standalone legacy route.
- [ ] Require an explicit operational handoff for competing publishers,
  incomplete releases and required checks such as `Changelog` versus native
  `Trellis`. Do not change repository rulesets or activate workflows here.
- [ ] Add provider-specific static doctor checks for the external baseline,
  native connections, exact pins and required secret names. Use read-only
  APIs, retain `UNVERIFIED` limits and reject repair before GitHub access.
  Do not require or report an Acme-specific activation-variable gate.
- [ ] Use the accepted native event and preparation trust model. Do not
  depend on the withdrawn tylerbutler/trellis#250. If a substantive
  native/workspace/lockfile prerequisite is unresolved,
  preserve the fail-closed availability guard and report B as incomplete.
- [ ] Run the focused tests, actionlint for any Acme-authored workflow and
  `just check`. Add a user-facing fragment with `mise exec -- changie new`.
  Commit as `feat(release): integrate native Trellis workflows`.

**Acceptance:** One native pipeline, no duplicate writers, safe ownership
handoff and accurate doctor output. Do not mark B complete with missing
baseline behavior merely because git-only fixtures pass.

### Task 6: Qualify native/SBOM evidence and remaining baseline gaps

**Files:** The approved qualification record, native producer/finalizer
integration tests, and a thin Acme-owned reusable finalizer for the selected
SBOM/signing policy. No custom archive parser or copied coordinator.

**Interfaces:** `ci.qualify` supplies the exact approved revision and qualified
artifact outputs; `ci.finalize` accepts `ref`/`packages` and returns evidence
artifact outputs. Its configured permissions grant only what the selected
path needs. Native `release finalize/status` retain and check completion.

- [ ] Extend the acceptance matrix with
  `registry_digest_without_original_report_is_not_signing_evidence`,
  `missing_original_sbom_stops_recovery`,
  `failed_required_finalizer_prevents_completion`, and
  `wrong_run_or_target_proof_blocks_native_publication`.
  Exercise actual native/action interfaces with controlled transports, not
  a second implementation of job policy.
- [ ] Prove the producer-to-finalizer mapping for original SBOM bytes,
  approved SHA, archive digest, run identity and required native targets.
  A successful job or `artifact_paths` wildcard is not complete target proof.
- [ ] Require independent published-package/embedded-SBOM verification,
  correct attestation subject/predicate/source/signer bindings and an
  isolated signer with no product checkout or publication/App credentials.
  Keep the pilot single-root Hex scope and bounded retry rules.
- [ ] Distinguish retained failed-job recovery from rebuilding/re-signing on
  a full rerun. The native registry-derived handoff does not relax Acme's
  original-operation evidence requirement. Missing primitives remain blocked
  or require their own approved contract/upstream work.
- [ ] Qualify partial workspace/native publication and failed lockfile-PR
  recovery without repeating package writes. Do not repurpose the secretless,
  permission-limited finalizer as an App-authenticated lockfile writer.
- [ ] Record exact command results and unresolved gaps. Do not claim hosted
  signing or artifact issuance from offline evidence. Commit qualification
  evidence separately from any separately authorized implementation.

**Acceptance:** The selected guarantees are demonstrated end-to-end.
Generic evidence files or a `trellis-finalization.json` asset are not proof
that an Acme-specific SBOM verification policy ran correctly.

### Task 7: Qualify a released onboarding path (#380)

**Files:** `docs/adoption.md`, complete example configuration and the
qualification record. No Spillway or Trellis consumer changes.

**Interfaces:** Consume human-merged implementation, the actual supporting
Acme release and a Trellis release containing the qualified interfaces.
Neither current PR head is a production version pin.

- [ ] Review the released Trellis tag against the pinned source baseline and
  refresh affected qualification. Record minimum supported released versions
  from evidence, not the anticipated `1.10.0` number.
- [ ] Demonstrate a complete git-only project with authored CI, native
  lifecycles and no Hex credentials. Run render/init/sync/check/doctor,
  repeat-sync and conflict/migration cases with the released tools.
- [ ] Document project-run `trellis ci generate`, review, then ordinary Acme
  sync; verification never generates or refreshes. Include the fixed
  preparation connection, credential trust boundary, module migration,
  required-check handoff and normal native workflow enablement. Do not add a
  separate Acme activation switch.
- [ ] Run the applicable focused tests and `just check` for any code or
  fixture changes. Link exact evidence and distinguish offline qualification
  from separately approved hosted or live acceptance.
- [ ] Keep #375 open until its released acceptance scenarios actually pass.
  Record any explicit scope amendment rather than claiming unsupported
  workspace, lockfile or SBOM paths were qualified.

**Acceptance:** A released, reproducible onboarding route with thin integration
glue, no duplicate release engine and no unapproved target changes.

## Execution and handoff

Execute one bounded issue/PR at a time after the corresponding authorization
and prerequisites. Task 1 and U establish what later implementation may
claim; they do not authorize bypassing native contract or operational gates.
The development-order amendment permits removing #379's development block.
Preserve #380's release/onboarding block until its prerequisites are met.

For code tasks, use focused RED/GREEN checks before the normal complete
`just check`. Use worktree-local Cargo output for full checks because Python
tests locate the checkout's `target/debug/acme`. A fresh review evaluates each
PR's approved scope and current evidence; no review result approves a merge.

The approved boundary is recorded here; the governing spec amendments,
implementation, qualification and issue-scope updates remain tracked work.
This plan does not change installed assets or remote workflow settings.
