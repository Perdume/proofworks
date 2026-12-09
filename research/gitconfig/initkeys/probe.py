#!/usr/bin/env python3
"""Keys git init writes into every new repository, and global values that
then apply where they should not.

`git init` and `git clone` write core.repositoryformatversion,
core.filemode, core.bare and core.logallrefupdates into each new
repository's config (and core.ignorecase, core.symlinks or
core.precomposeunicode where the file system needs them), so the same key
in ~/.gitconfig is overridden there. Where git writes nothing, a global
value applies. Each case puts one setting in a global config (HOME and the
config otherwise empty), creates a repository with `git init` or `git
clone` of a fixture made without it, and checks what git then does:

  core.fileMode = false        chmod +x on a tracked file: does status see it?
  core.logAllRefUpdates = false   a commit: is there a reflog?
  core.bare = true             status in the work tree
  core.ignoreCase = true       untracked `readme` beside tracked `README`
  core.symlinks = false        a tracked symbolic link, checked out
  core.autocrlf = true         a tracked LF text file, checked out
  core.precomposeUnicode = true   (macOS only) whether init writes it

usage: probe.py OUT.tsv   (GIT=... selects git; for a build tree, also
GIT_EXEC_PATH=<tree>)

OUT.tsv: setting, how the repository was made, the value its own config
holds for the key (`-` for none), and what git did."""
import os, shutil, subprocess, sys, tempfile

GIT = shutil.which(os.environ.get("GIT", "git"))
W = tempfile.mkdtemp()
HOME = f"{W}/home"
os.makedirs(HOME)
os.makedirs(f"{W}/templates")
env = {k: v for k, v in os.environ.items() if not k.startswith("GIT_")}
if "GIT_EXEC_PATH" in os.environ:
    env["GIT_EXEC_PATH"] = os.environ["GIT_EXEC_PATH"]
env.update(HOME=HOME, GIT_CONFIG_NOSYSTEM="1", LC_ALL="C", XDG_CONFIG_HOME=f"{HOME}/.config",
           GIT_TEMPLATE_DIR=f"{W}/templates", GIT_AUTHOR_NAME="p",
           GIT_AUTHOR_EMAIL="p@example.com", GIT_COMMITTER_NAME="p",
           GIT_COMMITTER_EMAIL="p@example.com")


def git(*args, cwd=W):
    p = subprocess.run([GIT, *args], cwd=cwd, env=env, capture_output=True, timeout=60)
    return p.stdout.decode(errors="replace"), p.returncode


def global_config(text):
    open(f"{HOME}/.gitconfig", "w").write(text)


# The fixture, made with an empty global config: a script, README, a
# symbolic link, an LF text file.
global_config("")
git("init", "-q", "-b", "main", "src")
S = f"{W}/src"
open(f"{S}/run.sh", "w").write("#!/bin/sh\necho hi\n")
open(f"{S}/README", "w").write("hello\n")
open(f"{S}/notes.txt", "w").write("one\ntwo\n")
os.symlink("README", f"{S}/link")
git("add", ".", cwd=S)
git("commit", "-q", "-m", "x", cwd=S)


def own(repo, key):
    out, code = git("config", "--local", "--get", key, cwd=repo)
    return out.strip() if code == 0 else "-"


def check(key, repo):
    if key == "core.filemode":
        os.chmod(f"{repo}/run.sh", 0o755)
        out, _ = git("status", "--porcelain", cwd=repo)
        return "status sees chmod" if "run.sh" in out else "status ignores chmod"
    if key == "core.logallrefupdates":
        git("commit", "-q", "--allow-empty", "-m", "y", cwd=repo)
        return "reflog" if os.path.exists(f"{repo}/.git/logs/refs/heads/main") else "no reflog"
    if key == "core.bare":
        _, code = git("status", "--porcelain", cwd=repo)
        return "status works" if code == 0 else f"status exits {code}"
    if key == "core.ignorecase":
        open(f"{repo}/readme", "w").write("other\n")
        out, _ = git("status", "--porcelain", "--untracked-files=all", cwd=repo)
        return "untracked readme shown" if "readme" in out else "untracked readme hidden"
    if key == "core.symlinks":
        return "link is a symlink" if os.path.islink(f"{repo}/link") else "link is a plain file"
    if key == "core.autocrlf":
        data = open(f"{repo}/notes.txt", "rb").read()
        return "checked out with CRLF" if b"\r\n" in data else "checked out with LF"
    return ""


SETTINGS = [
    ("core.filemode", "fileMode = false"),
    ("core.logallrefupdates", "logAllRefUpdates = false"),
    ("core.bare", "bare = true"),
    ("core.ignorecase", "ignoreCase = true"),
    ("core.symlinks", "symlinks = false"),
    ("core.autocrlf", "autocrlf = true"),
    ("core.precomposeunicode", "precomposeUnicode = true"),
    ("core.repositoryformatversion", "repositoryFormatVersion = 1"),
]
rows = []
for i, (key, line) in enumerate(SETTINGS):
    for how in ("none", "global"):
        global_config(f"[core]\n\t{line}\n" if how == "global" else "")
        for made in ("init", "clone"):
            repo = f"{W}/r{i}-{how}-{made}"
            if made == "init":
                git("init", "-q", "-b", "main", repo)
                # The same files as the fixture, committed.
                for f in ("run.sh", "README", "notes.txt"):
                    shutil.copy(f"{S}/{f}", f"{repo}/{f}")
                os.symlink("README", f"{repo}/link")
                git("add", ".", cwd=repo)
                git("commit", "-q", "-m", "x", cwd=repo)
                if key == "core.autocrlf":
                    # What a checkout writes: remove the file, check it out.
                    os.remove(f"{repo}/notes.txt")
                    git("checkout", "--", "notes.txt", cwd=repo)
                if key == "core.symlinks":
                    os.remove(f"{repo}/link")
                    git("checkout", "--", "link", cwd=repo)
            else:
                git("clone", "-q", S, repo)
            setting = f"[core] {line}" if how == "global" else "(none)"
            rows.append((setting, made, own(repo, key), check(key, repo)))

version = git("version")[0].strip()
with open(sys.argv[1], "w") as f:
    f.write(f"# {version}: global setting, repository made by, its own value, what git did\n")
    for r in rows:
        f.write("\t".join(r) + "\n")
shutil.rmtree(W)
