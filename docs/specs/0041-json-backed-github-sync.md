# JSON-backed GitHub settings synchronization

**Status: draft for [#333](https://github.com/tylerbutler/acme/issues/333).**

Implementation issue: https://github.com/tylerbutler/acme/issues/518 (phase A)

Implementation issue: https://github.com/tylerbutler/acme/issues/520 (phase B)

Implementation issue: https://github.com/tylerbutler/acme/issues/519 (phase C)

## Goal

Maintain GitHub policy in checked-in JSON and apply it through
`acme github sync`, without hand-written API requests or GitHub UI edits.
Two opt-in modules describe repository settings and the complete collection
of repository-owned rulesets. Initial setup exports existing policy for
review; subsequent synchronization creates, updates and deletes rulesets.

JSON is the policy source, not a snapshot that Acme continually regenerates
from another editable policy. Factory TOML selects modules and source paths.
The command is deterministic, calls no LLM and executes no config commands.
Ordinary local `acme sync` remains local.

This replaces #333's proposed extension of `doctor --fix`, not that command's
existing implementation. The owner selected this authoring task and lifted
its earlier authoring deferral. The required-check rollout, authored-CI
boundary and failure requirements from #333 remain part of this contract.
Label provisioning, including Shelf's missing `needs-human-review` label,
remains deferred.

## Prerequisites

- https://github.com/tylerbutler/acme/issues/408: phase A uses the review
  implementation merged in [#488](https://github.com/tylerbutler/acme/pull/488).
- Phase B requires the implementation of
  https://github.com/tylerbutler/acme/issues/518 to be human-merged.
- Phase C requires the implementation of
  https://github.com/tylerbutler/acme/issues/520 to be human-merged.

[Issue #481](https://github.com/tylerbutler/acme/issues/481) remains separate
local-sync warning work, not a prerequisite for this contract. Its warning
does not apply remote changes.

## Selected approach

The user-facing division is diagnosis versus two synchronization domains:

| Command | Responsibility |
| --- | --- |
| `doctor` | Read-only diagnosis and scoped repair guidance. |
| `sync` | Local managed files and their ownership record; no remote policy changes. |
| `github sync` | Selected JSON-backed remote policy; local source writes only during explicit bootstrap import. |
| `doctor --fix` | Restricted legacy repairs, retained without expansion. |

New JSON-backed configurations use doctor to find problems and the appropriate
sync command to repair them. Do not present `doctor --fix` as a general third
repair model or forward it automatically to either sync command. Its labels
and Actions-default repairs have no replacement in this version, and its
selected-resource authority differs from exclusive ruleset management.
Formal deprecation or removal is separate work; this contract adds no warning
or behavior change to the supported legacy path.

| Alternative | Decision and tradeoff |
| --- | --- |
| Extend `doctor --fix` | Rejected: couples general policy synchronization to diagnostic and preset-specific repair restrictions. |
| Add remote writes to ordinary local sync | Rejected: changes a credential-free local operation and mixes local and remote failures. |
| Dedicated command with JSON-backed modules | Selected: explicit remote mutation, shared desired-state checks, and independently selectable policy groups. |
| Partially own selected rulesets with an ownership ledger | Rejected: requires tracking former remote ownership and leaves policy outside the source of truth. |
| Exclusively manage repository-owned rulesets | Selected: the complete JSON inventory determines creates, updates and deletions; no per-ruleset ownership ledger. |
| One JSON array containing all rulesets | Rejected: simpler initialization, but individual policies need extraction before use with GitHub API tools. |
| One API-compatible JSON file per ruleset | Selected: interoperates with existing policy files and needs only an initialization marker. |
| TOML policy or multiple policy formats | Rejected for this version: JSON preserves GitHub interoperability; TOML remains module-selection input. |

## Modules and source files

Add optional schema-2 modules:

```toml
[acme.modules.rulesets]
enabled = true
source = ".github/rulesets"

[acme.modules.repository_settings]
enabled = true
source = ".github/repository-settings.json"
```

Each table accepts only `enabled` and optional `source`. `enabled` is required;
the examples show the default source paths. Omission or `enabled = false`
does not manage that policy group. Disabled modules do not read their sources
or request endpoints solely for their own policy comparisons. This does not
suppress legacy checks or independent module-prerequisite reads. Rust parsing
and generated schema must agree, including the conditional legacy-field rules
below.

These are built-in resource modules, not executable plugins. Rulesets supply
the existing `ruleset` capability without requiring merge, review, a native
language or generated CI. When selected, they replace the legacy implicit
ruleset provider; do not select two competing providers. Repository settings
have no ruleset dependency. Keep existing module-resolution checks.

Resolve config and repository root as existing root-aware commands do.
Source paths are repository-relative; reject escaping paths and symlinks in
the path or selected entries. Read only regular policy files. Validate the
entire selected inventory before local import writes or remote writes.
Neither source group belongs to `factory/managed-files.json`.

### Ruleset directory

The configured directory contains one GitHub request-body JSON object per
ruleset. Its direct `.json` files, sorted by relative path, form the complete
desired collection. Do not recurse into subdirectories or infer remote scope
from an unrelated directory. Reject ambiguous filename collisions. Non-JSON
regular files are not policies; the initialization marker is not a policy.

Each policy has explicit `name`, `target`, `enforcement`, `bypass_actors`,
`conditions` and `rules`. Names are nonempty, case-sensitive identities.
Reject duplicate names even when their definitions are identical. Filenames
do not identify remote objects: renaming a file alone changes no policy.

Use the writable repository-ruleset schema for the pinned GitHub REST API
version `2026-03-10`, including branch, tag and push targets. Validate rule
parameters and actor forms against that schema, not the narrower legacy
main-ruleset model. Reject duplicate JSON object keys, unknown policy fields,
invalid rule structures and unrepresentable policies. API response metadata
is not accepted as desired policy. There is no runtime schema download.

An existing repository-owned or desired policy that cannot be represented
safely blocks the whole ruleset operation. Never omit an unsupported existing
policy and then delete it as if the source intentionally excluded it.
Server-side capability or permission checks can still reject a locally valid
request.

### Repository settings

The settings file is one JSON object containing any subset of these booleans:

```json
{
  "has_wiki": false,
  "has_projects": false,
  "allow_auto_merge": false,
  "delete_branch_on_merge": true,
  "allow_merge_commit": false,
  "allow_squash_merge": true,
  "allow_rebase_merge": false
}
```

Only declared fields are compared or patched. Omitted fields remain
unmanaged; there are no legacy defaults layered over this JSON. `{}` is valid
and changes nothing. Reject nulls, duplicate keys, wrong types and unknown
fields. Repository identity is supplied by approved factory configuration,
not by a writable field in this file.

These seven fields bound the first version. Auto-merge availability is not
permission for an agent to merge. This module does not manage visibility,
repository renaming, archiving, security products, permissions or credentials.

## Ownership and initialization

An enabled rulesets module exclusively manages the repository-owned
collection. A remote policy is writable only when its source is the
authenticated target repository, not merely because its `source_type` says
`Repository`. Organization, enterprise and other-repository inherited policy
remains read-only and is reported separately.

List every page and inspect required policy details. Require usable IDs,
unique repository-owned names and enough source metadata to classify every
entry. Require full writable policy and explicit bypass evidence for owned
objects. Read inherited details only when selected-module prerequisites need
them; otherwise report that their contents were not verified. Missing required
evidence is an error, not an empty collection. Do not claim JSON represents
all effective protection: inherited policies can also apply.

The ruleset directory has a regular `.acme-initialized` file:

```json
{
  "format_version": 1,
  "repository": "example/project"
}
```

It records completed setup for one repository, not remote IDs, hashes or
individual ownership. Validate its version and repository identity. A
missing marker is uninitialized; a malformed or conflicting marker is an
error, not permission to restart setup silently.

With a valid marker, an empty policy directory explicitly declares no
repository-owned rulesets. Delete them only if the projected result satisfies
selected-module prerequisites. Removing the last policy does not re-import
it. Disabling the module leaves remote policy untouched; it does not mean an
empty inventory.

Commit the marker with the policy sources so initialization and an explicit
empty inventory survive a fresh checkout. No per-ruleset ownership ledger is
needed. A newly created repository-owned ruleset absent from an initialized
source is deletion drift, even if a person created it through GitHub's UI.

## Initial import

When a selected source is uninitialized, interactive sync offers import.
Rulesets are uninitialized without their marker; repository settings are
uninitialized without their source file. If either selected group needs
setup, do not apply changes to the other group during that run.

`acme github sync --import-existing` explicitly selects the same import
operation, including in unattended use. It is mutually exclusive with
`--check`. Without that option, non-interactive uninitialized sync fails with
setup guidance. Declining an interactive import writes nothing and fails.

Import reads complete repository-owned ruleset details and the supported
repository settings. Export only writable policy fields; remove the ruleset's
`id` and `node_id`, links, source metadata, timestamps and other server
metadata. Preserve policy references such as actor IDs, integration IDs and
IDs inside rule parameters. Do not export a raw repository response or
credential-bearing fields. Preserve full policy semantics, including bypass
actors and rule parameters.

Preserve every existing local policy definition. Import a remote name only
when no local policy already declares that name; do not replace local
differences with observed policy. Use `ruleset-<REMOTE_ID>.json` for new
exports, rejecting occupied paths rather than overwriting them. Existing
settings JSON is preserved; create a missing file with the supported observed
booleans. Unreadable required fields block setup.

Prepare the export plan before writes and use safe staged replacements.
Write the ruleset marker last, only after the complete export succeeds.
A local I/O failure can leave some new files without completed initialization;
report those files and let an explicit retry preserve them. Promise no local
rollback or protection against concurrent checkout writers.

Successful import reports the files and **stops with GitHub unchanged**.
The owner reviews the captured source before a later apply. Import does not
approve policy, activate review or repair authored project files.

## Shared planning, checks and apply

Expose:

```sh
acme github sync --check
acme github sync --import-existing
acme github sync
acme github sync --config path/to/factory.toml
```

Load and validate approved config before GitHub requests. A non-bootstrap
binary pin must match the executing binary before import or remote writes.
Bind requests to the configured repository and reject conflicting checkout
identity. Require authenticated repository-administration access and complete
read evidence before a mutation plan. Do not grant permissions or inspect
credential values; a successful read does not prove write-token scope.

One read-only snapshot produces the expected/observed diff and validated plan.
Check mode and apply use the same policy comparison and prerequisites. Check
mode never writes, exports, creates a marker or prompts. Uninitialized sources,
drift, malformed evidence and API failures exit unsuccessfully.

For each unique repository-owned name, plan create when missing, update when
different, and no operation when equal. Plan deletion for every extra
repository-owned name. A policy-name change is create plus delete, not a
heuristic rename. Changing a target under the same name is an update only
when the API accepts it; do not silently substitute destructive recreation.

Compare meaningful writable values, not response IDs, timestamps, object-key
order or documented unordered collection order. Normalize only documented
API defaults and set semantics. Keep complete rule parameters; do not reduce
comparison to legacy check names. Unknown or unreadable semantics must fail
rather than report a clean result or cause endless normalization updates.
Repository settings compare only declared booleans.

Report deterministic creates, updates, deletes and field differences, including
check contexts and integrations. Use a shared resource pipeline, not
preset-specific writes or arbitrary JSON-supplied endpoints and methods.

Validate selected-module requirements against the **projected final state**.
Current drift that the plan repairs must not itself prevent repair. Preserve
independent CI, human-merge and release protections, including configured check
identities, PR-only changes, non-fast-forward/deletion protection and the
applicable no-bypass requirements. Do not combine partial rulesets to claim
a single required protection contract. Required inherited evidence remains
mandatory when a selected module depends on it.

`release_intent`, `release`, `issue_management`, `spec_issues`, review and
existing CI do not cause blanket rejection of this command. Their actual
policy-related requirements still apply to the affected groups. Do not use
an aggregate clean doctor report, unrelated missing label, native build
preflight or compiled-workflow check as a gate for an otherwise valid policy
repair. Those findings remain doctor findings; synchronization does not claim
to repair them. Authored CI content, execution and coverage remain unverified
as under the existing contracts. An initialized empty collection is invalid
when selected modules require repository protection that the projected state
cannot establish.

Apply settings patches and ruleset creates/updates before ruleset deletions.
Use only fixed repository/ruleset endpoints and POST, PATCH, PUT and DELETE
as appropriate. Stop on the first failed write. Then read fresh state and run
the same comparisons, even if the failed request could have taken effect.
Report acknowledged operations, uncertain outcomes and remaining drift.
Partial application, unreadable verification or remaining drift fails.

A clean second run makes no changes. There is no transaction, rollback,
automatic retry, cross-resource atomicity or protection against concurrent
GitHub writers. Creating replacements before deletion reduces protection
gaps but does not guarantee uninterrupted or equivalent enforcement.

If neither module is enabled, report that no GitHub policy group was selected,
not that the repository's settings were verified. Make no policy-only requests.

## JSON authority and legacy transition

This section conditionally supersedes conflicting policy-source provisions in
[spec 0025](0025-configurable-repo-and-ruleset-settings.md),
[spec 0035](0035-factory-config-v1.md) and
[spec 0039](0039-composable-review.md), only for enabled JSON-backed groups.

Enabled repository settings reject `acme.github.repository` policy values.
Enabled rulesets reject `acme.github.ruleset` policy values and legacy
policy-value fields `modules.merge.required_approvals` and
`modules.merge.require_extra_approval_for_unattributed_changes`. Their values
belong in JSON's pull-request rule. Keep actor/authority constraints such as
human merge and `modules.merge.auto_merge = false`; these are not competing
GitHub policy sources.

With JSON rulesets enabled, reject explicitly configured
`automatic`, `review_drafts` and `review_on_push` on the
`copilot_code_review` reviewer. Presence and parameters of JSON review rules
control those behaviors; do not apply old defaults when fields are omitted.
Other Copilot settings stay under the existing review contract and remain
outside this command's mutation scope.

In this mode, merge/review no longer render, regenerate, adopt or remove
`main.json` or `acme-review.json` as managed outputs. The project owns the
declared JSON. Disabling review does not remove project policy; remove its
JSON declaration and run remote sync to stop the corresponding automatic
review rule. Report that distinction rather than imply disabling the
diagnostic module disables GitHub's reviewer.

Doctor remains the read-only diagnostic command. It reports JSON-backed policy
drift and still reports failures in other selected modules. Its repair guidance
directs supported JSON policy drift to `acme github sync --check` and
`acme github sync`, with initial import guidance when needed. This is not a
promise that GitHub sync repairs every doctor failure: missing labels,
credentials, local source problems and unsupported settings retain their
separate guidance.

Doctor compares the same complete JSON collection and settings as check mode.
Review's policy diagnostics use that collection, not a separately generated
`acme-review` policy or an implicit `automatic` value. Preserve its settings,
approval/access and other applicable `UNVERIFIED` notices. Keep independently
required module protections and do not claim authored CI was executed.

Before entering JSON mode, any existing managed ownership of a selected
source or retired generated policy path blocks local render/sync, import and
remote apply. An absent or modified owned file does not bypass the block.
Require an owner-reviewed handoff: preserve files, review policy, and remove
only the affected generated ownership entries in a reviewed local change.
Do not rewrite hashes, delete sources or release ownership silently. Then
remove competing TOML policy fields and import/review any remaining remote
policy before applying the complete collection.

Leaving JSON mode also requires reviewed policy configuration and ordinary
exact-byte local adoption; a conflicting project-owned JSON file blocks
legacy regeneration. Disabling JSON management performs no remote cleanup.

When a new group is disabled or absent, preserve its legacy policy behavior,
output bytes and ownership. Existing configs with neither new table retain
their normalized binding byte for byte. Explicit new tables participate in
the normal config binding even when disabled. The conditional Rust/schema
rules must permit the new source mode without relaxing the required fields
of legacy configurations.

`doctor --fix` retains its existing repair support and rejects these new
modules before GitHub access. This does not implement the deferred repair
extensions in [spec 0014](0014-rust-library-preset.md),
[spec 0018](0018-existing-rust-cli-compatibility.md) or
[spec 0024](0024-gleam-library-existing-ci.md). The new command is their
explicit JSON-policy alternative, not a bypass through `--fix`.

## Required-check rollout

Changing required check names is not just a file synchronization. An old
required check can block the PR that removes its workflow; a new required
check can block older PR heads that cannot report it.

Document this owner-operated sequence:

1. Prepare and review the workflow/config migration and its JSON policy.
   Identify affected open PRs. Verify that their intended heads can report
   the replacement check with the declared integration, or update/hold them
   explicitly. A matching configured name is not execution evidence.
2. From the reviewed migration checkout, run `acme github sync --check`.
   Review the removed and added requirements and any unrelated policy changes.
3. With explicit approval of that policy change, run `acme github sync`
   before human-merging the migration PR. Verify fresh policy and the required
   check results on that PR. If checks cannot coexist during transition,
   agree the compatibility or cutover step before applying; Acme does not
   invent a temporary weakening.
4. Human-merge the migration and bring remaining affected PRs onto the new
   workflow before expecting them to merge. Review any failed or partial
   synchronization before retrying.

Do not require the policy JSON to reach the default branch before this
explicit approved operation: the old gate can prevent that very merge.
Do not automatically apply policy on PR merge or claim the command proves
the availability of every authored workflow job.

The warning from #481 can direct users to this sequence when supported.
Its workflow-retirement detection remains separate from this JSON diff.
Shelf still needs its missing label through a separate supported operation.

## Acceptance and evidence

Use a fake GitHub transport and temporary project sources for deterministic
tests. Tests read bundled assets or dedicated fixtures, not this repository's
installed managed policy. Required cases are:

| Scenario | Decisive evidence |
| --- | --- |
| Module/source authority | Rust/schema agreement, conditional legacy-field rejection, pure JSON review/merge policy and unchanged disabled-mode fixtures. |
| Initial import | Full-detail paginated export, preserved local policy, metadata-free JSON, marker-last failure/retry, explicit unattended import and zero remote writes. |
| Complete convergence | Create/update/delete of repository-owned rulesets, untouched inherited sources, name/file rename distinction, initialized empty inventory and clean second run. |
| Safety and failure | Invalid JSON/paths/source identity, hidden required bypass evidence, unsupported owned policy and invalid projected protection cause zero writes; unrelated doctor failures do not block valid policy repairs; write failures produce fresh partial-state evidence. |
| Checks and handoff | Check mode never writes/prompts; doctor uses the same policy; generated ownership handoff preserves files; required-check rollout and remaining exclusions are documented. |

Include a supported-policy round-trip fixture for branch/tag/push targets and
documented default/order normalization. A failing unsupported fixture proves
rejection, not successful support. Fake-state tests do not prove live GitHub
capabilities, token scope, check availability or uninterrupted enforcement.
Any live import or repair qualification needs the owner's separate approval.

Run focused tests, schema/config checks and `just check` for implementation
slices. This spec-authoring PR changes documentation only.

API basis:

- [Repository rulesets](https://docs.github.com/en/rest/repos/rules?apiVersion=2026-03-10):
  paginated sources, full-detail reads, writable bodies and create/update/delete.
- [Repository settings](https://docs.github.com/en/rest/repos/repos?apiVersion=2026-03-10#update-a-repository):
  the seven supported PATCH fields and repository identity/permission evidence.

## Delivery

Phases A and B provide internal capabilities, not an installed remote-sync
command. The complete CLI and doctor guidance that directs users to it ship
with phase C; do not advertise an unavailable repair command earlier.

### Phase A: JSON policy and read-only planning

[Task #518](https://github.com/tylerbutler/acme/issues/518) delivers module and
schema contracts, safe policy loading, normalization and projected-state
planning, JSON-backed doctor checks, and the conditional merge/review
source/ownership transition. It provides testable internal interfaces and
no public remote-sync command or mutation. Preserve all legacy fixtures.

### Phase B: import-first bootstrap

[Task #520](https://github.com/tylerbutler/acme/issues/520) delivers the
testable import operation, writable-policy export, source preservation,
initialization marker and local partial-failure handling. It makes no remote
writes. Start only after phase A's implementation is human-merged.

### Phase C: command and remote reconciliation

[Task #519](https://github.com/tylerbutler/acme/issues/519) exposes the complete
CLI, shared preview/apply, interactive and unattended bootstrap handoff,
create/update/delete transport, fresh verification, adoption instructions
and the required-check rollout. Start only after phase B's implementation
is human-merged.

Human merge of this spec authorizes these bounded tasks under the repository's
merged-spec route, subject to the stated prerequisites and phase order.
Publication of a supporting release, target adoption, live repairs and
automation activation retain their separate operational approval.

## Non-goals

Label provisioning; Actions-default or Copilot-settings mutation; secrets,
permission grants, workflow enablement, budgets, assignments or issue-state
repair; scheduled reconciliation; executable providers; TOML policy support;
authored-CI rewrite or universal workflow-job discovery; expanding
`doctor --fix`; remote transactions or automatic rollback.
