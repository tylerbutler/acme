# Composable PR review

**Status: draft.** This spec replaces the
[review section of spec 0006](0006-m5-agent-modules-contract.md#proposed-optional-comment-only-review-modules),
including its separate `skill_review` module.

Implementation issue: https://github.com/tylerbutler/acme/issues/408 (phase 1)

Implementation issue: https://github.com/tylerbutler/acme/issues/409 (phase 2)

## Goal

A project chooses one or more automated reviewers for its pull requests. Each reviewer gives
the person who merges advisory findings. A project can combine GitHub's own reviewer with
reviewers that each apply one specific skill.

**Comment-only describes authority, not a GitHub API.** A reviewer can submit a `COMMENT`
review with inline findings and a summary. It never approves, requests changes, merges, or
sets a label or status check. Spec 0006 read this rule as a ban on review submissions and
threads, which the owner did not intend.

## Prerequisites

- Phase 1: none.
- Phase 2: https://github.com/tylerbutler/acme/issues/408

## Selected approach

One `review` module holds named reviewers. Each reviewer selects its own implementation.

| Alternative | Decision and tradeoff |
| --- | --- |
| Named reviewers in one module | Selected: any number of reviewers can work together. It is a new config pattern for Acme. |
| One module for each kind of review | Rejected: a project could not run two skill reviewers |
| One `implementation` for the whole module, as `release` has | Rejected: reviewers add to each other, so a project should not have to choose one |

The first implementation is GitHub's Copilot code review:

| Alternative | Decision and tradeoff |
| --- | --- |
| Copilot code review | Selected first: there is no workflow to maintain. It has no model choice, finding cap or exact credit cap. |
| gh-aw with its built-in review output | Selected second: it gives control of the model, skill, finding cap and credit cap, but Acme maintains a workflow |
| gh-aw with a custom snapshot and publisher ([#427](https://github.com/tylerbutler/acme/pull/427)) | Rejected: most of its code exists to post separate comments safely, which the corrected comment-only rule does not need |

Acme normally uses gh-aw when a module runs Copilot. `copilot_code_review` is an exception
because GitHub runs that reviewer itself, so there is no Acme workflow to write in gh-aw.

The owner selected these approaches on 2026-12-31.

## Configuration

```toml
[acme.modules.review]
enabled = true

[acme.modules.review.reviewers.general]
implementation = "copilot_code_review"
automatic = true
review_drafts = false
review_on_push = false
effort = "balanced"
min_severity = "medium"
custom_instructions_enabled = true
mcp_enabled = false
cross_repo_context_enabled = false

[acme.modules.review.reviewers.simplicity]
implementation = "gh_aw"
skill = "ponytail-review"
triggers = ["pr_opened", "on_demand"]
max_findings = 10
timeout_minutes = 10

[acme.modules.review.reviewers.simplicity.engine]
provider = "copilot"
inference_token_secret = "REVIEW_ENGINE_TOKEN"
max_ai_credits_per_run = 5000
model = "gpt-6.2-sol"
```

- An enabled module needs at least one reviewer. An omitted or disabled module keeps existing
  output byte-for-byte.
- A reviewer name has 1 to 32 lowercase letters, digits or hyphens, and starts and ends with a
  letter or digit.
- Every reviewer requires `implementation`. There is no default. All other settings belong to
  the selected implementation, and the schema rejects settings of another one.
- To turn off one reviewer, delete its table. Reviewers have no `enabled` setting.
- The Rust model and the generated schema must agree on all of these rules.

Until phase 2 ships, the schema and Rust model accept only `copilot_code_review`.

### Model selection

| Implementation | Control |
| --- | --- |
| `gh_aw` | `engine.model` selects the review model. `engine.threat_detection_model` selects the model that checks the output for threats. Both are optional and independent, and omission keeps the compiler default. |
| `copilot_code_review` | None. [GitHub does not support model switching](https://docs.github.com/en/copilot/concepts/agents/code-review#model-usage). Reject a model setting, and name `effort` in the error as the available control. |

The `engine` table is the shared type from
[spec 0035](0035-factory-config-v1.md#agents-and-module-graph), so each `gh_aw` reviewer can use
a different model. Phase 2 renames two optional fields in that type, for every module that uses it:

| Old name | New name |
| --- | --- |
| `controller_model` | `model` |
| `detection_model` | `threat_detection_model` |

Intake and Build-cloud change too, so that one setting does not have two names. Their rendered
output stays the same. Build-cloud's `builder_model` keeps its name, because it selects the
assigned builder and not the workflow's own model. Reject the old names with an error that gives
the new ones. If [spec 0038](0038-config-upgrades.md) is implemented by then, add a rename record
for each field in both modules.

A configured model does not prove which model ran, or that it differs from
the builder's model.

## Phase 1: `copilot_code_review`

Allow at most one reviewer with this implementation, because its settings apply to the whole
repository.

| Setting | Values | GitHub setting |
| --- | --- | --- |
| `automatic` | Boolean, default `true` | Presence of the `copilot_code_review` ruleset rule |
| `review_drafts` | Boolean, default `false` | `review_draft_pull_requests` in the rule |
| `review_on_push` | Boolean, default `false` | `review_on_push` in the rule |
| `effort` | `lite`, `balanced`, `max`, `adaptive` | `review_effort` |
| `min_severity` | `low`, `medium`, `high` | `severity_filter`: `no_filter`, `low`, `low_and_medium` |
| `custom_instructions_enabled` | Boolean | The same name |
| `mcp_enabled` | Boolean | The same name |
| `cross_repo_context_enabled` | Boolean | The same name |

- Reject `review_drafts = true` or `review_on_push = true` when `automatic = false`.
- The last five settings are optional. If one is omitted, Acme does not check it, and doctor
  reports it as `UNVERIFIED`.
- People can always request a review in GitHub. `automatic = false` means only on demand.
- Instruction text stays in project-owned files, such as `AGENTS.md` and
  `.github/instructions/`. Acme does not write or own those files.

**Owned file.** When `automatic` is true, the module owns
`.github/rulesets/acme-review.json`. It renders an active branch ruleset named `acme-review`
that targets `~DEFAULT_BRANCH`, has no bypass actors and contains only the
`copilot_code_review` rule. It is separate from `main.json` so that review does not depend on
the `merge` module. The file does not change GitHub: a person applies it, as with `main.json`.

**Doctor.** Read-only doctor:

- compares the live `acme-review` ruleset with the rendered one, and reports a missing or
  duplicate ruleset;
- when `automatic` is false, fails if a live `acme-review` ruleset still exists;
- reads `GET /repos/{owner}/{repo}/copilot/code-review/settings` and compares each configured
  setting. For `effort`, it compares the repository's configured value, not the effective one;
- reports as `UNVERIFIED` that Copilot approvals are off, because the API does not expose that
  setting; and
- reports as `UNVERIFIED` Copilot access, remaining credits, and other rulesets or personal
  settings that can also request reviews.

`doctor --fix` rejects an enabled `review` module before it contacts GitHub.

**Documentation.** The adoption guide explains how to:

- apply the ruleset and the settings;
- turn off both Copilot approval settings in the repository's Copilot settings page; and
- delete the live ruleset after the reviewer is removed. Sync removes only the file.

## Phase 2: `gh_aw`

Before building, use the pinned gh-aw v1.4.8 compiler to confirm that:

- a workflow can load a skill from `.github/skills/` in the trusted checkout, without
  downloading or installing anything. `{{#runtime-import}}` is the likely mechanism;
- the built-in review output can be limited to `COMMENT`, the triggering PR and a maximum
  number of inline findings; and
- only the publishing job gets write access, and it runs only after threat detection passes.

If any of these fails, stop and amend this spec. Do not add a custom publisher instead.

### Settings and files

| Setting | Rule |
| --- | --- |
| `skill` | Optional. A skill directory name under `.github/skills/`. If omitted, the reviewer does a general review. |
| `triggers` | Nonempty, without duplicates: `pr_opened`, `on_demand` |
| `max_findings` | 1 to 20 |
| `timeout_minutes` | Positive integer |
| `engine` | Required. See [Model selection](#model-selection). |

Any number of reviewers can use this implementation. A reviewer named `NAME` owns
`.github/workflows/acme-review-NAME.md` and its compiled `.lock.yml`. Compile, render, sync and
doctor treat them like other agent workflows. Removing a reviewer removes only its own
unchanged files.

Skills are project-owned files. Acme does not copy, download or change them. Validation fails
if the selected skill has no regular `SKILL.md`, or if its path contains a symlink. Git history
pins the skill, and the project reviews changes to it like any other change. This replaces the
`factory/review-skills.toml` manifest from spec 0006.

### Starting a review

- `pr_opened` uses `pull_request_target` with `opened` and `ready_for_review`.
- `on_demand` uses a new PR comment that contains only `/acme-review-NAME`. Edited comments and
  other text do not start a review. Use a plain `issue_comment` trigger, because gh-aw's
  `slash_command` accepts both.
- The PR must be open, not a draft, and from the same repository. The person or bot that
  triggers the review must have write, maintain or admin access.
- Serialize runs for each PR and reviewer. An unrelated comment must not cancel a review.

### Review boundary

- Load the workflow, instructions and skill from the trusted base repository, never from the PR.
- Do not check out or run PR code. Read the PR through read-only GitHub tools.
- Treat all PR content as untrusted data. It cannot change tools, permissions, targets or output.
- Report concrete bugs, regressions, security defects and test gaps, unless the skill sets
  another focus. Do not report style preferences in a general review.
- The summary names the reviewer, the reviewed commit, and anything the reviewer could not read.
- Set `report-issues: false`, so that no job gets general issue write access.

## Accepted limits

- **Overlap:** reviewers do not combine or deduplicate findings. Two reviewers can report the
  same defect, which is not independent confirmation. Each reviewer adds its own cost.
- **Repeated reviews:** a new request for the same commit posts another review. Marking a PR
  ready again can start another `gh_aw` review.
- **Late pushes:** a push during a review can make the findings outdated when they appear.
  The reviewed commit shows this.
- **Conversation resolution:** if a repository requires resolved conversations, someone must
  resolve each inline finding before merge. The project chose that rule, and its default in
  Acme is on.
- **Copilot instructions:** GitHub's reviewer reads instructions and skills from the PR branch,
  so a PR can change its own review guidance. `gh_aw` reviewers do not have this limit.

## Acceptance scenarios

Phase 1:

1. An omitted or disabled module keeps existing output. An enabled one adds only the
   `acme-review` ruleset file, and nothing if `automatic` is false.
2. The schema and Rust model both reject an empty reviewer list, an invalid name, a second
   `copilot_code_review` reviewer, a setting from another implementation, a model setting, and
   draft or push reviews without `automatic`.
3. With a stubbed GitHub API, doctor detects a missing, duplicate or changed ruleset and each
   changed setting. It reports omitted settings and approvals as `UNVERIFIED`, and writes
   nothing.
4. The module works with the `merge` module enabled or disabled, and does not change `main.json`.

Phase 2:

1. Two `gh_aw` reviewers with different skills and models render separate workflows. Each
   compiled workflow uses its own models, command and limits.
2. Offline checks show that forks, drafts, closed PRs, edited comments, other comment text and
   users without write access start no review.
3. Compiled workflows allow only `COMMENT` reviews on the triggering PR, within the finding cap,
   after threat detection. The agent job has no write access.
4. Intake and Build-cloud accept the new model field names, reject the old ones with the new name
   in the error, and render the same bytes for the same models.
5. A missing skill or a symlink in its path fails before any write. Removing one reviewer leaves
   the others unchanged.

Offline checks do not prove live behavior. Record the first live review as separate evidence.

## Non-goals

- Required checks, approvals or any other merge gate
- Combining findings from several reviewers
- Applying rulesets or repository settings automatically
- Reviewing PRs from forks with `gh_aw`
- Writing instruction or skill content for the project
