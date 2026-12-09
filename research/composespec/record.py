#!/usr/bin/env python3
"""Record what compose-go v2.17.0 (the library inside docker compose v5.7.1) says
for every case.

    python3 -I record.py CASES.jsonl ORACLE.jsonl [--runs N]

Builds the oracle runner (oracle/main.go, pinned by oracle/go.mod and go.sum)
with the go command on PATH, runs it over CASES.jsonl and writes one result per
line, in case order:

    {"id", "ok", "yaml" | "error", "warnings"}

Two things compose-go leaves to Go's randomized map iteration are normalized
here and in the replay test the same way: the order of logged warnings (sorted)
and the order of the lines of a multi-error `decoding failed` message (sorted).
With --runs N (N > 1) the oracle runs N times and any case whose normalized
result differs between runs is reported and the recording fails: the generator
must not produce cases whose answer depends on map order.
"""
import json
import os
import subprocess
import sys
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
DECODE = "decoding failed due to the following error(s):\n\n"


def normalize(line):
    r = json.loads(line)
    out = {"id": r["id"], "ok": r["ok"], "warnings": sorted(r.get("warnings") or [])}
    if r["ok"]:
        out["yaml"] = r["yaml"]
    else:
        e = r["error"]
        if e.startswith(DECODE):
            e = DECODE + "\n".join(sorted(e[len(DECODE):].split("\n")))
        out["error"] = e
    return json.dumps(out, ensure_ascii=False, sort_keys=True)


def main():
    args = [a for a in sys.argv[1:] if not a.startswith("--")]
    runs = 1
    if "--runs" in sys.argv:
        runs = int(sys.argv[sys.argv.index("--runs") + 1])
        args = [a for a in args if a != str(runs)]
    cases_path, out_path = args
    with tempfile.TemporaryDirectory() as tmp:
        exe = os.path.join(tmp, "cs-oracle")
        subprocess.run(["go", "build", "-o", exe, "."], cwd=os.path.join(HERE, "oracle"), check=True)
        with open(cases_path, "rb") as f:
            data = f.read()
        results = []
        for _ in range(runs):
            p = subprocess.run([exe], input=data, capture_output=True, check=True)
            lines = [normalize(l) for l in p.stdout.decode("utf-8").split("\n") if l]
            results.append(lines)
    ids = [json.loads(l)["id"] for l in data.decode("utf-8").split("\n") if l]
    first = results[0]
    if [json.loads(l)["id"] for l in first] != ids:
        sys.exit("record: the oracle's results are not in case order")
    unstable = [ids[i] for i in range(len(ids)) if len({r[i] for r in results}) > 1]
    if unstable:
        sys.exit("record: %d cases depend on Go map order: %s" % (len(unstable), " ".join(unstable[:20])))
    with open(out_path, "w", encoding="utf-8", newline="\n") as f:
        for l in first:
            f.write(l + "\n")
    ok = sum(1 for l in first if json.loads(l)["ok"])
    print("record: %d cases (%d ok, %d errors) -> %s" % (len(first), ok, len(first) - ok, out_path), file=sys.stderr)


if __name__ == "__main__":
    main()
