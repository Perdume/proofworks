#!/usr/bin/env python3
"""For every typed key git reaches in a battery of commands, run up to four
of the commands that read it with `-c KEY[=VALUE]` for each probe value and
record whether git rejected the value (an error naming the key).

usage: probe.py KEYS.tsv MEASURED.tsv OUT.tsv   (GIT=... selects the binary)
KEYS.tsv: extract.py output. MEASURED.tsv: battery.sh output (which
commands die on 'nonsense')."""
import os, re, subprocess, sys, tempfile
GIT = os.environ.get("GIT", "git")
keys_tsv, measured_tsv, out_tsv = sys.argv[1:4]
env = dict(os.environ, GIT_CONFIG_NOSYSTEM="1", HOME="/nonexistent", GIT_AUTHOR_NAME="a",
           GIT_AUTHOR_EMAIL="a@a", GIT_COMMITTER_NAME="a", GIT_COMMITTER_EMAIL="a@a",
           GIT_EDITOR="true", GIT_PAGER="cat", PAGER="cat")
PROBES = [None, "", "nonsense", "true", "false", "yes", "no", "on", "off", "TRUE", "Off",
          "1", "0", "-1", "2", "1k", "1m", "1g", "1K", "3000000000", "5000000000000",
          "99999999999999999999", "0x10", "010", "+1", "1 ", "1x", "input", "warn",
          "always", "inherit", "simple", "auto", "AUTO", "never", "merges", "only",
          "deep", "shallow", "whenAble", "user", "immediate", "prompt"]
# Numbers that parse, for the keys read as numbers: range checks after parsing.
NUMBERS = ["-1000", "-3", "-2", "5", "6", "7", "8", "9", "10", "11", "15", "16", "17", "31",
           "32", "33", "40", "41", "63", "64", "65", "100", "127", "128", "255", "256", "1000",
           "4096", "65535", "65536", "2147483647"]
NUMERIC = {"int", "ulong", "int,ulong", "bool_or_int", "int64"}

def number(v):
    """The value as git_parse_int reads it (strtoimax base 0, one unit)."""
    if not v:
        return None
    m = re.fullmatch(r"[ \t]*([+-]?)(0[xX][0-9a-fA-F]+|0[0-7]*|[1-9][0-9]*)([kKmMgG]?)", v)
    if not m:
        return None
    sign, digits, u = m.groups()
    n = int(digits, 16) if digits[:2].lower() == "0x" else int(digits, 8 if digits[0] == "0" else 10)
    n *= {"": 1, "k": 1 << 10, "m": 1 << 20, "g": 1 << 30}[u.lower()]
    return -n if sign == "-" else n
W = tempfile.mkdtemp()
def g(*a, cwd=None, check=True):
    return subprocess.run([GIT, *a], cwd=cwd, env=env, capture_output=True, check=check)
bare = os.path.join(W, "bare.git"); r = os.path.join(W, "r")
g("init", "-q", "--bare", bare); g("init", "-q", r)
open(os.path.join(r, "a"), "w").write("hello\nworld\n")
g("add", "a", cwd=r); g("commit", "-q", "-m", "one", cwd=r); g("tag", "v1", cwd=r)
open(os.path.join(r, "a"), "w").write("hello\nthere\n")
g("commit", "-q", "-am", "two", cwd=r); g("push", "-q", bare, "HEAD:refs/heads/main", cwd=r)
g("remote", "add", "origin", bare, cwd=r)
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
PREF = ["rev-parse", "var", "status", "log", "diff", "commit", "fetch", "repack", "gc",
        "format-patch", "pull", "branch", "grep", "cherry-pick", "revert", "archive"]
def restore():
    subprocess.run(["rm", "-rf", f"{W}/c"])
    g("checkout", "-q", "-", cwd=r, check=False); g("branch", "-q", "-D", "tmp-x", cwd=r, check=False)
    for a in (("cherry-pick", "--quit"), ("revert", "--quit"), ("merge", "--abort"),
              ("rebase", "--quit")):
        g(*a, cwd=r, check=False)
    # an aborted git leaves its lock and state behind
    subprocess.run(["rm", "-rf", f"{r}/.git/index.lock", f"{r}/.git/rebase-merge",
                    f"{r}/.git/sequencer", f"{r}/.git/CHERRY_PICK_HEAD", f"{r}/.git/REVERT_HEAD",
                    f"{r}/.git/MERGE_HEAD"])
    g("reset", "-q", "--hard", "HEAD", cwd=r, check=False)
    open(os.path.join(r, "a"), "w").write("hello\nchanged\n")
restore()
died_on = {}
for line in open(measured_tsv):
    k, t, v, d = line.rstrip("\n").split("\t")
    if v == "nonsense" and d:
        cmds = []
        for c in d.split(","):
            if c not in cmds:
                cmds.append(c)
        cmds.sort(key=lambda c: PREF.index(c) if c in PREF else 99)
        chosen = cmds[:4]
        # merges check their options with assert(): keep one merging command
        merging = [c for c in ("cherry-pick", "revert", "pull") if c in cmds]
        if merging and not set(merging) & set(chosen):
            chosen = cmds[:3] + merging[:1]
        died_on[k] = chosen
with open(out_tsv, "w") as out:
    out.write(f"# {g('--version').stdout.decode().strip()}: does git reject KEY=VALUE "
              "(an error naming the key) in the commands that read it?\n"
              "# key\tcommands\tvalue (- for no '=')\tverdict: 0 fine, 1 rejected by the parser "
              "(an error naming the key), 2 killed by a signal, 3 parsed and then refused "
              "(numeric keys: exit differs from no -c, error names the key or the number)\n")
    for line in open(keys_tsv):
        key = line.split("\t")[0]
        if key not in died_on:
            continue
        cmds = died_on[key]
        numeric = line.split("\t")[1] in NUMERIC
        base = {}
        for c in cmds:
            p = subprocess.run([GIT, *CMDS[c].split()], cwd=r, env=env, capture_output=True,
                               stdin=subprocess.DEVNULL)
            base[c] = p.returncode
            restore()
        for v in PROBES + (NUMBERS if numeric else []):
            arg = key if v is None else f"{key}={v}"
            bad = 0
            for c in cmds:
                p = subprocess.run([GIT, "-c", arg, *CMDS[c].split()], cwd=r, env=env,
                                   capture_output=True, stdin=subprocess.DEVNULL)
                err = p.stderr.decode(errors="replace").lower()
                n = number(v)
                if f"for '{key}'" in err:
                    bad = 1
                elif p.returncode < 0:
                    bad = 2  # killed by a signal: an assertion or a crash
                elif (numeric and n is not None and p.returncode != base[c]
                      and (key in err or re.search(r"(?<![\w.])" + str(n) + r"(?![\w.])", err))):
                    bad = 3  # parsed, then refused (a range check)
                    sys.stderr.write(f"{key}={v} {c}: {err.strip().splitlines()[-1][:120]}\n")
                restore()
                if bad:
                    break
            vv = "-" if v is None else v.encode().hex() or '""'
            out.write(f"{key}\t{','.join(cmds)}\t{vv}\t{bad}\n")
        out.flush()
