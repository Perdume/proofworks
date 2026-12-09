#!/usr/bin/env python3
"""Compare the Rust models with the real loaders, result by result.

    python3 compare.py --full FULL.jsonl --corpus DIR [--show N] [--only DIALECT]

FULL.jsonl is what record.py --full wrote for DIR. The models run through
`cargo run --example models`. Errors compare by kind only (ok vs error) plus, for dotenvy,
the variables set before the error.
"""
import argparse, collections, json, os, subprocess, sys
O = ["python", "npm", "node", "godotenv", "compose", "dotenvy"]
ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))


def norm(r, o):
    if "ok" in r:
        return ("ok", r["ok"])
    return ("err", r.get("partial", {}) if o == "dotenvy" else {})


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--full", required=True)
    ap.add_argument("--corpus", required=True)
    ap.add_argument("--show", type=int, default=3)
    ap.add_argument("--only")
    a = ap.parse_args()
    real = [json.loads(l) for l in open(a.full)]
    paths = "".join(os.path.join(a.corpus, r["case"]) + "\n" for r in real)
    p = subprocess.run(["cargo", "run", "-q", "--release", "-p", "dotenv-canon", "--example", "models"],
                       input=paths, capture_output=True, text=True, cwd=ROOT)
    if p.returncode:
        sys.exit(p.stderr)
    model = [json.loads(l) for l in p.stdout.split("\n") if l]
    bad = collections.Counter(); shown = collections.Counter()
    for r, m in zip(real, model):
        for o in O:
            if a.only and o != a.only:
                continue
            if norm(r[o], o) != norm(m[o], o):
                bad[o] += 1
                if shown[o] < a.show:
                    shown[o] += 1
                    body = open(os.path.join(a.corpus, r["case"]), encoding="utf-8", newline="").read()
                    print(f"--- {o} {r['case']} {body!r}\n  real  {norm(r[o], o)}\n  model {norm(m[o], o)}")
    for o in O:
        if not a.only or o == a.only:
            print(f"{o:9s} mismatches {bad[o]:6d} / {len(real)}")


if __name__ == "__main__":
    main()
