#!/usr/bin/env python3
"""lockdiff against the package managers on real lockfile history.

  make -C crates/lockdiff realworld        (part of `make verify-full`)

pairs.tsv lists 132 (commit^1, commit) changes of package-lock.json in 36
popular repositories, picked by collect.py: every lockfileVersion transition,
then dependency-bot updates and ordinary commits spread over each history;
and 12 changes of yarn.lock (Yarn 1 and Yarn 2+, one project moving from
Yarn 1 to Yarn 2+) and pnpm-lock.yaml (lockfile v5.4, v6 and v9, two
projects moving from v6 to v9) between release tags of 8 projects, picked by
hand. This script

1. fetches the 282 distinct lockfiles from raw.githubusercontent.com at their
   commits or tags (cached by sha256 under target/oracle-cache/lockdiff-corpus/, each
   checked against the sha256 in pairs.tsv);
2. reads every file with its package manager (../inventory.js: npm's
   Arborist.loadVirtual, the code behind `npm ls --all --package-lock-only`;
   ../inventory-yarn.js and ../inventory-berry.cjs: Yarn 1's Lockfile and
   Yarn 4's Project, the latter when it claims the file; ../inventory-pnpm.js:
   pnpm 10's and pnpm 8's readWantedLockfile) and with lockdiff
   (examples/inventory.rs), and requires identical package lists, flags and
   root/workspace invalid edges;
3. computes each pair's change list with npm's node-semver (../changes.js) and
   with `lockdiff --json --top 0`, and requires identical rows;
4. prints the security signals lockdiff raises on the 144 real changes.

Needs node and `npm ci --ignore-scripts` in research/lockdiff (the pinned npm
12.2.3, yarn 1.22.22, Yarn 4.19.0, pnpm 8.15.9 and 10.34.9), curl for the
first fetch, and the release binaries
(`cargo build --release -p lockdiff --bins --examples`).
Exit status: 0 identical, 1 a difference, 2 could not run.
"""
import collections
import concurrent.futures
import hashlib
import json
import os
import subprocess
import sys
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
RESEARCH = os.path.dirname(HERE)
ROOT = os.path.abspath(os.path.join(RESEARCH, "..", ".."))
NPM = os.path.join(RESEARCH, "node_modules", "npm")
YARN1 = os.path.join(RESEARCH, "node_modules", "yarn")
YARN4 = os.path.join(RESEARCH, "node_modules", "@yarnpkg", "cli-dist")
SEMVER = os.path.join(NPM, "node_modules", "semver")
CACHE = os.environ.get("LOCKDIFF_CORPUS") or os.path.join(ROOT, "target", "oracle-cache", "lockdiff-corpus")
BIN = os.path.join(ROOT, "target", "release", "lockdiff")
INVENTORY = os.path.join(ROOT, "target", "release", "examples", "inventory")


def die(msg, code=2):
    print(f"realworld: {msg}", file=sys.stderr)
    sys.exit(code)


def read_pairs():
    pairs = []
    with open(os.path.join(HERE, "pairs.tsv")) as f:
        for line in f:
            if line.startswith("#") or not line.strip():
                continue
            repo, before, after, path, hb, ha = line.rstrip("\n").split("\t")[:6]
            pairs.append((repo, before, after, path, hb, ha))
    return pairs


def fetch(item):
    sha, repo, commit, path = item
    dest = os.path.join(CACHE, sha)
    if os.path.exists(dest):
        with open(dest, "rb") as f:
            if hashlib.sha256(f.read()).hexdigest() == sha:
                return None
    url = f"https://raw.githubusercontent.com/{repo}/{commit}/{path}"
    tmp = dest + ".part"
    r = subprocess.run(["curl", "-fsSL", "--retry", "3", "--max-time", "120", "-o", tmp, url], capture_output=True)
    if r.returncode != 0:
        return f"{url}: curl failed: {r.stderr.decode().strip()}"
    with open(tmp, "rb") as f:
        got = hashlib.sha256(f.read()).hexdigest()
    if got != sha:
        os.remove(tmp)
        return f"{url}: sha256 {got}, expected {sha}"
    os.replace(tmp, dest)
    return None


def npm_comparable(text):
    out = []
    for line in text.splitlines():
        if line.startswith("!edge\t"):
            f = line.split("\t")
            if len(f) != 6 or f[5] != "invalid" or "node_modules" in f[1].split("/"):
                continue
        out.append(line)
    return "".join(l + "\n" for l in out)


def main():
    for p, what in ((NPM, "run `npm ci --ignore-scripts` in research/lockdiff"),
                    (BIN, "run `cargo build --release -p lockdiff --bins --examples`"),
                    (INVENTORY, "run `cargo build --release -p lockdiff --bins --examples`")):
        if not os.path.exists(p):
            die(f"{p} is missing: {what}")
    pairs = read_pairs()
    os.makedirs(CACHE, exist_ok=True)
    files = {}
    kind = {}  # sha256 -> npm / yarn / pnpm
    for repo, before, after, path, hb, ha in pairs:
        files.setdefault(hb, (hb, repo, before, path))
        files.setdefault(ha, (ha, repo, after, path))
        k = {"yarn.lock": "yarn", "pnpm-lock.yaml": "pnpm"}.get(os.path.basename(path), "npm")
        kind[hb] = kind[ha] = k
    with concurrent.futures.ThreadPoolExecutor(8) as ex:
        errors = [e for e in ex.map(fetch, files.values()) if e]
    if errors:
        die("could not fetch the corpus:\n  " + "\n  ".join(errors[:10]))
    print(f"corpus: {len(pairs)} changes, {len(files)} lockfiles, "
          f"{sum(os.path.getsize(os.path.join(CACHE, s)) for s in files) / 1e6:.0f} MB")

    failed = False
    with tempfile.TemporaryDirectory() as tmp:
        def listing(k=None):
            return "".join(f"{s}\t{os.path.join(CACHE, s)}\n" for s in sorted(files) if k in (None, kind[s]))

        mine_dir = os.path.join(tmp, "mine")
        for script, arg, k, sub in [("inventory.js", NPM, "npm", "npm"),
                                    ("inventory-yarn.js", YARN1, "yarn", "yarn1"),
                                    ("inventory-berry.cjs", YARN4, "yarn", "yarn4"),
                                    ("inventory-pnpm.js", RESEARCH, "pnpm", "pnpm")]:
            r = subprocess.run(["node", os.path.join(RESEARCH, script), arg, os.path.join(tmp, sub)],
                               input=listing(k).encode(), capture_output=True)
            if r.returncode != 0:
                die(f"{script} failed: " + r.stderr.decode()[-2000:])

        def oracle(s):
            """The package manager's reading (Yarn 4's when it claims a yarn.lock)."""
            if kind[s] == "yarn":
                with open(os.path.join(tmp, "yarn4", s + ".tsv")) as f:
                    t = f.read()
                return os.path.join(tmp, "yarn4" if not t.startswith("!note\t") else "yarn1", s + ".tsv")
            return os.path.join(tmp, kind[s], s + ".tsv")

        r = subprocess.run([INVENTORY, mine_dir], input=listing().encode(), capture_output=True)
        if r.returncode != 0:
            die("lockdiff inventory failed: " + r.stderr.decode()[-2000:])
        same, packages, bundled = 0, 0, 0
        for s in sorted(files):
            with open(oracle(s)) as f:
                want = npm_comparable(f.read()) if kind[s] == "npm" else f.read()
            with open(os.path.join(mine_dir, s + ".tsv")) as f:
                got = f.read()
            if want == got:
                same += 1
                rows = [l for l in got.splitlines() if not l.startswith("!")]
                packages += len(rows)
                bundled += sum("inBundle" in l.split("\t")[5].split(",") for l in rows)
            else:
                failed = True
                w, g = want.splitlines(), got.splitlines()
                i = next((k for k in range(max(len(w), len(g))) if (w[k:k+1] or [None]) != (g[k:k+1] or [None])), 0)
                print(f"DIFFERS {s}: line {i + 1}\n  {kind[s]}:     {w[i:i+1]}\n  lockdiff: {g[i:i+1]}")
        counts = collections.Counter(kind[s] for s in files)
        print(f"inventories: {same}/{len(files)} identical to the package managers "
              f"({counts['npm']} package-lock.json, {counts['yarn']} yarn.lock, {counts['pnpm']} pnpm-lock.yaml; "
              f"{packages} package instances, {bundled} in bundles)")

        # change lists
        ids = [f"{repo}@{after[:12]}" for repo, before, after, *_ in pairs]
        stdin = "".join(f"{i}\t{oracle(p[4])}\t{oracle(p[5])}\n" for i, p in zip(ids, pairs))
        r = subprocess.run(["node", os.path.join(RESEARCH, "changes.js"), SEMVER],
                           input=stdin.encode(), capture_output=True)
        if r.returncode != 0:
            die("node-semver change oracle failed: " + r.stderr.decode()[-2000:])
        want = collections.defaultdict(list)
        for line in r.stdout.decode().splitlines():
            want[line.split("\t", 1)[0]].append(line)

        signals = collections.Counter()
        flagged = []
        total = same_pairs = 0
        for i, p in zip(ids, pairs):
            r = subprocess.run([BIN, "--json", "--top", "0", "--fail-on", "never",
                                os.path.join(CACHE, p[4]), os.path.join(CACHE, p[5])], capture_output=True)
            if r.returncode != 0:
                failed = True
                print(f"DIFFERS {i}: lockdiff exited {r.returncode}: {r.stderr.decode().strip()}")
                continue
            rep = json.loads(r.stdout)
            got = sorted("\t".join([i, c["kind"], c["name"], c["from"] or "", c["to"] or "", c["level"] or "",
                                    "true" if c["breaking"] else "false"]) for c in rep["changes"])
            w = sorted(want.get(i, []))
            total += len(w)
            if got == w:
                same_pairs += 1
            else:
                failed = True
                extra, missing = sorted(set(got) - set(w)), sorted(set(w) - set(got))
                print(f"DIFFERS {i}: lockdiff only {extra[:3]}, node-semver only {missing[:3]}")
            for s in rep["findings"]:
                signals[(s["severity"], s["kind"])] += 1
                if s["severity"] != "low":
                    flagged.append((i, s))
        print(f"changes: {same_pairs}/{len(pairs)} pairs identical to node-semver ({total} changes)")
        print("signals on the real changes:")
        for (sev, kind), n in sorted(signals.items(), key=lambda kv: ({"high": 0, "medium": 1, "low": 2}[kv[0][0]], kv[0][1])):
            print(f"  {sev:<6} {kind:<20} {n}")
        for i, s in flagged:
            what = s.get("after") or s.get("before") or ""
            print(f"  {i}: {s['severity']} {s['kind']} {s['name']}@{s['version']} {what[:90]}")
    if failed:
        print("realworld: DIFFERENT")
        sys.exit(1)
    print("realworld: IDENTICAL")


main()
