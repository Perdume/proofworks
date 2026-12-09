#!/usr/bin/env python3
"""Replay the cronie conformance suites against popular cron libraries.

    survey.py                 run every library, print a summary, write results/<lib>.tsv
    survey.py croniter ...    only the named libraries
    survey.py --check         run every library, compare with results/summary.txt

Each mismatch row: suite, zone, expression, start, expected (cronie), got (library).
Libraries and adapters (versions pinned to what the phase-0 survey installed):
    croniter 7.0.0     croniter_adapter.py   PYTHONPATH=$PYLIB (default /tmp/r2/py/lib)
    cron-parser 5.10.7 node_adapter.js       NODE_PATH=$NODE_MODULES (default /tmp/r2/node/node_modules)
    croner 11.1.0      node_adapter.js
    gronx 1.20.15      gronx/build.sh -> $ORACLE_BIN/gronx_adapter
    robfig 3.0.1       ../oracles/robfig  -> $ORACLE_BIN/robfig_oracle (the K8s dialect itself)
"""
import datetime as dt
import os
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.abspath(os.path.join(HERE, "..", "..", ".."))
SUITE = os.path.join(ROOT, "crates", "cronspec", "suite", "cronie")
BIN = os.environ.get("ORACLE_BIN", "/tmp/r2/bin")
PYLIB = os.environ.get("PYLIB", "/tmp/r2/py/lib")
NODE = os.environ.get("NODE_MODULES", "/tmp/r2/node/node_modules")
LIBS = {
    "croniter": ([sys.executable, os.path.join(HERE, "croniter_adapter.py")], {"PYTHONPATH": PYLIB}),
    "cron-parser": (["node", os.path.join(HERE, "node_adapter.js"), "cron-parser"], {"NODE_PATH": NODE}),
    "croner": (["node", os.path.join(HERE, "node_adapter.js"), "croner"], {"NODE_PATH": NODE}),
    "gronx": ([os.path.join(BIN, "gronx_adapter")], {}),
    "robfig": ([os.path.join(BIN, "robfig_oracle")], {}),
}
SETS = ["realistic", "random", "dst"]


def unix(s):
    return int(dt.datetime.strptime(s, "%Y-%m-%dT%H:%M:%SZ").replace(tzinfo=dt.timezone.utc).timestamp())


def iso(t):
    return dt.datetime.fromtimestamp(int(float(t)), dt.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")


def load(name):
    rows = []
    for line in open(os.path.join(SUITE, f"{name}.tsv")):
        if line.startswith("#"):
            continue
        z, e, s, n, exp = line.rstrip("\n").split("\t")
        rows.append((z, e, s, int(n), exp))
    return rows


def norm(out, n):
    """Library output -> ('!error' | tuple of ISO runs)."""
    out = out.strip()
    if out.startswith(("!error", "!panic")):
        return "!error"
    runs = [iso(x) for x in out.split() if not x.startswith("!")]
    return tuple(runs[:n])


def compare(exp, got):
    if exp == "!error" or got == "!error":
        if exp == got:
            return None
        return "accepts" if exp == "!error" else "rejects"
    want = tuple(exp.split()) if exp else ()
    if want == got:
        return None
    if len(got) < len(want) and want[: len(got)] == got:
        return "stops"
    return "runs"


def main():
    check = "--check" in sys.argv
    only = [a for a in sys.argv[1:] if not a.startswith("-")] or list(LIBS)
    os.makedirs(os.path.join(HERE, "results"), exist_ok=True)
    table = [f"{'library':12} {'set':10} {'cases':>6} {'ok':>6} {'rejects':>8} {'accepts':>8} {'runs':>6} {'stops':>6}"]
    print(table[0])
    for lib in only:
        cmd, env = LIBS[lib]
        rows_out = []
        for name in SETS:
            rows = load(name)
            inp = "".join(f"{z}\t{e}\t{unix(s)}\t{n}\n" for z, e, s, n, _ in rows)
            p = subprocess.run(cmd, input=inp, capture_output=True, text=True, timeout=900, env={**os.environ, **env})
            outs = p.stdout.splitlines()
            assert len(outs) == len(rows), (lib, name, len(outs), len(rows), p.stderr[-500:])
            tally = {"ok": 0, "rejects": 0, "accepts": 0, "runs": 0, "stops": 0}
            for (z, e, s, n, exp), o in zip(rows, outs):
                got = norm(o, n)
                kind = compare(exp, got)
                tally[kind or "ok"] += 1
                if kind:
                    g = o.strip() if got == "!error" else " ".join(got)
                    rows_out.append(f"{name}\t{kind}\t{z}\t{e}\t{s}\t{exp}\t{g}")
            table.append(f"{lib:12} {name:10} {len(rows):6} {tally['ok']:6} {tally['rejects']:8} {tally['accepts']:8} {tally['runs']:6} {tally['stops']:6}")
            print(table[-1])
        with open(os.path.join(HERE, "results", f"{lib}.tsv"), "w") as f:
            f.write("# suite\tkind\tzone\texpression\tstart\texpected (cronie)\tgot\n")
            f.write("\n".join(rows_out) + ("\n" if rows_out else ""))
    summary = os.path.join(HERE, "results", "summary.txt")
    if check:
        same = open(summary).read() == "\n".join(table) + "\n"
        print(f"survey: {'identical to' if same else 'DIFFERS from'} results/summary.txt")
        sys.exit(0 if same else 1)
    if only == list(LIBS):
        with open(summary, "w") as f:
            f.write("\n".join(table) + "\n")


if __name__ == "__main__":
    main()
