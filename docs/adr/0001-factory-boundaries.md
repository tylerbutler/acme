# ADR 0001: deterministic engine, replaceable agents

Status: accepted for bootstrap.

The bootstrap decisions and status below are historical. The current
[build authorization policy](../../AGENTS.md#build-authorization) requires
owner authorization for each bounded build. A spec merge settles the design.
[Spec 0031](../specs/0031-intake-validated-bug-assignment.md) proposes
standing authorization for a separate job in opted-in projects. It does
not change the installed routes or give the Intake agent write access.
Full PR merge-metadata and prerequisite verification runs at
[dispatch time](../../AGENTS.md#dispatch-time-verification); for an assigned
issue dispatched through Build-cloud or owner direct assignment, the builder
relies on locally verifiable checkout and visible issue/PR context under
[builder-time checks](../../AGENTS.md#builder-time-checks).
Its [direct-owner amendment exception](../../AGENTS.md#approved-amendments-to-existing-specs)
also permits an explicitly approved existing-spec amendment and bounded
implementation in one PR, without a prior spec-only merge. Scope review remains
an agent and human obligation, not a new workflow gate. The owner-label workflow
below remains installed. Historical documentation merges do not gain retroactive
authorization.
[Proposed ADR 0002](0002-modular-factory-composition.md) extends composition
direction without replacing the deterministic-engine, approval or safe-ownership
boundaries. It supplies no runtime support or implementation approval.

## Decision

Use a Rust binary for deterministic configuration and rendering. It never calls
an LLM. Agent skills draft config and specs; a human approves them before the
binary writes project files.

`factory/factory.toml` is the desired source of truth. During M0 it is a draft
and fixture, not a parsed contract. Hand-built workflows, labels, ruleset and
agent instructions define the output the later renderer must reproduce.
Modules must own their outputs so removing one cannot delete unrelated files.

Use issues and labels as shared state. One system owns each responsibility.
Use Copilot for all stages by owner decision. The later reviewer must use a
different model from the builder. Review is not enabled in M0.

Use L3 and human merge for all paths. Keep schema, modules and the renderer
under human merge even if later profiles allow lower-risk auto-merge.
Solo mode needs zero required approvals because an owner cannot approve a
requested agent PR. Require CI and resolved threads instead.

Keep agent jobs read-only and route writes through safe outputs. Both workflows
started with staged outputs. After the staged tests passed, the owner approved
leaving Intake and Build-cloud enabled with live safe outputs. The repository
variables remain kill switches. Only the owner can approve a build with the
ready label; all merges remain human-controlled.
Amendment: the owner may also assign Copilot directly. That route skips the
Build-cloud workflow and its gates; it is still owner approval of one build.
The owner initially declined budget caps, then approved 5000 AI credits per
main agent run after the pinned firewall rejected the negative no-cap value.
Monthly and daily budgets remain off. Staged runs still use AI credits.

Holdout scenarios will live in a separate private repository. No holdout repo
or token is provisioned in M0. Release, ops and local orchestration are also off.
The first tagged CLI release will be built by hand; later projects pin a release,
not HEAD. No usable stage0 release exists yet.

## Consequences

The factory can host work on its own CLI before that CLI exists. Adoption needs
an exact renderer golden check, a passing doctor check and zero-diff sync.
The draft schema and manual provisioning tool may change at M1 and M2.
Path restrictions, model separation and cloud runtime limits remain explicit
unimplemented gates; documentation must not present them as enforced.
