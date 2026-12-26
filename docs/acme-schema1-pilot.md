# Acme schema-1 onboarding pilot

## Decisions before adoption

This local rehearsal does **not** qualify an installed-factory upgrade.
The migrated checkout passes compilation, deterministic rendering, sync and
read-only doctor, but its `just check` stops at the installed-release preflight.
`scripts/check-installed-factory.py` still reads schema-0 `target_version`;
the migrated config supplies schema-1 `version`.
[The separately approved fix PR #359](https://github.com/tylerbutler/acme/pull/359)
makes this project-owned reader schema-aware without changing installed assets.
It does not qualify the later released-version upgrade. Do not skip the preflight.

In the follow-up, the owner chose to keep the deliberate v1 graph unchanged.
The v1 built-in Spec manifest has no dependencies. Keeping Intake enabled
does not preserve the old config's ordering requirement. No compatibility
override exists. This choice accepts the removed Spec dependency on
`triaged-issue`; it does not approve adoption. Identical workflow bytes alone
would not settle this contract change.

A supporting release is still required. At the rehearsal, v0.12.0 was the
latest published release and [#355](https://github.com/tylerbutler/acme/pull/355)
proposed v0.13.0. The current-source binary also reports `acme 0.12.0`, but it
is **not** the released v0.12.0 binary. Never use that tag with the v1 config.

## Scope and identities

The owner approved an Acme-only disposable migration rehearsal on December 25,
2026, tracked in [#356](https://github.com/tylerbutler/acme/issues/356).
It follows the [manual migration guide](adoption.md#proposed-migration-from-schema-0-to-1)
and [spec 0035](specs/0035-factory-config-v1.md). The spec's opening
schema-0/current-reader status is historical after implementation merged in
[#354](https://github.com/tylerbutler/acme/pull/354); its adoption boundary remains.

| Input | Identity |
| --- | --- |
| Latest `main` used for the source build and disposable target | `be429aab5d12d070e6f12d367d8491e7d6a81996` |
| Released baseline source, tag `v0.12.0` | `8b7641857a4f42713bf954ab53d86d403698f179` |
| Source-built debug binary SHA-256 | `74d0df20acc8bc5311fd988dae7e737b3d8d1f8fb3b0d37a4d7a1ebaee3704b1` |
| Released-source debug binary SHA-256 | `b7b7f89c79375a569629f835ed88a5422621232df20b78cceba04d3e97b9f19a` |
| Rust toolchain | `1.88` |
| Compiler | gh-aw `v1.4.8` |
| Native validator | actionlint `1.7.12` |
| External generator | cargo-dist `0.34.0` |

Binary hashes identify these local builds, not reproducible-build attestations.
Both binaries were built with `cargo build --locked --bin acme`.
The shared gh extension reported v0.93.5; compilation rejected it.
A session-local gh-aw executable was downloaded from the upstream v1.4.8
`linux-amd64` release asset and checked against its published SHA-256:
`706ecc3eb412d19e0fa4059c87bf8e18c945e61d1e599792697e76886a567826`.
The shared extension was not upgraded.

## Acceptance evidence

Commands below use `OLD` for the released-source binary, `NEW` for the
current-source binary, `OLD_REVIEW` and `NEW_REVIEW` for separate review
directories, and `OLD_PREVIEW`, `PREVIEW_A`, `PREVIEW_B` for fresh destinations.
Run each command from the checkout named in the scope column.

| Scenario / scope | Command or observation | Result and limit |
| --- | --- | --- |
| Build / source checkout | `cargo build --locked --bin acme` | Passed at the recorded `main` revision. |
| Old baseline / unchanged `main` checkout | `"$OLD" compile --output "$OLD_REVIEW"`; `"$OLD" sync --check --compiled-inputs "$OLD_REVIEW"` | Passed with fresh v0 inputs; `Sync is clean.` |
| Version boundary / unchanged `main` checkout | `"$NEW" sync --check` | Expected exit 1: schema 0 is unsupported; diagnostic points to manual migration. No checkout changes. |
| Migration / disposable target | Compare the original document with the complete v1 document below and the selected manifests | Module selections, activation flags, names, models, limits and risk policy preserved. Spec's triage dependency is not preserved; the owner subsequently chose the v1 graph unchanged. Merge's explicit `ci`/`ruleset` requirements replace the prior implicit ruleset requirement. |
| Fresh review / disposable target | `"$NEW" compile --output "$NEW_REVIEW"` with session-local gh-aw first on `PATH` | Passed with five reviewed outputs: two workflow sources, two locks and the build-approval helper. Never reused the v0 review record. |
| Preview / unchanged baseline and disposable target, respectively | `"$OLD" render --compiled-inputs "$OLD_REVIEW" --output "$OLD_PREVIEW"`; `"$NEW" render --compiled-inputs "$NEW_REVIEW" --output "$PREVIEW_A"`; repeat to `"$PREVIEW_B"` | Passed; each inventory has 21 files. `diff -r "$PREVIEW_A" "$PREVIEW_B"` returned 0. |
| Upgrade diff / previews | `diff -rq "$OLD_PREVIEW" "$PREVIEW_A"` and review both helper diffs | Expected exit 1: only `.github/acme/prepare-release.py` and `.github/acme/release.py` differ. All workflow sources, locks, CI, labels, issue forms and ruleset outputs match. |
| Read-only drift / disposable target before sync | `"$NEW" sync --check --compiled-inputs "$NEW_REVIEW"` | Expected exit 1; reports those two helpers and `factory/managed-files.json`. Checkout diff SHA-256 stayed `36c400d30f2a7c4460f69bfc5c6dc34894c4c19f92501788424c7a1eabbbdf7a` before/after; only the manually edited config was dirty. |
| Apply and repeat / disposable target only | `mise exec cargo-dist@0.34.0 -- "$NEW" sync --compiled-inputs "$NEW_REVIEW"`; `"$NEW" sync --check --compiled-inputs "$NEW_REVIEW"`; repeat both | Passed; both checks report `Sync is clean.` Repeat-sync checkout diff SHA-256 stayed `dedeea1d215946c3ba92964310d257bb2a23e3f60c2fab4ca647a4f65621aa13`. |
| Ownership / disposable target after sync | Compare every recorded SHA-256 with its file bytes | All 21 owned-file hashes match. Only the two helper hashes changed; no hand-edited locks or records. |
| Native preservation / disposable target | Compare SHA-256 before and after sync | `Cargo.toml`, `Cargo.lock`, `rust-toolchain.toml`, `mise.toml`, `dist-workspace.toml`, `.github/workflows/release.yml` and `factory/external-files.json` stayed byte-identical. Sync ran the pinned external generator's check, not regeneration or publication. |
| Remote observations / disposable target | `"$NEW" doctor --compiled-inputs "$NEW_REVIEW"` | Exit 0: 113 PASS checks, no FAIL checks, seven UNVERIFIED notices. Read-only metadata confirms current flags, workflow states, required checks, secret names and empty ruleset bypass actors; not token scope or execution. |
| Actual upgraded-project checks / disposable target | `just check` | **Failed** at `check-installed-factory`: `missing or invalid Acme pin or Rust channel`. Remaining recipes did not run in this checkout. No bypass or code fix attempted. |
| Documentation PR / unchanged installed factory | `just check` | Passed. Python suite: 246 tests, three skipped. Skipped/runtime and ignored live/compiler tests are not proof of hosted execution; explicit fresh compilation above is separate evidence. |

The disposable target's final diff contains exactly four paths: the migrated
config, the two release helpers, and the ownership record. The helper changes
read schema 1, the renamed Acme version pin and nested `cargo_dist` settings.
There are no inventory additions or removals.

The migrated document SHA-256 is
`25c23ac3aa0d8d710717a93d90664e669039c1377803d21d4df8d910a43d96b0`.
Its new `compiled-workflows.json` SHA-256 is
`c5d800df2199b6ce626cfe809c31ef0889cd8c806ea95648e83d35f38f9e2d6a`;
the record binds normalized config SHA-256
`198a1ddddf4c7a8108ed3c05783a1af7fc6e057543feabd6d55a36eefda23385`.
These records detect drift, not compiler authenticity.

No installed managed assets are changed by this documentation PR. No settings
were provisioned, workflow gates changed, jobs dispatched, inference started
or release published by the rehearsal. Doctor's seven notices leave release
assurance, generation, runtime activation policy, authored release-intent
semantics, comment delivery, execution and competing writers unverified.
Sync's generator check does not establish a non-publishing release plan,
hosted release preparation or publication. No owner-time comparison was made.

## Complete disposable v1 configuration

This is the exact rehearsal document, not an approved installed config.
For a later adoption, use the supporting released version and recompile,
render, review and check again. Do not copy this `0.12.0` pin into production.

```toml
# Approved acme settings in the shared factory document.
[acme]
schema_version = 1
repository = "tylerbutler/acme"
profile = "cli"
languages = ["rust"]
autonomy = "L3"
solo = true

[acme.github.issue_forms]
blank_issues_enabled = false

[acme.toolchain.acme]
bootstrap = false
version = "0.12.0"

[acme.budget]
enforce_monthly = false
enforce_ai_credits = true
max_ai_credits_per_run = 5000
reason = "Owner approved 5000 AI credits per main agent run; monthly and daily budgets remain off."

[acme.modules.issue_forms]
enabled = true

[acme.modules.intake]
enabled = true
staged = false
workflow_enabled = true
roles = ["admin"]

[acme.modules.intake.engine]
provider = "copilot"
inference_token_secret = "GH_PAT"

[acme.modules.spec]
enabled = true

[acme.modules.build_cloud]
enabled = true
staged = false
workflow_enabled = true
assignment_enabled = true
assignment_token_secret = "GH_PAT"
token_configured = true
token_verified = true
max_repositories = 1
max_pull_requests = 1
target_minutes = 59

[acme.modules.build_cloud.engine]
provider = "copilot"
builder_model = "gpt-6.1-sol"
inference_token_secret = "GH_PAT"

[acme.modules.ci]
enabled = true
implementation = "rust"
required_checks = ["CI"]
commands = [
  "cargo fmt --all -- --check",
  "cargo clippy --locked --all-targets --all-features -- -D warnings",
  "cargo test --locked --all-features",
  "cargo run --quiet --locked --bin generate-schema -- --check",
  "python3 scripts/check-configs-sync.py",
  "python3 -m unittest discover -s tests -p 'test_*.py'",
]
step_names = [
  "Check formatting",
  "Clippy",
  "Rust tests",
  "Factory schema freshness",
  "Commit-config consistency",
  "Bootstrap tool tests",
]

[acme.modules.merge]
enabled = true
required_approvals = 0
require_extra_approval_for_unattributed_changes = false
auto_merge = false

[acme.modules.review]
enabled = false

[acme.modules.review.engine]
provider = "copilot"
model_policy = "different-from-builder"

[acme.modules.holdout]
enabled = false

[acme.modules.build_local]
enabled = false

[acme.modules.release_intent]
enabled = true
implementation = "changie"

[acme.modules.release_intent.changie]
version_files = ["Cargo.toml:package.version"]
update_cargo_lock = true
pr_title_template = "chore: release acme {version}"

[acme.modules.release]
enabled = true
implementation = "cargo_dist"

[acme.modules.release.cargo_dist]
automatic_handoff_enabled = true
release_label = "release"

[acme.modules.ops]
enabled = false

[acme.risk]
default = "human-merge"
auto_merge = []
human_merge = [
  "schema/**",
  "modules/**",
  "src/render/**",
  "src/render.rs",
  ".github/**",
  "factory/**",
  "scripts/**",
]
never_agent = [
  "**/.env",
  "**/.env.*",
  "secrets/**",
  "credentials/**",
  "scenarios/private/**",
]
path_gate_enforced = false

[acme.bootstrap]
milestone = "M0"
golden_source = "hand-built"
live_loop_verified = true
deferred = [
  "CLI schema and module manifest types",
  "doctor and enforced path policy",
  "render and sync",
  "first release-tag pin",
  "second template repository",
]
```
