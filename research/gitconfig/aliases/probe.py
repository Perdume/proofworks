#!/usr/bin/env python3
"""Which alias names does git never use? For each name, set
alias.NAME = "!echo ALIAS" and run `git NAME --no-such-option-xyz` in a
throwaway repository: git ran the alias when stdout is ALIAS, and its own
command (which dies on the made-up option) otherwise. (git appends the
arguments to a ! alias: ALIAS --no-such-option-xyz.)

Names: every built-in command of this git (git --list-cmds=builtins), every
command in its exec path and on PATH (--list-cmds=main,others), git's
deprecated commands, and control names that are no command.

usage: probe.py OUT.tsv   (GIT=... selects git; GIT_EXEC_PATH as usual)
OUT.tsv: name, where the name comes from, alias|command"""
import os, subprocess, sys, tempfile
from concurrent.futures import ThreadPoolExecutor
GIT = os.environ.get("GIT", "git")
out_tsv = sys.argv[1]
W = tempfile.mkdtemp()
env = dict(os.environ, GIT_CONFIG_NOSYSTEM="1", HOME=W, GIT_TERMINAL_PROMPT="0",
           GIT_PAGER="cat", PAGER="cat", GIT_EDITOR="true")
def git(*args, cwd=W):
    return subprocess.run([GIT, *args], cwd=cwd, env=env, capture_output=True,
                          stdin=subprocess.DEVNULL, timeout=20, text=True)
def cmds(kind):
    return set(git(f"--list-cmds={kind}").stdout.split())
version = git("--version").stdout.strip()
builtins, deprecated = cmds("builtins"), cmds("deprecated")
listed = cmds("main") | cmds("others")
controls = {"st", "co", "lg", "ci", "br", "unstage", "last", "visual", "hist", "amend"}
origin = {}
for n in sorted(controls): origin[n] = "control"
for n in sorted(listed): origin[n] = "exec-path"
for n in sorted(builtins): origin[n] = "builtin"
for n in sorted(deprecated): origin[n] = "deprecated"
git("init", "-q", "r")
R = f"{W}/r"
def probe(name):
    d = tempfile.mkdtemp(dir=W)  # some commands create files in the cwd
    try:
        p = subprocess.run([GIT, "-C", R, "-c", f"alias.{name}=!echo ALIAS", name,
                            "--no-such-option-xyz"], cwd=d, env=env, capture_output=True,
                           stdin=subprocess.DEVNULL, timeout=10, text=True)
        return name, "alias" if p.stdout.startswith("ALIAS") else "command"
    except subprocess.TimeoutExpired:
        return name, "command"  # git ran its own command, which waited for input
with ThreadPoolExecutor(4) as ex:
    rows = list(ex.map(probe, sorted(origin)))
with open(out_tsv, "w") as f:
    f.write(f"# {version}: alias name, where the name comes from, what `git NAME` runs\n")
    for name, ran in rows:
        f.write(f"{name}\t{origin[name]}\t{ran}\n")
print(version, {k: sum(1 for n, r in rows if origin[n] == k and r == "command")
                for k in ("builtin", "deprecated", "exec-path", "control")}, file=sys.stderr)
