# Trellis releases

Status: implemented for
[#375](https://github.com/tylerbutler/acme/issues/375) in
[#396](https://github.com/tylerbutler/acme/pull/396). It replaces the earlier
version of this spec and the Trellis requirements in
[spec 0026](0026-release-intent-module.md) and
[spec 0029](0029-multi-target-release-execution.md).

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

- The project owns the generated files. Acme never writes or adopts them.
- `acme sync` checks the pinned Trellis version, runs
  `trellis ci generate --check` and records file hashes in
  `factory/external-files.json`, with one entry for each module.
- `acme sync --check` and `doctor` compare hashes and run no tools.
- Do not record `gleam.toml`: its version changes in every release PR. The
  generated PR workflow finds configuration drift.
- The mise config must pin Trellis before the first sync, because the
  generated workflows depend on that pin. Acme then manages the version.
- If both modules are enabled, both must use Trellis or neither.
- Doctor checks that the repository has each secret that the recorded
  workflows name.
- `trellis_hex` and `[acme.modules.release_intent.trellis]` are removed.
  Sync deletes their unedited Acme-owned files.

## Acceptance

1. Each module alone, and both together, records only its own files.
2. A missing, edited or outdated workflow fails with the command that fixes it.
3. A release version bump leaves the record current.
4. Changie, cargo-dist and `rust_coordinated` behavior does not change.

## Non-goals

Acme does not generate Trellis workflows, install Trellis, publish packages,
create secrets or activate workflows.
