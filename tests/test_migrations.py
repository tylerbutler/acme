import contextlib
import importlib.util
import io
from pathlib import Path
import subprocess
import tempfile
import unittest


SCRIPT = Path(__file__).resolve().parents[1] / "scripts/check-migrations.py"
SPEC = importlib.util.spec_from_file_location("check_migrations", SCRIPT)
migrations = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(migrations)


class MigrationCheckTests(unittest.TestCase):
    def test_new_records_use_the_newest_stable_release_not_dev_tags(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)

            def git(*args):
                return subprocess.check_output(
                    ["git", *args], cwd=root, text=True, stderr=subprocess.DEVNULL,
                )

            git("init", "--quiet")
            git("config", "user.name", "Test")
            git("config", "user.email", "test@example.invalid")
            git("remote", "add", "origin", str(root))
            (root / "migrations").mkdir()
            old = root / "migrations/released.toml"
            old.write_text('last_version = "0.14.0"\n')
            git("add", ".")
            git("commit", "--quiet", "-m", "test: baseline")
            git("tag", "v0.17.0")
            git("tag", "v0.9.0")
            git("tag", "v0.18.0-dev.42.gabcdef0")
            new = root / "migrations/new.toml"
            new.write_text('last_version = "0.16.0"\n')
            with self.assertRaisesRegex(ValueError, "must be 0.17.0"):
                migrations.check(root)
            new.write_text('last_version = "0.17.0"\n')
            with contextlib.redirect_stdout(io.StringIO()):
                migrations.check(root)

    def test_check_does_not_guess_when_release_evidence_is_missing(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            subprocess.run(["git", "init", "--quiet", root], check=True)
            subprocess.run(["git", "remote", "add", "origin", str(root)], cwd=root, check=True)
            with self.assertRaisesRegex(ValueError, "no stable"):
                migrations.check(root)
