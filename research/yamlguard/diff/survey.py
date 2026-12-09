#!/usr/bin/env python3
"""Wider differential run than the recorded corpus (not committed).

Generates COUNT mutants with SEED, runs yamlguard and the three pinned
oracles, prints how often yamlguard has each oracle's verdict, and writes every
mutant where yamlguard agrees with none of the three to OUT/none-<n>.yaml for
review (classify.py explains the usual reasons). Exit 1 if there are more such
mutants than --max-none.

usage: survey.py [--count 20000] [--seed 2] [--out DIR] [--max-none N] [--yamlguard BIN]
"""
import argparse
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from mutate import mutants  # noqa: E402
from run import run_all  # noqa: E402

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", "..", ".."))


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--count", type=int, default=20000)
    ap.add_argument("--seed", type=int, default=2)
    ap.add_argument("--out", default=os.path.join(ROOT, "target/yamlguard-survey"))
    ap.add_argument("--max-none", type=int, default=10)
    ap.add_argument("--yamlguard", default=os.path.join(ROOT, "target/release/yamlguard"))
    a = ap.parse_args()
    texts = mutants(os.path.join(ROOT, "crates/yamlguard/suite/yaml-test-suite"), a.seed, a.count)
    v = run_all(texts, a.yamlguard)
    y = v["yamlguard"]
    agree = {k: sum(1 for i in range(a.count) if v[k][i] == y[i]) for k in ("ref", "fy", "js")}
    none = [i for i in range(a.count) if y[i] not in (v["ref"][i], v["fy"][i], v["js"][i])]
    os.makedirs(a.out, exist_ok=True)
    for i in none:
        with open(os.path.join(a.out, f"none-{i}.yaml"), "w", encoding="utf-8", newline="") as f:
            f.write(texts[i])
    print(
        f"survey: {a.count} mutants (seed {a.seed}); same verdict as the reference parser {agree['ref']} "
        f"({100 * agree['ref'] / a.count:.2f}%), libfyaml {agree['fy']} ({100 * agree['fy'] / a.count:.2f}%), "
        f"eemeli/yaml {agree['js']} ({100 * agree['js'] / a.count:.2f}%); agrees with none of them {len(none)}"
        + (f" (written to {os.path.relpath(a.out, ROOT)})" if none else "")
    )
    if len(none) > a.max_none:
        sys.exit(1)


if __name__ == "__main__":
    main()
