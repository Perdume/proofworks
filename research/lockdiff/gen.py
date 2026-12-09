#!/usr/bin/env python3
"""Regenerate lockdiff's committed oracle data from npm itself.

Oracle: npm 12.2.3 (pinned in package.json + package-lock.json here, installed
with `npm ci`): @npmcli/arborist's loadVirtual, the reader behind
`npm ls --all --package-lock-only`, and the node-semver copy npm bundles.

  npm ci --ignore-scripts && python3 -I gen.py

Writes, under crates/lockdiff/tests/data/:
  signals/*.json, signals/cases.tsv   attack lockfiles (attacks.py)
  oracle/<set>/<name>.tsv             npm's reading of every npm/*.json and
                                      signals/*.json (inventory.js)
  changes.tsv                         the change list between fixture pairs,
                                      computed with npm's semver (changes.js)
  semver.tsv                          compare / diff / caret for every pair in
                                      semver-pairs.txt (semver.js)
The Rust tests (tests/oracle.rs, tests/semver.rs, tests/signals.rs) compare
lockdiff with these files; `make oracle-drift.lockdiff` reruns this script
and requires byte-identical output.
"""
import os
import subprocess
import sys
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.abspath(os.path.join(HERE, "..", ".."))
DATA = os.path.join(ROOT, "crates", "lockdiff", "tests", "data")
NPM = os.path.join(HERE, "node_modules", "npm")
SEMVER = os.path.join(NPM, "node_modules", "semver")

# Fixture pairs for the change oracle: every lockfile format transition within
# one project, the dependency upgrade basic-old -> basic, and project switches
# (everything added and removed, links, aliases, git and file sources).
CHANGE_PAIRS = [
    ("basic-v1", "basic-v2"), ("basic-v2", "basic-v3"), ("basic-v1", "basic-v3"),
    ("basic-old-v3", "basic-v3"), ("basic-v3", "basic-old-v3"), ("basic-v1", "basic-old-v3"),
    ("sources-v1", "sources-v3"), ("sources-v2", "sources-v3"),
    ("workspaces-v1", "workspaces-v3"), ("workspaces-v2", "workspaces-v3"),
    ("peers-v1", "peers-v3"), ("peers-v2", "peers-v3"),
    ("basic-v3", "sources-v3"), ("sources-v3", "workspaces-v3"),
    ("workspaces-v3", "peers-v3"), ("peers-v3", "basic-old-v3"),
    ("basic-v1", "workspaces-v1"), ("sources-v2", "peers-v2"),
]


def node(script, args, stdin):
    r = subprocess.run(["node", os.path.join(HERE, script)] + args, input=stdin.encode(),
                       capture_output=True, check=False)
    if r.returncode != 0:
        sys.stderr.write(r.stderr.decode())
        sys.exit(f"gen.py: {script} failed")
    return r.stdout.decode()


def write(path, text):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "w", newline="\n") as f:
        f.write(text)


def main():
    if not os.path.isdir(NPM):
        sys.exit("gen.py: run `npm ci --ignore-scripts` in research/lockdiff first")

    # 1. attack lockfiles, derived from the npm-generated fixtures
    subprocess.run([sys.executable, "-I", os.path.join(HERE, "attacks.py"), DATA], check=True)

    # 2. npm's reading of every committed lockfile
    sets = ["npm", "signals"]
    with tempfile.TemporaryDirectory() as tmp:
        lines = []
        for s in sets:
            for f in sorted(os.listdir(os.path.join(DATA, s))):
                if f.endswith(".json"):
                    lines.append(f"{s}__{f[:-5]}\t{os.path.join(DATA, s, f)}")
        node("inventory.js", [NPM, tmp], "\n".join(lines) + "\n")
        out = os.path.join(DATA, "oracle")
        for s in sets:
            d = os.path.join(out, s)
            os.makedirs(d, exist_ok=True)
            for old in os.listdir(d):
                os.remove(os.path.join(d, old))
        for line in lines:
            ident = line.split("\t", 1)[0]
            s, name = ident.split("__", 1)
            with open(os.path.join(tmp, ident + ".tsv")) as f:
                write(os.path.join(out, s, name + ".tsv"), f.read())

    # 3. change lists between fixture pairs
    inv = os.path.join(DATA, "oracle", "npm")
    pairs = "".join(f"{b}>{a}\t{inv}/{b}.tsv\t{inv}/{a}.tsv\n" for b, a in CHANGE_PAIRS)
    write(os.path.join(DATA, "changes.tsv"),
          "# pair\tkind\tname\tfrom\tto\tlevel\tbreaking  (research/lockdiff/changes.js)\n"
          + node("changes.js", [SEMVER], pairs))

    # 4. semver answers
    with open(os.path.join(HERE, "semver-pairs.txt")) as f:
        pairs = f.read()
    write(os.path.join(DATA, "semver.tsv"), node("semver.js", [SEMVER], pairs))


main()
