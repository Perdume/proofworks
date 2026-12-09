#!/usr/bin/env python3
"""Which `onbranch:` patterns include their file on which branch? Puts
`[includeIf "onbranch:PATTERN"] path = hit-N.cfg` for every pattern below in
`~/.gitconfig`, checks out (as an unborn branch) each branch name below in
turn, and records which hit-N.cfg files git read.

usage: onbranch.py OUT.tsv   (GIT=... selects git)
OUT.tsv: the pattern (hex, as it stands in the subsection after
`onbranch:`), then each branch that included the file."""
import os, subprocess, sys, tempfile
GIT = os.environ.get("GIT", "git")
BRANCHES = ["master", "main", "Main", "dev", "x", "a.b", "release-1.0", "feature/login",
            "feature/a/b", "heads/main", "refs/heads/main", "refs/heads/feature/login",
            "origin/main", "fix-#12"]
PATTERNS = ["main", "Main", "MAIN", "master", "dev", "x", "a.b", "a?b", "a*b", "release-*",
            "release-[0-9]*", "release-1.0", "feature", "feature/", "feature/*", "feature/**",
            "feature/login", "feature/l*", "feat*", "f*/l*", "*/login", "**/login", "*", "**",
            "?", "?ain", "[mM]ain", "\\main", "ma\\in", "heads/main", "heads/*",
            "refs/heads/main", "refs/heads/*", "refs/heads/**", "refs/heads/", "refs/", "refs/*",
            "origin/main", "origin/*", "main/", "main/*", "/main", "//main", "./main",
            "feature//login", "feature/./login", "feature/../main", " main", "main ", "\tmain",
            "main\t", " ", "", "~main", "main~1", "main^", "HEAD", "@", "fix-#12",
            "release-1.0/", "Feature/", "**/main", "**/", "*/", "m*n"]
W = tempfile.mkdtemp()
env = dict(os.environ, GIT_CONFIG_NOSYSTEM="1", HOME=W, GIT_TERMINAL_PROMPT="0")
def git(*args, cwd=W, check=True):
    return subprocess.run([GIT, *args], cwd=cwd, env=env, capture_output=True, check=check,
                          text=True)
def quote(s):
    return s.replace("\\", "\\\\").replace('"', '\\"')
with open(f"{W}/.gitconfig", "w") as f:
    for i, p in enumerate(PATTERNS):
        f.write(f'[includeIf "onbranch:{quote(p)}"]\n\tpath = {W}/hit-{i}.cfg\n')
        with open(f"{W}/hit-{i}.cfg", "w") as h:
            h.write(f"[hit]\n\tp{i} = true\n")
git("init", "-q", "r")
R = f"{W}/r"
hits = {i: [] for i in range(len(PATTERNS))}
for b in BRANCHES:
    git("symbolic-ref", "HEAD", f"refs/heads/{b}", cwd=R)
    out = git("config", "--get-regexp", r"^hit\.", cwd=R, check=False).stdout
    for line in out.splitlines():
        hits[int(line.split()[0][len("hit.p"):])].append(b)
version = git("--version").stdout.strip()
with open(sys.argv[1], "w") as f:
    f.write(f"# {version}: onbranch: pattern (hex), the branches that included it, of "
            f"{' '.join(BRANCHES)}\n")
    for i, p in enumerate(PATTERNS):
        f.write("\t".join([p.encode().hex() or "-", *hits[i]]) + "\n")
print(version, sum(1 for v in hits.values() if v), "of", len(PATTERNS),
      "patterns included somewhere", file=sys.stderr)
