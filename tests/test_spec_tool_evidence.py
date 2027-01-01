"""Test the project-owned execution fixture and its failure boundaries."""

import os
import re
import shutil
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
FIXTURE = ROOT / "tests/fixtures/spec-tool-evidence"


class SpecToolEvidenceTest(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.work = Path(temporary.name) / "project"
        shutil.copytree(FIXTURE, self.work)
        self.pin = ".".join(map(str, sys.version_info[:3]))
        (self.work / ".python-version").write_text(self.pin + "\n")

    def run_fixture(self, *args):
        environment = dict(os.environ, PYTHONDONTWRITEBYTECODE="1")
        return subprocess.run(
            [sys.executable, "test_python_preservation.py", *args],
            cwd=self.work, env=environment, capture_output=True, text=True, check=False,
        )

    def rewrite_tests(self, old, new):
        path = self.work / "test_python_preservation.py"
        text = path.read_text()
        self.assertIn(old, text)
        path.write_text(text.replace(old, new))

    def failed_tool(self, body):
        path = self.work / "python-tool"
        path.write_text("#!/bin/sh\n" + body + "\n")
        path.chmod(0o755)
        return str(path)

    def assert_no_execution(self, result):
        self.assertNotEqual(result.returncode, 0, result.stdout + result.stderr)
        self.assertNotIn("Entry Meaning", result.stdout)
        self.assertNotIn("Entry Comment normalization", result.stdout)

    def test_real_pinned_python_runs_each_declared_claim(self):
        result = self.run_fixture()
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        self.assertIn(f"tool=Python {self.pin}", result.stdout)
        self.assertIn("test_printed_result_survives_rewriting", result.stdout)
        self.assertIn("test_accepted_comment_does_not_survive_rewriting", result.stdout)
        self.assertIn("Entry Meaning: executed=1 skipped=0 result=PASS", result.stdout)
        self.assertIn("Entry Comment normalization: executed=1 skipped=0 result=PASS",
                      result.stdout)

    def test_real_tool_rejects_original_rule_and_accepts_corrected_rule(self):
        original = self.run_fixture("--rule", "original")
        self.assertNotEqual(original.returncode, 0, original.stdout + original.stderr)
        self.assertIn("'# Keep this project note.' not found", original.stdout)
        self.assertIn("Entry Meaning: executed=1 skipped=0 result=PASS", original.stdout)
        self.assertIn("Entry Comment normalization: executed=1 skipped=0 result=FAIL",
                      original.stdout)
        corrected = self.run_fixture("--rule", "corrected")
        self.assertEqual(corrected.returncode, 0, corrected.stdout + corrected.stderr)
        self.assertIn("Entry Comment normalization: executed=1 skipped=0 result=PASS",
                      corrected.stdout)

    def test_missing_tool_fails_before_tests(self):
        result = self.run_fixture("--python", str(self.work / "missing-python"))
        self.assert_no_execution(result)
        self.assertIn("No such file", result.stderr)

    def test_failed_download_is_an_acquisition_failure_not_a_skip(self):
        tool = self.failed_tool("echo 'injected Python download failure' >&2\nexit 1")
        result = self.run_fixture("--python", tool)
        self.assert_no_execution(result)
        self.assertIn("Python acquisition failed: injected Python download failure",
                      result.stderr)
        self.assertNotIn("skipped", result.stdout)

    def test_version_is_read_from_pin_before_real_tool_execution(self):
        (self.work / ".python-version").write_text("0.0.0\n")
        result = self.run_fixture()
        self.assert_no_execution(result)
        self.assertIn(f"expected 0.0.0, resolved Python {self.pin}", result.stderr)

    def test_each_entry_rejects_failed_skipped_and_zero_executed_tests(self):
        cases = (
            ("Meaning", "test_printed_result_survives_rewriting"),
            ("Comment normalization", "test_accepted_comment_does_not_survive_rewriting"),
        )
        path = self.work / "test_python_preservation.py"
        original = path.read_text()
        for claim, method in cases:
            for outcome in ("failure", "expected failure", "skip", "zero"):
                with self.subTest(claim=claim, outcome=outcome):
                    path.write_text(original)
                    signature = f"    def {method}(self):\n"
                    if outcome in ("failure", "expected failure"):
                        replacement = signature + "        self.fail('injected failure')\n"
                        if outcome == "expected failure":
                            replacement = "    @unittest.expectedFailure\n" + replacement
                        expected = "executed=1 skipped=0"
                    elif outcome == "skip":
                        replacement = "    @unittest.skip('injected skip')\n" + signature
                        expected = "executed=0 skipped=1"
                    else:
                        replacement = signature.replace(f"def {method}", f"def not_{method}")
                        expected = "executed=0 skipped=0"
                    self.rewrite_tests(signature, replacement)
                    result = self.run_fixture()
                    self.assertNotEqual(result.returncode, 0, result.stdout + result.stderr)
                    self.assertIn(f"Entry {claim}: {expected} result=FAIL", result.stdout)
                    other = cases[1][0] if claim == cases[0][0] else cases[0][0]
                    self.assertIn(f"Entry {other}: executed=1 skipped=0 result=PASS",
                                  result.stdout)

    def test_old_results_do_not_replace_current_execution(self):
        previous = self.run_fixture()
        self.assertEqual(previous.returncode, 0, previous.stdout + previous.stderr)
        (self.work / "old-success.txt").write_text(previous.stdout)
        (self.work / "input.py").write_text("# Keep this project note.\nprint(41)\n")
        current = self.run_fixture()
        self.assertNotEqual(current.returncode, 0, current.stdout + current.stderr)
        self.assertIn("Entry Meaning: executed=1 skipped=0 result=FAIL", current.stdout)
        self.assertIn("'41\\n' != '42\\n'", current.stdout)
        self.assertNotEqual(self.revision(previous), self.revision(current))

    def revision(self, result):
        return re.search(r"revision=([0-9a-f]{64})", result.stdout).group(1)

    def test_spec_test_and_pin_changes_have_fresh_execution(self):
        previous = self.run_fixture()
        self.assertEqual(previous.returncode, 0, previous.stdout + previous.stderr)
        for name in ("spec.txt", "test_python_preservation.py", ".python-version"):
            with self.subTest(changed=name):
                path = self.work / name
                path.write_text(path.read_text() + "\n")
                current = self.run_fixture()
                self.assertEqual(current.returncode, 0, current.stdout + current.stderr)
                self.assertNotEqual(self.revision(previous), self.revision(current))
                self.assertIn("Entry Meaning: executed=1 skipped=0 result=PASS", current.stdout)
                self.assertIn("Entry Comment normalization: executed=1 skipped=0 result=PASS",
                              current.stdout)
                previous = current


if __name__ == "__main__":
    unittest.main()
