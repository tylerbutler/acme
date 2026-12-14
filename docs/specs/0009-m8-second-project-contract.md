# M8: second-project acceptance

**Status: revised draft acceptance plan; no target changes or execution approved.**

## Goal and basis

Qualify core factory onboarding and portability on
[tylerbutler/tiny-update-check](https://github.com/tylerbutler/tiny-update-check),
an existing Rust library whose authored CI and toolchain must stay intact.
Keep fresh-template onboarding as a distinct route. Follow the
[merged roadmap](https://github.com/tylerbutler/acme/blob/main/docs/specs/0001-bootstrap.md#factory-value-and-portability)
and [factory boundaries](https://github.com/tylerbutler/acme/blob/main/docs/adr/0001-factory-boundaries.md).
Portability evidence does not establish reduced owner effort on acme itself.
The value/portability clarification merged in
[#112](https://github.com/tylerbutler/acme/pull/112); it is not pending.

Separate core onboarding from optional full review/holdout/provenance
qualification. Completing all of M6 or M7 is not a prerequisite for the core
journey. Deferred workers and ops must not delay it.

## Selected target and core prerequisites

The owner selected the existing-library route and preservation of authored CI,
with acme managing only the selected factory assets. Use the merged
[Rust-library contract](https://github.com/tylerbutler/acme/blob/main/docs/specs/0014-rust-library-preset.md)
and its [design revision #161](https://github.com/tylerbutler/acme/pull/161).
That design does not itself supply released runtime support.

Core execution waits for library selection/preflight
[#116](https://github.com/tylerbutler/acme/issues/116) and public command
integration [#117](https://github.com/tylerbutler/acme/issues/117) to merge with
their separate sequential approvals. Then publish and install a matching
supporting release under separate approval. Use a real concrete acme pin,
not HEAD, an unreleased checkout, a hidden patch or bootstrap mode.
The existing v0.6.0 tag and
[merged acme adoption #160](https://github.com/tylerbutler/acme/pull/160) do not
prove that a supporting library release exists.

Preserve the target's edition 2024 package, Rust 1.89 authored toolchain,
package MSRV 1.87, `src/lib.rs`, committed lockfile, examples/benches and
bounded Cargo config. The library contract defines validation limits; this
plan does not authorize edits to make unsupported inputs fit.

The [M4 installation contract](https://github.com/tylerbutler/acme/blob/main/docs/specs/0005-m4-init-template-contract.md)
and [M5 module contract](https://github.com/tylerbutler/acme/blob/main/docs/specs/0006-m5-agent-modules-contract.md)
remain the shared baseline. M4 is closed with recorded sample exceptions.
[M5 is accepted](https://github.com/tylerbutler/acme/issues/33), including the
[waived staged/live tests](https://github.com/tylerbutler/acme/issues/95);
do not describe that waiver as passing evidence on this target.

## Two starting routes

| Route | Starting point | Required distinction |
| --- | --- | --- |
| Existing repository: selected next target | Read the library's existing brief, project inputs, workflows and settings; author only missing approved factory inputs | Do not create a repository, copy a template over it, replace its CI/toolchain or claim CI ownership from matching file names |
| Fresh template: separate supported route | Use the published pinned template and authored inputs for a supported preset, initially Rust CLI | Record template version and any separately approved repository creation; do not describe the existing library as this route |

Both routes require approved config and reviewed generated output. Selecting
one does not prove the other. Keep the M4 under-30-minute init target attached
to its template/sample scope; do not invent that timing result for this target.

## Core acceptance journey

1. **Inspect and approve:** record the target revision, installed supporting
   binary, source prerequisites, current workflows and relevant repository
   settings. Interview only unresolved choices. A human approves the brief,
   config, path risks, selected modules, required-check names and cost limits.
   Record credentials by name only. No secret values enter public evidence.
2. **Select existing CI:** set `modules.ci.management = "existing"` with empty
   commands/step-name lists and exact approved status contexts. Confirm names
   from repository evidence, not concatenated workflow/job display names.
   Review the exact factory inventory. Do not generate or adopt CI workflows
   or setup actions, even if authored files use generated-mode paths.
3. **Generate and review:** use root-aware preflight and init to prepare one
   local change set; use sync for an already configured project. Review config
   bytes, inventory and ownership records. Preserve source, tests, workflows,
   toolchain, Cargo config and other authored files. Required checks for the
   onboarding PR must pass before human merge; record actual run/head evidence.
   Do not hand-fix rendered output or infer success from a test's existence.
4. **Verify settings and evidence limits:** run read-only doctor against the
   selected assets and supported repository settings, including exact required
   contexts. Authored CI semantics, feature/MSRV coverage and executed results
   need owner-reviewed workflow/run evidence; doctor does not certify them.
   Record any drift or unavailable evidence. Provisioning or repairs need
   separate approval and cannot follow implicitly from init or a clean report.
5. **Prove lifecycle:** repeat sync and `sync --check`; both must be clean with
   no metadata drift or authored-file changes. Exercise an approved supported
   config change and an explicit version-pin upgrade with matching binaries.
   Use controlled versioned fixtures if a second supporting release is not
   available; do not invent a published release or claim a real target upgrade.
   Review exact changed inventory and repeat-check results. Controlled fixtures
   may also demonstrate modified-owned-file and conflicting-unowned-file
   rejection without risking the target. Label fixture evidence separately
   from real target evidence, and preserve CI ownership-handoff rules.
6. **Record the boundary:** show which core claims passed and which remain
   unknown. If an engine fix is needed, fix it upstream, publish an approved
   supporting release and repeat the affected checks; do not add hidden local
   patches or undocumented setup commands. Incomplete upgrade/conflict evidence
   limits lifecycle qualification, not permission to skip it.

This journey qualifies configuration, ownership and portability. It does not
claim an activated agent loop, independent review, private holdout or automated
release attestation.

## Optional operational and full qualification

Only a separate owner-approved scope may select additional qualifications:

- **M5 agent loop:** if selected, preserve explicit compilation and reviewed
  source/lock/helper inputs. Record separately approved staged/live evidence
  for Intake, owner-approved assignment, a draft build PR, required gates and
  human merge. Selecting factory assets or merging config does not activate
  workflows or authorize paid tests.
- **Independent review/private holdout:** wait for accepted implementation and
  rollout of the [deferred M6 proposal](https://github.com/tylerbutler/acme/pull/36).
  Bind authenticated results to exact heads, prove model independence and
  preserve scenario/credential isolation. Unknown evidence blocks this claim.
- **Automated release provenance:** first select and accept bounded scope under
  the [deferred M7 proposal](https://github.com/tylerbutler/acme/pull/40), then
  verify the implemented artifact/source/attestation contract. Existing manual
  build/tag/hash evidence does not prove that future full contract.

Full review/holdout/provenance qualification needs evidence for all three
capabilities. A narrower selection qualifies only its named capabilities.
Do not label core success as full qualification, or an unselected/unavailable
gate as passed. Local workers and ops are independent optional tracks, not
prerequisites for core or for the other advanced claims.

## Evidence and closure

Keep a versioned, non-sensitive record of target/config/CLI versions, template
version only where used, reviewed inventory and hashes, PR/run links, actual
check names, settings observations, timings and unresolved gaps. Use exact-head
evidence; distinguish static validation, fixture results and actual target
execution. Separate owner effort from elapsed time and external waits.
Public evidence excludes secrets, private cases and scenario-bearing artifacts.

Close a bounded core acceptance task only for the scope its evidence proves.
Keep missing lifecycle or optional qualification explicit. This tracker does
not require completing the whole M6/M7 umbrella, and core completion does not
close those deferred tracks. No new implementation issues or split PRs are
created just to populate this plan.

## Non-goals and approval

No target changes or execution in this documentation revision. No repository
or secret creation, paid tests, module/workflow activation, dispatch changes,
publication, product features, automatic merge or generated-file hand patches.
Keep the milestone tracker blocked, unassigned and without `ready-for-agent`.
Later execution needs bounded scope and separate owner approval; this proposal
and selection of a repository grant no operational permission.
