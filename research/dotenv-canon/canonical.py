#!/usr/bin/env python3
"""Real-loader checks for `make verify-full`.

    python3 canonical.py files DIR          # DIR from `cargo run --example canonical -- DIR`
    python3 canonical.py conformance FILE   # crates/dotenv-canon/conformance/cases.jsonl

files: every file must be read by all six real loaders as exactly its expected variables
(the strict parser's reading), with no error.
conformance: every case's recorded loader readings (from the Rust models) must be what the
real loaders do.
"""
import json, os, sys, tempfile
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import run


def reading(r):
    """An oracle result as {"vars": ..., "error": bool}."""
    if "ok" in r:
        return {"vars": r["ok"], "error": False}
    return {"vars": r.get("partial", {}), "error": True}


def check_files(d):
    exp = [json.loads(l) for l in open(os.path.join(d, "expected.jsonl"), encoding="utf-8")]
    paths = [os.path.join(d, e["file"]) for e in exp]
    res = run.run_all(paths)
    bad = 0
    for o in run.ORACLES:
        for e, r in zip(exp, res[o]):
            got = reading(r)
            if got["error"] or got["vars"] != e["vars"]:
                bad += 1
                if bad <= 10:
                    text = open(os.path.join(d, e["file"]), encoding="utf-8", newline="").read()
                    print(f"MISMATCH {o} {e['file']} {text!r}: got {got}, want {e['vars']}")
    print(f"canonical files: {len(exp)} files x {len(run.ORACLES)} real loaders, {bad} mismatches")
    return bad == 0


def check_conformance(path):
    cases = [json.loads(l) for l in open(path, encoding="utf-8")]
    with tempfile.TemporaryDirectory() as d:
        paths = []
        for i, c in enumerate(cases):
            p = os.path.join(d, f"case-{i}.env")
            with open(p, "w", encoding="utf-8", newline="") as f:
                f.write(c["input"])
            paths.append(p)
        res = run.run_all(paths)
    bad = 0
    for o in run.ORACLES:
        for c, r in zip(cases, res[o]):
            got = reading(r)
            want = c["loaders"][o]
            want = {"vars": want["vars"], "error": "error" in want}
            if got != want:
                bad += 1
                print(f"MISMATCH {o} {c['id']} {c['input']!r}: real {got}, recorded {want}")
    print(f"conformance: {len(cases)} cases x {len(run.ORACLES)} real loaders, {bad} mismatches")
    return bad == 0


if __name__ == "__main__":
    mode, arg = sys.argv[1], sys.argv[2]
    ok = check_files(arg) if mode == "files" else check_conformance(arg)
    sys.exit(0 if ok else 1)
