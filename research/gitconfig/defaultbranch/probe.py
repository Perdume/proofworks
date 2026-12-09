#!/usr/bin/env python3
"""init.defaultBranch: which values git refuses, and which commands die.

git checks the name with check_refname_format("refs/heads/<name>") when
it needs a default branch, and dies on a name that fails ("invalid branch
name: init.defaultBranch = ..."). Each value below goes into a global
config file (HOME and the config otherwise empty), and each command runs
in a fresh directory: `git init`, `git init -b main` (the option wins?),
`git clone` of a repository with a commit and of an empty one, `git var
GIT_DEFAULT_BRANCH`, and `git status` and `git fetch` in an existing
repository; and in a new repository, after a first commit, `git status`
(does the branch name confuse git?).

usage: probe.py OUT.tsv   (GIT=... selects git; for a build tree, also
GIT_EXEC_PATH=<tree>)

OUT.tsv: value (as written after `=`; `(none)` for a line with no `=`),
command, exit status, git's first error (else its first message;
temporary paths replaced by $W)."""
import os, shutil, subprocess, sys, tempfile

GIT = shutil.which(os.environ.get("GIT", "git"))
W = tempfile.mkdtemp()
HOME = f"{W}/home"
os.makedirs(HOME)
env = {k: v for k, v in os.environ.items() if not k.startswith("GIT_")}
# A build tree's own helpers (git maintenance); no templates anywhere.
if "GIT_EXEC_PATH" in os.environ:
    env["GIT_EXEC_PATH"] = os.environ["GIT_EXEC_PATH"]
os.makedirs(f"{W}/templates")
env["GIT_TEMPLATE_DIR"] = f"{W}/templates"
env.update(HOME=HOME, GIT_CONFIG_NOSYSTEM="1", LC_ALL="C", XDG_CONFIG_HOME=f"{HOME}/.config",
           GIT_AUTHOR_NAME="p", GIT_AUTHOR_EMAIL="p@example.com", GIT_COMMITTER_NAME="p",
           GIT_COMMITTER_EMAIL="p@example.com")


def git(*args, cwd=W):
    return subprocess.run([GIT, *args], cwd=cwd, env=env, capture_output=True, timeout=60)


# Fixtures, made with no global config.
open(f"{HOME}/.gitconfig", "w").write("")
git("init", "-q", "-b", "main", "src")
git("commit", "-q", "--allow-empty", "-m", "x", cwd=f"{W}/src")
git("init", "-q", "--bare", "-b", "main", "empty.git")
git("clone", "-q", "src", "work")

VALUES = ["main", "trunk", "feature/x", "ü", "(none)", "", "foo bar", "a..b", "-x", "HEAD",
          "@", "x.lock", "x/", "/x", "a//b", "~x", "x^", "x:y", "x?", "x*", "x[y", "x\\\\y",
          ".x", "x.", "a/.b", "@{x}", "refs/heads/x", '"x "', '"x;y"']
COMMANDS = {
    "init": lambda d: git("init", "-q", d),
    "init -b main": lambda d: git("init", "-q", "-b", "main", d),
    "clone": lambda d: git("clone", "-q", "src", d),
    "clone empty": lambda d: git("clone", "-q", "empty.git", d),
    "var GIT_DEFAULT_BRANCH": lambda d: git("var", "GIT_DEFAULT_BRANCH"),
    "status": lambda d: git("status", "--porcelain", cwd=f"{W}/work"),
    "init, commit, status": lambda d: after_init(d),
    "fetch": lambda d: git("fetch", "-q", cwd=f"{W}/work"),
}
def after_init(d):
    """A new repository on the default branch, one commit, then status."""
    p = git("init", "-q", d)
    if p.returncode == 0:
        git("commit", "-q", "--allow-empty", "-m", "x", cwd=f"{W}/{d}")
        p = git("status", cwd=f"{W}/{d}")
    return p


rows = []
for i, value in enumerate(VALUES):
    line = "\tdefaultBranch\n" if value == "(none)" else f"\tdefaultBranch = {value}\n"
    open(f"{HOME}/.gitconfig", "w").write("[init]\n" + line)
    for j, (name, run) in enumerate(COMMANDS.items()):
        p = run(f"d{i}-{j}")
        out = p.stderr.decode(errors="replace").replace(W, "$W")
        lines = [l.strip() for l in out.splitlines() if l.strip()]
        # The error, not a warning before it.
        first = next((l for l in lines if l.startswith(("fatal:", "error:"))),
                     lines[0] if lines else "")
        rows.append((value, name, str(p.returncode), first))

version = git("version").stdout.decode().strip()
with open(sys.argv[1], "w") as f:
    f.write(f"# {version}: value, command, exit status, first error or message\n")
    for r in rows:
        f.write("\t".join(r) + "\n")
shutil.rmtree(W)
