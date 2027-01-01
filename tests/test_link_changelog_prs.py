"""Test that changelog fragments record the PR that added them."""

import contextlib
import importlib.util
import io
import os
import subprocess
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
MODULE = importlib.util.spec_from_file_location(
    "link_changelog_prs", ROOT / "modules/release-intent/assets/link-changelog-prs.py"
)
tool = importlib.util.module_from_spec(MODULE)
MODULE.loader.exec_module(tool)


def git(cwd, *args):
    subprocess.run(
        ["git", "-c", "user.name=t", "-c", "user.email=t@example.com", "-c", "commit.gpgsign=false", *args],
        cwd=cwd, check=True, capture_output=True,
    )


class AddPrTests(unittest.TestCase):
    def test_adds_a_custom_section(self):
        self.assertEqual(
            tool.add_pr("kind: Fixed\nbody: foo\n", "12"),
            'kind: Fixed\nbody: foo\ncustom:\n  PR: "12"\n',
        )

    def test_adds_to_an_existing_custom_section(self):
        self.assertEqual(
            tool.add_pr('custom:\n    Issue: "5"\nkind: Fixed\n', "12"),
            'custom:\n    PR: "12"\n    Issue: "5"\nkind: Fixed\n',
        )

    def test_keeps_an_existing_value(self):
        for text in ('custom:\n  Issue: "5"\n  PR: "7"\n', "custom: {PR: 7}\n"):
            with self.subTest(text=text):
                self.assertEqual(tool.add_pr(text, "12"), text)

    def test_ignores_custom_inside_the_body(self):
        text = "body: |-\n  custom:\n    PR: example\n"
        self.assertEqual(tool.add_pr(text, "12"), text + 'custom:\n  PR: "12"\n')


class LinkTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.repo = self.root / "repo"
        self.fragments = self.repo / "notes/pending"
        self.fragments.mkdir(parents=True)
        git(self.repo, "init", "-q")
        (self.repo / ".changie.yaml").write_text("changesDir: notes\nunreleasedDir: pending\n")
        for name, title in (
            ("a", "fix: first (#11)"),
            ("b", "fix: follow up to (#11) (#12)"),
            ("c", "fix: pushed directly"),
        ):
            (self.fragments / f"{name}.yaml").write_text(f"kind: Fixed\nbody: {name}\n")
            git(self.repo, "add", ".")
            git(self.repo, "commit", "-q", "-m", title, "-m", "Mentions (#99)")
        (self.fragments / "a.yaml").write_text("kind: Fixed\nbody: reworded\n")
        git(self.repo, "commit", "-qam", "docs: reword (#13)")

    def run_in(self, path):
        previous = os.getcwd()
        self.addCleanup(os.chdir, previous)
        os.chdir(path)
        with contextlib.redirect_stdout(io.StringIO()):
            tool.main()

    def test_uses_the_commit_that_added_each_fragment(self):
        self.run_in(self.repo)
        self.assertIn('PR: "11"', (self.fragments / "a.yaml").read_text())
        self.assertIn('PR: "12"', (self.fragments / "b.yaml").read_text())
        self.assertNotIn("PR", (self.fragments / "c.yaml").read_text())

    def test_rejects_a_shallow_checkout(self):
        clone = self.root / "clone"
        git(self.root, "clone", "-q", "--depth", "1", self.repo.as_uri(), str(clone))
        with self.assertRaisesRegex(SystemExit, "fetch-depth: 0"):
            self.run_in(clone)


if __name__ == "__main__":
    unittest.main()
