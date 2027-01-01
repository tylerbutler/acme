"""Check Python's source normalization for this example project."""

import argparse
import hashlib
import re
import shutil
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent
PYTHON = sys.executable
RULE = "corrected"


class SourceTest(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.work = Path(temporary.name)
        self.source = self.work / "input.py"
        shutil.copyfile(ROOT / "input.py", self.source)

    def python(self, *args):
        result = subprocess.run(
            [PYTHON, *map(str, args)], capture_output=True, text=True, check=False,
        )
        self.assertEqual(result.returncode, 0, result.stderr)
        return result.stdout

    def check_and_rewrite(self):
        self.python("-m", "ast", self.source)
        self.python(
            "-c",
            "import ast, pathlib, sys; "
            "p = pathlib.Path(sys.argv[1]); "
            "p.write_text(ast.unparse(ast.parse(p.read_text())) + '\\n')",
            self.source,
        )
        return self.source.read_text()


class MeaningTests(SourceTest):
    def test_printed_result_survives_rewriting(self):
        before = self.source.read_text()
        self.assertEqual(self.python(self.source), "42\n")
        after = self.check_and_rewrite()
        self.assertNotEqual(before, after)
        self.assertEqual(self.python(self.source), "42\n")


class CommentTests(SourceTest):
    def test_accepted_comment_does_not_survive_rewriting(self):
        note = "# Keep this project note."
        self.assertIn(note, self.source.read_text())
        after = self.check_and_rewrite()
        if RULE == "original":
            self.assertIn(note, after)
        else:
            self.assertNotIn(note, after)


def main(argv=None):
    global PYTHON, RULE
    parser = argparse.ArgumentParser()
    parser.add_argument("--python", default=sys.executable)
    parser.add_argument("--rule", choices=("original", "corrected"), default="corrected")
    args = parser.parse_args(argv)
    PYTHON, RULE = args.python, args.rule
    inputs = (".python-version", "spec.txt", "input.py", "test_python_preservation.py")
    digest = hashlib.sha256()
    try:
        for name in inputs:
            digest.update(name.encode() + b"\0" + (ROOT / name).read_bytes() + b"\0")
        pin = (ROOT / ".python-version").read_text().strip()
        if not re.fullmatch(r"\d+\.\d+\.\d+", pin):
            raise ValueError("the Python pin must select an exact version")
        resolved = subprocess.run(
            [PYTHON, "--version"], capture_output=True, text=True, check=False,
        )
        if resolved.returncode:
            raise ValueError(f"Python acquisition failed: {resolved.stderr.strip()}")
        version = resolved.stdout.strip()
        if version != f"Python {pin}":
            raise ValueError(f"Python pin mismatch: expected {pin}, resolved {version}")
    except (OSError, ValueError) as error:
        print(f"FAIL: {error}", file=sys.stderr)
        return 1

    print(f"Spec tool evidence: revision={digest.hexdigest()} tool={version} rule={RULE}")
    passed = True
    for claim, case in (("Meaning", MeaningTests), ("Comment normalization", CommentTests)):
        suite = unittest.defaultTestLoader.loadTestsFromTestCase(case)
        result = unittest.TextTestRunner(stream=sys.stdout, verbosity=2).run(suite)
        executed = result.testsRun - len(result.skipped)
        accepted = (result.wasSuccessful() and not result.skipped
                    and not result.expectedFailures and executed > 0)
        print(f"Entry {claim}: executed={executed} skipped={len(result.skipped)} "
              f"result={'PASS' if accepted else 'FAIL'}")
        passed = passed and accepted
    return 0 if passed else 1


if __name__ == "__main__":
    sys.exit(main())
