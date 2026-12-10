#!/usr/bin/env python3
"""Validate `proofkit scan --format sarif` output against the SARIF 2.1.0 JSON schema.

    python3 -I research/proofkit/sarif-validate.py SCHEMA.json LOG.sarif [LOG.sarif ...]

SCHEMA.json is the OASIS schema, as published at
https://json.schemastore.org/sarif-2.1.0.json (it is not kept in this
repository). Needs the `jsonschema` package. Prints one line per log and exits
1 when a log does not validate.

The gate itself (`make verify.proofkit`) stays offline: it checks the shape of
the log in Rust. This script is the check against the standard's own schema,
run by hand when the SARIF writer changes; PROGRESS.md records the last run.
"""
import json
import sys

import jsonschema


def main() -> int:
    with open(sys.argv[1], encoding="utf-8") as handle:
        schema = json.load(handle)
    validator = jsonschema.validators.validator_for(schema)(schema)
    failed = 0
    for path in sys.argv[2:]:
        with open(path, encoding="utf-8") as handle:
            log = json.load(handle)
        errors = sorted(validator.iter_errors(log), key=lambda error: list(error.absolute_path))
        run = log["runs"][0]
        notes = run["invocations"][0]["toolExecutionNotifications"]
        summary = f"{len(run['results'])} results, {len(run['tool']['driver']['rules'])} rules, {len(notes)} notifications"
        if errors:
            failed += 1
            print(f"INVALID {path}: {summary}")
            for error in errors[:10]:
                print(f"  at {'/'.join(map(str, error.absolute_path))}: {error.message[:200]}")
        else:
            # What the schema cannot say: every result points at a rule that is listed.
            rules = [rule["id"] for rule in run["tool"]["driver"]["rules"]]
            for result in run["results"]:
                assert rules[result["ruleIndex"]] == result["ruleId"], result
            print(f"valid   {path}: {summary}")
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
