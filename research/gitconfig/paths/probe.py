#!/usr/bin/env python3
"""What does git do when a path-valued setting names a file or directory
that does not exist? For each key below (the keys git's sources read with
git_config_pathname that a local command uses), run the command that reads
it three times in a throwaway repository: with the key unset, set to a path
that exists and makes a visible difference (the control: proof that the
command reads the key), and set to a path that does not exist, absolute
and relative to the work tree. The outcome is `dies` (a different exit
status), `crashes` (killed by a signal), `warns` (the same status and a new
message on stderr) or `silent`.

usage: probe.py OUT.tsv   (GIT=... selects git)
OUT.tsv: key, command, control (read|unread), whether a path relative to
the work tree is found from a subdirectory (top|not-top), the outcome for a
missing absolute path and for a missing relative one, for a missing path
behind git 2.52's `:(optional)` prefix, whether the control is read behind
that prefix, the outcome for `~no-such-user/file`, and git's first message
for the missing path. A last row asks whether `.git/hooks` still runs when
core.hooksPath names a missing directory."""
import os, shutil, subprocess, sys, tempfile
GIT = os.environ.get("GIT", "git")
W = tempfile.mkdtemp()
env = dict(os.environ, GIT_CONFIG_NOSYSTEM="1", HOME=f"{W}/home", GIT_AUTHOR_NAME="a",
           GIT_AUTHOR_EMAIL="a@a", GIT_COMMITTER_NAME="a", GIT_COMMITTER_EMAIL="a@a",
           GIT_EDITOR="true", GIT_PAGER="cat", PAGER="cat", GIT_TERMINAL_PROMPT="0")
os.makedirs(env["HOME"])
def run(args, cwd, extra=()):
    p = subprocess.run([GIT, *extra, *args], cwd=cwd, env=env, capture_output=True,
                       stdin=subprocess.DEVNULL, timeout=60)
    out = p.stdout
    if args[:1] == ["init"]:  # what git init copied from the template
        made = os.path.join(cwd, args[-1])
        try:
            out += open(f"{made}/.git/description", "rb").read()
        except OSError:
            pass
        shutil.rmtree(made, ignore_errors=True)
    return p.returncode, out, p.stderr
def write(path, text, mode=None):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    open(path, "w").write(text)
    if mode:
        os.chmod(path, mode)
def repo():
    r = tempfile.mkdtemp(dir=W)
    for c in (["init", "-q", "-b", "main"],):
        run(c, r)
    write(f"{r}/a", "one\ntwo\n")
    write(f"{r}/b", "b\n")
    run(["add", "a", "b"], r)
    run(["commit", "-q", "-m", "first"], r)
    write(f"{r}/a", "one\nTWO\n")
    run(["commit", "-q", "-am", "second"], r)
    write(f"{r}/a", "one\nTWO\nthree\n")
    write(f"{r}/b", "bb\n")
    write(f"{r}/untracked", "u\n")
    return r
EX = 0o755
# key, command, files of the control (path -> text, mode), the control value
KEYS = [
    ("core.excludesFile", ["status", "--porcelain"], {"ctl/ignore": ("untracked\n", None)}, "ctl/ignore"),
    ("core.attributesFile", ["check-attr", "-a", "a"], {"ctl/attrs": ("a myattr=yes\n", None)}, "ctl/attrs"),
    ("mailmap.file", ["shortlog", "-sn", "HEAD"], {"ctl/mailmap": ("Bob <a@a>\n", None)}, "ctl/mailmap"),
    ("core.hooksPath", ["commit", "-q", "-m", "x", "--allow-empty"],
     {"ctl/hooks/pre-commit": ("#!/bin/sh\necho hook-ran >&2\nexit 1\n", EX)}, "ctl/hooks"),
    ("commit.template", ["commit", "-q", "--allow-empty"], {"ctl/template": ("subject\n", None)}, "ctl/template"),
    ("commit.template", ["commit", "-q", "--allow-empty", "-m", "x"], {"ctl/template": ("subject\n", None)}, "ctl/template"),
    ("blame.ignoreRevsFile", ["blame", "-s", "a"], {"ctl/revs": ("{HEAD}\n", None)}, "ctl/revs"),
    ("diff.orderFile", ["diff", "--name-only"], {"ctl/order": ("b\na\n", None)}, "ctl/order"),
    ("format.signatureFile", ["format-patch", "-1", "--stdout"], {"ctl/sig": ("SIGNED\n", None)}, "ctl/sig"),
    ("fsck.skipList", ["fsck"], {"ctl/skip": ("not-an-object-name\n", None)}, "ctl/skip"),
    ("init.templateDir", ["init", "-q", "fresh"], {"ctl/tpl/description": ("TEMPLATE\n", None)}, "ctl/tpl"),
    ("core.fsmonitor", ["status", "--porcelain"],
     {"ctl/fsm": ("#!/bin/sh\necho fsmonitor-ran >&2\nexit 1\n", EX)}, "ctl/fsm"),
]
def outcome(base, got):
    if got[0] < 0:  # killed by a signal: git crashed
        return "crashes"
    if got[0] != base[0]:
        return "dies"
    if got[2] != base[2]:
        return "warns"
    return "silent"
rows = []
for key, cmd, files, control in KEYS:
    r = repo()
    head = run(["rev-parse", "HEAD"], r)[1].decode().strip()
    os.makedirs(f"{r}/sub")
    for path, (text, mode) in files.items():
        write(f"{r}/{path}", text.replace("{HEAD}", head), mode)
    base = run(cmd, r)
    ctl = "read"
    if control:
        got = run(cmd, r, ["-c", f"{key}={r}/{control}"])
        ctl = "read" if got != base else "unread"
        # The same path relative to the work tree, from a subdirectory.
        up = ["../a" if a == "a" and cmd[0] == "blame" else a for a in cmd]
        sub_base = run(up, f"{r}/sub")
        sub = run(up, f"{r}/sub", ["-c", f"{key}={control}"])
        rel = "top" if sub != sub_base else "not-top"
    else:
        rel = "-"
    missing = [run(cmd, r, ["-c", f"{key}={p}"]) for p in (f"{W}/no/such/file", "no-such-file")]
    first = (missing[0][2].decode(errors="replace").strip().splitlines() or [""])[0]
    # git 2.52's `:(optional)` prefix: a missing path is as if unset, an
    # existing one is read.
    opt_missing = outcome(base, run(cmd, r, ["-c", f"{key}=:(optional){W}/no/such/file"]))
    if control:
        got = run(cmd, r, ["-c", f"{key}=:(optional){r}/{control}"])
        opt_ctl = "read" if got != base else "unread"
    else:
        opt_ctl = "-"
    # A user that does not exist: git cannot expand the path.
    nouser = outcome(base, run(cmd, r, ["-c", f"{key}=~no-such-user-xyz/file"]))
    rows.append((key, " ".join(cmd), ctl, rel, outcome(base, missing[0]),
                 outcome(base, missing[1]), opt_missing, opt_ctl, nouser,
                 first.replace(W, "$W")))
# .git/hooks/pre-commit fails; does it run when core.hooksPath is missing?
r = repo()
write(f"{r}/.git/hooks/pre-commit", "#!/bin/sh\necho hook-ran >&2\nexit 1\n", EX)
cmd = ["commit", "-q", "-m", "x", "--allow-empty"]
base = run(cmd, r)
gone = run(cmd, r, ["-c", f"core.hooksPath={W}/no/such/dir"])
rows.append(("core.hooksPath", "commit with .git/hooks/pre-commit failing",
             "read" if base[0] != 0 else "unread", "-", outcome(base, gone), "-", "-", "-", "-",
             "git hooks dir ran" if gone[0] != 0 else "git hooks dir did not run"))
version = run(["--version"], W)[1].decode().strip()
with open(sys.argv[1], "w") as f:
    f.write(f"# {version}: key, command, control (read|unread), relative path from a "
            "subdirectory (top|not-top), missing absolute path, missing relative path, "
            ":(optional) missing path, :(optional) control, ~no-such-user/file, "
            "first message\n")
    for row in rows:
        f.write("\t".join(row) + "\n")
for row in rows:
    print("\t".join(row), file=sys.stderr)
