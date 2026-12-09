#!/usr/bin/env python3
"""Regenerate lockdiff's committed oracle data from the package managers
themselves.

Oracles, pinned in package.json + package-lock.json here and installed with
`npm ci`:
  npm 12.2.3      @npmcli/arborist's loadVirtual, the reader behind
                  `npm ls --all --package-lock-only`, and the node-semver copy
                  npm bundles (inventory.js, changes.js, semver.js)
  yarn 1.22.22    the Lockfile class behind `yarn install --frozen-lockfile`
                  (inventory-yarn.js)
  Yarn 4.19.0     Project#setupResolutions, behind `yarn install --immutable`
                  (inventory-berry.cjs)
  pnpm 10.34.9    readWantedLockfile, behind `pnpm install --frozen-lockfile`,
  pnpm 8.15.9     for lockfile v9 and v5.4/v6 (inventory-pnpm.js)

  npm ci --ignore-scripts && python3 -I gen.py

Writes, under crates/lockdiff/tests/data/:
  signals/*, signals/cases.tsv        attack lockfiles (attacks.py)
  oracle/<set>/<name>.tsv             the package manager's reading of every
                                      npm/*.json, yarn/*.lock, pnpm/*.yaml and
                                      signals/* file; a yarn.lock is Yarn 4's
                                      when Yarn 4 claims it (a truthy
                                      `__metadata`), else Yarn 1's
  changes.tsv                         the change list between fixture pairs,
                                      computed with npm's semver (changes.js)
  semver.tsv                          compare / diff / caret for every pair in
                                      semver-pairs.txt (semver.js)
  yaml/corpus.jsonl                   1000 seeded YAML documents and how
                                      pnpm's, yarn 1's and Yarn 4's YAML
                                      readers load each (yaml-corpus.js)
The Rust tests (tests/oracle.rs, tests/semver.rs, tests/signals.rs, the yaml
module's js_yaml_corpus) compare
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
YARN1 = os.path.join(HERE, "node_modules", "yarn")
YARN4 = os.path.join(HERE, "node_modules", "@yarnpkg", "cli-dist")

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
    # yarn and pnpm: the same upgrade, lockfile versions of one project, and
    # moving a project between package managers
    ("yarn/basic-old-yarn1", "yarn/basic-yarn1"), ("yarn/basic-old-berry3", "yarn/basic-berry3"),
    ("yarn/basic-old-berry4", "yarn/basic-berry4"), ("yarn/basic-berry3", "yarn/basic-berry4"),
    ("yarn/workspaces-yarn1", "yarn/workspaces-berry4"), ("yarn/sources-berry3", "yarn/sources-berry4"),
    ("pnpm/basic-old-pnpm8", "pnpm/basic-pnpm8"), ("pnpm/basic-old-pnpm10", "pnpm/basic-pnpm10"),
    ("pnpm/basic-pnpm7", "pnpm/basic-pnpm12"), ("pnpm/peers-pnpm8", "pnpm/peers-pnpm10"),
    ("pnpm/workspaces-pnpm7", "pnpm/workspaces-pnpm10"), ("pnpm/sources-pnpm8", "pnpm/sources-pnpm10"),
    ("npm/basic-v3", "yarn/basic-yarn1"), ("yarn/basic-yarn1", "pnpm/basic-pnpm10"),
    ("pnpm/basic-pnpm10", "yarn/basic-berry4"), ("npm/peers-v3", "pnpm/peers-pnpm10"),
    ("npm/sources-v3", "yarn/sources-berry4"), ("yarn/workspaces-berry4", "pnpm/workspaces-pnpm10"),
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

    # 2. each package manager's reading of every committed lockfile
    out = os.path.join(DATA, "oracle")
    sets = ["npm", "yarn", "pnpm", "signals"]
    for s in sets:
        d = os.path.join(out, s)
        os.makedirs(d, exist_ok=True)
        for old in os.listdir(d):
            os.remove(os.path.join(d, old))
    listed = {".json": [], ".lock": [], ".yaml": []}
    for s in sets:
        for f in sorted(os.listdir(os.path.join(DATA, s))):
            stem, ext = os.path.splitext(f)
            if ext in listed:
                listed[ext].append((s, stem, f"{s}__{stem}\t{os.path.join(DATA, s, f)}"))
    with tempfile.TemporaryDirectory() as tmp:
        def run(script, arg, ext, sub):
            stdin = "".join(l + "\n" for _, _, l in listed[ext])
            node(script, [arg, os.path.join(tmp, sub)], stdin)

        def result(sub, s, stem):
            with open(os.path.join(tmp, sub, f"{s}__{stem}.tsv")) as f:
                return f.read()

        run("inventory.js", NPM, ".json", "npm")
        run("inventory-yarn.js", YARN1, ".lock", "yarn1")
        run("inventory-berry.cjs", YARN4, ".lock", "yarn4")
        run("inventory-pnpm.js", HERE, ".yaml", "pnpm")
        for ext, pick in [
            (".json", lambda s, n: result("npm", s, n)),
            # Yarn 4's reading when it claims the file, else Yarn 1's
            (".lock", lambda s, n: result("yarn4", s, n)
                if not result("yarn4", s, n).startswith("!note\t") else result("yarn1", s, n)),
            (".yaml", lambda s, n: result("pnpm", s, n)),
        ]:
            for s, stem, _ in listed[ext]:
                text = pick(s, stem)
                if ext != ".json" and any(l.startswith(("!error", "!note")) for l in text.splitlines()):
                    sys.exit(f"gen.py: the package manager refuses {s}/{stem}{ext}: {text.splitlines()[0]}")
                write(os.path.join(out, s, stem + ".tsv"), text)

    # 3. change lists between fixture pairs
    # an unqualified name is in npm/; the pair id keeps the names as written
    inv = lambda n: os.path.join(DATA, "oracle", n if "/" in n else "npm/" + n) + ".tsv"
    pairs = "".join(f"{b}>{a}\t{inv(b)}\t{inv(a)}\n" for b, a in CHANGE_PAIRS)
    write(os.path.join(DATA, "changes.tsv"),
          "# pair\tkind\tname\tfrom\tto\tlevel\tbreaking  (research/lockdiff/changes.js)\n"
          + node("changes.js", [SEMVER], pairs))

    # 4. semver answers
    with open(os.path.join(HERE, "semver-pairs.txt")) as f:
        pairs = f.read()
    write(os.path.join(DATA, "semver.tsv"), node("semver.js", [SEMVER], pairs))

    # 5. the YAML differential corpus: 1000 seeded documents, each loaded by
    # pnpm's, yarn 1's and Yarn 4's YAML readers
    node("yaml-corpus.js", [os.path.join(DATA, "yaml", "corpus.jsonl"), "1000", "1"], "")


main()
