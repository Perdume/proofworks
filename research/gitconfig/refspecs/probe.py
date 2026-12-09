#!/usr/bin/env python3
"""Which `remote.<name>.fetch` and `remote.<name>.push` values does git
refuse? git parses every refspec of every remote when it reads the remote
configuration, and dies on one it cannot parse ("fatal: invalid refspec"),
in `git status`, `branch`, `fetch` and `push` alike.

The refspecs: every string up to 4 characters over `a * : + ^ / . @`, the
refspecs people write (the default ones, tags, pull requests, negative
ones, object names, `HEAD`, `@`, `:`), and deterministic mutations of those
(an interesting character or sequence inserted, a character dropped or
doubled). Each runs as `git -c remote.origin.KIND=SPEC status` in a
repository whose branch tracks origin.

usage: probe.py OUT.tsv   (GIT=... selects git)
OUT.tsv: kind (fetch|push), the refspec (hex), 1 if git died on it"""
import itertools, os, random, subprocess, sys, tempfile
from concurrent.futures import ThreadPoolExecutor
GIT = os.environ.get("GIT", "git")
W = tempfile.mkdtemp()
env = dict(os.environ, GIT_CONFIG_NOSYSTEM="1", HOME=W, GIT_AUTHOR_NAME="a",
           GIT_AUTHOR_EMAIL="a@a", GIT_COMMITTER_NAME="a", GIT_COMMITTER_EMAIL="a@a",
           GIT_TERMINAL_PROMPT="0")
def git(*args, cwd=W):
    return subprocess.run([GIT, *args], cwd=cwd, env=env, capture_output=True,
                          stdin=subprocess.DEVNULL, timeout=30)
git("init", "-q", "--bare", "b.git")
git("init", "-q", "-b", "main", "r")
R = f"{W}/r"
git("commit", "-q", "--allow-empty", "-m", "x", cwd=R)
git("remote", "add", "origin", f"{W}/b.git", cwd=R)
git("push", "-q", "origin", "main", cwd=R)
git("fetch", "-q", "origin", cwd=R)
git("branch", "-q", "-u", "origin/main", cwd=R)

OID = "0123456789abcdef0123456789abcdef01234567"
BASE = ["+refs/heads/*:refs/remotes/origin/*", "refs/heads/main:refs/remotes/origin/main",
        "+refs/tags/*:refs/tags/*", "refs/pull/*/head:refs/remotes/origin/pr/*",
        "^refs/heads/tmp/*", "^refs/heads/wip", "HEAD", "@", ":", "+:", "main", "main:main",
        "refs/heads/*", "HEAD:refs/heads/main", "refs/heads/feature/*:refs/remotes/o/f/*",
        OID, f"{OID}:refs/heads/x", "refs/heads/main:", ":refs/heads/gone",
        "+refs/heads/*:refs/remotes/origin/", "+refs/heads/*:refs/remotes/origin",
        "refs/heads/*/main:refs/remotes/o/*/main", "refs/notes/*:refs/notes/*",
        "+refs/heads/*:refs/remotes/origin/*/x", "refs/heads/a*b:refs/remotes/o/a*b"]
INSERT = [" ", "\t", "~", "^", ":", "?", "*", "[", "\\", ".", "..", "@", "@{", "{", "/", "//",
          ".lock", "+", "\x01", "\x7f", "é", "-", "#", ";", "\"", "'"]
specs = set(BASE)
for n in range(0, 5):
    for t in itertools.product("a*:+^/.@", repeat=n):
        specs.add("".join(t))
rng = random.Random(2026)
for b in BASE:
    for _ in range(120):
        s, op = b, rng.randrange(3)
        i = rng.randrange(len(s) + 1)
        if op == 0:
            s = s[:i] + rng.choice(INSERT) + s[i:]
        elif op == 1 and s:
            s = s[:i] + s[i + 1:]
        else:
            s = s[:i] + s[i:i + 1] * 2 + s[i + 1:]
        specs.add(s)
specs = sorted(s for s in specs if "\n" not in s and "\0" not in s)

def probe(job):
    kind, spec = job
    p = subprocess.run([GIT, "-c", f"remote.origin.{kind}={spec}", "status"],
                       cwd=R, env=env, capture_output=True, stdin=subprocess.DEVNULL, timeout=30)
    died = p.returncode != 0 and b"invalid refspec" in p.stderr
    if p.returncode != 0 and not died:
        print(f"other failure: {kind} {spec!r}: {p.stderr[:200]!r}", file=sys.stderr)
    return kind, spec, int(died)
jobs = [(k, s) for k in ("fetch", "push") for s in specs]
with ThreadPoolExecutor(4) as ex:
    rows = list(ex.map(probe, jobs))
version = git("--version").stdout.decode().strip()
with open(sys.argv[1], "w") as f:
    f.write(f"# {version}: kind, refspec (hex, - for empty), 1 if git died on it\n")
    for kind, spec, died in rows:
        f.write(f"{kind}\t{spec.encode().hex() or '-'}\t{died}\n")
print(version, len(rows), "refspecs,", sum(r[2] for r in rows), "refused", file=sys.stderr)
