#!/usr/bin/env python3
"""List the recorded mutants where yamlguard and the reference parser differ,
with every oracle's output, to review and keep crates/yamlguard/tests/data/
divergences.tsv up to date (that file is written by hand: one reviewed
category per row).

usage: classify.py [--yamlguard BIN] [ID...]
"""
import argparse
import json
import os
import subprocess
import sys
import tempfile

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from run import ORACLES, _one, ok  # noqa: E402

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", "..", ".."))
TSV = os.path.join(ROOT, "crates/yamlguard/tests/data/differential.tsv")


def events(cmd, env=None, stdin=None):
    r = subprocess.run(cmd, capture_output=True, env=env, input=stdin)
    return r.returncode, r.stdout.decode("utf-8", "replace") + r.stderr.decode("utf-8", "replace")[-300:]


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--yamlguard", default=os.path.join(ROOT, "target/release/yamlguard"))
    ap.add_argument("ids", nargs="*")
    a = ap.parse_args()
    rows = [l.rstrip("\n").split("\t") for l in open(TSV, encoding="utf-8") if l[0].isdigit()]
    node_modules = os.path.join(ORACLES, "node", "node_modules")
    for r in rows:
        i, text, ref, fy, js = r[0], json.loads(r[1]), r[2], r[3], r[4]
        if a.ids and i not in a.ids:
            continue
        with tempfile.NamedTemporaryFile("w", suffix=".yaml", delete=False, encoding="utf-8", newline="") as f:
            f.write(text)
            p = f.name
        yg = _one([a.yamlguard, "events", p])
        if yg == ref and not a.ids:
            os.unlink(p)
            continue
        agree = [n for n, v in (("libfyaml", fy), ("eemeli-yaml", js)) if v == yg]
        print(f"===== {i}: ref {ref}  yamlguard {yg}  agree: {','.join(agree) or 'none'}")
        print(repr(text))
        print("--- reference parser")
        print(events(["node", os.path.join(ORACLES, "ref_batch.js"), os.path.join(ORACLES, "ref", "parser-1.2", "javascript")],
                     dict(os.environ, NODE_PATH=node_modules), (p + "\n").encode())[1])
        print("--- yamlguard")
        print(events([a.yamlguard, "events", p])[1])
        os.unlink(p)


if __name__ == "__main__":
    main()
