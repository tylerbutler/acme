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
toolchain management does not install tools.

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
  `factory/external-files.json`, with one entry for each module.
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
2. Checks for manual edits, as described below.
3. Writes the pin and its ownership record together.
4. Runs `trellis ci generate --check` with the required version. If that fails, it runs
   `trellis ci generate`, without `--force`, and then the check again.
5. Records the version and hashes, and lists each workflow that changed.

Steps 1 and 2 finish before any write.

**Trellis version.** Sync runs Trellis through `mise exec` with an exact
`github:tylerbutler/trellis` version, whatever the project or global mise config selects.
This can download Trellis. If mise is missing, sync fails before any write.

**Manual edits.** Sync must not discard an edit to a generated workflow, except a changed
`TRELLIS_VERSION`. `trellis ci generate --check` accepts two kinds of edit:

- Updated action pins, for example from Dependabot. Trellis keeps them when it generates.
- A changed `TRELLIS_VERSION`. This is a tool pin, and this sync updates tool pins. Trellis
  replaces the value, or removes it when mise pins Trellis. Sync does not stop or warn. If
  the value is newer than the required version, Trellis does not generate; see **Failures**.

| Existing workflows | Sync |
| --- | --- |
| None | Continue |
| Match the recorded hashes | Continue |
| Differ from the record, or have no record | Run `trellis ci generate --check` with the required version, then with the recorded version if there is one. Continue if either passes. Otherwise, stop and name the files. |

When sync stops, it tells the person to move the edit into `[tools.trellis.ci]` or restore
the files, and then rerun sync. A settings change in `gleam.toml` needs no manual
generation if the workflows still match the record.

**Failures.** Sync does not roll back. After a failure in step 4, the new pin and its
ownership record stay, and `factory/external-files.json` keeps the old version and hashes. A
rerun continues from there. If Trellis stopped between two files, the manual edit check can
stop the rerun; its message covers this case, because restoring the files from Git fixes it.

**Check mode.** `sync --check` runs no tools and writes nothing. It fails and reports a
pending update if the recorded Trellis version is not the required one.

**Without the toolchain module.** Sync does not change the pin or generate workflows. It
fails and prints the commands to run.

## Acceptance

1. Each module alone, and both together, records only its own files.
2. A missing, edited or outdated workflow fails with the command that fixes it.
3. A release version bump leaves the record current.
4. Changie, cargo-dist and `rust_coordinated` behavior does not change.
5. With the toolchain module, one sync updates an older pin, generates the workflows and
   records them. A second sync is clean. A project with no Trellis pin or workflows also
   needs only one sync.
6. An updated action pin does not stop sync, and the new pin stays. A `TRELLIS_VERSION`
   that is not newer than the required version does not stop sync, and Trellis can replace
   or remove it. Any other edit to a generated workflow stops sync before any write.
7. If generation fails, the next sync completes after the cause is fixed. Until then,
   `sync --check` fails.
8. Sync uses the required Trellis version when the mise config selects a different one.
9. Without the toolchain module, sync does not change the pin or the workflows.

## Non-goals

Acme does not render Trellis workflows itself, change `gleam.toml`, publish packages,
create secrets or activate workflows. Cargo-dist generation does not change.

## Delivery

Generation during sync is one task. It updates `README.md` and `docs/adoption.md`, and adds
a changelog entry.
