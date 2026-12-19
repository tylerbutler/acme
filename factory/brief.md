# Project brief

Acme is a software factory for GitHub repositories. Help maintainers compose
the factory capabilities they need while preserving useful project tooling
and human responsibilities. The Rust CLI configures supported assets; broader
composition remains a [proposed architecture decision](../docs/adr/0002-modular-factory-composition.md),
not current runtime support.

The binary reads approved TOML and performs deterministic work. It never calls
an LLM. An agent skill conducts the interview and drafts config. Durable assets
are specs, tests, scenarios, skills and the agent map; agent engines are replaceable.

The first project is `tylerbutler/acme`, a public CLI repository. Bootstrap the
minimum loop by hand: issue forms, labels, CI, ruleset, staged intake and
owner-authorized cloud assignment. Use Copilot for all agent stages. The later
review stage must use a different model from the builder.

Use L3 autonomy. A human approves the config and authorizes bounded builds
through an implementation-ready spec merge or the existing owner routes.
Direct owner approval may cover a concrete existing-spec amendment and its
bounded implementation in one PR under the
[amendment exception](../AGENTS.md#approved-amendments-to-existing-specs).
Agents may assign spec-authorized tasks after verifying prerequisites, without
a second approval. PR merge-metadata and prerequisite verification runs at
[dispatch time](../AGENTS.md#dispatch-time-verification); for an assigned issue
dispatched through Build-cloud or owner direct assignment, the builder verifies
only locally inspectable checkout and visible issue/PR context under
[builder-time checks](../AGENTS.md#builder-time-checks). A human reviews
changes and merges. The schema, modules and renderer always need human merge.
Secrets and private holdout scenarios must never be changed or exposed by agents.

Use a 5000-AI-credit cap per main agent run. Do not configure monthly or daily
budgets at this stage. The owner approved leaving Intake and Build-cloud enabled
with live safe outputs and both variable gates on. Qualifying events can use
paid inference. Build-cloud still requires an owner-applied ready label;
spec-authorized agent assignment uses an available direct route instead.
Follow [build authorization](../AGENTS.md#build-authorization). Research/design-only
documents and roadmaps must state that they do not authorize implementation.
Historical documentation merges do not gain retroactive build authorization.

The M0 scope deferred the CLI, a second template, holdout, local builds,
automated review, release and ops. Its sequence was schema, doctor, then a
renderer that reproduces the hand-built factory with zero diff.

## Current delivery direction

Follow the [project-readiness sequence](../docs/specs/0001-bootstrap.md#project-readiness-sequence):
complete the bounded Rust-library slices (#116 then #117), onboard
tiny-update-check with its authored CI/toolchain intact, scope existing-CLI
compatibility separately, and then onboard trellis. Collect evidence from useful
routine changes rather than treating more installed modules as success.
Bounded implementation follows the spec-merge authorization policy.
Release publication, credential provisioning, target operations and automation
activation retain their separate owner approvals.

Continue the [manual PR review pilot](../docs/specs/0017-pr-review-handoff.md).
The builder uses the approved issue's acceptance scenarios to plan checks,
then shows the owner what those checks established and what remains unknown.
Use ordinary approved work and the existing acceptance record to find out
whether this saves owner review time without hiding missed criteria.

Maintain the installed CLI and approved workflows. The
[library contract](../docs/specs/0014-rust-library-preset.md) merged in #161;
#116/#117 retain their bounded scope and recorded prerequisites and approvals.
This policy change starts no pending task. Keep other presets and automatic
dispatch paused.
M6 private holdout stays deferred. The proposed
[comment-only review modules](../docs/specs/0006-m5-agent-modules-contract.md#proposed-optional-comment-only-review-modules)
is separate from M6 and is not activated. M7 workers, automated provenance and
ops are independent optional tracks. Their whole milestones do not block core
onboarding. The pilot is human review, not activation of the automated stage.
