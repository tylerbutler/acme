# Configurable GitHub repository and ruleset settings

**Status: proposed for [#198](https://github.com/tylerbutler/acme/issues/198).
Documentation only. Human review and merge are required before implementation;
this spec does not authorize live adoption or remote changes.**

## Goal and boundary

Allow approved configuration to describe supported differences in repository
settings and one branch ruleset, without changing the legacy output or doctor
expectations when the new tables are omitted. This extends
[M1](0002-m1-config-contract.md), [M2](0003-m2-doctor-contract.md),
[M3](0004-m3-render-sync-contract.md) and
[namespaced configuration](0019-namespaced-factory-config.md). Where this
contract differs, it supersedes their fixed-value descriptions for these
fields only. It applies to supported Rust CLI and library configurations,
including generated and existing CI; it adds no preset.

The choices below are a proposal for human review, not observations of the
named target repositories. Confirm actual settings before approving each
repository's config. A config can deliberately describe weaker protection;
approval of that config is a human decision, not a finding that the protection
is adequate.

## Configuration and validation

Add these optional tables inside `[acme]`; all examples are excerpts from a
complete config. Keep schema version 0, strict unknown-key rejection, and the
existing namespace and foreign-root behavior. Rust validation and the generated
JSON schema must agree on types and representable local constraints; Rust also
enforces cross-field and duplicate-identity constraints that JSON Schema cannot
express. Older binaries reject these tables; use a supporting released binary
and matching pin before adoption.

```toml
[acme.modules.ci]
management = "existing"
required_checks = ["CI", "external/check"]
commands = []
step_names = []

[acme.github.repository]
allow_auto_merge = true
has_wiki = false
has_projects = false
delete_branch_on_merge = true
allow_merge_commit = false
allow_squash_merge = true
allow_rebase_merge = false

[acme.github.ruleset]
name = "protected-main"
required_linear_history = true
required_review_thread_resolution = false
required_status_checks = [
  { context = "CI", integration_id = 15368 },
  { context = "external/check" },
]
bypass_actors = [
  { actor_type = "Integration", actor_id = 123, bypass_mode = "pull_request" },
]
```

`acme.github`, `repository`, and `ruleset` are optional objects, not arbitrary
maps. Every field in each is optional. Reject nulls, unknown keys and wrong
types. Omission is distinct from an explicit value:

| Field | Type | Omitted behavior |
| --- | --- | --- |
| `repository.allow_auto_merge` | boolean | Expect `false` |
| `repository.has_wiki` | boolean | Expect `false` |
| `repository.has_projects` | boolean | Do not check this field |
| `repository.delete_branch_on_merge` | boolean | Expect `true` |
| `repository.allow_merge_commit` | boolean | Expect `false` |
| `repository.allow_squash_merge` | boolean | Expect `true` |
| `repository.allow_rebase_merge` | boolean | Expect `false` |
| `ruleset.name` | string | `main` |
| `ruleset.target_ref` | `"refs/heads/main"` or `"~DEFAULT_BRANCH"` | `"refs/heads/main"` |
| `ruleset.required_linear_history` | boolean | `false` |
| `ruleset.dismiss_stale_reviews_on_push` | boolean | `true` |
| `ruleset.required_review_thread_resolution` | boolean | `true` |
| `ruleset.required_status_checks` | array of objects | Derive contexts from `modules.ci.required_checks`, with integration ID `15368` on each |
| `ruleset.bypass_actors` | array of objects | `[]` |

Names and contexts are nonempty strings with no leading or trailing
whitespace or control characters. Preserve case and internal characters.
`ruleset.target_ref` accepts only the exact values `"refs/heads/main"` or
`"~DEFAULT_BRANCH"` (matching GitHub's default branch ruleset target); reject
other ref strings, wildcards, nulls and wrong types. `ruleset.dismiss_stale_reviews_on_push`
accepts a boolean and defaults to `true` when omitted (set `false` for repositories
that do not enable stale-review dismissal, such as solo repositories with zero
required approvals).
Each explicit status object has exactly `context` and optional
`integration_id`; the latter is an integer from 1 through 9223372036854775807.
Reject an empty list and duplicate contexts, including duplicates with
different IDs. The explicit context sequence must equal
`modules.ci.required_checks` exactly, including order and case. This keeps
one source for generated CI job names and existing-CI obligations. Existing
CI mode and enabled-merge validation remain in force; these fields do not
authorize new CI modes. The example uses a Rust library with existing CI;
generated CI allows exactly one context, so the two-check example is invalid
in generated mode. An omitted ID means any integration, not the legacy default
ID; do not infer an ID from a context.

Each bypass object has exactly `actor_type`, `actor_id` and `bypass_mode`.
Support `Integration`, `RepositoryRole`, and `Team`, with a positive integer
ID in the same range, and modes `always` or `pull_request`. Reject duplicates
by `(actor_type, actor_id)`, even if modes differ. Reject other actor types,
null IDs, modes and extra keys rather than guessing GitHub semantics. An empty
array explicitly requires no bypass. Preserve array order for rendering; doctor
compares the tuples as an unordered set.

Do not silently rewrite names, IDs, or lists. No new cross-field validation
infers GitHub capabilities or equates repository merge-method flags with
ruleset merge methods. The existing `modules.merge.auto_merge = false` and
human-merge constraints remain: `repository.allow_auto_merge` describes
GitHub availability, not permission for an agent to merge. The existing
`required-ci-and-resolved-threads` gate remains the supported gate identifier;
an explicit `required_review_thread_resolution = false` changes the GitHub
expectation, not that identifier, and reports that this ruleset does not require
thread resolution. Do not claim that the gate itself enforces resolved threads.

Preserve the serialized normalized acme config and compiled-input binding
when all new tables are absent: omitted optional fields must not add serialized
nulls or defaults. Foreign-root changes remain excluded from the hash. An
explicit new table or field participates in the normalized binding even if
its effective values match defaults. Do not rewrite the shared source document.

## Deterministic ruleset output

The owned path remains `.github/rulesets/main.json`, regardless of ruleset
name. Render the existing fixture's formatting, key order, whitespace and final
newline. Its fixed fields, exclude list, remaining PR parameters, status policy,
and merge methods stay unchanged. `modules.merge.required_approvals` and
`modules.merge.require_extra_approval_for_unattributed_changes` continue to
control their existing PR parameters.

Substitute `name`, `conditions.ref_name.include` (single-element array
containing `target_ref`), `bypass_actors`, `dismiss_stale_reviews_on_push`, and
`required_review_thread_resolution` from the effective configuration.
Insert `{"type": "required_linear_history"},` immediately after
`non_fast_forward` only when enabled. Render status objects in configured
order: `{"context": <JSON string>, "integration_id": <integer>}` when
an ID is present, otherwise `{"context": <JSON string>}`. Use JSON string
escaping, never raw interpolation. Render bypass objects in configured order
as `{"actor_type": <JSON string>, "actor_id": <integer>, "bypass_mode": <JSON string>}`.
For nonempty arrays, put each object on its own line, indented by four spaces
for bypass actors and ten spaces for status checks, with commas between
objects. Empty bypass remains `  "bypass_actors": [],`. No trailing commas.
All other bytes follow the existing fixture/template, including dynamic CI
contexts and approval values. In particular, completely omitted new tables
must produce the exact pre-change bytes for every already-supported config,
not merely for acme's checked-in fixture.

For the example above, assuming matching CI contexts, zero approvals and
unattributed approval disabled, the complete output is:

```json
{
  "name": "protected-main",
  "target": "branch",
  "enforcement": "active",
  "bypass_actors": [
    {"actor_type": "Integration", "actor_id": 123, "bypass_mode": "pull_request"}
  ],
  "conditions": {
    "ref_name": {
      "include": ["refs/heads/main"],
      "exclude": []
    }
  },
  "rules": [
    {"type": "deletion"},
    {"type": "non_fast_forward"},
    {"type": "required_linear_history"},
    {
      "type": "pull_request",
      "parameters": {
        "required_approving_review_count": 0,
        "dismiss_stale_reviews_on_push": true,
        "require_code_owner_review": false,
        "require_last_push_approval": false,
        "require_extra_approval_for_unattributed_changes": false,
        "required_review_thread_resolution": false,
        "allowed_merge_methods": ["squash"]
      }
    },
    {
      "type": "required_status_checks",
      "parameters": {
        "strict_required_status_checks_policy": false,
        "do_not_enforce_on_create": false,
        "required_status_checks": [
          {"context": "CI", "integration_id": 15368},
          {"context": "external/check"}
        ]
      }
    }
  ]
}
```

Sync ownership, drift detection, staging and version-pin rules do not change.
No new path is owned and no remote setting is applied by render or sync.

## Read-only doctor

Validate config before local checks or API requests. If `acme.github` is
present, use the rendered ruleset values as expected data. If the ruleset
module is not selected, construct the same expected JSON in memory without
adding an owned output or changing module selection. If `acme.github` is
absent, retain the existing preset-specific expected-data selection, including
the bundled CLI fixture. Use `GET /repos/{owner}/{repo}` for repository fields.
Compare each of the six legacy booleans to its effective value. Compare
`has_projects` only when explicitly configured. A missing, null or non-boolean
checked field fails; API and permission failures remain failures.

List all pages of `/repos/{owner}/{repo}/rulesets?per_page=100`, including
inherited rulesets as today. Match the configured name exactly and
case-sensitively; require exactly one match, a usable numeric ID, and one
detail object from `/repos/{owner}/{repo}/rulesets/{id}`. Missing, duplicate,
malformed or inaccessible responses fail; unrelated names are ignored. Compare
the detail name, target, enforcement, branch conditions, rule types and
previously checked PR and status-policy parameters to the planned output.
Require linear-history rule presence exactly when configured true. Compare
thread-resolution boolean exactly. When `acme.github` is present, fail on
duplicate rule types or malformed checked structures rather than dropping
entries. When it is absent, preserve existing legacy check IDs, comparisons
and expectations, including their handling of malformed entries. New checks
need stable IDs and actionable expected/observed output.

When `acme.github` is present, compare bypass actor tuples without order,
ignoring other response metadata;
missing or malformed tuples and extra or duplicate actors fail. In that same
opt-in path, compare required contexts as an unordered, case-sensitive set
with no duplicates. When `required_status_checks` is omitted, compare contexts
only, including no claim that app ID `15368` was verified. When it is explicit,
each configured ID must equal the corresponding API `integration_id`;
an omitted ID accepts a missing, null or integer ID and makes no app-identity
claim. Missing contexts, unexpected contexts, duplicate contexts, invalid
entries or an incorrect configured ID fail in the opt-in path. Without
`acme.github`, retain the complete legacy comparison, including its handling
of duplicates and malformed entries. A passing context does not prove the
workflow ran or that its code is safe.

Continue checking `require_extra_approval_for_unattributed_changes` against
the selected expected ruleset; in the opt-in path it comes from
`modules.merge.require_extra_approval_for_unattributed_changes`. It is not
pass-through. Other PR parameters and extra rule types remain outside this
config's model. An unexpected rule type fails the existing exact type-set
check; unknown parameters on a supported rule are not verified or rendered.
Doctor must not claim those parameters, effective branch protection across
other rulesets, actor eligibility, app identity when unpinned, or CI execution
were verified. Document these limits; when `acme.github` is present, report
unverified claims without changing the exit status solely for those notices.
Do not change existing-CI `UNVERIFIED` reporting.

In the opt-in path, use `github.repository.has_projects` for that comparison,
`github.ruleset.bypass-actors` for actor tuples, and
`github.ruleset.integration-ids` for explicitly pinned check IDs. Continue
using `github.ruleset.rule-types` for linear-history presence and
`github.ruleset.pull-request.required_review_thread_resolution` for the
configured boolean. Preserve existing IDs for other checks. Add the following
`UNVERIFIED` entries when applicable:

| ID | Condition and detail |
| --- | --- |
| `unverified.ruleset.thread-resolution` | Configured false: this ruleset does not require thread resolution. |
| `unverified.repository.has-projects` | Omitted `has_projects`: the repository setting was not checked. |
| `unverified.ruleset.check-integrations` | One or more check IDs are unpinned or use the legacy context-only comparison: list the affected contexts; their app identities were not verified. |
| `unverified.ruleset.unsupported-parameters` | Always in the opt-in path: unmodeled parameters and other rulesets' effective protection were not verified. |

These are informational entries, not successful enforcement checks. When
`acme.github` is absent, do not add them or alter legacy report output.

### Repair safety

Existing CLI `doctor --fix` uses hard-coded repository values and may replace
or create the `main` ruleset. Until a separately approved repair contract
exists, reject `--fix` before any GitHub request whenever `acme.github` is
present, even if empty or equivalent to defaults. With that table absent,
preserve the existing CLI repair behavior and its restrictions. Keep rejecting
`--fix` for library and existing-CI configs. Read-only doctor never creates,
updates or deletes a ruleset. This spec authorizes no live repair or test.

## Implementation handoff

Source issue: https://github.com/tylerbutler/acme/issues/198

Implementation readiness: implementation-ready

Implementation title: Support configurable repository and ruleset expectations

Goal: Implement this single bounded config, render, sync and read-only doctor
contract, including the repair safety guard and associated documentation.

Acceptance scenarios:

1. Omitted tables preserve existing normalized config binding, rendered bytes,
   doctor expectations and supported CLI repair behavior across existing
   fixtures and both CI modes.
2. Typed parsing and generated schema agree on representable defaults, types
   and constraints; Rust also rejects duplicates and context mismatches.
   Invalid config fails before effects.
3. Golden tests cover exact example output, escaping, ordered checks and bypass
   actors, linear history, omitted app IDs, existing CI and sync drift safety.
4. Fake GitHub tests cover pagination, configured names, missing/duplicate
   rulesets, every repository boolean, rules and actor drift, pinned and
   unpinned app IDs, malformed data, and unverified claims. Default doctor
   makes no writes; configured `--fix` makes no GitHub request.
5. Existing tests and `just check` pass. Document any unavailable checks and
   do not represent fake-API evidence as live target verification.

Non-goals: No new preset, branch selection, arbitrary GitHub rule types,
remote ruleset creation for target onboarding, expanded repair support,
agent merge permission, workflow activation, live adoption, or change to
`factory/factory.toml` defaults.

Prerequisites: Human merge of this implementation-ready spec and the
namespacing implementation
[#184](https://github.com/tylerbutler/acme/pull/184). Verify current
authorization, prerequisites and duplicate work under
[build authorization](../../AGENTS.md#build-authorization) before assignment.
This handoff identifies one bounded task; until the standing policy recognizes
the unnumbered handoff or a linked implementation issue exists, do not infer
assignment authorization from this section alone. All schema, renderer and
doctor changes remain human-merge. Separate owner approval is required for
live adoption or repairs.
