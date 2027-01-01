"""Check the Trellis version-edit preservation rule against the pinned tool."""

import argparse
import re
import subprocess
import sys
import tempfile
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parents[3]
WORKFLOW = ".github/workflows/trellis-pr.yml"


def run(command, directory):
    result = subprocess.run(command, cwd=directory, capture_output=True, text=True, check=False)
    if result.returncode:
        raise RuntimeError(f"{command[0]} failed: {result.stderr or result.stdout}")
    return result.stdout.strip()


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--trellis", required=True, type=Path)
    parser.add_argument("--rule", choices=("original", "corrected"), required=True)
    args = parser.parse_args()
    binary = str(args.trellis.resolve())
    with (ROOT / "modules/release-intent/module.toml").open("rb") as source:
        manifest = tomllib.load(source)
    version = manifest["dependencies"]["trellis"].removeprefix("=")
    try:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            resolved = run([binary, "--version"], root)
            if resolved != f"trellis {version}":
                raise RuntimeError(f"expected trellis {version}, got {resolved}")
            run(["git", "init", "--quiet"], root)
            (root / "gleam.toml").write_text(
                'name = "demo"\nversion = "1.0.0"\n\n[tools.trellis.ci]\n'
                'workflows = ["pr", "prepare", "publish"]\n'
            )
            (root / "mise.toml").write_text(
                '[tools]\ngleam = "1.19.2"\nerlang = "28.1"\nrebar = "3.25.0"\n'
            )
            run([binary, "ci", "generate"], root)
            workflow = root / WORKFLOW
            text = workflow.read_text()
            edited, count = re.subn(
                r'^  TRELLIS_VERSION: ".+"$', '  TRELLIS_VERSION: "0.0.1"', text,
                flags=re.MULTILINE,
            )
            if count != 1 or edited == text:
                raise RuntimeError("expected one generated TRELLIS_VERSION value")
            workflow.write_text(edited)
            print(f"tool={resolved} rule={args.rule}", flush=True)
            print(f"check: {run([binary, 'ci', 'generate', '--check'], root)}", flush=True)
            print(f"generate: {run([binary, 'ci', 'generate'], root)}", flush=True)
            after = workflow.read_text()
            if after != text:
                raise RuntimeError("generated workflow did not return to its original contents")
            if args.rule == "original" and after != edited:
                raise RuntimeError("original rule failed: accepted version edit was overwritten")
            if args.rule == "corrected" and after == edited:
                raise RuntimeError("corrected rule failed: generated version was not restored")
            print(f"{args.rule} rule passed")
    except (OSError, RuntimeError) as error:
        print(f"FAIL: {error}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
