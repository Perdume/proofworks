#!/usr/bin/env python3
# Round 26: CODEOWNERS matching -- GitHub vs gitignore-dialect differential.
#
# Oracles (runnable reference implementations):
#   GitHub dialect   : github.com/hmarr/codeowners v1.2.1 (Go) -- the de-facto
#                      reference for GitHub's CODEOWNERS algorithm; last-match.
#   gitignore dialect: codeowners-utils (npm), which matches via the `ignore`
#                      package (gitignore semantics) with first-match -- how
#                      GitLab-style / many CI linters resolve ownership.
#
# Builds CODEOWNERS files + target paths, records each oracle's resolved owner
# string, and emits crates/codeowners/tests/corpus.rs. A third party reruns this
# to re-capture the oracle (make verify-full).
import json, os, subprocess, random, sys, tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.abspath(os.path.join(HERE, "..", "..", ".."))
OUT = os.path.join(ROOT, "crates", "codeowners", "tests", "corpus.rs")
JS_NODE_MODULES = os.path.join(HERE, "node_modules")  # npm ci (package-lock.json)

def rule(pattern, owner):
    return f"{pattern} {owner}"

suites = []  # each: {label, text, paths}

def add(label, rules, paths):
    text = "\n".join(rules) + "\n"
    suites.append({"label": label, "text": text, "paths": paths})

# ---- hand-crafted suites: each exercises a documented divergence or feature ----
add("tail_star", ["apps/* @o1"],
    ["apps", "apps/foo", "apps/foo/bar", "apps/foo/bar/baz", "other/x"])
add("bare_name", ["docs @o1"],
    ["docs", "docs/readme", "x/docs", "x/docs/y", "x/docsy", "docsy"])
add("anchored_slash", ["/build @o1"],
    ["build", "build/out", "x/build", "x/build/y"])
add("trailing_slash_dir", ["logs/ @o1"],
    ["logs", "logs/a", "logs/a/b", "x/logs", "x/logs/a", "xlogs/a"])
add("ext_glob", ["*.js @o1"],
    ["a.js", "x/a.js", "x/a.js/y", "a.jsx", "a.ts", "x/y/a.js"])
add("star_only", ["* @o1"], ["a", "a/b", "a/b/c"])
add("doublestar_only", ["** @o1"], ["a", "a/b", "a/b/c"])
add("mid_doublestar", ["a/**/z @o1"],
    ["a/z", "a/b/z", "a/b/c/z", "a/z/y", "az", "a/zz"])
add("lead_doublestar", ["**/z @o1"], ["z", "a/z", "a/b/z", "zz", "a/zz"])
add("trail_doublestar", ["a/** @o1"], ["a", "a/b", "a/b/c"])
add("question", ["a?c @o1"], ["abc", "axc", "a/c", "ac", "abcd", "x/abc"])
add("nested_literal", ["a/b/c @o1"],
    ["a/b/c", "a/b/c/d", "a/b", "x/a/b/c", "a/b/cd"])
add("two_segments_star", ["src/*.go @o1"],
    ["src/main.go", "src/x/main.go", "src/main.go/z", "src/main.rs"])
# precedence: last-match (GitHub) vs first-match (gitignore)
add("precedence_overlap",
    ["* @o1", "*.js @o2", "/app/*.js @o3"],
    ["a", "x.js", "app/x.js", "app/sub/x.js", "app/x.ts"])
add("precedence_dir",
    ["src/ @o1", "src/vendor/ @o2", "src/vendor/lib.js @o3"],
    ["src/a", "src/vendor/a", "src/vendor/lib.js", "src/vendor/lib.js/x"])
add("overlap_bare_anchored",
    ["config @o1", "/config @o2"],
    ["config", "config/x", "x/config", "x/config/y"])
add("star_then_literal",
    ["a/*/c @o1"],
    ["a/b/c", "a/b/c/d", "a/c", "a/b/x/c", "a/bb/c"])
add("dot_literal",
    ["a.txt @o1"],
    ["a.txt", "x/a.txt", "aXtxt", "a.txt/y"])
add("multi_owner",
    ["pkg/ @o1 @o2"],
    ["pkg", "pkg/a", "pkg/a/b"])
add("deep_mix",
    ["a/b/* @o1", "a/b/**/d @o2", "a/** @o3"],
    ["a/b/c", "a/b/c/d", "a/b/d", "a/x/d", "a/x", "a/b/c/e"])
add("email_owner",
    ["secret/ dev@example.com"],
    ["secret", "secret/key", "secret/key/x"])

# ---- fuzz suites over a restricted but CODEOWNERS-realistic alphabet ----
SEG_LITS = ["a", "b", "c", "ab", "bc", "a.js", "b.go", "x"]
def rand_pattern(rng):
    n = rng.randint(1, 4)
    segs = []
    for _ in range(n):
        k = rng.random()
        if k < 0.18:
            segs.append("*")
        elif k < 0.30:
            segs.append("**")
        elif k < 0.45:
            # literal with an embedded glob
            lit = rng.choice(["a", "b", "x", "ab"])
            g = rng.choice(["*", "?"])
            segs.append(rng.choice([lit + g, g + lit, lit + g + "c"]))
        else:
            segs.append(rng.choice(SEG_LITS))
    # collapse consecutive '**' -- adjacent double-stars (`**/**`) are a
    # degenerate construct that no real CODEOWNERS file uses and that the
    # `ignore` engine compiles irregularly; keep to the realistic one-`**` space.
    collapsed = []
    for s in segs:
        if s == "**" and collapsed and collapsed[-1] == "**":
            continue
        collapsed.append(s)
    segs = collapsed
    pat = "/".join(segs)
    if rng.random() < 0.3:
        pat = "/" + pat
    if rng.random() < 0.2:
        pat = pat + "/"
    return pat

def valid_pat(p):
    if not p or p == "/" or "***" in p:
        return False
    if p.endswith("//") or "//" in p:
        return False
    return True

def rand_path(rng):
    n = rng.randint(1, 4)
    parts = [rng.choice(SEG_LITS) for _ in range(n)]
    return "/".join(parts)

def fuzz(count, seed, prefix):
    rng = random.Random(seed)
    for i in range(count):
        nrules = rng.randint(1, 4)
        rules = []
        pats = []
        for r in range(nrules):
            for _ in range(20):
                p = rand_pattern(rng)
                if valid_pat(p):
                    break
            pats.append(p)
            rules.append(rule(p, f"@o{r+1}"))
        paths = set()
        # some random paths
        for _ in range(rng.randint(3, 6)):
            paths.add(rand_path(rng))
        # some paths derived from the patterns (replace globs with literals,
        # extend to probe descendant behaviour)
        for p in pats:
            base = p.strip("/").replace("**", "x").replace("*", "y").replace("?", "z")
            base = base.replace("//", "/")
            if base:
                paths.add(base)
                paths.add(base + "/deep")
                paths.add(base + "/deep/er")
        add(f"{prefix}_{i}", rules, sorted(paths))

fuzz(260, 20261, "f1")
fuzz(180, 777, "f2")

# ---- run the oracles ----
suites_json = os.path.join(tempfile.mkdtemp(prefix="co_"), "suites.json")
with open(suites_json, "w") as f:
    json.dump(suites, f)

def parse_tsv(text):
    d = {}
    for ln in text.splitlines():
        if not ln:
            continue
        parts = ln.split("\t")
        label, path = parts[0], parts[1]
        owners = parts[2] if len(parts) > 2 else ""
        d[(label, path)] = owners
    return d

go = subprocess.run(["go", "run", "probe.go", suites_json], cwd=HERE,
                    capture_output=True, text=True)
if go.returncode != 0:
    sys.stderr.write("GO PROBE FAILED:\n" + go.stderr)
    sys.exit(1)
github = parse_tsv(go.stdout)

env = dict(os.environ, NODE_PATH=JS_NODE_MODULES)
js = subprocess.run(["node", os.path.join(HERE, "probe.js"), suites_json],
                    capture_output=True, text=True, env=env)
if js.returncode != 0:
    sys.stderr.write("JS PROBE FAILED:\n" + js.stderr)
    sys.exit(1)
gitignore = parse_tsv(js.stdout)

# ---- emit corpus.rs ----
def rs_str(s):
    return '"' + s.replace("\\", "\\\\").replace('"', '\\"').replace("\n", "\\n") + '"'

ncases = 0
ndiv = 0
chunks = []
for s in suites:
    rows = []
    for p in s["paths"]:
        gh = github.get((s["label"], p), "")
        gi = gitignore.get((s["label"], p), "")
        rows.append((p, gh, gi))
        ncases += 1
        if gh != gi:
            ndiv += 1
    rows_rs = ",\n        ".join(
        f"({rs_str(p)}, {rs_str(gh)}, {rs_str(gi)})" for (p, gh, gi) in rows)
    chunks.append(
        "    Suite {\n"
        f"        label: {rs_str(s['label'])},\n"
        f"        text: {rs_str(s['text'])},\n"
        f"        cases: &[\n        {rows_rs},\n        ],\n"
        "    }")

body = (
    "// AUTO-GENERATED by research/round26/co/gen.py -- do not edit by hand.\n"
    "// Oracles: github.com/hmarr/codeowners (Go, GitHub, last-match) and\n"
    "// codeowners-utils (npm `ignore`, gitignore dialect, first-match).\n"
    "// Each case: (path, github_owners, gitignore_owners), owners comma-joined.\n\n"
    "pub struct Suite {\n"
    "    pub label: &'static str,\n"
    "    pub text: &'static str,\n"
    "    pub cases: &'static [(&'static str, &'static str, &'static str)],\n"
    "}\n\n"
    f"// {ncases} cases across {len(suites)} CODEOWNERS files; {ndiv} dialect-divergent.\n"
    "pub const SUITES: &[Suite] = &[\n" + ",\n".join(chunks) + ",\n];\n")

with open(OUT, "w") as f:
    f.write(body)

print(f"wrote {OUT}: {len(suites)} suites, {ncases} cases, {ndiv} dialect-divergent")
