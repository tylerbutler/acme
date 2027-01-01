# Upgrade the factory config with sync

**Status: draft.** This spec replaces the "no automated migration" rule in
[spec 0035](0035-factory-config-v1.md) and the matching non-goal in
[spec 0033](0033-managed-config-settings.md). Their other rules still apply.

Implementation issue: https://github.com/tylerbutler/acme/issues/448

## Goal

A project moves to a newer Acme by running `acme sync` with that version. Sync updates
`factory/factory.toml` across every release in between. A person fills in only the settings
that need a decision, then reviews the diff.

Five releases from 0.9 to 0.16 had breaking entries, and some later removals did not change
`schema_version`. Each one needed a manual edit in each project.

## Prerequisites

None.

## Selected approach

Each config change ships with a small data file, built into the binary. Sync applies the
files that are newer than the project's pin.

| Alternative | Decision and tradeoff |
| --- | --- |
| Data files with a fixed set of operations | Selected: easy to review and test, and the preview describes exactly what sync does. It cannot restructure settings, such as merging two lists into one. |
| A Rust function for each change | Rejected: it can do anything, but each one is custom code, and its description can drift from its behavior |
| Data files plus Rust functions for hard cases | Rejected for now: two mechanisms before any supported change needs the second |

The owner selected data files on 2026-12-30. The owner also decided that sync converts what
it can and then stops when a change needs a decision, and that upgrades start at 0.14.0.

## Upgrade records

A record is a TOML file under `migrations/`. The PR that changes the config contract adds it.

```toml
last_version = "0.15.0"
summary = "Issue management no longer creates trackers for specs."

[[change]]
remove = "modules.issue_management.coverage"
```

`last_version` is the newest release that still has the old contract. It is known when the
PR is written, so the release process does not edit records. A record applies when the
project's pin is `last_version` or older. [Dev builds](#dev-builds) have one more rule.

Paths are TOML keys relative to `[acme]`. They name tables and settings, not array items.
Each change has exactly one operation:

| Operation | Form | Effect |
| --- | --- | --- |
| Remove | `remove = "PATH"` | Delete the setting or table |
| Rename | `rename = "PATH"`, `to = "PATH"` | Move the setting or table and keep its value |
| Replace | `replace = "PATH"`, `from = VALUE`, `to = VALUE` | Change the value only if it equals `from` |
| Ask | `ask = "PATH"`, `message = "TEXT"` | Report a newly required setting that is absent. Never write a value. |
| Notice | `notice = "TEXT"` | Report a behavior change that needs no config edit |

- Any change can add `when = "PATH"`. It then applies only if that setting exists.
- Remove, rename and replace do nothing if the old setting is absent.
- If both paths of a rename exist, the upgrade fails and writes nothing.
- Use `ask` only for a setting that validation requires. Use `notice` for an optional one.
- Records apply in `last_version` order, then in file-name order. Changes in a file apply in
  the order written. Each change sees the result of the previous one, including for `when`.
- Unknown fields and invalid records fail the tests, not a user's sync.

## What sync does

| Config pin | `acme sync` |
| --- | --- |
| Equals the binary | Normal sync. No records apply. |
| 0.14.0 or later, older than the binary | Upgrade the config, then continue as below |
| Older than 0.14.0, or `schema_version` is not 2 | Fail with a link to the manual guide. Write nothing. |
| Newer than the binary | Fail as it does today. Write nothing. |

Compare versions by SemVer precedence. See [Dev builds](#dev-builds) for the order of dev
versions. To upgrade, sync:

1. Applies the records in memory and sets `acme.version` to the binary's version.
2. Validates the result. If it is invalid and no `ask` is open, sync fails and writes nothing:
   either the old config was already invalid, or a record is missing.
3. Writes the config file, and prints each change and notice. If there are notices, it also
   tells the user to copy them into the PR description, because the diff does not show them.
4. If an `ask` is open, lists each missing setting with its message, and exits with a failure.
   It does not change generated files, native pins or ownership records.
5. Otherwise, continues with a normal sync.

The pin moves with the settings, so there is no separate progress state. After the person adds
the missing settings, the next sync is a normal one, and validation rejects anything still
missing. If step 5 fails, the upgraded config stays, and a rerun continues from there.

For a project with agent workflows, step 5 stops if no matching compiled inputs were given.
The person then runs `acme compile` with the upgraded config, reviews the result and runs sync
with `--compiled-inputs`, as they do today.

Example:

```text
Upgrading factory/factory.toml from 0.14.0 to 0.18.0
  replaced modules.release_intent.runs_on: "ubuntu-22.04" -> "ubuntu-24.04"
  removed  modules.issue_management.coverage
  notice   Scheduled issue-management runs now write repairs. Remove `schedule` to
           keep manual runs only.
Copy the notices into the PR description. The diff does not show them.
```

`acme sync --check` prints the same report, writes nothing and fails if an upgrade is pending.
It does not check generated files until the config is upgraded.

Other commands never upgrade the config. When the pin is an upgradable older version and the
command fails because of the config or the pin, the error tells the user to run `acme sync`.

## Dev builds

`just trial` builds versions such as `0.18.0-dev.g5920fed`. SemVer compares the commit hash
as text, so a later build can look older, and sync would refuse it. The owner selected a
numbered version on 2026-12-31:

```text
0.18.0-dev.42.g5920fed
```

`42` is the number of commits on `main` since the newest stable release tag. Update
`just trial` to use this form, and its cleanup to recognize both forms. Sync then needs no
special version comparison.

SemVer sorts numbers below text, so an old unnumbered pin looks newer than each numbered
build of the same version. Set such a pin by hand once. `just trial` already writes the pin.

A dev pin does not show whether its build had a contract change from the same release cycle.
For a pin of `X.Y.Z-dev.*`, also apply the records with the highest `last_version` that is
lower than `X.Y.Z`. For example, a `0.18.0-dev` pin gets the 0.17.0 records. Remove, rename
and replace then do nothing if the change was already made, but a notice can appear again.

## Safety

- Sync edits only the file that `--config` names, and only its `[acme]` table. Other root
  tables, comments on kept settings, order and formatting stay the same. Removing a setting
  also removes the comments attached to it.
- The write uses sync's existing protections: no symlinks or special files, a check that the
  file did not change since it was read, and a staged replacement.
- Disabled modules with retained settings are upgraded too, because validation checks them.
- Sync still never downloads another Acme, compiles agents, changes GitHub settings or commits.
- The project approves the upgraded config by reviewing and merging its diff. A notice is the
  only warning for a behavior change, so it must state the effect and how to avoid it.

## Records to include

These cover the known config changes since 0.14.0:

| `last_version` | Change |
| --- | --- |
| 0.14.0 | Replace release intent `runs_on` `ubuntu-22.04` with `ubuntu-24.04` |
| 0.15.0 | Remove `modules.issue_management.coverage` |
| 0.16.0 | Notice, when `modules.issue_management.schedule` exists: scheduled runs now write repairs, and the `ACME_ISSUE_*` activation variables have no effect |
| 0.17.0 | Notice, when `modules.issue_management` exists: if you use issue management, it is now a `gh-aw` workflow. Run `acme compile` and pass the result to `acme sync --compiled-inputs`. Start the workflow as `issue-management.lock.yml`, not `issue-management.yml`. |

Before finishing, compare the config contract at `v0.14.0` with the current one, and add any
change that is missing here.

## Contributor rules

- A PR that removes, renames or newly requires a setting, narrows its accepted values, or
  changes what an existing config does must add a record. Add this rule to `AGENTS.md` and
  `CONTRIBUTING.md`.
- A check rejects a new record with a stale `last_version`, such as when a release ships before
  its PR merges. A record that is absent from the newest release tag must name that release.
  Ignore dev tags in this check.
- Within one release cycle, do not reuse a removed or renamed setting, or a replaced value, for
  something else. A repeated record would change it.
- Released records do not change, except to fix a defect.

## Acceptance scenarios

1. A valid 0.14.0 config that uses `coverage`, `ubuntu-22.04` and `schedule` upgrades in one
   sync. The new config validates, unrelated bytes are the same, and the notice is printed
   with the reminder to copy it into the PR description.
   A second sync is clean.
2. With a test record that has an open `ask`, sync writes the config, names the setting, changes
   no other file and fails. After the setting is added, sync completes.
3. `--check` on an old pin reports the same changes, writes nothing and fails.
4. A rename conflict, an already invalid config, an unsupported pin and an unsafe config file
   each fail with no writes.
5. For each `last_version` in the bundled records, a full example config for that release
   upgrades to a valid config.
6. Sync upgrades a `0.18.0-dev.9` pin with a `0.18.0-dev.42` binary and applies the 0.17.0
   records. With the versions swapped, it fails and writes nothing.

## Non-goals

- Downgrades, and upgrades from before 0.14.0.
- Changes to generated files, native pins or ownership records. Normal sync handles those.
- Interactive prompts, or suggested values for an `ask`.
- Records supplied by a project.
- Detection of every contract change that has no record.

## Left to the builder

- Module layout, record file names, and how records are embedded.
- Exact message wording, within the content rules above.
- How the stale `last_version` check finds the newest release tag.

## Delivery

One task implements the whole spec, with updates to `docs/adoption.md` and `README.md` and an
**Added** changelog entry. It does not change this repository's installed factory. The next
adoption of a released Acme that contains this feature is its first live use.
