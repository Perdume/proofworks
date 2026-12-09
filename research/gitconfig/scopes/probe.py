#!/usr/bin/env python3
"""Where does git read a setting from? Most keys count wherever they are
set, but git reads a few only from some of its config files: the
"protected" ones (system, global, command line) for the settings a
repository must not choose for itself, only the system and global files
for trace2 (read before git finds the repository), only the repository's
own file for its format. For each such key, set it in one place at a time
in a throwaway layout and run a command whose result shows whether git
used it (a control: the key set where git surely reads it must change the
result).

Places: system (`$GIT_CONFIG_SYSTEM`), global (`~/.gitconfig`), local
(the repository's `config`), worktree (`config.worktree` with
`extensions.worktreeConfig`), a file each of these includes, the command
line (`git -c`) and the environment (`GIT_CONFIG_COUNT`).

usage: probe.py OUT.tsv   (GIT=... selects git)
OUT.tsv: key, value, command, then `used` or `ignored` for each place"""
import os, shutil, subprocess, sys, tempfile

GIT = os.environ.get("GIT", "git")
PLACES = ["system", "system-include", "global", "global-include", "local", "local-include",
          "worktree", "worktree-include", "command-line", "environment"]
BASE = tempfile.mkdtemp()
ENV0 = {k: v for k, v in os.environ.items()
        if not k.startswith("GIT_") or k in ("GIT_EXEC_PATH",)}
ENV0.update(GIT_AUTHOR_NAME="a", GIT_AUTHOR_EMAIL="a@a", GIT_COMMITTER_NAME="a",
            GIT_COMMITTER_EMAIL="a@a", GIT_TERMINAL_PROMPT="0", TZ="UTC")

def sh(args, cwd, env):
    return subprocess.run([GIT, *args], cwd=cwd, env=env, capture_output=True, timeout=60)

def layout(n):
    """A home, a work tree `repo` with a linked worktree config, a bare
    `upstream.git`, a template directory."""
    W = f"{BASE}/{n}"
    os.makedirs(f"{W}/home")
    os.makedirs(f"{W}/tmpl")
    open(f"{W}/tmpl/marker", "w").write("from the template\n")
    env = dict(ENV0, HOME=f"{W}/home", GIT_CONFIG_NOSYSTEM="1")
    sh(["init", "-q", "-b", "main", "repo"], W, env)
    sh(["commit", "-q", "--allow-empty", "-m", "one"], f"{W}/repo", env)
    sh(["clone", "-q", "--bare", "repo", "upstream.git"], W, env)
    sh(["config", "core.repositoryFormatVersion", "1"], f"{W}/repo", env)
    sh(["config", "extensions.worktreeConfig", "true"], f"{W}/repo", env)
    open(f"{W}/repo/.git/config.worktree", "w").write("")
    hook = f"{W}/hook"
    open(hook, "w").write(f'#!/bin/sh\ntouch "{W}/hook-ran"\nexec "$@"\n')
    os.chmod(hook, 0o755)
    open(f"{W}/system", "w").write("")
    return W

def append(path, key, value):
    sec, _, rest = key.partition(".")
    name = rest.rsplit(".", 1)[-1]
    sub = rest[: -len(name) - 1] if "." in rest else None
    head = f'[{sec} "{sub}"]' if sub else f"[{sec}]"
    with open(path, "a") as f:
        f.write(f"{head}\n\t{name} = {value}\n")

# key, value ({W} is the layout), command, cwd, extra env, how to tell
# whether git used the key: a function of (W, returncode, stdout, stderr).
def ran(W, rc, out, err):
    return os.path.exists(f"{W}/hook-ran")
def made(name):
    return lambda W, rc, out, err: os.path.exists(f"{W}/{name}")
def failed(W, rc, out, err):
    return rc != 0
def succeeded(W, rc, out, err):
    return rc == 0
def printed(text):
    return lambda W, rc, out, err: text in out.decode()

CASES = [
    ("safe.directory", "*", ["status"], "repo", {"GIT_TEST_ASSUME_DIFFERENT_OWNER": "1"},
     succeeded, "a repository owned by someone else"),
    ("safe.bareRepository", "explicit", ["rev-parse", "--git-dir"], "upstream.git", {},
     failed, "a bare repository git finds"),
    ("uploadpack.packObjectsHook", "{W}/hook", ["clone", "-q", "--no-local", "--bare",
     "upstream.git", "c.git"], ".", {}, ran, "clone from upstream.git"),
    ("init.templateDir", "{W}/tmpl", ["init", "-q", "new"], "repo", {},
     made("repo/new/.git/marker"), "git init inside the work tree"),
    ("init.templateDir", "{W}/tmpl", ["init", "-q"], "repo", {},
     made("repo/.git/marker"), "git init again in the repository"),
    ("trace2.normalTarget", "{W}/trace", ["status"], "repo", {}, made("trace"), "git status"),
    ("trace2.eventTarget", "{W}/trace", ["status"], "repo", {}, made("trace"), "git status"),
    ("trace2.perfTarget", "{W}/trace", ["status"], "repo", {}, made("trace"), "git status"),
    ("core.bare", "true", ["status"], "repo", {}, failed, "git status in the work tree"),
    ("core.worktree", "{W}/home", ["rev-parse", "--show-toplevel"], "repo", {},
     lambda W, rc, out, err: f"{W}/home" in out.decode(), "git rev-parse --show-toplevel"),
    ("extensions.worktreeConfig", "true", ["config", "user.name"], "repo", {},
     printed("FROMWT"), "config.worktree with user.name"),
    ("extensions.noSuchExtension", "true", ["status"], "repo", {}, failed,
     "an extension git does not know (git status dies where git reads it)"),
    ("core.repositoryFormatVersion", "99", ["status"], "repo", {}, failed,
     "a format git does not know (git status dies where git reads it)"),
    ("core.abbrev", "12", ["log", "-1", "--format=%h"], "repo", {},
     lambda W, rc, out, err: len(out.strip()) == 12, "an ordinary key, for comparison"),
]

def place(W, where, key, value, args, env):
    if where == "system":
        append(f"{W}/system", key, value)
        env.pop("GIT_CONFIG_NOSYSTEM")
        env["GIT_CONFIG_SYSTEM"] = f"{W}/system"
    elif where == "system-include":
        append(f"{W}/system", "include.path", f"{W}/inc")
        append(f"{W}/inc", key, value)
        env.pop("GIT_CONFIG_NOSYSTEM")
        env["GIT_CONFIG_SYSTEM"] = f"{W}/system"
    elif where == "global":
        append(f"{W}/home/.gitconfig", key, value)
    elif where == "global-include":
        append(f"{W}/home/.gitconfig", "include.path", f"{W}/inc")
        append(f"{W}/inc", key, value)
    elif where == "local":
        target = f"{W}/upstream.git/config" if key.startswith(("uploadpack.", "safe.bare")) \
            else f"{W}/repo/.git/config"
        append(target, key, value)
    elif where == "local-include":
        target = f"{W}/upstream.git/config" if key.startswith(("uploadpack.", "safe.bare")) \
            else f"{W}/repo/.git/config"
        append(target, "include.path", f"{W}/inc")
        append(f"{W}/inc", key, value)
    elif where == "worktree":
        if key.startswith(("uploadpack.", "safe.bare")):
            return None  # a bare repository has no worktree config
        append(f"{W}/repo/.git/config.worktree", key, value)
    elif where == "worktree-include":
        if key.startswith(("uploadpack.", "safe.bare")):
            return None
        append(f"{W}/repo/.git/config.worktree", "include.path", f"{W}/inc")
        append(f"{W}/inc", key, value)
    elif where == "command-line":
        args = ["-c", f"{key}={value}", *args]
    elif where == "environment":
        env.update(GIT_CONFIG_COUNT="1", GIT_CONFIG_KEY_0=key, GIT_CONFIG_VALUE_0=value)
    return args

if __name__ == "__main__":
    out = sys.argv[1]
    n = 0
    with open(out, "w") as f:
        ver = subprocess.run([GIT, "--version"], capture_output=True, text=True).stdout.strip()
        f.write(f"# {ver}: key, value, what runs, then for each of "
                f"{', '.join(PLACES)}: used, ignored or - (no such place)\n")
        for key, value, args, cwd, extra, used, what in CASES:
            row = []
            # Unset: the result git gives without the key.
            n += 1
            W = layout(n)
            env = dict(ENV0, HOME=f"{W}/home", GIT_CONFIG_NOSYSTEM="1", **extra)
            if key == "extensions.worktreeConfig":
                sh(["config", "--unset", "extensions.worktreeConfig"], f"{W}/repo", env)
                append(f"{W}/repo/.git/config.worktree", "user.name", "FROMWT")
            p = sh(args, os.path.join(W, cwd), env)
            base = used(W, p.returncode, p.stdout, p.stderr)
            assert not base, f"{key}: git already acts as if it were set"
            for where in PLACES:
                n += 1
                W = layout(n)
                env = dict(ENV0, HOME=f"{W}/home", GIT_CONFIG_NOSYSTEM="1", **extra)
                if key == "extensions.worktreeConfig":
                    sh(["config", "--unset", "extensions.worktreeConfig"], f"{W}/repo", env)
                    append(f"{W}/repo/.git/config.worktree", "user.name", "FROMWT")
                v = value.replace("{W}", W)
                a = place(W, where, key, v, args, env)
                if a is None:
                    row.append("-")
                    continue
                p = sh(a, os.path.join(W, cwd), env)
                row.append("used" if used(W, p.returncode, p.stdout, p.stderr) else "ignored")
            assert "used" in row, f"{key}: no place where git uses it ({what})"
            f.write("\t".join([key, value, what, *row]) + "\n")
            print(key, what, dict(zip(PLACES, row)), flush=True)
    shutil.rmtree(BASE, ignore_errors=True)
