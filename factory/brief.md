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

Use L3 autonomy. A human approves the config, adds `ready-for-agent`, reviews
changes and merges. The schema, modules and renderer always need human merge.
Secrets and private holdout scenarios must never be changed or exposed by agents.

Use a 5000-AI-credit cap per main agent run. Do not configure monthly or daily
budgets at this stage. The owner approved leaving Intake and Build-cloud enabled
with live safe outputs and both variable gates on. Qualifying events can use
paid inference. Only the owner can approve a build. Agents may assign approved
work under [Build routes](../AGENTS.md#build-routes); human merge is still required.

The M0 scope deferred the CLI, a second template, holdout, local builds,
automated review, release and ops. Its sequence was schema, doctor, then a
renderer that reproduces the hand-built factory with zero diff.

## Current delivery direction

Follow the [project-readiness sequence](../docs/specs/0001-bootstrap.md#project-readiness-sequence):
complete the bounded Rust-library slices (#116 then #117), onboard
tiny-update-check with its authored CI/toolchain intact, scope existing-CLI
compatibility separately, and then onboard trellis. Collect evidence from useful
routine changes rather than treating more installed modules as success.
Each implementation, release and target operation retains its own approval.

Continue the [manual PR review pilot](../docs/specs/0017-pr-review-handoff.md).
The builder uses the approved issue's acceptance scenarios to plan checks,
then shows the owner what those checks established and what remains unknown.
Use ordinary approved work and the existing acceptance record to find out
whether this saves owner review time without hiding missed criteria.

Maintain the installed CLI and approved workflows. The
[library contract](../docs/specs/0014-rust-library-preset.md) merged in #161;
#116 is active within its approved scope and #117 still needs #116 merged and
separate approval. Keep other presets and automatic dispatch paused.
M6 review/holdout stays deferred; M7 workers, automated provenance and ops are
independent optional tracks. Their whole milestones do not block core
onboarding. The pilot is human review, not activation of the automated stage.
