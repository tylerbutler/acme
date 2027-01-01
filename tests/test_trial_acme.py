import contextlib
import importlib.util
import io
import json
from pathlib import Path
import tarfile
import tempfile
import unittest
from unittest import mock


SCRIPT = Path(__file__).resolve().parents[1] / "scripts/trial-acme.py"
SPEC = importlib.util.spec_from_file_location("trial_acme", SCRIPT)
trial = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(trial)


class HelperTests(unittest.TestCase):
    def test_dev_version(self):
        self.assertEqual(trial.dev_version("v0.18.0", 42, "0328669"),
                         "0.18.0-dev.42.g0328669")

    def test_commit_count_uses_the_newest_stable_main_tag(self):
        run = mock.Mock(side_effect=["v0.9.0\nv0.17.0\nv0.18.0-dev.gaaaaaaa", "42"])
        with mock.patch.object(trial, "run", run):
            self.assertEqual(trial.commits_since_release(Path.cwd(), {}), 42)
        self.assertEqual(run.call_args.args,
                         ("git", "rev-list", "--count", "v0.17.0..origin/main"))

    def test_commit_count_requires_a_stable_tag(self):
        with mock.patch.object(trial, "run", return_value="v0.18.0-dev.1.gaaaaaaa"):
            with self.assertRaisesRegex(trial.TrialError, "stable release"):
                trial.commits_since_release(Path.cwd(), {})

    def test_pin_changes_only_the_root_version(self):
        text = '[acme]\nschema_version = 2\nversion = "0.17.0" # pin\n[other]\nversion = "0.17.0"\n'
        self.assertEqual(
            trial.pin_version(text, "0.18.0-dev.gabc1234"),
            '[acme]\nschema_version = 2\nversion = "0.18.0-dev.gabc1234" # pin\n'
            '[other]\nversion = "0.17.0"\n',
        )

    def test_pin_requires_a_root_version(self):
        with self.assertRaises(trial.TrialError):
            trial.pin_version("[acme]\nschema_version = 2\n", "0.18.0-dev.gabc1234")

    def test_stale_tags_never_select_other_releases(self):
        def release(tag, pre=True):
            return {"tagName": tag, "isPrerelease": pre}

        releases = [
            release("v0.17.0", False), release("v0.18.0-rc.1"),
            release("v0.18.0-dev.gaaaaaaa", False), release("v0.18.0-dev.gbbbbbbb"),
            release("v0.18.0-dev.gccccccc"), release("v0.18.0-dev.gddddddd"),
            release("v0.18.0-dev.9.gabcdef0"), release("v0.18.0-dev.42.gabcdef0"),
        ]
        keep = {"v0.18.0-dev.gccccccc", "v0.18.0-dev.gddddddd", "v0.18.0-dev.42.gabcdef0"}
        self.assertEqual(trial.stale_tags(releases, keep),
                         ["v0.18.0-dev.gbbbbbbb", "v0.18.0-dev.9.gabcdef0"])


COMMIT = "328f669" + "0" * 33
VERSION = "0.18.0-dev.42.g328f669"
TAG = f"v{VERSION}"
BRANCH = f"chore/adopt-acme-{TAG}"
WRITES = [("git", "push"), ("gh", "release", "create"), ("gh", "release", "delete"),
          ("gh", "pr", "create")]


class FakeCommands:
    """Record commands and supply the output of the external tools."""

    def __init__(self, pin="0.17.0", fragments=True, tags=(), releases=(), branch=False, fail=None,
                 drafts=(), later_pin=None):
        self.pin, self.fragments, self.branch, self.fail = pin, fragments, branch, fail
        self.tags, self.releases, self.drafts = tags, releases, drafts
        self.later_pin = later_pin or pin
        self.calls, self.archive, self.pinned, self.manifest = [], None, None, None

    def __call__(self, *args, cwd, env=None):
        args = tuple(map(str, args))
        self.calls.append(args)
        if self.fail and self.fail in args:
            raise trial.TrialError(f"{self.fail} failed")
        if args[:3] == ("git", "worktree", "add"):
            self.checkout(Path(args[-2]))
        elif args[:2] == ("cargo", "build"):
            self.manifest = (cwd / "Cargo.toml").read_text()
            binary = Path(env["CARGO_TARGET_DIR"]) / "release/acme"
            binary.parent.mkdir(parents=True, exist_ok=True)
            binary.write_text("binary")
        elif args[1:2] == ("sync",):
            self.pinned = (cwd / "factory/factory.toml").read_text()
        elif args[:3] == ("gh", "release", "create"):
            with tarfile.open(args[4]) as archive:
                self.archive = (Path(args[4]).name, sorted(archive.getnames()))
        return self.output(args)

    def checkout(self, path):
        for name, text in {
            "Cargo.toml": '[package]\nname = "acme"\nversion = "0.17.0"\n',
            "factory/factory.toml": f'[acme]\nschema_version = 2\nversion = "{self.pin}"\n',
            "LICENSE-MIT": "", "LICENSE-APACHE": "", ".changes/unreleased/.gitkeep": "",
            **({".changes/unreleased/Added-1.yaml": ""} if self.fragments else {}),
        }.items():
            (path / name).parent.mkdir(parents=True, exist_ok=True)
            (path / name).write_text(text)

    def output(self, args):
        if "changie" in args:
            return {"auto": "v0.18.0", "patch": "v0.17.1"}[args[-1]]
        if args[:2] == ("git", "rev-parse"):
            if "--is-shallow-repository" in args:
                return "true"
            return COMMIT[:7] if "--short=7" in args else COMMIT
        if args[:2] == ("git", "tag"):
            return "v0.17.0\nv0.18.0-dev.gaaaaaaa"
        if args[:2] == ("git", "rev-list"):
            return "42"
        if args[:2] == ("git", "ls-remote"):
            if "--heads" in args:
                return f"{COMMIT}\trefs/heads/{BRANCH}" if self.branch else ""
            return "\n".join(f"{COMMIT}\trefs/tags/{tag}" for tag in self.tags
                             if args[-1] in (f"refs/tags/{tag}", "refs/tags/v*-dev.*"))
        if args[-1] == "--version":
            return f"acme {VERSION}"
        if args[:3] == ("gh", "release", "list"):
            return json.dumps([{"tagName": tag, "isPrerelease": True, "isDraft": tag in self.drafts}
                               for tag in self.releases])
        if args[:2] == ("git", "show"):
            return f'[acme]\nversion = "{self.later_pin}"'
        if args[:3] == ("gh", "pr", "create"):
            return "https://github.com/tylerbutler/acme/pull/1"
        return ""

    def index(self, *part):
        for index, call in enumerate(self.calls):
            if all(item in call for item in part):
                return index
        raise AssertionError(f"no command contains {part}: {self.calls}")

    def matching(self, *prefix):
        return [call for call in self.calls if call[:len(prefix)] == prefix]


class ToolTests(unittest.TestCase):
    def check(self, run):
        with mock.patch.object(trial.platform, "system", return_value="Linux"), \
                mock.patch.object(trial.platform, "machine", return_value="x86_64"), \
                mock.patch.object(trial.shutil, "which", return_value="/bin/tool"), \
                mock.patch.object(trial, "run", run):
            trial.check_tools(Path.cwd())

    def test_missing_gh_aw_is_reported_before_the_build(self):
        with self.assertRaisesRegex(trial.TrialError, "gh-aw"):
            self.check(mock.Mock(side_effect=trial.TrialError("command failed")))

    def test_installed_tools_pass(self):
        run = mock.Mock(return_value="gh aw version v1.4.8")
        self.check(run)
        run.assert_called_once_with("gh", "aw", "version", cwd=Path.cwd())


class FlowTests(unittest.TestCase):
    def trial(self, **options):
        fake = FakeCommands(**options)
        with tempfile.TemporaryDirectory() as root, \
                mock.patch.object(trial, "run", fake), \
                mock.patch.object(trial, "check_tools"), \
                contextlib.redirect_stderr(io.StringIO()) as errors:
            try:
                fake.result = trial.trial(Path(root))
            except trial.TrialError as error:
                fake.result = error
        fake.errors = errors.getvalue()
        return fake

    def test_publishes_only_after_local_checks(self):
        fake = self.trial(releases=["v0.17.1-dev.gaaaaaaa"])
        self.assertEqual(fake.result, "https://github.com/tylerbutler/acme/pull/1")
        order = [
            fake.index("prepare-release", "--check"),
            fake.index("git", "push", f"{COMMIT}:refs/tags/{TAG}"),
            fake.index("gh", "release", "create", TAG, "--prerelease", "--verify-tag",
                       "--latest=false"),
            fake.index("git", "push", f"HEAD:refs/heads/{BRANCH}"),
            fake.index("gh", "pr", "create", "--draft", f"chore(factory): adopt acme {TAG}"),
            fake.index("gh", "release", "delete"),
        ]
        self.assertEqual(order, sorted(order))
        self.assertIn(f'version = "{VERSION}"', fake.pinned)
        self.assertIn(f'version = "{VERSION}"', fake.manifest)
        folder = "acme-x86_64-unknown-linux-gnu"
        self.assertEqual(fake.archive, (f"{folder}.tar.xz", [
            f"{folder}/LICENSE-APACHE", f"{folder}/LICENSE-MIT", f"{folder}/acme"]))

    def test_local_failure_publishes_nothing(self):
        for step in ("build", "compile", "sync", "prepare-release"):
            with self.subTest(step=step):
                fake = self.trial(fail=step)
                self.assertIsInstance(fake.result, trial.TrialError)
                fake.index(step)
                for write in WRITES:
                    self.assertEqual(fake.matching(*write), [])
                self.assertTrue(fake.matching("git", "worktree", "remove"))

    def test_existing_tag_and_release_are_reused(self):
        for releases in ([], [TAG]):
            with self.subTest(releases=releases):
                fake = self.trial(tags=[TAG], releases=releases)
                self.assertEqual(len(fake.matching("git", "push")), 1)
                self.assertEqual(len(fake.matching("gh", "release", "create")), 1 - len(releases))
                self.assertTrue(fake.matching("gh", "pr", "create"))

    def test_leftover_draft_is_replaced(self):
        fake = self.trial(tags=[TAG], releases=[TAG], drafts=[TAG])
        self.assertEqual(fake.matching("gh", "release", "delete"),
                         [("gh", "release", "delete", TAG, "--yes")])
        self.assertLess(fake.index("release", "delete"), fake.index("release", "create"))

    def test_no_fragments_uses_next_patch(self):
        fake = self.trial(fragments=False)
        fake.index("changie", "next", "patch")
        self.assertFalse([call for call in fake.calls if "auto" in call])

    def test_stops_before_build_when_already_tried(self):
        for options in ({"pin": VERSION}, {"branch": True}):
            with self.subTest(options=options):
                fake = self.trial(**options)
                self.assertIsInstance(fake.result, trial.TrialError)
                self.assertIn("already", str(fake.result))
                self.assertEqual(fake.matching("cargo"), [])

    def test_cleanup_keeps_new_and_main_pins(self):
        old, pinned = "v0.17.0-dev.gaaaaaaa", "v0.17.1-dev.gbbbbbbb"
        fake = self.trial(pin=pinned[1:], releases=[TAG, pinned, old, "v0.17.0"])
        self.assertEqual(fake.matching("gh", "release", "delete"),
                         [("gh", "release", "delete", old, "--yes", "--cleanup-tag")])

    def test_cleanup_keeps_a_pin_merged_during_the_build(self):
        merged = "v0.17.1-dev.gbbbbbbb"
        fake = self.trial(later_pin=merged[1:], releases=[merged])
        self.assertEqual(fake.matching("gh", "release", "delete"), [])

    def test_cleanup_is_skipped_when_the_current_pin_is_unknown(self):
        fake = self.trial(releases=["v0.17.0-dev.gaaaaaaa"], fail="origin/main:factory/factory.toml")
        self.assertEqual(fake.result, "https://github.com/tylerbutler/acme/pull/1")
        self.assertEqual(fake.matching("gh", "release", "delete"), [])

    def test_existing_branch_message_covers_a_missing_pull_request(self):
        self.assertIn("open one", str(self.trial(branch=True).result))

    def test_worktree_removal_failure_keeps_the_result(self):
        fake = self.trial(fail="remove")
        self.assertEqual(fake.result, "https://github.com/tylerbutler/acme/pull/1")
        self.assertIn("could not remove", fake.errors)

    def test_cleanup_deletes_only_dev_tags_without_a_release(self):
        for orphan in ("v0.17.0-dev.2.gaaaaaaa", "v0.17.0-dev.gaaaaaaa"):
            with self.subTest(orphan=orphan):
                released = "v0.17.1-dev.gbbbbbbb"
                fake = self.trial(pin=released[1:], releases=[released],
                                  tags=[TAG, orphan, released, "v0.17.0-dev.guide"])
                deletes = [call for call in fake.matching("git", "push") if "--delete" in call]
                self.assertEqual(deletes,
                                 [("git", "push", "origin", "--delete", f"refs/tags/{orphan}")])

    def test_cleanup_failure_still_returns_the_pull_request(self):
        fake = self.trial(releases=["v0.17.0-dev.gaaaaaaa"], fail="delete")
        self.assertEqual(fake.result, "https://github.com/tylerbutler/acme/pull/1")
        self.assertIn("v0.17.0-dev.gaaaaaaa", fake.errors)


if __name__ == "__main__":
    unittest.main()
