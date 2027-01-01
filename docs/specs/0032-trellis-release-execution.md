# Trellis releases

Status: implemented for
[#375](https://github.com/tylerbutler/acme/issues/375) in
[#396](https://github.com/tylerbutler/acme/pull/396). It replaces the earlier
version of this spec and the Trellis requirements in
[spec 0026](0026-release-intent-module.md) and
[spec 0029](0029-multi-target-release-execution.md).

Implementation issue: https://github.com/tylerbutler/acme/issues/482

The owner added [Generation during sync](#generation-during-sync) on 2026-12-31. For
Trellis workflows, it replaces the rule in [spec 0035](0035-factory-config-v1.md) that
toolchain management does not install tools. It also replaces the tool installation non-goal
in [spec 0034](0034-exact-tool-dependencies.md).

## Prerequisites

None.

## Design

Trellis generates its own release workflows, as cargo-dist does. Acme checks
and records them. Two modules select them, alone or together:

| Module | `implementation` | Generated files | Purpose |
| --- | --- | --- | --- |
| `release_intent` | `"trellis"` | `.github/workflows/trellis-pr.yml`, `.github/workflows/trellis-prepare.yml` | Check changelogs; prepare the release PR |
| `release` | `"trellis"` | `.github/workflows/trellis-publish.yml` | Publish the merged release PR |

```toml
[acme.modules.release_intent]
enabled = true
implementation = "trellis"

[acme.modules.release]
enabled = true
implementation = "trellis"
```

Neither module takes other settings. Branches, lifecycles (`hex`, `git_only`
or a mix), tags and signing belong in `gleam.toml`. The project selects the
workflows there:

```toml
[tools.trellis.ci]
workflows = ["pr", "release"]
```

`release` means `prepare` and `publish`. For one module, list `pr` and
`prepare`, or only `publish`.

## Rules

- The project owns the generated files. Acme never edits or adopts them. Only Trellis
  writes them, and sync can run it; see [Generation during sync](#generation-during-sync).
- `acme sync` records the Trellis version and file hashes in
  `factory/external-files.json`, with one entry for each module. A separate entry holds any
  other workflow that Trellis manages, so that sync can protect it.
- The hashes leave out the version of each action and the value of `TRELLIS_VERSION`, because
  other tools can update them. A raw hash from an earlier Acme version stays valid until the
  next sync replaces it.
- `acme sync --check` and `doctor` compare hashes and run no tools.
- Do not record `gleam.toml`: its version changes in every release PR. The
  generated PR workflow finds configuration drift.
- The generated workflows depend on the mise pin, so the pin must exist before they are
  generated. With the toolchain module, sync writes it. Otherwise, the project does.
- If both modules are enabled, both must use Trellis or neither.
- Doctor checks that the repository has each secret that the recorded
  workflows name.
- `trellis_hex` and `[acme.modules.release_intent.trellis]` are removed.
  Sync deletes their unedited Acme-owned files.

## Generation during sync

With `modules.toolchain` enabled, one `acme sync` updates the Trellis pin and the generated
workflows. The person reviews both in the diff. Sync:

1. Checks that `[tools.trellis.ci]` in `gleam.toml` selects the workflows of each enabled
   module.
2. Runs `trellis ci generate --check` with the required version, even if every workflow
   matches its recorded hash. A tool error stops sync before any write.
3. Checks for manual edits, as described below, using the result from step 2.
4. Finishes without writes only if the Trellis pin and record are current, the check in
   step 2 passes, and no other sync changes are needed. Otherwise, saves the checked files'
   hashes in `factory/external-files.json` and marks the record as pending.
5. Makes the other sync changes, including the pin, and writes `factory/managed-files.json`
   last.
6. Runs `trellis ci generate --check` with the required version again. Only exit code 1 leads
   to `trellis ci generate`, without `--force`, and then the check again. Any other failure
   stops sync and reports the tool's error.
7. Records the version and hashes, clears the pending mark, and lists each workflow that
   changed or was deleted.

A clean Trellis state does not skip other planned sync changes.

Steps 1 to 3, and every other sync conflict check, finish before any write.

**Trellis version.** Sync runs Trellis through `mise exec` with an exact
`github:tylerbutler/trellis` version, whatever the project or global mise config selects.
This can download Trellis. If mise is missing, sync fails before any write.

**Manual edits.** Sync must not discard an edit to a workflow that Trellis can write or
delete, except a changed `TRELLIS_VERSION`. This covers `trellis-pr.yml`,
`trellis-prepare.yml`, `trellis-publish.yml` and the retired `trellis-release.yml`, even if
their module is disabled. `trellis ci generate --check` accepts two kinds of edit:

- Updated action pins, for example from Dependabot. Trellis keeps them when it generates.
- A changed `TRELLIS_VERSION`. This is a tool pin, and this sync updates tool pins. Trellis
  replaces the value, or removes it when mise pins Trellis. Sync does not stop or warn. If
  the value is newer than the required version, Trellis does not generate; see **Failures**.

Sync checks each file separately:

| File | Sync |
| --- | --- |
| Missing | Continue. This is not an edit. |
| Matches its recorded hash | Continue |
| Differs from the record, or has no record | Use the required-version check from step 2, then run the check with the recorded version if needed and there is one. Continue if either run does not list the file. Otherwise, stop and name the file. |

Only exit code 1 from Trellis's check means that files differ. A mise failure, such as a
failed download, is a tool error, not workflow drift. Any other Trellis failure, such as an
invalid setting, is also a tool error. These errors stop sync and report the tool's error,
not an edit. Errors in step 2 or the recorded-version check stop sync before any write.
Errors after writes leave the pending record; see **Failures**.

If `gleam.toml` no longer selects a workflow, Trellis deletes its file. Sync permits this only
if the file passes the check above.

Sync cannot always tell an edit from a settings change if a file has no record, or if an
earlier sync did not finish. The message then says so. Each message tells the person to move
the edit into `[tools.trellis.ci]`, or to run the printed `mise exec` command that generates
the files, review the diff, and rerun sync.

**Failures.** Sync does not roll back. After a failure in steps 5 to 7, the changes so far and
the pending record stay. A rerun compares the files with the pending record and continues.

**Check mode.** `sync --check` runs no tools and writes nothing. It fails and reports a
pending update if the record is pending or its Trellis version is not the required one.

**Without the toolchain module.** Sync does not change the pin or generate workflows. It runs
`trellis ci generate --check` with the installed Trellis, as before, and records the files if
the pin and the workflows are current. Otherwise, it fails and prints the commands to run.

## Acceptance

1. Each module entry records only its own files.
2. In check mode, in `doctor` and without the toolchain module, a missing, edited or outdated
   workflow fails with the command that fixes it.
3. A release version bump leaves the record current.
4. Changie, cargo-dist and `rust_coordinated` behavior does not change.
5. With the toolchain module, one sync updates an older pin, generates the workflows and
   records them. A second sync is clean. A project with no Trellis pin or workflows also
   needs only one sync.
6. An updated action pin does not stop sync, and the new pin stays. A `TRELLIS_VERSION`
   that is not newer than the required version does not stop sync, and Trellis can replace
   or remove it. Any other edit to a generated workflow stops sync before any write.
7. If generation fails or sync is interrupted, `sync --check` fails until a later sync
   completes. After the cause is fixed, a rerun completes, including on a first sync. The
   exception is a settings change after Trellis wrote only some files: sync can stop, and its
   message gives the command that fixes it.
8. Sync uses the required Trellis version when the mise config selects a different one.
9. Without the toolchain module, sync does not change the pin or the workflows. It succeeds
   and records them if they are current.
10. An updated action pin and a settings change in the same sync do not stop it.
11. An edit to a workflow of a disabled module, or to one that `gleam.toml` no longer selects,
    stops sync before any write.
12. A failed download or an invalid setting is not reported as a manual edit. A preflight
    failure stops sync before any write, even when every workflow matches its recorded hash.
13. With the Trellis pin, record and workflows current, sync still repairs a missing managed
    output or an outdated managed setting. A second sync is clean.

## Non-goals

Acme does not render Trellis workflows itself, change `gleam.toml`, publish packages,
create secrets or activate workflows. Cargo-dist generation does not change.

## Delivery

Generation during sync is one task. It updates `README.md` and `docs/adoption.md`, and adds
a changelog entry.
