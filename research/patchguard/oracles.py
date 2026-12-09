#!/usr/bin/env python3
"""Run five existing diff appliers (seven configurations) over the exported drift benchmark.

    cargo run --release -p patchguard --example bench -- export /tmp/pgbench
    python3 research/patchguard/oracles.py /tmp/pgbench --write crates/patchguard/bench/oracle-record.tsv

For every case and patch kind (plain, unique, unique1) each applier's result
is classified against the provenance-defined expected file:
    c        correct (byte-identical to expected)
    r        refused (non-zero exit, exception, or `false`)
    w:HASH   applied, but the output differs from expected (a silent
             misapply); HASH is the FNV-1a hash used by the Rust gate.

Appliers (pinned versions; see setup.sh):
    git      git apply 2.43 (default options)
    gnu      GNU patch 2.7.6 (default fuzz 2)
    gnuF0    GNU patch 2.7.6 with -F0 (no fuzz)
    jsdiff0  jsdiff 8.0.4 applyPatch, fuzzFactor 0
    jsdiff2  jsdiff 8.0.4 applyPatch, fuzzFactor 2
    diffy    Rust diffy 0.4.2 (diffy::apply)
    patchng  Python patch-ng 1.19.1
"""
import json
import os
import shutil
import subprocess
import sys
import tempfile
from concurrent.futures import ProcessPoolExecutor

ORACLE = os.environ.get("PG_ORACLES", "/tmp/r2")
KINDS = ["plain", "unique", "unique1"]
TOOLS = ["git", "gnu", "gnuF0", "jsdiff0", "jsdiff2", "diffy", "patchng"]


def fnv(b: bytes) -> str:
    h = 0xCBF29CE484222325
    for x in b:
        h ^= x
        h = (h * 0x100000001B3) & 0xFFFFFFFFFFFFFFFF
    return "%012x" % (h >> 16)


def classify(out, expected):
    if out is None:
        return "r"
    if expected is not None and out == expected:
        return "c"
    return "w:" + fnv(out)


def run_cli(cmd, drifted, patch, stdin=False):
    with tempfile.TemporaryDirectory(prefix="pgo.") as w:
        with open(os.path.join(w, "f"), "wb") as fh:
            fh.write(drifted)
        pp = os.path.join(w, "p.patch")
        with open(pp, "wb") as fh:
            fh.write(patch)
        if stdin:
            with open(pp, "rb") as inp:
                r = subprocess.run(cmd, stdin=inp, cwd=w, capture_output=True)
        else:
            r = subprocess.run(cmd + [pp], cwd=w, capture_output=True)
        if r.returncode != 0:
            return None
        with open(os.path.join(w, "f"), "rb") as fh:
            return fh.read()


def run_diffy(drifted, patch):
    with tempfile.TemporaryDirectory(prefix="pgd.") as w:
        b, p, o = (os.path.join(w, x) for x in ("b", "p", "o"))
        open(b, "wb").write(drifted)
        open(p, "wb").write(patch)
        r = subprocess.run([ORACLE + "/rs/diffy-oracle/target/release/diffy-oracle", b, p, o], capture_output=True)
        return open(o, "rb").read() if r.returncode == 0 else None


def run_patchng(drifted, patch):
    sys.path.insert(0, ORACLE + "/py/lib")
    import logging

    import patch_ng

    logging.disable(logging.CRITICAL)
    with tempfile.TemporaryDirectory(prefix="pgp.") as w:
        open(os.path.join(w, "f"), "wb").write(drifted)
        try:
            ps = patch_ng.fromstring(patch)
            ok = ps and ps.apply(strip=1, root=w)
        except Exception:
            ok = False
        return open(os.path.join(w, "f"), "rb").read() if ok else None


def one_case(args):
    d, = args
    drifted = open(os.path.join(d, "drifted"), "rb").read()
    ep = os.path.join(d, "expected")
    expected = open(ep, "rb").read() if os.path.exists(ep) else None
    row = {}
    for k in KINDS:
        patch = open(os.path.join(d, k + ".patch"), "rb").read()
        row[(k, "git")] = classify(run_cli(["git", "apply", "-p1"], drifted, patch), expected)
        row[(k, "gnu")] = classify(
            run_cli(["patch", "-s", "-N", "-p1", "-r", "-", "--no-backup-if-mismatch"], drifted, patch, stdin=True), expected
        )
        row[(k, "gnuF0")] = classify(
            run_cli(["patch", "-s", "-N", "-F0", "-p1", "-r", "-", "--no-backup-if-mismatch"], drifted, patch, stdin=True), expected
        )
        row[(k, "diffy")] = classify(run_diffy(drifted, patch), expected)
        row[(k, "patchng")] = classify(run_patchng(drifted, patch), expected)
    return row


NODE = r"""
const fs = require('fs'), path = require('path');
const Diff = require(process.env.PG_ORACLES + '/node/node_modules/diff');
const dir = process.argv[1]; const names = JSON.parse(fs.readFileSync(0, 'utf8'));
const out = {};
for (const n of names) {
  const d = path.join(dir, n);
  const drifted = fs.readFileSync(path.join(d, 'drifted'), 'utf8');
  for (const k of ['plain', 'unique', 'unique1']) {
    const p = fs.readFileSync(path.join(d, k + '.patch'), 'utf8');
    for (const fz of [0, 2]) {
      let o; try { o = Diff.applyPatch(drifted, p, { fuzzFactor: fz }); } catch (e) { o = false; }
      out[n + '\t' + k + '\tjsdiff' + fz] = (o === false) ? null : Buffer.from(o, 'utf8').toString('base64');
    }
  }
}
process.stdout.write(JSON.stringify(out));
"""


def main():
    root = sys.argv[1]
    write = sys.argv[sys.argv.index("--write") + 1] if "--write" in sys.argv else None
    index = [l.rstrip("\n").split("\t") for l in open(os.path.join(root, "index.tsv"))][1:]
    names = ["%s-%s" % (r[0], r[1]) for r in index]
    with ProcessPoolExecutor(max_workers=os.cpu_count()) as ex:
        rows = list(ex.map(one_case, [(os.path.join(root, n),) for n in names], chunksize=8))
    env = dict(os.environ, PG_ORACLES=ORACLE)
    js = json.loads(subprocess.run(["node", "-e", NODE, root], input=json.dumps(names).encode(), capture_output=True, env=env, check=True).stdout)
    for n, row in zip(names, rows):
        d = os.path.join(root, n)
        ep = os.path.join(d, "expected")
        expected = open(ep, "rb").read() if os.path.exists(ep) else None
        for k in KINDS:
            for fz in (0, 2):
                b64 = js[n + "\t" + k + "\tjsdiff%d" % fz]
                import base64

                out = None if b64 is None else base64.b64decode(b64)
                row[(k, "jsdiff%d" % fz)] = classify(out, expected)
    versions = "git %s; GNU patch %s; jsdiff %s; diffy 0.4.2; patch-ng 1.19.1" % (
        subprocess.run(["git", "--version"], capture_output=True, text=True).stdout.split()[-1],
        subprocess.run(["patch", "--version"], capture_output=True, text=True).stdout.split()[2],
        json.load(open(ORACLE + "/node/node_modules/diff/package.json"))["version"],
    )
    lines = ["# patchguard drift bench oracle record: " + versions,
             "set\tid\tfingerprint\tkind\t" + "\t".join(TOOLS)]
    for r, row in zip(index, rows):
        for k in KINDS:
            lines.append("\t".join([r[0], r[1], r[4], k] + [row[(k, t)] for t in TOOLS]))
    text = "\n".join(lines) + "\n"
    if write:
        open(write, "w").write(text)
    # Summary
    for s in ("probe", "mixed", "hostile"):
        for k in KINDS:
            for t in TOOLS:
                cl = [row[(k, t)][0] for r, row in zip(index, rows) if r[0] == s]
                print("%-8s %-8s %-8s correct %5d refused %5d wrong %5d" % (s, k, t, cl.count("c"), cl.count("r"), cl.count("w")))


if __name__ == "__main__":
    main()
