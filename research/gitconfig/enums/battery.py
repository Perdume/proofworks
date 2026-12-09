#!/usr/bin/env python3
"""Which string-valued config keys make a command die (or warn) on the value
`nonsense`? For each key of `git help --config` that is not a boolean or
number key (research/gitconfig/typed) and not a color, run 50 everyday
commands with `-c KEY=nonsense` and compare with the same command without:
a different exit status with an error that names the key or the value is a
death; the same status with such a message on stderr is a warning.

usage: battery.py KEYS.txt TYPED.tsv OUT.tsv   (GIT=... selects git)"""
import os, subprocess, sys, tempfile, shutil
from concurrent.futures import ThreadPoolExecutor
GIT = os.environ.get("GIT", "git")
keys_txt, typed_tsv, out_tsv = sys.argv[1:4]
env = dict(os.environ, GIT_CONFIG_NOSYSTEM="1", HOME="/nonexistent", GIT_AUTHOR_NAME="a",
           GIT_AUTHOR_EMAIL="a@a", GIT_COMMITTER_NAME="a", GIT_COMMITTER_EMAIL="a@a",
           GIT_EDITOR="true", GIT_PAGER="cat", PAGER="cat", GIT_TERMINAL_PROMPT="0")
def sh(args, cwd, check=False):
    return subprocess.run(args, cwd=cwd, env=env, capture_output=True, check=check,
                          stdin=subprocess.DEVNULL, timeout=60)
def setup():
    W = tempfile.mkdtemp()
    bare, r = f"{W}/bare.git", f"{W}/r"
    sh([GIT, "init", "-q", "--bare", bare], W, True)
    sh([GIT, "init", "-q", "-b", "master", r], W, True)
    open(f"{r}/a", "w").write("hello\nworld\n")
    for c in (["add", "a"], ["commit", "-q", "-m", "one"], ["tag", "v1"]):
        sh([GIT, *c], r, True)
    open(f"{r}/a", "w").write("hello\nthere\n")
    sh([GIT, "commit", "-q", "-am", "two"], r, True)
    sh([GIT, "push", "-q", bare, "HEAD:refs/heads/main"], r, True)
    sh([GIT, "remote", "add", "origin", bare], r, True)
    open(f"{r}/a", "w").write("hello\nchanged\n")
    open(f"{r}/untracked", "w").write("junk\n")
    return W, bare, r
CMDS = ["status", "log -1 -p", "diff", "diff --cached", "show --stat", "branch", "tag",
  "commit --dry-run -a", "add --dry-run .", "stash list", "grep hello", "blame a",
  "describe --tags", "format-patch -1 --stdout", "shortlog -1 HEAD", "fetch -q origin",
  "push --dry-run origin HEAD:refs/heads/x", "ls-remote origin", "rev-parse HEAD",
  "rev-list -1 HEAD", "cat-file -p HEAD", "ls-files", "reflog -1", "checkout -q -b tmp-x",
  "merge-base HEAD HEAD~1", "clean -n", "rm --dry-run a", "mv --dry-run a b", "notes list",
  "worktree list", "count-objects", "fsck --no-progress", "gc --auto", "repack -q -d",
  "archive HEAD -o /dev/null", "apply --check /dev/null", "clone -q {bare} {W}/c",
  "pull -q --ff-only origin main", "submodule status", "cherry-pick --no-commit HEAD~1",
  "revert --no-commit HEAD", "rebase --show-current-patch", "update-index --refresh",
  "read-tree -n HEAD", "pack-refs", "for-each-ref --count=1", "range-diff HEAD~1 HEAD~1 HEAD",
  "var GIT_EDITOR", "merge --no-commit --no-ff main", "switch -q -c tmp-y"]
MUTATES = ("checkout", "clone", "pull", "cherry-pick", "revert", "gc", "repack", "fetch",
           "pack-refs", "merge", "switch")
def restore(W, r):
    shutil.rmtree(f"{W}/c", ignore_errors=True)
    for a in (["merge", "--abort"], ["cherry-pick", "--quit"], ["revert", "--quit"],
              ["checkout", "-q", "master"], ["branch", "-q", "-D", "tmp-x", "tmp-y"]):
        sh([GIT, *a], r)
    for p in ("index.lock", "MERGE_HEAD", "CHERRY_PICK_HEAD", "REVERT_HEAD"):
        try: os.remove(f"{r}/.git/{p}")
        except OSError: pass
    shutil.rmtree(f"{r}/.git/sequencer", ignore_errors=True)
    sh([GIT, "reset", "-q", "--hard", "HEAD"], r)
    open(f"{r}/a", "w").write("hello\nchanged\n")
typed = {l.split("\t")[0].lower() for l in open(typed_tsv)}
SUBS = {"remote": "origin", "branch": "master", "submodule": "x"}
keys = []
for line in open(keys_txt):
    k = line.strip()
    if not k or " " in k or ":" in k or k.endswith((".*", ">")):
        continue
    parts = k.split(".")
    sec = parts[0].lower()
    if sec == "color" or k.lower() in typed or sec in ("alias", "http", "credential", "url", "sendemail", "guitool", "gui", "instaweb", "gitweb", "gitcvs", "svn", "mergetool", "difftool"):
        continue
    if len(parts) > 2 and parts[1].startswith("<"):
        parts[1] = SUBS.get(sec, "x")
    keys.append(".".join(parts))
def work(chunk):
    W, bare, r = setup()
    base = {}
    for c in CMDS:
        base[c] = sh([GIT, *c.format(bare=bare, W=W).split()], r).returncode
        if c.startswith(MUTATES): restore(W, r)
    rows = []
    for key in chunk:
        died, warned = [], []
        for c in CMDS:
            p = sh([GIT, "-c", f"{key}=nonsense", *c.format(bare=bare, W=W).split()], r)
            err = p.stderr.decode(errors="replace").lower()
            named = key.lower() in err or "nonsense" in err
            if p.returncode != base[c] and named: died.append(c.split()[0])
            elif named: warned.append(c.split()[0])
            if c.startswith(MUTATES) or p.returncode != base[c]: restore(W, r)
        rows.append(f"{key}\t{','.join(dict.fromkeys(died))}\t{','.join(dict.fromkeys(warned))}")
    shutil.rmtree(W, ignore_errors=True)
    return rows
n = 4
chunks = [keys[i::n] for i in range(n)]
with ThreadPoolExecutor(n) as ex:
    results = list(ex.map(work, chunks))
rows = sorted(r for rs in results for r in rs)
with open(out_tsv, "w") as o:
    o.write(f"# {sh([GIT, '--version'], '/').stdout.decode().strip()}: key, commands that die on "
            "KEY=nonsense, commands that only warn\n")
    o.write("\n".join(rows) + "\n")
print(len(keys), "keys", file=sys.stderr)
