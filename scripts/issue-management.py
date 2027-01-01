#!/usr/bin/env python3
"""Inspect offline evidence or run one gated Actions stage."""

import argparse
from dataclasses import asdict
import json
import sys

from issue_management.evidence import build_evidence
from issue_management.reasoning import (
    AssessmentError,
    REQUESTED_MODEL,
    load_json,
    require_model,
    review_assessment,
)


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    stages = ("capture", "check", "apply")
    for stage in stages:
        commands.add_parser(stage, help="Run the installed workflow stage")
    model = commands.add_parser("model", help="Check the required model integration")
    model.add_argument("--engine", required=True)
    model.add_argument("--model", required=True)
    validate = commands.add_parser("validate", help="Validate captured offline evidence")
    validate.add_argument("--inventory", required=True)
    validate.add_argument("--assessment", required=True)
    validate.add_argument("--label", help="Match the label of a manual run")
    args = parser.parse_args(argv)
    if args.command in stages:
        from issue_management.runtime import run
        return run(args.command)
    try:
        if args.command == "model":
            require_model(args.engine, args.model)
        else:
            inventory = load_json(args.inventory)
            assessment = load_json(args.assessment)
            scope = build_evidence(inventory, args.label).scope
            review = review_assessment(inventory, assessment, scope.assessed)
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
                        "unknown_references",
                    )
                },
                "scope": asdict(scope),
                "rejected_issues": review.rejected,
                "missing_issues": review.missing,
                "issue_assessments": review.assessment["issues"],
                "proposal": review.assessment["proposal"],
                "gaps": [
                    "Semantic judgments are supplied evidence, not qualified model behavior.",
                    "Executor fresh-read, identity and provenance validation is still required.",
                    "Offline validation does not check live credentials or operational settings.",
                ],
            }, indent=2, sort_keys=True))
    except (AssessmentError, OSError, TypeError, KeyError) as error:
        print(f"Issue management unavailable: {error}", file=sys.stderr)
        return 2
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
