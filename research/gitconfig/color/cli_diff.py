#!/usr/bin/env python3
"""Differential check of `gitconfig get/get-urlmatch --type color` against
`git config --type=color --get[-all] / --get-urlmatch`.

usage: cli_diff.py GITCONFIG_BIN N SEED
The oracle is the system git (2.43 here), so the CLI runs with --git244
(no #rgb). stdout, stderr and the exit status must all be equal.
"""
import os, random, subprocess, sys, tempfile

WORDS = ["red", "RED", "brightblue", "Bright", "default", "normal", "reset",
         "bold", "Bold", "no-bold", "nodim", "ul", "strike", "-1", "7", "15",
         "16", "255", "256", "#ff8000", "#f80", "x", "blink", "reverse"]

def value(r):
    n = r.choice([0, 1, 1, 2, 2, 3, 4])
    return r.choice([" ", "  ", "\t"]).join(r.choice(WORDS) for _ in range(n))

def entry(r, key):
    k = r.random()
    if k < 0.08:
        return f"\t{key}\n"                       # no value
    if k < 0.12:
        return f"\t{key} = \"{value(r)}\"\n"
    return f"\t{key} = {value(r)}\n"

def doc(r):
    out = []
    for _ in range(r.randint(1, 3)):
        sec = r.choice(['[c]', '[http "http://x"]', '[http "http://y"]', '[http]'])
        out.append(sec + "\n")
        for _ in range(r.randint(1, 3)):
            out.append(entry(r, r.choice(["k", "k", "j"])))
    if r.random() < 0.1:
        out.append("[bad\n")
    return "".join(out)

def run(cmd, cwd):
    p = subprocess.run(cmd, cwd=cwd, capture_output=True)
    return p.returncode, p.stdout, p.stderr

def main():
    exe, n, seed = sys.argv[1], int(sys.argv[2]), int(sys.argv[3], 16)
    r = random.Random(seed)
    bad = 0
    statuses = {}
    with tempfile.TemporaryDirectory() as d:
        f = os.path.join(d, "f")
        for i in range(n):
            text = doc(r)
            open(f, "w").write(text)
            q = r.random()
            if q < 0.5:
                key = r.choice(["c.k", "c.j", "http.k"])
                allf = r.random() < 0.3
                g = ["git", "config", "-f", "f", "--type=color",
                     "--get-all" if allf else "--get", key]
                o = [exe, "--git244", "get", "--type", "color"] + (["--all"] if allf else []) + ["f", key]
            else:
                name = r.choice(["http", "http.k", "c", "http.j"])
                url = r.choice(["http://x", "http://y/z", "http://q"])
                g = ["git", "config", "-f", "f", "--type=color", "--get-urlmatch", name, url]
                o = [exe, "--git244", "get-urlmatch", "--type", "color", "f", name, url]
            a, b = run(g, d), run(o, d)
            statuses[a[0]] = statuses.get(a[0], 0) + 1
            if a != b:
                bad += 1
                if bad <= 5:
                    print("MISMATCH", g[5:], repr(text))
                    print("  git      ", a)
                    print("  gitconfig", b)
    print(f"{n} cases from seed {seed:#x}: git exit {dict(sorted(statuses.items()))}, {bad} mismatches")
    return 1 if bad else 0

sys.exit(main())
