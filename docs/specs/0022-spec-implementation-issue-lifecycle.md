# Separate specification and implementation issues

**Status: owner-selected design decisions for
[#177](https://github.com/tylerbutler/acme/issues/177); merged through
[#178](https://github.com/tylerbutler/acme/pull/178).
Amended for [#410](https://github.com/tylerbutler/acme/issues/410) to match the
[merged-spec rules](../../AGENTS.md#merged-specs), and for
[#335](https://github.com/tylerbutler/acme/issues/335) to replace the post-merge
handoff with a PR check. Amended for
[#442](https://github.com/tylerbutler/acme/issues/442) to remove a stale `needs-spec`
label. Amended for
[#500](https://github.com/tylerbutler/acme/issues/500) to
[open spec issues](#open-spec-issues) automatically, and for
[#507](https://github.com/tylerbutler/acme/issues/507) to add the
[outside tools list and behavioral evidence](#the-outside-tools-list).
Amended for [#540](https://github.com/tylerbutler/acme/issues/540) to make
[`needs-spec` a hard assignment block](#needs-spec-hard-assignment-block).
Merging an amendment authorizes its task in
[Implementation tasks](#implementation-tasks).**

Implementation issues: https://github.com/tylerbutler/acme/issues/335, https://github.com/tylerbutler/acme/issues/442,
https://github.com/tylerbutler/acme/issues/505, https://github.com/tylerbutler/acme/issues/508

Implementation issue: https://github.com/tylerbutler/acme/issues/539

## Goal and basis

Finish a specification-authoring task when a human accepts its specification.
Track delivery in a separate implementation issue, and make sure that no spec merges
without one.

The lifecycle is: the author opens the implementation issue and names it in the
spec; the spec PR merge closes the authoring issue, if there is one; the
implementation PR merge closes the implementation issue.

Merging a spec already authorizes its bounded tasks. This design adds no approval
step and starts no build. Follow
[build authorization](../../AGENTS.md#build-authorization) and
[issue roles](0016-issue-role-labels.md). The [brief](../../factory/brief.md) retains
the human code-merge boundary and separate operational approvals.

## Selected approach

A required line in each spec names its implementation issue. A deterministic check
reads that line on each PR. After a spec change merges, a second job adds GitHub's
"blocked by" links for the prerequisites and removes a stale `needs-spec` label. A third
job opens the spec-authoring issue for an issue that needs a spec. No job uses a model.
Deliver them as one optional Acme module that any project can adopt.

| Alternative | Decision and tradeoff |
| --- | --- |
| Name the issue in the spec before the merge | Selected: a small read-only check; the author must open the issue first |
| Create the issue after the merge | Rejected: needs a signal, duplicate protection, recovery from uncertain writes and issue-creation authority |
| Keep one issue open through implementation | Rejected: does not represent completion of the authoring task |
| Open spec-authoring issues in a separate job | Selected: automatic, fixed text, no model, and it works without Intake |
| Open spec-authoring issues from Intake | Rejected: Intake runs only on new issues, so it misses labels added later. It would also give issue creation to an agent that reads untrusted text |
| Open a spec-authoring issue when a person asks | Rejected by the owner: a manual step is the problem to solve |
| Extend Intake or restore the dispatch coordinator | Rejected: adds inference or execution authority to a tracking operation; specs 0010/0011 are retired |

On 2026-12-29 the owner replaced the post-merge handoff that this spec first
selected. That design made one issue for each source issue, recorded each step in a
comment and needed a maintainer to resolve uncertain writes.

### Module contract

```toml
[acme.modules.spec_issues]
enabled = true
comment_on_skip = true
outside_tools = ["Trellis", "gh-aw"]
```

- The module is optional. If it is omitted or disabled, existing configs and rendered
  output do not change.
- `outside_tools` is optional, and turns on the [outside tools list](#the-outside-tools-list) check. It
  lists the tools that the check looks for in spec text. An empty list turns on the check
  without that search. If the setting is omitted, the check works as before.
- Each name in `outside_tools` is unique, ignoring case. It has 1 to 64 letters, digits,
  spaces, dots, hyphens or underscores, and starts and ends with a letter or digit.
- `comment_on_skip` is optional and defaults to `false`. It adds
  [comments on skipped issues](#comments-on-skipped-issues).
- It owns `.github/workflows/acme-spec-issues.yml` and
  `.github/acme/spec-issues.py`. The script holds all the logic; the workflow only
  runs it. Render, sync, removal and read-only doctor follow the existing module
  rules in [spec 0027](0027-module-scoped-composition.md).
- Render the repository from `acme.repository`. The module declares the `needs-spec`,
  `task` and `documentation` labels and needs no other module.
- The module works with every other module disabled. Its files do not name another module.
  A module that builds on it declares `needs = ["spec-issues"]`; this module does not
  change for it.
- It uses no model, stored secret or compiled agent input.
- The project's own instructions decide what a merged spec authorizes. References to
  `AGENTS.md` in this spec describe Acme's own policy.

**Adoption turns it on.** The workflow runs after a project enables the module and
merges the synced files. A release of Acme does not enable it anywhere, including in
Acme's own repository. A project that wants the check to stop a merge must also make
`Spec issues` a required check; the module does not change rulesets. A project that enables
`outside_tools` also makes its declared [behavioral evidence checks](#behavioral-evidence-before-merge)
required. Enabling the setting without those checks adds a declaration check, not the
complete evidence gate.

## Issue identity and completion

| Record | Scope | Completion |
| --- | --- | --- |
| Spec-authoring issue, for an issue with `needs-spec` | Produce the named, reviewable specification | Human merges its specification PR to the default branch |
| Implementation issue | Deliver bounded work in the accepted spec | Human merges its implementation PR to the default branch |
| Optional tracking issue | Coordinate multiple tasks | Its own stated completion checks |

The spec PR closes the authoring issue only. The implementation PR closes the
implementation issue, and links the spec PR and authoring issue without closing
keywords. Closing an issue does not prove a spec merge or an implementation merge.

The implementation issue exists before the spec merges, but it adds no scope or
approval. Until the merge, the [merged-spec route](../../AGENTS.md#merged-specs) does
not cover it, so it needs no `blocked` label for that reason. If the owner rejects the
spec, the author closes the issue as not planned.

## The implementation issue line

Each spec has a line with this form:

```markdown
Implementation issue: https://github.com/OWNER/REPO/issues/NUMBER
```

- The label can be bold, a list item or the plural `Implementation issues`. The value
  can be a Markdown link, and can name more than one issue.
- A spec that needs no implementation says `Implementation issue: none, REASON`.
- Ignore text in code blocks and HTML comments.

The check runs on each PR. It looks at each Markdown file under `docs/specs/` that the
PR adds, edits or renames, except `README.md`. It fails when:

- the line or its link is missing, or `none` has no reason;
- a named issue does not exist, is a PR or is in another repository;
- the PR adds the spec and a named issue is closed; or
- the check cannot read an issue. Report that as unreadable, not as missing.

An edited spec can name closed issues, because corrections must stay easy. If all of
them are closed, the check gives a warning. It cannot tell a correction from new work;
the reviewer decides that. Older specs need the line only when a PR edits them.

The check does not run when only the issue changes. Run it again after such a change.

## Prerequisites and "blocked by" links

A spec can have a `Prerequisites` section. After a spec change reaches the default
branch, the second job adds a "blocked by" link from each open implementation issue to
each open issue that the section links with a full URL. The PR check fails if a listed
issue in this repository does not exist, and shows the links that the merge will add.

- Skip links that exist. A repeated run changes nothing, so a failed run needs only a
  rerun. If GitHub loses a response, read the links again before reporting a failure.
- Do not link a spec's implementation issues to each other.
- Warn about a prerequisite PR or an issue in another repository, and do not link it.
- An entry without a link, such as manual evidence, stays in the spec for a person.
- Never remove a link. If an amendment drops a prerequisite, remove its link by hand.

The job does not add the `blocked` label. A link shows the current state of its
blocker; a label needs a person to remove it. Keep the label for explicit pauses and
blockers without an issue. No link is authorization evidence, and no missing link
proves readiness. The assigning agent still does the checks in `AGENTS.md`, including
open "blocked by" links.

## The `needs-spec` label

A project can label an issue `needs-spec` while its design is open. A merged spec that names
the issue settles that, so the second job removes the label.

An active `needs-spec` label blocks agent assignment for every task type, including
spec authoring. A canonical marker, merged spec or owner approval does not waive
the label. Authoring issues use `task` and `documentation`, with the standalone
`Task type: spec-authoring` marker and no `needs-spec`; the source implementation
issue keeps `needs-spec` until its design is settled. The documentation label is
not an assignment gate.

- Remove it only from an open issue that a changed spec names now, and that no spec named at
  the commit before the push. A later correction to the spec then does not undo a label that
  a person added again. If an amendment settles such a label, remove it by hand.
- Add the "blocked by" links first. If a link for the issue fails, leave the label. The issue
  then does not look ready before its blockers are visible.
- If the issue does not have the label, do nothing. This covers a project that does not use
  the label, and a rerun. If GitHub loses a response, read the labels again before reporting
  a failure.
- The PR check shows the labels that the merge will remove.

Who added the label does not matter for its removal. Another tool that also removes the label causes no error. To hold an issue after its
spec merges, use `blocked`.

Removal says that a merged spec names the issue. It is not approval or proof of readiness.

## The outside tools list

A spec can rely on how another tool behaves. If that belief is wrong, the implementation
stops or does the wrong thing. For example, spec 0032 said that sync stops on every edit
except an action pin, and also that it continues when a Trellis check passes. That check
accepts one more kind of edit, so both rules could not hold. Nobody found this until a
builder stopped in [#496](https://github.com/tylerbutler/acme/pull/496).

A spec therefore links each tool-dependent rule to a test that runs the real tool and to
the project CI check that runs that test:

```markdown
## Outside tools

- Trellis: claim "Acceptance 6"; pin `modules/release-intent/module.toml`; test `tests/trellis_sync_rules.rs`; check "Spec tool evidence"
- GitHub Actions: claim "Trigger and permissions"; untested, live-only, the order of queued runs needs a live repository
```

- **Claim:** the section or acceptance scenario that states the rule being tested. Use one
  entry for each claim; a tool can appear in more than one entry.
- **Pin:** the file that selects the tool's version. The spec does not repeat the version,
  and the test reads this file to select the version that it runs. A pin file need not
  contain the tool's name; files such as `.python-version` and `.nvmrc` are valid.
- **Test:** a file that checks the spec's claims against that version. An entry can name more
  than one, separated by commas.
- **Check:** the name of a dedicated project CI job that runs the listed tests. A green
  aggregate CI result is not a substitute for this evidence.
- **Untested:** only for a claim that requires a live service and cannot be tested before
  the merge. Use the literal `untested, live-only, REASON`. Missing local tools, download
  failures, CI cost and missing implementation are not reasons to use this exception.
- **No outside tools:** write `None, REASON` instead of a list.

Tested entries use the fixed field order `claim`, `pin`, `test`, `check`, separated by
semicolons. Quote the claim and check names, and put paths in inline code. Untested entries
use `claim`, then the untested declaration. Each entry occupies one line, and each name,
reference and reason is nonblank. The claim reference is for the reviewer; the check does
not interpret the rule's prose.

An outside tool is a program, action or service that the project does not build. Do not list
one that the spec only mentions.

**When the section is required.** The PR must add it when the spec is new, or when the edit
names an open implementation issue that the spec did not name before. Such an edit adds work.
A spec whose line says `none` does not need the section.

| Finding | Result |
| --- | --- |
| The section is required, and it is missing or empty | Fail |
| The spec has more than one `Outside tools` section | Fail |
| An entry has the wrong format, or `None` or `untested` has no reason | Fail |
| A tested entry has no claim reference or CI check name | Fail |
| A pin file or test file is not a regular file in the PR's commit | Fail |
| An untested entry lacks the literal `live-only` marker | Fail |
| An entry is a valid live-only exception | Warning: the claim remains unverified and needs owner review |
| The spec has no section, and it is not required | Warning |
| The spec mentions a tool from `outside_tools` that its section does not list | One warning for each tool |

The search for mentions ignores case and matches whole names. It skips code blocks, HTML
comments, URLs and the section itself. This is a warning because a mention is often not a
claim, and a false failure would block a correct spec.

- The check reads files from the PR's commit. It never runs a listed test or tool, because it
  runs on PRs from forks. The project's own CI runs the tests with its fixed commands,
  never with command text from the spec.
- Messages give the spec and the entry's position, not the entry's text. They can give a name
  from `outside_tools`, because that comes from the config.
- The link job does not read the section.

### Behavioral evidence before merge

For each tested entry, the declared project CI check must pass for the spec PR's current
revision before the spec merges. The declaration check and this execution check are
separate requirements. The project owns the CI jobs and makes their check names required
through its normal ruleset configuration. Acme does not create arbitrary test jobs, read
their logs as proof, or change rulesets.

- Run the real tool at the version selected by the listed pin. Report the resolved version
  and which listed tests ran.
- Fail if a required tool is missing, its download fails, the resolved version differs from
  the pin, a listed test fails or is skipped, or a tested entry has no executed test.
- A skipped job, an old successful run, or a successful job that did not run the listed tests
  is not evidence. Refresh the run after changes to the spec, tests or pin.
- Run in ordinary unprivileged PR CI, including for fork PRs. Do not use the link job,
  repository secrets or a privileged workflow to run the tests.
- If no tested entry needs evidence, report that explicitly. This is not a skipped required
  test. Live-only exceptions remain visible even when all tested entries pass.

The author supplies focused behavioral tests, not just a tool smoke test. For a rule that
promises to preserve edits, test both what the tool's check accepts and what its next
operation writes or deletes. For other rules, test the relevant failure boundary.

For the failure in #496, change `TRELLIS_VERSION`, run the pinned Trellis's check, then
generate. The original rule claimed that only action-pin edits could survive the manual
edit check, but Trellis accepts a version edit that generation replaces. A test of that
original rule must fail. The corrected rule and its test must agree on the version
exception. [#504](https://github.com/tylerbutler/acme/pull/504) demonstrates this test design;
it is an example, not a prerequisite of this amendment.

When a known counterexample motivates a spec change, record the command and result that
reject the original rule, then the command and result that accept the corrected rule.
The reviewer checks that these results cover the named claim and the current revision.
Neither file existence nor the test's name proves coverage.

**Where the tests go.** A listed test must be in the spec's PR or already on the default
branch. It needs no Acme implementation: it can run the tool directly, or run a small model of
the spec's rules against the tool. [#504](https://github.com/tylerbutler/acme/pull/504) is an
example. In Acme's own `AGENTS.md`, permit a spec-authoring task to add the tests that its
spec lists and their ordinary PR CI integration. It still cannot change other product code,
activate automation, or hotfix installed managed files. Follow the existing source and
released-version upgrade rules when CI integration uses managed assets.

**Live-only exceptions.** The owner reviews the reason and decides whether to accept the
remaining gap before merging. A runnable local-tool claim needs a test, not an exception.
The declaration check verifies the marker and reason, not whether the reason is true.

**Limits.** The declaration check proves that the referenced files and fields exist.
Project CI supplies execution evidence. The reviewer still decides whether the tests cover
the claims, whether an exception is genuinely live-only, and whether the list is complete.
This design can expose a contradiction such as #496; it does not prove every spec correct.

| Alternative | Decision and tradeoff |
| --- | --- |
| List claims, pins, tests and required project CI checks | Selected: separates declarations from behavioral evidence and works with any test framework |
| Require test-file paths without execution evidence | Rejected: an unused or skipped test would not expose the failure in #496 |
| Ask a model to review each spec | Rejected as a gate: in five trial reviews of two specs, none found the problem that later affected the build |
| Fail on an unlisted mention | Rejected: a mention is often not a claim |
| Repeat the version in the spec | Rejected: it goes out of date when the pin changes |
| Run listed commands in the declaration or link job | Rejected: the project owns its test commands and unprivileged CI environment |

Older specs need no change now. An edit that adds work to one adds the section.

## Open spec issues

Each open issue that needs a spec has a spec-authoring issue that blocks it. A job keeps this
true without a person.

The job runs when someone adds `needs-spec` to an issue, and every six hours. The schedule is
necessary because GitHub starts no workflow for a label that `GITHUB_TOKEN` adds, and Intake adds
labels that way. Each run checks all open issues with `needs-spec`, so a later run repairs a
missed event or a failure. This includes issues that had the label before the project adopted
the job.

### Eligible issues

The issue with the label is the **source issue**. For each one, use the first row that applies:

| Case | Result |
| --- | --- |
| It is a spec-authoring issue, or has the `tracking` label | Skip |
| The last person who added `needs-spec` has no write access to the repository | Skip |
| An open spec issue for it exists | Add the link if it is missing |
| A closed spec issue for it exists, and no open one | Skip. Closing the spec issue is how a person declines it |
| A spec on the default branch, or in an open PR, names it as an implementation issue | Skip, and report that the label can be stale or that the spec needs an amendment |
| None of these | Create the spec issue and add the link |

- Accept a label from `github-actions[bot]`, because Intake uses it. An issue form adds its
  labels as the author, so the second row stops an outside author from creating extra issues.
- If the job cannot complete a check for an issue, create nothing for it, report it as
  unreadable and continue with the others. The run then fails.
- A spec issue belongs to the source if it has the `Task type: spec-authoring` marker and either
  blocks the source or has the line `Spec for: SOURCE_URL`. Trust that line only in an issue
  that `github-actions[bot]` opened.
- List issues through the REST API, not search, because the search index can be late.

### Comments on skipped issues

The job summary always gives the reason for a skip. With `comment_on_skip` on, the job also
comments on the source issue in the two cases that need a person:

| Case | Comment |
| --- | --- |
| The person who added `needs-spec` has no write access | No spec issue was opened, because someone without write access added the label. To continue, a maintainer removes `needs-spec` and adds it again. |
| A spec already names the issue | No spec issue was opened, because a spec names this issue. The comment links the spec, or its open PR. A maintainer removes `needs-spec` if the spec settles the issue, or opens a spec issue for an amendment. |

- Use fixed text. Do not mention anyone or copy text from the issue, the label event or a spec.
- Put a hidden marker with the reason in the comment. Write one comment for each issue and
  reason, and find earlier comments by the marker and the author `github-actions[bot]`.
- Write at most 10 comments in a run. The next run continues.
- If GitHub rejects a comment, for example on a locked issue, report it and continue with the
  other issues. The run then fails.

### The new issue

- **Title:** `[spec] ` and the source title, without a leading tag such as `[idea]`. Remove
  control characters, and shorten the title to 200 characters.
- **Labels:** `task` and `documentation`, without `needs-spec`. If either creation label
  does not exist, the job fails before it
  creates an issue.
- **Body:** this fixed text, with only the source URL and number filled in:

```markdown
Task type: spec-authoring

Spec for: SOURCE_URL

### Goal

Settle the design for #NUMBER in a new or amended spec.

### Acceptance scenarios

- The spec settles each open decision and each gap listed on #NUMBER.
- It covers each acceptance scenario of #NUMBER, or says why one changed.
- It defines bounded implementation work and names #NUMBER as an implementation issue.

### Spec and prerequisites

This task blocks #NUMBER.

### Non-goals

Implementation, and the exclusions in #NUMBER.

### Risks and human gates

The owner reviews and merges the spec.
```

The job does not copy the source body or comments, because anyone can write them. It assigns
nobody and starts no build.

Creation and linking do not remove `needs-spec` from the source or replace its native
"blocked by" link. Authoring without the label still needs no prospective spec or spec
PR, subject to the existing marker, role and other eligibility checks in spec 0006.

### Limits and recovery

- Only one run at a time works on the repository. A waiting run can replace another waiting
  run, because each run checks every issue.
- A run creates at most 10 issues, oldest source first. The next run continues.
- If a link fails, the next run adds it. If GitHub loses the response to a create request, the
  run fails and does not retry it. The next run finds the issue.
- The job summary lists each issue that the run created, linked or skipped, with the reason.
- GitHub starts no workflow for an issue that `GITHUB_TOKEN` opens. Intake does not run on it, and
  the job cannot start itself.

Without this module, the person who adds `needs-spec` opens the spec-authoring issue and adds the
"blocked by" link.

## Trigger and permissions

- The check uses the `pull_request` event with read-only permissions, so it also works
  for PRs from forks. It has no path filter, because a required check that does not run
  blocks the PR.
- The link job uses the `push` event on the default branch, with `issues: write`. The
  job can write only "blocked by" links and the removal of `needs-spec`. It never adds a
  label, or creates, edits or closes an issue.
- The job that opens spec issues uses the `issues` event, type `labeled`, for `needs-spec` only,
  and the `schedule` event. It has `issues: write`, `contents: read` and `pull-requests: read`. It
  checks out the default branch. It can write only new spec issues, "blocked by" links and,
  with `comment_on_skip` on, the fixed comments. It reads specs from open PRs as data and never checks them out.
- All jobs use the repository `GITHUB_TOKEN` and SHA-pinned Actions. Treat spec text as
  untrusted data, and do not print it, because Actions reads commands from logs.

## Rollout and compatibility

Update the authoring form in the `issue_forms` module to distinguish authoring checks
from implementation checks. Update Acme's `AGENTS.md`. The hard-block amendment
below adds bounded Build-cloud source changes; otherwise Intake, Build-cloud and
installed compiled outputs remain unchanged. Changes in `acme-template` need a separate task.

Until a project adopts the module, authors follow the same rule by hand. No
retrospective migration follows from this spec.

## Acceptance scenarios

1. **New spec:** A PR that adds a spec passes only if each named issue is an open issue
   in the repository, or the spec gives a reason for `none`. Each failure names the spec
   and the correction.
2. **Edited spec:** A correction passes while the line stays valid. Only closed issues
   give a warning. A PR that changes no spec passes without GitHub requests.
3. **Prerequisites:** The merge adds one "blocked by" link for each open prerequisite
   issue. A rerun, an existing link and a lost response make no duplicate. A failed write
   is visible, and a rerun repairs it.
4. **Authority:** The PR check has no write permission. The link job can write only
   "blocked by" links and the removal of `needs-spec`.
5. **Module behavior:** Fixtures for two repositories render only the module's files
   with the correct repository. Omitted and disabled configs keep existing bytes. Repeat
   sync is clean, edited files block sync, disabling the module removes only unchanged
   owned files, and doctor reports drift without writes.
6. **Compatibility:** Local fake-GitHub tests and `just check` pass.
7. **Label:** The merge that first names an issue adds its links, then removes `needs-spec`.
   A failed link leaves the label. A later edit, a missing label and a rerun write nothing.
8. **Composition:** A config with only this module renders and works. Enabling or disabling
   another module does not change this module's files.
9. **Open spec issues:** Each eligible issue gets one linked spec issue with the fixed body,
   whether a person, a form or Intake added the label. Each other row of the table creates
   nothing and gives its reason.
10. **Recovery:** After a failed link, a lost create response, a repeated event or a run that
    reached its limit, later runs leave one spec issue and one link for each source.
11. **Untrusted text:** An outside author cannot make the job create an issue. A hostile title,
    body or comment cannot change the new issue's body, labels or target, or add a command to
    the log.
12. **Comments:** With `comment_on_skip` on, each of the two cases gets one fixed comment, and a
    rerun adds none. When the setting is off or omitted, the job writes no comment.
13. **Outside tools, required:** A new spec without the section fails. An edit that names a new
    open implementation issue also fails without it. Another edit gives a warning, and a spec
    whose line says `none` passes.
14. **Outside tools, entries:** Each failure in the table names the spec and the entry's
    position. A path outside the repository and a symlink fail. Valid pin files without a
    tool name pass, and multiple claims about one tool can name different tests and checks.
15. **Outside tools, mentions:** An unlisted tool from the config gives one warning. A listed
    tool, a code block, a URL and part of a longer word give none.
16. **Behavioral evidence:** A project-owned required CI check runs the declared tests at the
    listed pin for the current revision. A missing tool, failed download, wrong version,
    failed or skipped test, or no executed test for a tested entry fails that check.
    An old result or a skipped job does not satisfy the evidence requirement.
17. **Failure boundary:** A focused test of a preservation claim checks accepted edits against
    actual generated output. For the #496 counterexample, the original version-edit rule
    fails and the corrected rule passes. The handoff gives the commands and observed results.
18. **Live-only gap:** An untested entry without `live-only` or a reason fails the declaration
    check. A valid entry warns and stays unverified; owner review rejects the exception for
    a runnable local-tool claim. No test execution is reported for the live-only claim.
19. **Outside tools, compatibility:** Without `outside_tools`, results and output do not
    change. An empty list enables the requirement without mention search. The Rust model
    and schema reject the same invalid names. The declaration check runs no listed test,
    and the link and issue-opening jobs do not consume the evidence declarations.

Offline evidence does not establish real event delivery or token capabilities.

## Outside tools

- GitHub: claim "Trigger and permissions"; untested, live-only, real event delivery needs a live repository

## `needs-spec` hard assignment block

### Prerequisites

Human merge of this amendment and the matching
[spec 0006 amendment](0006-m5-agent-modules-contract.md#needs-spec-hard-assignment-block)
precedes #539. The existing spec-authoring marker, fixed issue payload, required-label
check, deduplication and native prerequisite-link behavior are in the checkout.
No new earlier implementation task or live acceptance run is required.

### Bounded implementation and evidence

[#539](https://github.com/tylerbutler/acme/issues/539) delivers both amendments in one
bounded implementation PR. Change the creation payload and required-label check in
`modules/spec-issues/assets/spec-issues.py`, declare `documentation` alongside the
retained `task` and source `needs-spec` labels in `modules/spec-issues/module.toml`,
and change `modules/issue-forms/assets/spec-request.yml` to use `task` and
`documentation` without `needs-spec`. Preserve the form's canonical marker.
Declare the same `documentation` label in `modules/issue-forms/module.toml`, with
identical color and description in both modules. This extends the issue-forms label
list in [spec 0027](0027-module-scoped-composition.md#module-owned-labels-and-independent-forms-approved-resource-amendment);
either module must work alone, and their combined labels must remain conflict-free.
Include the helper/prompt changes and checks named in spec 0006, focused existing
tests/rendered fixtures and matching shared guidance. Do not redesign creation,
deduplication, skip rules, source labels or prerequisite links.

Extend `tests/test_spec_issues.py` to assert the new fixed creation labels, fail
before creation when either `task` or `documentation` is unavailable, and preserve
the source's `needs-spec` label and native blocker link. Retain existing checks for
last-labeler access, authoring/tracking skips, open/closed deduplication, specs on the
default branch or in open PRs, unreadable evidence, repeated runs and write recovery.
The post-merge source-label removal and prerequisite-link behavior stay unchanged.
Extend `tests/module_portability.rs` and the existing rendered fixtures to cover
the form's marker/labels and `documentation` declarations with each module alone
and both enabled.
Run `python3 -m unittest discover -s tests -p 'test_spec_issues.py'`, the helper and
rendered-fixture checks in spec 0006,
`cargo test --locked --test module_portability` and `just check`; record results at #539's
revision. Do not add tests that duplicate CI policy.

The released helper and current bundled form/payload still use the old exception
and authoring labels. This documentation-only PR defines the correction; #539
implements it in bundled sources. Keep installed managed assets, ownership hashes
and the live version pin unchanged until a separate released-version upgrade.
Do not bulk relabel existing issues or change workflow triggers, permissions,
enablement or build routes.

## Implementation tasks

[#539](https://github.com/tylerbutler/acme/issues/539) implements the
[hard assignment block](#needs-spec-hard-assignment-block) and the matching spec 0006
amendment with the bounded sources and regression evidence above.

[#508](https://github.com/tylerbutler/acme/issues/508) adds the
[outside tools list](#the-outside-tools-list) declaration check: the setting, schema,
script, workflow argument and offline tests. It updates `README.md`, `docs/adoption.md`,
`AGENTS.md` and the authoring form to require the separate project CI evidence gate,
claim-to-test mapping, failure-boundary tests and restricted live-only exceptions.
Its focused fixtures demonstrate the declaration check and the project-owned execution
check, including failure, skip, missing-tool, wrong-version and zero-test cases. It adds a
changelog entry in the same PR. It does not build a universal test runner, inspect CI policy,
change rulesets, or turn the setting on in Acme's own repository.

[#442](https://github.com/tylerbutler/acme/issues/442) adds the `needs-spec` removal, its
offline tests and the matching `AGENTS.md` text in one PR. It changes no config.

[#505](https://github.com/tylerbutler/acme/issues/505) adds the job that opens spec issues, its
labels, the `comment_on_skip` setting and schema, and its offline tests in one PR. It updates `README.md`,
`docs/adoption.md` and the matching `AGENTS.md` text, and adds a changelog entry that tells users
about the new write access and the issues that the first run opens.

[#335](https://github.com/tylerbutler/acme/issues/335) is complete. It delivers the module,
schema, workflow, script, offline tests, authoring form and guidance in one PR.
Acme's own adoption is a later config change, after a release
contains the module. Track completion of the capability in
[#182](https://github.com/tylerbutler/acme/issues/182).

Opening implementation issues, automatic assignment, retroactive migration, new approver
policy, dispatch and enforcement-gap repair are out of scope.
