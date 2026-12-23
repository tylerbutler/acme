#!/usr/bin/env python3
import runpy
import sys
from pathlib import Path


ROOT = Path(__file__).resolve().parent.parent


def main(root=ROOT):
    helper = runpy.run_path(str(root / ".github/acme/release.py"))
    try:
        helper["verify_external"](root)
    except (helper["ReleaseError"], KeyError, TypeError, ValueError, OSError) as error:
        print(f"Release snapshot check failed: {error}", file=sys.stderr)
        return 1
    print("Release snapshot matches the recorded baseline; generator verification was not run.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
