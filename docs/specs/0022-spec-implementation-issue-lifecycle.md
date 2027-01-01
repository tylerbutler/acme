# Separate specification and implementation issues

**Status: owner-selected design decisions for
[#177](https://github.com/tylerbutler/acme/issues/177); merged through
[#178](https://github.com/tylerbutler/acme/pull/178).
Amended for [#410](https://github.com/tylerbutler/acme/issues/410) to match the
[merged-spec rules](../../AGENTS.md#merged-specs), and for
[#335](https://github.com/tylerbutler/acme/issues/335) to replace the post-merge
handoff with a PR check. Amended for
[#442](https://github.com/tylerbutler/acme/issues/442) to remove a stale `needs-spec`
label, and for [#507](https://github.com/tylerbutler/acme/issues/507) to add the
[outside tools list](#the-outside-tools-list). Merging an amendment authorizes its task in
[Implementation tasks](#implementation-tasks).**

Implementation issues: https://github.com/tylerbutler/acme/issues/335, https://github.com/tylerbutler/acme/issues/442,
https://github.com/tylerbutler/acme/issues/508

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
"blocked by" links for the prerequisites and removes a stale `needs-spec` label. Neither
job uses a model. Deliver both as one optional Acme module that any project can adopt.

| Alternative | Decision and tradeoff |
| --- | --- |
| Name the issue in the spec before the merge | Selected: a small read-only check; the author must open the issue first |
| Create the issue after the merge | Rejected: needs a signal, duplicate protection, recovery from uncertain writes and issue-creation authority |
| Keep one issue open through implementation | Rejected: does not represent completion of the authoring task |
| Extend Intake or restore the dispatch coordinator | Rejected: adds inference or execution authority to a tracking operation; specs 0010/0011 are retired |

On 2026-12-29 the owner replaced the post-merge handoff that this spec first
selected. That design made one issue for each source issue, recorded each step in a
comment and needed a maintainer to resolve uncertain writes.

### Module contract

```toml
[acme.modules.spec_issues]
enabled = true
outside_tools = ["Trellis", "gh-aw"]
```

- The module is optional. If it is omitted or disabled, existing configs and rendered
  output do not change.
- `outside_tools` is optional, and turns on the [outside tools list](#the-outside-tools-list) check. It
  lists the tools that the check looks for in spec text. An empty list turns on the check
  without that search. If the setting is omitted, the check works as before.
- Each name in `outside_tools` is unique, ignoring case. It has 1 to 64 letters, digits,
  spaces, dots, hyphens or underscores, and starts and ends with a letter or digit.
- It owns `.github/workflows/acme-spec-issues.yml` and
  `.github/acme/spec-issues.py`. The script holds all the logic; the workflow only
  runs it. Render, sync, removal and read-only doctor follow the existing module
  rules in [spec 0027](0027-module-scoped-composition.md).
- Render the repository from `acme.repository`. The module declares no labels and
  needs no other module.
- The module works with every other module disabled. Its files do not name another module.
  A module that builds on it declares `needs = ["spec-issues"]`; this module does not
  change for it.
- It uses no model, stored secret or compiled agent input.
- The project's own instructions decide what a merged spec authorizes. References to
  `AGENTS.md` in this spec describe Acme's own policy.

**Adoption turns it on.** The workflow runs after a project enables the module and
merges the synced files. A release of Acme does not enable it anywhere, including in
Acme's own repository. A project that wants the check to stop a merge must also make
`Spec issues` a required check; the module does not change rulesets.

## Issue identity and completion

| Record | Scope | Completion |
| --- | --- | --- |
| Spec-authoring issue, optional | Produce the named, reviewable specification | Human merges its specification PR to the default branch |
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

- Remove it only from an open issue that a changed spec names now, and that no spec named at
  the commit before the push. A later correction to the spec then does not undo a label that
  a person added again. If an amendment settles such a label, remove it by hand.
- Add the "blocked by" links first. If a link for the issue fails, leave the label. The issue
  then does not look ready before its blockers are visible.
- If the issue does not have the label, do nothing. This covers a project that does not use
  the label, and a rerun. If GitHub loses a response, read the labels again before reporting
  a failure.
- The PR check shows the labels that the merge will remove.

Who added the label does not matter. The module does not declare it, because it never adds
it. Another tool that also removes the label causes no error. To hold an issue after its
spec merges, use `blocked`.

Removal says that a merged spec names the issue. It is not approval or proof of readiness.

## The outside tools list

A spec can rely on how another tool behaves. If that belief is wrong, the implementation
stops or does the wrong thing. For example, spec 0032 said that sync stops on every edit
except an action pin, and also that it continues when a Trellis check passes. That check
accepts one more kind of edit, so both rules could not hold. Nobody found this until a
builder stopped in [#496](https://github.com/tylerbutler/acme/pull/496).

A spec therefore lists each outside tool that its rules depend on, with a test that runs the
real tool:

```markdown
## Outside tools

- Trellis: pin `modules/release-intent/module.toml`, test `tests/trellis_sync_rules.rs`
- GitHub Actions: untested, the order of queued runs needs a live repository
```

- **Pin:** the file that selects the tool's version. The spec does not repeat the version,
  so the two cannot disagree, and a test that reads the pin also runs after an upgrade.
- **Test:** a file that checks the spec's claims against that version. An entry can name more
  than one, separated by commas.
- **Untested:** for a claim that no test can check before the merge. Give the reason.
- **No outside tools:** write `None, REASON` instead of a list.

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
| A pin file or test file is not a regular file in the PR's commit | Fail |
| The pin file does not contain the tool's name, ignoring case | Fail |
| An entry is `untested` | Warning, so that the person who merges sees the risk |
| The spec has no section, and it is not required | Warning |
| The spec mentions a tool from `outside_tools` that its section does not list | One warning for each tool |

The search for mentions ignores case and matches whole names. It skips code blocks, HTML
comments, URLs and the section itself. This is a warning because a mention is often not a
claim, and a false failure would block a correct spec.

- The check reads files from the PR's commit. It never runs a listed test or tool, because it
  runs on PRs from forks. The project's own CI runs the tests.
- Messages give the spec and the entry's position, not the entry's text. They can give a name
  from `outside_tools`, because that comes from the config.
- The link job does not read the section.

**Where the tests go.** A listed test must be in the spec's PR or already on the default
branch. It needs no Acme implementation: it can run the tool directly, or run a small model of
the spec's rules against the tool. [#504](https://github.com/tylerbutler/acme/pull/504) is an
example. In Acme's own `AGENTS.md`, permit a spec-authoring task to add the tests that its
spec lists and the CI step that runs them. It still cannot change other code.

**Limits.** The check proves that a test exists. It does not prove that the test covers each
claim, that CI runs it, or that the list is complete. The reviewer decides that.

| Alternative | Decision and tradeoff |
| --- | --- |
| List tools and tests in the spec | Selected: small, needs no model, and works with any test framework |
| Ask a model to review each spec | Rejected as a gate: in five trial reviews of two specs, none found the problem that later affected the build |
| Fail on an unlisted mention | Rejected: a mention is often not a claim |
| Repeat the version in the spec | Rejected: it goes out of date when the pin changes |
| Run the tests in this workflow | Rejected: it would run code from a PR, and needs each project's tools |

Older specs need no change now. An edit that adds work to one adds the section.

## Trigger and permissions

- The check uses the `pull_request` event with read-only permissions, so it also works
  for PRs from forks. It has no path filter, because a required check that does not run
  blocks the PR.
- The link job uses the `push` event on the default branch, with `issues: write`. The
  script can write only "blocked by" links and the removal of `needs-spec`. It never adds a
  label, or creates, edits or closes an issue.
- Both use the repository `GITHUB_TOKEN` and SHA-pinned Actions. Treat spec text as
  untrusted data, and do not print it, because Actions reads commands from logs.

## Rollout and compatibility

Update the authoring form in the `issue_forms` module to distinguish authoring checks
from implementation checks. Update Acme's `AGENTS.md`. Do not change Intake,
Build-cloud or their compiled outputs. Changes in `acme-template` need a separate task.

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
9. **Outside tools, required:** A new spec without the section fails. An edit that names a new
   open implementation issue also fails without it. Another edit gives a warning, and a spec
   whose line says `none` passes.
10. **Outside tools, entries:** Each failure in the table names the spec and the entry's
    position. A path outside the repository and a symlink fail. An `untested` entry gives a
    warning.
11. **Outside tools, mentions:** An unlisted tool from the config gives one warning. A listed
    tool, a code block, a URL and part of a longer word give none.
12. **Outside tools, compatibility:** Without `outside_tools`, results do not change. The Rust
    model and the schema reject the same invalid names. The check runs no listed test.

Offline evidence does not establish real event delivery or token capabilities.

## Outside tools

- GitHub: untested, offline tests use a fake API, and real events need a live repository

## Implementation tasks

[#508](https://github.com/tylerbutler/acme/issues/508) adds the [outside tools list](#the-outside-tools-list) check: the
setting, schema, script, workflow argument and offline tests, with updates to `README.md`,
`docs/adoption.md`, `AGENTS.md` and the authoring form, and a changelog entry, in one PR. It
does not turn the setting on in Acme's own repository.

[#442](https://github.com/tylerbutler/acme/issues/442) adds the `needs-spec` removal, its
offline tests and the matching `AGENTS.md` text in one PR. It changes no config.

[#335](https://github.com/tylerbutler/acme/issues/335) is complete. It delivers the module,
schema, workflow, script, offline tests, authoring form and guidance in one PR.
Acme's own adoption is a later config change, after a release
contains the module. Track completion of the capability in
[#182](https://github.com/tylerbutler/acme/issues/182).

Automatic issue creation, automatic assignment, retroactive migration, new approver
policy, dispatch and enforcement-gap repair are out of scope.
