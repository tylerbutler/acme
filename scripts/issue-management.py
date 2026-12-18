#!/usr/bin/env python3
"""Validate offline issue-management evidence without remote access."""

import argparse
import json
import sys

from issue_management.reasoning import (
    AssessmentError,
    REQUESTED_MODEL,
    load_json,
    require_model,
    task_text,
    validate_assessment,
)


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    commands.add_parser("task", help="Print the read-only reasoning task")
    model = commands.add_parser("model", help="Check the required model integration")
    model.add_argument("--engine", required=True)
    model.add_argument("--model", required=True)
    validate = commands.add_parser("validate", help="Validate captured offline evidence")
    validate.add_argument("--inventory", required=True)
    validate.add_argument("--assessment", required=True)
    args = parser.parse_args(argv)
    try:
        if args.command == "task":
            print(task_text())
        elif args.command == "model":
            require_model(args.engine, args.model)
        else:
            inventory = load_json(args.inventory)
            assessment = load_json(args.assessment)
            proposal = validate_assessment(inventory, assessment)
            print(json.dumps({
                "mode": "offline-validation",
                "mutations": 0,
                "model": {
                    "requested": REQUESTED_MODEL,
                    "configured": None,
                    "observed_serving_model": None,
                },
                "inventory": {
                    key: inventory.get(key)
                    for key in (
                        "repository", "repository_id", "revision", "observed_at",
                        "complete", "counts", "pages", "exclusions", "gaps", "digest",
                    )
                },
                "coverage": assessment["coverage"],
                "issue_assessments": assessment["issues"],
                "proposal": proposal,
                "gaps": [
                    "Semantic judgments are supplied evidence, not qualified model behavior.",
                    "Executor fresh-read, identity and provenance validation is still required.",
                    "Model integration, live backend and operational settings are unavailable.",
                ],
            }, indent=2, sort_keys=True))
    except (AssessmentError, OSError, TypeError, KeyError) as error:
        print(f"Issue management unavailable: {error}", file=sys.stderr)
        return 2
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
