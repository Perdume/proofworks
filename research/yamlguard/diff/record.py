#!/usr/bin/env python3
"""Record the oracles' verdicts on a fixed set of mutants.

Writes crates/yamlguard/tests/data/differential.tsv: 3,000 mutants of the
vendored yaml-test-suite inputs (seed 1) with the verdicts of the YAML
reference parser, libfyaml and eemeli/yaml (see run.py). The Rust test
tests/differential.rs parses every mutant and compares. With --check the file
is regenerated in memory and must be byte-identical to the committed one.

usage: record.py [--check] [--yamlguard BIN | --no-yamlguard]   (run oracles/install.sh first)
"""
import argparse
import json
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from mutate import mutants  # noqa: E402
from run import run_all  # noqa: E402

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", "..", ".."))
SUITE = os.path.join(ROOT, "crates/yamlguard/suite/yaml-test-suite")
OUT = os.path.join(ROOT, "crates/yamlguard/tests/data/differential.tsv")
SEED, COUNT = 1, 3000


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--check", action="store_true")
    ap.add_argument("--yamlguard", default=os.path.join(ROOT, "target/release/yamlguard"))
    ap.add_argument("--no-yamlguard", action="store_true", help="oracles only (scripts/oracle-drift.sh)")
    a = ap.parse_args()
    texts = mutants(SUITE, SEED, COUNT)
    v = run_all(texts, None if a.no_yamlguard else a.yamlguard)
    lines = [
        "# yamlguard differential corpus: research/yamlguard/diff/record.py (seed %d, %d mutants of yaml-test-suite data-2022-01-17)" % (SEED, COUNT),
        "# oracles: research/yamlguard/oracles/pins.env; verdict = err | crash | timeout | ok:<FNV-1a 64 of the event text>",
        "id\tinput\tref\tlibfyaml\teemeli-yaml",
    ]
    for i, t in enumerate(texts):
        lines.append(f"{i}\t{json.dumps(t, ensure_ascii=False)}\t{v['ref'][i]}\t{v['fy'][i]}\t{v['js'][i]}")
    text = "\n".join(lines) + "\n"
    if v["yamlguard"] is not None:
        agree = {k: sum(1 for i in range(COUNT) if v[k][i] == v["yamlguard"][i]) for k in ("ref", "fy", "js")}
        print(f"record: {COUNT} mutants; yamlguard agrees with the reference parser on {agree['ref']}, libfyaml {agree['fy']}, eemeli/yaml {agree['js']}")
    if a.check:
        with open(OUT, encoding="utf-8") as f:
            if f.read() != text:
                print("record: differential.tsv differs from what the pinned oracles produce")
                sys.exit(1)
        print("record: differential.tsv is identical to the pinned oracles' output")
    else:
        os.makedirs(os.path.dirname(OUT), exist_ok=True)
        with open(OUT, "w", encoding="utf-8") as f:
            f.write(text)
        print(f"record: wrote {os.path.relpath(OUT, ROOT)}")


if __name__ == "__main__":
    main()
