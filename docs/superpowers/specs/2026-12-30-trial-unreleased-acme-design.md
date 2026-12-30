# Trial unreleased Acme in this repository

## Intent

Run merged but unreleased Acme changes in this repository's own factory, on
`main`, to find problems in live workflows before a release contains them. The
trial must look like an ordinary Acme upgrade and stay mostly invisible.

## Goals

- One command, `just trial`, opens the upgrade PR.
- Trials cover new modules and settings, not only changes to enabled modules.
- The pin identifies the exact source commit.

Non-goals: trials in other repositories, a publishing workflow, macOS or
Windows dev builds, vergen, and any change to the released CLI or its modules.

It would be a failure if a trial disturbed real releases, needed edits to
generated workflows, or left a growing list of dev releases.

## Approaches

1. **Local build, uploaded as a GitHub prerelease (chosen).** CI installs it
   through the existing `mise` pin. It leaves a tag and a release while in use.
2. **A workflow that publishes dev builds.** Same result with more machinery.
   The owner rejected it as too much fuss.
3. **CI builds Acme from source.** Publishes nothing, but needs trial-only steps
   in workflows that Acme generates, and slows CI.
4. **No published binary.** Works for enabled modules only. The released binary
   rejects unknown config, so new modules fail the required `CI` check.

A tag is unavoidable: published releases need one and `mise` resolves by it.

## Behavior

`just trial` works in a temporary worktree of `origin/main`. It never changes
the caller's checkout, so that checkout does not have to be clean.

1. Compute `<base>-dev.g<short commit>`, for example `0.18.0-dev.g328f669`.
   The base is `changie next auto`, or `changie next patch` when there are no
   unreleased fragments. The `g` keeps an all-digit hash valid as SemVer.
2. Commit that version to `Cargo.toml` and `Cargo.lock` on top of the `main`
   commit, and build from it. This commit is tagged but never reaches `main`.
   `check-installed-factory.py` installs from the tag and needs its version to
   match the pin.
3. Starting again from `origin/main`, set the pin, compile, sync and run
   `prepare-release --check` with the dev binary.
4. Only after all of that succeeds, push the tag and create the prerelease with
   the Linux x64 archive.
5. Push `chore/adopt-acme-v<version>` and open a draft PR titled
   `chore(factory): adopt acme v<version>`.
6. Delete older dev prereleases and their tags. Keep the new one and the one
   that `main` pins.

To try a new module, add its config to the PR branch and run compile and sync
again with the pinned dev binary.

End a trial by reverting the PR or by adopting the next real release. After a
dev release is deleted, CI reruns of old commits that pin it fail. Other open
trial PRs also lose their binary; the newest trial replaces them.

## Rules

`AGENTS.md` gets a narrow exception. The owner may run `just trial`; an agent
may run it only when the owner asks for that run. The owner merges the PR.

## Verified

In a disposable clone, a dev-versioned build compiled, synced, passed
`prepare-release --check` and passed the Rust and Python tests. A tagged
version commit installed correctly with `cargo install --git --tag`. The
release script ignores dev tags, and no workflow runs on a tag push.

Not verified: a real `mise` download of a dev prerelease. The first trial
tests it.
