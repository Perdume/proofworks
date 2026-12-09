#!/usr/bin/env python3
# Round 27: npm semver range satisfaction -- faithful replication of node-semver.
#
# Oracle (runnable reference implementation): node-semver (`semver`), the npm
# reference for `satisfies(version, range)`. gen.py builds (version, range)
# pairs (crafted edge cases + fuzzed over npm's range grammar), records the
# oracle's range-validity + satisfaction, and emits
# crates/semverreq/tests/corpus.rs. A third party reruns gen.py (make verify-full).
import json, os, subprocess, random, sys, tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.abspath(os.path.join(HERE, "..", "..", ".."))
OUT = os.path.join(ROOT, "crates", "semverreq", "tests", "corpus.rs")
NODE_MODULES = os.path.join(HERE, "node_modules")  # npm ci (package-lock.json)

pairs = []  # list of [version, range]

def add(v, r):
    pairs.append([v, r])

# ---- crafted versions x crafted ranges (every operator / rule) ----
CRAFT_VERS = [
    "0.0.0", "1.0.0", "1.2.3", "1.2.4", "0.2.3", "0.2.5", "0.3.0", "0.0.3",
    "0.0.4", "2.0.0", "1.9.9", "1.3.0", "1.2.0", "2.3.4", "2.3.5",
    "1.2.3-alpha", "1.2.3-alpha.1", "1.2.3-alpha.2", "1.2.3-beta",
    "1.2.3-rc.1", "1.2.4-alpha", "2.0.0-rc.1", "1.0.0-0", "1.2.3+build",
    "3.0.0", "10.0.0", "1.2.10",
]
CRAFT_RANGES = [
    "*", "", "1", "1.2", "1.2.3", "1.x", "1.2.x", "1.X", "1.*", "x",
    "=1.2.3", ">1.2.3", "<1.2.3", ">=1.2.3", "<=1.2.3",
    "^1.2.3", "^0.2.3", "^0.0.3", "^1.2.x", "^0.0.x", "^0.x", "^0", "^1",
    "^0.0", "^1.2", "^0.2.3-beta.2", "^1.2.3-alpha",
    "~1.2.3", "~1.2", "~1", "~0.2.3", "~1.2.3-beta.2", "~1.x",
    ">=1.2.3 <2.0.0", ">1.0.0 <1.5.0", ">=1.2.0 <1.3.0",
    "1.2.3 - 2.3.4", "1.2 - 2.3", "1.2.3 - 2.3", "1 - 2",
    "1.2.3 || 2.3.4", "^1.0.0 || ^2.0.0", "<1.0.0 || >=2.0.0",
    ">=1.2.3-alpha <1.2.3", ">1.2.0", ">=1.0.0-alpha",
    ">=1.2.3-alpha.1 <1.2.4", "1.2.3 - 1.2.3",
]
for v in CRAFT_VERS:
    for r in CRAFT_RANGES:
        add(v, r)

# ---- a few intentionally invalid ranges (oracle marks them invalid) ----
for r in ["foo", ">=", "1.2.3...4", "^^1", ">= <", "1.2.3 2.3.4 -"]:
    add("1.2.3", r)

# ---- fuzz over npm's range grammar (always well-formed so validity holds) ----
def rnum(rng):
    return rng.choice([0, 0, 1, 1, 2, 3])

def partial(rng, allow_wild=True, allow_pre=True):
    k = rng.random()
    if allow_wild and k < 0.15:
        return rng.choice(["*", "x", "X"])
    if allow_wild and k < 0.30:
        return f"{rnum(rng)}.{rng.choice(['x','X','*'])}"
    if allow_wild and k < 0.42:
        return f"{rnum(rng)}"
    if k < 0.55:
        return f"{rnum(rng)}.{rnum(rng)}"
    base = f"{rnum(rng)}.{rnum(rng)}.{rnum(rng)}"
    if allow_pre and rng.random() < 0.3:
        base += "-" + rng.choice(["alpha", "alpha.1", "beta", "beta.2", "rc.1", "0", "1"])
    return base

def comparator(rng):
    k = rng.random()
    if k < 0.25:
        return rng.choice(["^", "~"]) + partial(rng)
    if k < 0.45:
        op = rng.choice(["", "", "=", ">", "<", ">=", "<="])
        return op + partial(rng, allow_wild=(op == ""))
    # a plain simple/partial
    return partial(rng)

def and_set(rng):
    if rng.random() < 0.18:
        # hyphen range
        return partial(rng, allow_wild=False) + " - " + partial(rng, allow_wild=False)
    n = rng.randint(1, 3)
    return " ".join(comparator(rng) for _ in range(n))

def rand_range(rng):
    n = rng.randint(1, 3)
    return " || ".join(and_set(rng) for _ in range(n))

def rand_version(rng):
    base = f"{rnum(rng)}.{rnum(rng)}.{rnum(rng)}"
    if rng.random() < 0.4:
        base += "-" + rng.choice(["alpha", "alpha.1", "alpha.2", "beta", "beta.2",
                                   "rc.1", "0", "1", "0.0"])
    if rng.random() < 0.1:
        base += "+build." + str(rng.randint(1, 9))
    return base

def fuzz(count, seed):
    rng = random.Random(seed)
    for _ in range(count):
        add(rand_version(rng), rand_range(rng))

fuzz(5000, 27001)
fuzz(3000, 424242)

# ---- run the oracle ----
pairs_json = os.path.join(tempfile.mkdtemp(prefix="svr_"), "pairs.json")
with open(pairs_json, "w") as f:
    json.dump(pairs, f)

env = dict(os.environ, NODE_PATH=NODE_MODULES)
res = subprocess.run(["node", os.path.join(HERE, "satisfies.js"), pairs_json],
                     capture_output=True, text=True, env=env)
if res.returncode != 0:
    sys.stderr.write("NODE ORACLE FAILED:\n" + res.stderr)
    sys.exit(1)

rows = []
nvalid = ninvalid = nsat = 0
for ln in res.stdout.splitlines():
    if not ln:
        continue
    parts = ln.split("\t")
    v, r, valid, sat = parts[0], parts[1], parts[2] == "1", parts[3] == "1"
    rows.append((v, r, valid, sat))
    if valid:
        nvalid += 1
        if sat:
            nsat += 1
    else:
        ninvalid += 1

# dedup (version, range)
seen = set()
uniq = []
for row in rows:
    key = (row[0], row[1])
    if key in seen:
        continue
    seen.add(key)
    uniq.append(row)
rows = uniq

def rs_str(s):
    return '"' + s.replace("\\", "\\\\").replace('"', '\\"') + '"'

lines = []
for (v, r, valid, sat) in rows:
    lines.append(f"    Case {{ v: {rs_str(v)}, range: {rs_str(r)}, valid: {str(valid).lower()}, sat: {str(sat).lower()} }},")

body = (
    "// AUTO-GENERATED by research/round27/ver/gen.py -- do not edit by hand.\n"
    "// Oracle: node-semver (`semver`) satisfies(version, range), the npm reference.\n"
    "// valid = the range parses; sat = version satisfies it (includePrerelease=false).\n\n"
    "pub struct Case {\n"
    "    pub v: &'static str,\n"
    "    pub range: &'static str,\n"
    "    pub valid: bool,\n"
    "    pub sat: bool,\n"
    "}\n\n"
    f"// {len(rows)} cases ({nsat} satisfied, {nvalid} valid ranges, {ninvalid} invalid).\n"
    "pub const CASES: &[Case] = &[\n" + "\n".join(lines) + "\n];\n")

with open(OUT, "w") as f:
    f.write(body)

print(f"wrote {OUT}: {len(rows)} unique cases ({nvalid} valid, {ninvalid} invalid, {nsat} satisfied)")
