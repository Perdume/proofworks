#!/usr/bin/env python3
"""Check cronspec's cronie-vs-Kubernetes lint claims against the real
schedulers and record the evidence (crates/cronspec/tests/data/lint_record.tsv).

For every corpus expression and zone, both oracles (cronie's own parser plus
crond-loop replay, and robfig/cron v3.0.1) compute 12 runs from fixed starts
(2026-01-01 in UTC; 6 hours before each 2026 transition in DST zones) and
from every witness start the lint reported. tests/lint.rs then requires:
  * at a fixed start where the two oracles disagree, lint made a claim;
  * every claim's witness runs are exactly the oracles' first runs, and differ.

    lint_record.py            regenerate the record
    lint_record.py --check    regenerate in memory and compare byte for byte
"""
import os
import subprocess
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import cases as C

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
OUT = os.path.join(ROOT, "crates", "cronspec", "tests", "data", "lint_record.tsv")
BIN = os.environ.get("ORACLE_BIN", "/tmp/r2/bin")
CLI = os.path.join(ROOT, "target", "release", "cronspec")


def corpus():
    rows = []
    for e in C.vixie_realistic(400, 21) + C.vixie_random(400, 23):
        rows.append(("UTC", e))
    seen = set()
    for z, e, s, n in C.dst_cases("cronie"):
        if (z, e) not in seen:
            seen.add((z, e))
            rows.append((z, e))
    return rows


def oracle(name, cases):
    inp = "".join(f"{z}\t{e}\t{s}\t{n}\n" for z, e, s, n in cases)
    out = subprocess.run([f"{BIN}/{name}"], input=inp, capture_output=True, text=True, check=True).stdout.splitlines()
    assert len(out) == len(cases)
    return out


def main():
    rows = corpus()
    by_zone = {}
    for z, e in rows:
        by_zone.setdefault(z, []).append(e)
    witness = []  # (zone, expr, start)
    for z, es in by_zone.items():
        args = [CLI, "lint", "--tsv", "-d", "cronie,k8s", "--from", "2026-01-01T00:00:00Z", "--years", "1"]
        if z != "UTC":
            args += ["-z", z]
        out = subprocess.run(args, input="".join(e + "\n" for e in es), capture_output=True, text=True).stdout
        for line in out.splitlines():
            c = line.split("\t")
            if c[1] in ("runs-differ", "dst-differs") and c[5]:
                witness.append((z, c[0], int(c[5])))
    starts = []
    for z, e in rows:
        if z == "UTC":
            starts.append((z, e, C.START))
        else:
            for kind, at, _, _ in C.transitions_2026(z):
                starts.append((z, e, at - 6 * 3600))
    keys = list(dict.fromkeys([(z, e, s, "fixed") for z, e, s in starts] + [(z, e, s, "witness") for z, e, s in witness]))
    cases = [(z, e, s, 12) for z, e, s, _ in keys]
    cr = oracle("cronie_oracle", cases)
    k8 = oracle("robfig_oracle", cases)
    lines = ["# cronie vs robfig/cron v3.0.1 runs at fixed and lint-witness starts (research/cronspec/lint_record.py)",
             "# columns: zone, expression, start, kind, cronie oracle runs, robfig oracle runs"]
    for (z, e, s, k), a, b in zip(keys, cr, k8):
        lines.append(f"{z}\t{e}\t{s}\t{k}\t{a}\t{b}")
    text = "\n".join(lines) + "\n"
    differ = sum(1 for a, b in zip(cr, k8) if a != b and not a.startswith("!") and not b.startswith("!"))
    print(f"lint record: {len(rows)} expressions, {len(keys)} starts ({len(witness)} witnesses), oracles disagree at {differ}")
    if "--check" in sys.argv:
        same = open(OUT).read() == text
        print("lint record:", "identical" if same else "DIFFERS")
        sys.exit(0 if same else 1)
    open(OUT, "w").write(text)


if __name__ == "__main__":
    main()
