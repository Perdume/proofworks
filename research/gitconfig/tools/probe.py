#!/usr/bin/env python3
"""merge.tool and diff.tool: which names git knows, which program each
runs, and what git mergetool / git difftool do when the name is unknown,
the program is not installed, or the user defines the tool.

1. `git mergetool --tool-help` and `git difftool --tool-help` with the
   full PATH list every built-in tool (available or not).
2. Each listed name, and names that are not built in (typos, other case,
   `code`), runs as `git mergetool -t NAME` on a conflict and
   `git difftool -y -t NAME` on a change, with PATH holding only git and
   the utilities its scripts use: no tool is installed, so git names the
   program it looked for ("not available as 'meld'").
3. User-defined tools: `mergetool.<tool>.cmd`, `difftool.<tool>.cmd`,
   `mergetool.<tool>.path`, and `merge.tool` / `diff.tool` instead of -t.

usage: probe.py OUT.tsv   (GIT=... selects git; for a build tree, also
GIT_EXEC_PATH=<tree> after `make git-mergetool git-mergetool--lib
git-difftool--helper git-sh-setup git-sh-i18n git-sh-i18n--envsubst`)
4. Each program git said it looked for (and the alternatives its tool
   scripts try first: bcomp, kdiff3, tortoisegitmerge), installed alone
   as a stub: whether git then runs the tool.

OUT.tsv: mode (merge|diff), name, how it is chosen (-t, the
configuration, or `program P` for step 4), listed by --tool-help
(yes|no|-), exit status, git's first message (empty when git prints
nothing), the control's or stub's marker (ran|not-run|not-available|-)"""
import os, re, shutil, subprocess, sys, tempfile
GIT = shutil.which(os.environ.get("GIT", "git"))
W = tempfile.mkdtemp()
BIN = f"{W}/bin"
os.makedirs(BIN)
for u in ("sh", "sed", "cat", "mktemp", "cmp", "mv", "cp", "rm", "basename", "dirname",
          "expr", "tr", "printf", "ls", "grep", "sort", "uniq", "head", "wc", "env", "uname",
          "id", "cut", "awk", "touch", "test", "sleep", "mkdir", "rmdir", "true", "false"):
    p = shutil.which(u, path="/usr/bin:/bin")
    if p:
        os.symlink(os.path.realpath(p), f"{BIN}/{u}")
os.symlink(GIT, f"{BIN}/git")
MARK = f"{W}/control-ran"
open(f"{BIN}/ctl-tool", "w").write(f"#!/bin/sh\ntouch {MARK}\nsleep 1\n"
                                   "for a; do last=\"$a\"; done\necho resolved > \"$last\"\n")
os.chmod(f"{BIN}/ctl-tool", 0o755)
base = {k: v for k, v in os.environ.items() if not k.startswith(("GIT_", "DISPLAY", "VISUAL",
                                                                   "EDITOR"))}
if "GIT_EXEC_PATH" in os.environ:
    base["GIT_EXEC_PATH"] = os.environ["GIT_EXEC_PATH"]
base.update(GIT_CONFIG_NOSYSTEM="1", HOME=W, GIT_AUTHOR_NAME="a", GIT_AUTHOR_EMAIL="a@a",
            GIT_COMMITTER_NAME="a", GIT_COMMITTER_EMAIL="a@a", LC_ALL="C")
full = dict(base)
minimal = dict(base, PATH=BIN)
def git(args, cwd, env=base, stdin=b""):
    return subprocess.run([GIT, *args], cwd=cwd, env=env, capture_output=True,
                          input=stdin, timeout=60)
def repo(mode):
    r = tempfile.mkdtemp(dir=W)
    git(["init", "-q", "-b", "main"], r)
    open(f"{r}/f", "w").write("one\n")
    git(["add", "f"], r)
    git(["commit", "-q", "-m", "1"], r)
    if mode == "diff":
        open(f"{r}/f", "w").write("two\n")
        return r
    git(["checkout", "-q", "-b", "o"], r)
    open(f"{r}/f", "w").write("two\n")
    git(["commit", "-q", "-am", "2"], r)
    git(["checkout", "-q", "main"], r)
    open(f"{r}/f", "w").write("three\n")
    git(["commit", "-q", "-am", "3"], r)
    git(["merge", "-q", "o"], r)
    return r
def listed(mode):
    out = git([f"{mode}tool", "--tool-help"], repo(mode), env=full).stdout.decode()
    return [m.group(1) for m in re.finditer(r"^\t\t(\S+)", out, re.M)]
EXTRA = ["code", "vscode", "VIMDIFF", "Meld", "vimdif", "kdiff", "bc5", "vimdiff4",
         "beyondcompare", "intellij", "nvim", "vim", "vimdiff1", "tortoisemerge", "kompare"]
rows = []
def stubs(programs):
    d = tempfile.mkdtemp(dir=W)
    for program in programs:
        open(f"{d}/{program}", "w").write(f"#!/bin/sh\ntouch {MARK}\n")
        os.chmod(f"{d}/{program}", 0o755)
    return d
def run(mode, name, config, how, installed=()):
    r = repo(mode)
    if os.path.exists(MARK):
        os.remove(MARK)
    env = dict(minimal, PATH=f"{stubs(installed)}:{BIN}")
    args = [a for c in config for a in ("-c", c)]
    cmd = ["mergetool"] if mode == "merge" else ["difftool", "-y"]
    if how == "-t":
        cmd += ["-t", name]
    # git mergetool asks before it runs a tool it guessed: say yes.
    stdin = b"\n" if mode == "merge" else b""
    p = git([*args, *cmd], r, env=env, stdin=stdin)
    # git's messages go to stderr; mergetool's prompts to stdout.
    text = (p.stderr + b"\n" + p.stdout).decode(errors="replace").replace(W, "$W")
    text = text.replace(os.environ.get("GIT_EXEC_PATH", "\0"), "$EXEC_PATH")
    first = next((l.strip() for l in text.splitlines()
                  if l.strip() and l.strip() not in ("Merging:", "f")
                  and not l.startswith("Normal merge conflict")
                  and not l.strip().startswith("{")), "")
    return p.returncode, first, "ran" if os.path.exists(MARK) else "-"
for mode in ("merge", "diff"):
    known = listed(mode)
    for name in known + [n for n in EXTRA if n not in known]:
        status, first, ran = run(mode, name, [], "-t")
        rows.append((mode, name, "-t", "yes" if name in known else "no", str(status), first, ran))
    # User-defined tools and configuration instead of -t.
    cases = [
        ("code", ["mergetool.code.cmd=ctl-tool $MERGED"], "-t"),
        ("code", ["difftool.code.cmd=ctl-tool $LOCAL $REMOTE"], "-t"),
        ("meld", ["mergetool.meld.cmd=ctl-tool $MERGED"], "-t"),
        ("meld", ["mergetool.meld.path=/no/such/meld"], "-t"),
        ("meld", ["difftool.meld.path=/no/such/meld"], "-t"),
        ("meld", ["mergetool.meld.path=ctl-tool"], "-t"),
        ("vimdif", ["merge.tool=vimdif"], "merge.tool"),
        ("vimdif", ["diff.tool=vimdif"], "diff.tool"),
        ("meld", ["merge.tool=meld"], "merge.tool"),
        ("code", ["merge.tool=code", "mergetool.code.cmd=ctl-tool $MERGED"], "merge.tool"),
        ("-", [], "nothing"),
        # A name git does not know, with a tool it would guess installed.
        ("vimdif", ["merge.tool=vimdif"], "merge.tool, vim and vimdiff installed"),
        ("vimdif", ["diff.tool=vimdif"], "diff.tool, vim and vimdiff installed"),
        ("-", [], "nothing, vim and vimdiff installed"),
        ("meld", ["merge.tool=meld"], "merge.tool, vim and vimdiff installed"),
    ]
    for name, config, how in cases:
        installed = ["vim", "vimdiff"] if how.endswith("vimdiff installed") else []
        status, first, ran = run(mode, name, config, how.split(",")[0], installed)
        label = how if how != "-t" else "-t " + " ".join(config)
        rows.append((mode, name, label, "-", str(status), first, ran))
# Each program git said it looked for, and the alternatives its tool
# scripts try first, installed one at a time as a stub: git runs the tool.
ALTERNATIVES = {"bc": ["bcomp", "bcompare"], "bc3": ["bcomp", "bcompare"],
                "bc4": ["bcomp", "bcompare"], "kdiff3": ["kdiff3", "kdiff3.exe"],
                "tortoisemerge": ["tortoisegitmerge", "tortoisemerge"]}
def with_program(mode, name, program):
    d = tempfile.mkdtemp(dir=W)
    open(f"{d}/{program}", "w").write(f"#!/bin/sh\ntouch {MARK}\n")
    os.chmod(f"{d}/{program}", 0o755)
    r = repo(mode)
    if os.path.exists(MARK):
        os.remove(MARK)
    cmd = ["mergetool"] if mode == "merge" else ["difftool", "-y"]
    p = git([*cmd, "-t", name], r, env=dict(minimal, PATH=f"{d}:{BIN}"))
    text = (p.stdout + p.stderr).decode(errors="replace")
    return "ran" if os.path.exists(MARK) else ("not-available" if "not available" in text
                                                else "not-run")
for row in list(rows):
    mode, name, how, known, _, first, _ = row
    m = re.search(r"not available as '([^'/]+)'$", first)
    if how != "-t" or known != "yes" or not m:
        continue
    for program in dict.fromkeys(ALTERNATIVES.get(name, []) + [m.group(1)]):
        rows.append((mode, name, f"program {program}", "-", "-", "-",
                     with_program(mode, name, program)))
version = git(["--version"], W).stdout.decode().strip()
with open(sys.argv[1], "w") as f:
    f.write(f"# {version}: mode, name, how it is chosen, listed by --tool-help, exit status, "
            "first message, control ran\n")
    for row in rows:
        f.write("\t".join(row) + "\n")
for row in rows:
    print("\t".join(row), file=sys.stderr)
