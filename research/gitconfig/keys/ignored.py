#!/usr/bin/env python3
"""Does git ignore the misspelt keys lint reports as UnknownKey?

For every key the typed-value battery saw a command die on (`KEY=nonsense`,
research/gitconfig/typed/battery-git-*.tsv) and every color slot git died
on (research/gitconfig/color/slots.LOG.txt), make misspellings: the name
with its last letter dropped, its last two letters swapped, a letter
doubled, the section one letter short, and for color slots the subsection
in another case or one letter short. Keep those `gitconfig lint` reports as
UnknownKey and run the command that died with `-c VARIANT=nonsense`, then
with `-c KEY=nonsense` and with neither.

usage: ignored.py BATTERY.tsv SLOTS.LOG.txt GITCONFIG_BIN > OUT.tsv
(GIT=... selects git). Output: key, variant, command, exit status with the
key, with the variant, without either. git ignores the variant when the
last two agree and the key's differs."""
import os, subprocess, sys, tempfile

GIT = os.environ.get("GIT", "git")
battery, slots, gitconfig = sys.argv[1:4]
env = dict(os.environ, GIT_CONFIG_NOSYSTEM="1", HOME="/nonexistent", GIT_AUTHOR_NAME="a",
           GIT_AUTHOR_EMAIL="a@a", GIT_COMMITTER_NAME="a", GIT_COMMITTER_EMAIL="a@a",
           GIT_EDITOR="true", GIT_PAGER="cat", PAGER="cat")
W = tempfile.mkdtemp()
def g(*a, cwd=None, check=True):
    return subprocess.run([GIT, *a], cwd=cwd, env=env, capture_output=True, check=check,
                          stdin=subprocess.DEVNULL)
bare = os.path.join(W, "bare.git"); r = os.path.join(W, "r")
g("init", "-q", "--bare", bare); g("init", "-q", r)
open(os.path.join(r, "a"), "w").write("hello\nworld\n")
g("add", "a", cwd=r); g("commit", "-q", "-m", "one", cwd=r); g("tag", "v1", cwd=r)
open(os.path.join(r, "a"), "w").write("hello\nthere\n")
g("commit", "-q", "-am", "two", cwd=r); g("push", "-q", bare, "HEAD:refs/heads/main", cwd=r)
g("remote", "add", "origin", bare, cwd=r)
open(os.path.join(r, "untracked"), "w").write("junk\n")
# The commands of research/gitconfig/typed/probe.py.
CMDS = {
  "status": "status", "log": "log -1 -p", "diff": "diff", "show": "show --stat",
  "branch": "branch", "tag": "tag", "commit": "commit --dry-run -a", "add": "add --dry-run .",
  "stash": "stash list", "grep": "grep hello", "blame": "blame a", "describe": "describe --tags",
  "format-patch": "format-patch -1 --stdout", "shortlog": "shortlog -1 HEAD",
  "fetch": "fetch -q origin", "push": "push --dry-run origin HEAD:refs/heads/x",
  "rev-parse": "rev-parse HEAD", "rev-list": "rev-list -1 HEAD", "cat-file": "cat-file -p HEAD",
  "ls-files": "ls-files", "reflog": "reflog -1", "checkout": "checkout -q -b tmp-x",
  "merge-base": "merge-base HEAD HEAD~1", "clean": "clean -n", "rm": "rm --dry-run a",
  "mv": "mv --dry-run a b", "notes": "notes list", "worktree": "worktree list",
  "count-objects": "count-objects", "fsck": "fsck --no-progress", "gc": "gc --auto",
  "repack": "repack -q -d", "archive": "archive HEAD -o /dev/null", "apply": "apply --check /dev/null",
  "clone": f"clone -q {bare} {W}/c", "pull": "pull -q --ff-only origin main",
  "submodule": "submodule status", "cherry-pick": "cherry-pick --no-commit HEAD~1",
  "revert": "revert --no-commit HEAD", "rebase": "rebase --show-current-patch",
  "update-index": "update-index --refresh", "read-tree": "read-tree -n HEAD",
  "pack-refs": "pack-refs", "for-each-ref": "for-each-ref --count=1",
  "range-diff": "range-diff HEAD~1 HEAD~1 HEAD", "var": "var GIT_EDITOR",
}
PREF = ["rev-parse", "var", "status", "log", "diff", "branch", "grep", "commit", "fetch",
        "format-patch", "repack", "gc", "archive"]
MUTATES = {"checkout", "clone", "pull", "cherry-pick", "revert", "gc", "repack", "pack-refs",
           "fetch", "commit"}
def restore():
    subprocess.run(["rm", "-rf", f"{W}/c"])
    g("checkout", "-q", "-", cwd=r, check=False); g("branch", "-q", "-D", "tmp-x", cwd=r, check=False)
    for a in (("cherry-pick", "--quit"), ("revert", "--quit"), ("merge", "--abort")):
        g(*a, cwd=r, check=False)
    subprocess.run(["rm", "-rf", f"{r}/.git/index.lock", f"{r}/.git/sequencer"])
    g("reset", "-q", "--hard", "HEAD", cwd=r, check=False)
    open(os.path.join(r, "a"), "w").write("hello\nchanged\n")
restore()

def run(cmd, arg=None):
    c = CMDS.get(cmd, cmd).split()
    p = subprocess.run([GIT, *(["-c", arg] if arg else []), *c], cwd=r, env=env,
                       capture_output=True, stdin=subprocess.DEVNULL)
    if cmd in MUTATES:
        restore()
    return p.returncode

def variants(key, color):
    parts = key.split(".")
    sec, name = parts[0], parts[-1]
    mid = parts[1:-1]
    def k(s, m, n):
        return ".".join([s, *m, n])
    out = []
    if len(name) > 2:
        out.append(k(sec, mid, name[:-1]))
    if len(name) > 2 and name[-1] != name[-2]:
        out.append(k(sec, mid, name[:-2] + name[-1] + name[-2]))
    h = len(name) // 2
    out.append(k(sec, mid, name[:h] + name[h] + name[h:]))
    if len(sec) > 3:
        out.append(k(sec[:-1], mid, name))
    if color and mid:
        out.append(k(sec, [mid[0].capitalize()], name))
        if len(mid[0]) > 3:
            out.append(k(sec, [mid[0][:-1]], name))
    return [v for v in dict.fromkeys(out) if v.lower() != key.lower()]

targets = []  # (key, command, color?)
for line in open(battery):
    key, _, value, died = line.rstrip("\n").split("\t")
    if value == "nonsense" and died:
        cmds = sorted(set(died.split(",")), key=lambda c: PREF.index(c) if c in PREF else 99)
        targets.append((key, cmds, False))
for line in open(slots):
    f = line.split()
    if not f or not f[0].startswith(("color.", "diff.", "status.")) or "=" not in line:
        continue
    prefix = f[0]
    i = next(i for i, w in enumerate(f) if "=" in w)
    cmd = " ".join(f[2:i])
    if "$W" in cmd:
        continue
    for w in f[i:]:
        slot, rc = w.split("=")
        if rc == "128" and slot != "madeup":
            targets.append((f"{prefix}.{slot}", [cmd], True))

# Which variants does lint report?
cands = [(key, v, cmds) for key, cmds, color in targets for v in variants(key, color)]
cfg = os.path.join(W, "variants.cfg")
with open(cfg, "w") as f:
    for _, v, _ in cands:
        p = v.split(".")
        sub = f' "{".".join(p[1:-1])}"' if len(p) > 2 else ""
        f.write(f"[{p[0]}{sub}]\n\t{p[-1]} = nonsense\n")
lint = subprocess.run([gitconfig, "lint", cfg], capture_output=True).stdout.decode()
flagged = {int(l.split(":")[1]) for l in lint.splitlines() if ": UnknownKey:" in l}
print(f"# {g('--version').stdout.decode().strip()}: key, variant lint reports as "
      "UnknownKey, command, exit status with -c KEY=nonsense, with -c VARIANT=nonsense, "
      "without -c")
base, dies = {}, {}
skipped = 0
for i, (key, v, cmds) in enumerate(cands):
    if 2 * i + 2 not in flagged:
        skipped += 1
        continue
    if key not in dies:
        # The first command that dies on the key in this run.
        dies[key] = None
        for cmd in cmds:
            if cmd not in base:
                base[cmd] = run(cmd)
            rc = run(cmd, key + "=nonsense")
            if rc != base[cmd]:
                dies[key] = (cmd, rc)
                break
    if dies[key] is None:
        continue
    cmd, rc = dies[key]
    print(f"{key}\t{v}\t{cmd}\t{rc}\t{run(cmd, v + '=nonsense')}\t{base[cmd]}", flush=True)
missing = sorted(k for k, d in dies.items() if d is None)
sys.stderr.write(f"{len(cands)} variants, {skipped} not reported by lint; no command died "
                 f"on {len(missing)} keys here: {' '.join(missing)}\n")
