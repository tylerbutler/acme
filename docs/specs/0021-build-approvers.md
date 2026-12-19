# Build approvers: build approval by more than one maintainer

**Status: owner-selected design decisions; merged through
[#171](https://github.com/tylerbutler/acme/pull/171). No implementation
or rollout approval.**

## Goal and basis

Let a repository name the people who may approve a build. Today Build-cloud
accepts the ready label only from the account that owns the repository.
A second maintainer cannot approve a build. An organization-owned repository
can never pass the check, because `github.repository_owner` is then the
organization login.

Operation with one maintainer is the current practice. It is not an intended
product boundary. [ADR 0001](../adr/0001-factory-boundaries.md) requires a
human build approval and a human merge. This spec changes who can give the
build approval. It does not change whether a human gives it.

These items lock the factory to one maintainer or record that assumption:

| Location | Current behavior | Effect |
| --- | --- | --- |
| Build-cloud `if:` in [`build-cloud.md`](../../modules/build-cloud/assets/build-cloud.md) | `github.actor` and `github.triggering_actor` must equal `github.repository_owner` | One login can start a build; no login can on an organization-owned repository |
| Build-cloud `on.roles` | Fixed `[admin]` | A maintainer must be an admin to approve |
| [Spec 0006](0006-m5-agent-modules-contract.md) contract and scenario 2 | Requires owner and triggering-owner checks and a non-owner rejection fixture | The lock is a spec requirement |
| ADR 0001, `AGENTS.md`, `factory/brief.md`, `docs/bootstrap.md`, Intake prompt, `ready-for-agent` label description | Only the owner approves a build | The text assumes one person |
| `solo` config field | Required and parsed; no code reads it | Records a team size that no behavior uses |
| `gate = "owner-ready-for-agent"` | The gate value names the owner | The value assumes one person |
| `src/coordinator_event.rs`, `src/github_state.rs`, `src/claim_store.rs`, [spec 0011](0011-github-claim-store.md) | Owner-only actor checks and a `"User"` owner type | Paused dispatch code; not used |

The ruleset is not a lock. The merge module's `required_approvals` field is
already configurable. Render supports values above zero, and doctor compares
the live value with config.

## Contract

### Config

Add two required fields to `[acme.modules.build_cloud]`, following the
namespaced layout in merged
[#169](https://github.com/tylerbutler/acme/pull/169):

```toml
[acme.modules.build_cloud]
approvers = ["tylerbutler"]
roles = ["admin"]
```

- `approvers` lists the GitHub logins that may approve a build with the ready
  label. It contains 1 to 50 logins. A login has 1 to 39 ASCII letters, digits
  and single hyphens. It does not start or end with a hyphen. Reject
  duplicates without regard to case. Legacy logins outside this syntax are
  not supported.
- `roles` lists the repository roles that an approver must also hold. Allowed
  values are `admin`, `maintainer` and `maintain`. The list must not be empty.
- Both fields are required. Do not fall back to the repository owner. An
  omitted or invalid field fails validation with an error that names it.
- Validation is the trust boundary for rendering. Render never puts
  unvalidated text into a workflow expression.

Set acme's own `factory/factory.toml` to `approvers = ["tylerbutler"]` and
`roles = ["admin"]`. The interview skill proposes approvers as part of the
draft config. A human approves them with the rest of the config.

### Build-cloud guard

Replace the owner comparison with approver membership for both actors. For
one approver, render:

```yaml
  github.actor == 'tylerbutler' &&
  github.triggering_actor == 'tylerbutler'
```

For more approvers, render one parenthesized `||` chain for each actor, in
config order. GitHub expressions compare strings without regard to case, so
login case in config does not change matching. Render `on.roles` from
`roles`. Keep the variable gates and the ready-label condition unchanged.

Remove each `github.repository_owner` reference from the Build-cloud source.
Recompile the lock file with the pinned gh-aw. Do not hand-edit it.

The guard compares login text. A renamed account stops matching, so the
guard fails closed. A new account that takes a released login matches the
text. It must also pass the `roles` check, so it needs a permission that a
maintainer granted. Numeric account IDs are a possible later change.

### Direct assignment

The direct route runs no workflow. Any account that GitHub lets assign Copilot
can start a build on that route. Acme cannot apply the approver list to it.
Document direct assignment by an approver as a convention, not as an
enforced rule.

### Merge approvals

Do not change merge authority or the ruleset defaults. Replace the ADR 0001
rationale for solo mode with this rule: the person who requested an agent PR
cannot approve it. A repository with one maintainer therefore uses zero
required approvals. A repository with more maintainers can set
`acme.modules.merge.required_approvals` to 1 or more. Another maintainer then
approves.

Inference, not verified: for Build-cloud, GitHub records the `GH_PAT` account
as the requester, not the person who applied the label. If so, that account
cannot approve any Build-cloud PR, whoever approved the build. Verify this
before a config relies on it.

### Doctor

- Check the rendered Build-cloud guard and roles against config, as for
  other rendered guards.
- For each approver, read the repository permission with a read-only API
  call. Fail when the account does not exist or holds no configured role.
  Report `UNVERIFIED` when the token cannot read the permission.
- `doctor --fix` never changes collaborators, teams or permissions.

### `solo` and the gate name

Remove `acme.solo` from config, schema and fixtures. It has no behavior. The
approver list and `required_approvals` now hold the decisions that it named.

Rename the gate value `owner-ready-for-agent` to `approver-ready-for-agent`
in config, manifests, validation and documentation.

Both are breaking config changes. Add no compatibility reader. The
namespaced-config spec in #169 merged first; use its `[acme]` layout.
These field changes alter normalized typed config and require new compiled
review inputs. The namespace-only hash-preservation rule does not apply
across these config changes. Keep the existing compiled-input validation
and explicit recompilation requirements.

### Wording

Replace "owner" with "build approver" where text says who may apply
`ready-for-agent` or assign a builder. This applies to `AGENTS.md`,
`factory/brief.md`, `docs/bootstrap.md`, the Intake prompt and the
`ready-for-agent` label description. Add an amendment to ADR 0001 and keep
its historical record. Recompile the Intake lock after the prompt change.

Keep "owner" where text describes other approvals: config approval, workflow
activation, paid runs, target operations and releases. This spec does not
decide who gives those approvals.

The new label description must fit GitHub's 100-character limit. A change to
the live label needs separate owner approval.

### Paused dispatch

Do not change the paused dispatch code. Before dispatch resumes, replace the
owner-only actor checks in `src/coordinator_event.rs` and the `"User"` owner
type checks in `src/github_state.rs` and `src/claim_store.rs` with approver
checks, or record why they stay. Specs 0010 and 0011 keep their status.

### Organization-owned repositories

This change removes the identity check that blocks an organization-owned
repository. It does not qualify one. Copilot coding agent policy, token
ownership and organization rulesets stay unverified until an approved
onboarding tests them.

## Owner decisions

The owner selected the approval, fallback, cleanup and role rules below on
2026-12-14. These decisions settle the proposals in this document; they do
not approve implementation or rollout.

1. **Approval identity: decided.** Require both a login list and a repository
   role check. The owner selected this rule over role-only or list-only
   approval. Holding a permitted role does not authorize an unlisted account.
2. **Fallback: decided.** Require explicit `approvers` with no default or
   owner fallback, including on user-owned repositories. Missing config fails
   validation instead of granting build authority.
3. **Cleanup: decided.** Remove the unused `solo` field and rename
   `owner-ready-for-agent` to `approver-ready-for-agent`. The owner selected
   both breaking changes rather than retaining the field or old gate name.
4. **Roles: decided.** Allow `admin` and `maintain`, including the `maintainer`
   alias. Do not allow `write`. A listed approver must hold a configured role.
5. **Order: resolved.** #169 merged first. Use its namespaced config layout;
   this spec does not reopen the namespace decisions.

## Acceptance scenarios

1. **Config.** Acme's namespaced config with one approver and
   `roles = ["admin"]` validates. `maintain` and its `maintainer` alias are
   accepted. Each of these fails before any write, with an error that names
   the field: a missing field, an empty list, more than 50 logins, invalid
   login syntax, duplicates that differ only in case, an unknown role,
   `write`, a remaining `acme.solo` field and the old
   `owner-ready-for-agent` gate value. The generated schema matches the config
   types. Changed typed fields invalidate old compiled review inputs under
   the existing config-binding rules.
2. **Render and compile.** Render produces deterministic Build-cloud source
   with the approver guard for both actors and no `github.repository_owner`
   reference. Fixtures with one and two approvers have reviewed golden bytes.
   The pinned gh-aw compiles the source, and the committed lock matches its
   output. Acme's own source changes only in the guard and approval wording.
3. **Event gates.** Workflow-event fixtures accept a label from an approver.
   They reject a label from an admin who is not an approver, a rerun of an
   approver's label by a non-approver and an approver without a configured
   role. Existing rejections for a missing ready label and disabled gates
   stay. A fixture whose `repository_owner` is an organization accepts an
   approver. A login that differs from config only in case is accepted.
   No rejected path can assign a builder.
4. **Doctor.** Doctor reports drift in the guard or roles. With a fake
   transport, it fails an unknown approver login and an approver with no
   configured role. It reports `UNVERIFIED` when the permission read is
   denied. `doctor --fix` sends no collaborator or permission request.
5. **Wording.** The changed documents and assets name build approvers for
   build approval. They describe zero required approvals as the default for
   one maintainer and direct assignment by an approver as unenforced. No text
   still says that only the repository owner may apply `ready-for-agent`.

## Non-goals

- Approval by team membership. A team check needs organization read scope.
- Tokens for each approver, or a change to `GH_PAT`.
- Changes to merge authority, auto-merge or acme's own `required_approvals`.
- Qualification of an organization-owned repository.
- Changes to who gives config, activation, paid-run, target-operation or
  release approval.
- Changes to the paused dispatch code or to specs 0010 and 0011.
- Live workflow, label or ruleset changes. Each needs separate owner approval
  after merge.
