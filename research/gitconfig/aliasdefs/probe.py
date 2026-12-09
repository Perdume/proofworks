#!/usr/bin/env python3
"""Which alias definitions does git die on when the alias is run?

git splits an alias's value like a shell (quotes, backslashes), applies the
global options at its start (`-p`, `-c k=v`, `--git-dir=...`), and then
runs the rest, expanding further aliases. (A `!` alias that runs `git <itself>`
is left out: git cannot see that loop, and it spawns processes until killed.) Each case writes some
`alias.<name>` entries to a throwaway repository's config and runs
`git <name>`; the aliases end in `version` (or `rev-parse --git-dir`) so a
working one prints a known line.

usage: probe.py OUT.tsv   (GIT=... selects git)
OUT.tsv, one case per line, strings in hex:
  aliases   `name=value`, `;`-joined (each part hex)
  run       the alias name given to git
  status    git's exit status
  stdout    the first line git printed
  stderr    git's stderr lines (the repository's path as `W`), `,`-joined"""
import os, subprocess, sys, tempfile

GIT = os.environ.get("GIT", "git")
ENV = {k: v for k, v in os.environ.items() if not k.startswith("GIT_") or k == "GIT_EXEC_PATH"}
ENV.update(GIT_CONFIG_NOSYSTEM="1", GIT_TERMINAL_PROMPT="0", GIT_PAGER="cat", PAGER="cat",
           LC_ALL="C")

OPTIONS = ["-p", "--paginate", "-P", "--no-pager", "--no-lazy-fetch", "--no-replace-objects",
           "--git-dir=.git", "--git-dir .git", "--namespace=x", "--namespace x",
           "--work-tree=.", "--work-tree .", "--bare", "-c core.abbrev=12", "-c",
           "--config-env=core.abbrev=HOME", "--config-env core.abbrev=HOME",
           "--literal-pathspecs", "--no-literal-pathspecs", "--glob-pathspecs",
           "--noglob-pathspecs", "--icase-pathspecs", "--no-optional-locks",
           "--shallow-file x", "-C .", "-C ''", "-C sub", "-C /nonexistent-dir",
           "--attr-source=HEAD", "--attr-source HEAD", "--no-advice", "--exec-path",
           "--exec-path=/nonexistent", "--html-path", "--list-cmds=builtins",
           "--no-such-option", "-x", "--", "-", "--help", "-h", "--version", "-v",
           "--super-prefix=x/", "--man-path", "--info-path", "--git-dir"]
VALUES = [
    "version", "  version", "version  --build-options", '"version"', "'version'",
    '"version" "--build-options"', "ver'sion'", 'ver"sion"', "ver\\sion", "version \\",
    "version '--build-options", 'version "--build-options', "version 'a\\'", 'version "a\\"',
    '"version "', '" version"', "", '""', "''", '"" version', "version ''", "\\ version",
    "version\\\\", "version --build-options\\", "!echo SHELL", "!", "! echo SHELL",
    "!false", "rev-parse --git-dir", "status -s -b", 'version "--build-options"x',
]

def hx(s):
    return s.encode().hex()

def quote(v):
    return '"' + v.replace("\\", "\\\\").replace('"', '\\"') + '"'

def cases():
    for v in VALUES:
        yield [("x", v)], "x"
    for o in OPTIONS:
        yield [("x", f"{o} version")], "x"
        yield [("x", o)], "x"
    # recursion, loops, chains, case
    yield [("x", "x")], "x"
    yield [("x", "x --flag")], "x"
    yield [("x", "X")], "x"
    yield [("x", "-p x")], "x"
    yield [("x", "y"), ("y", "x")], "x"
    yield [("x", "y"), ("y", "z"), ("z", "x")], "x"
    yield [("x", "y"), ("y", "z"), ("z", "y")], "x"
    yield [("x", "y"), ("y", "version")], "x"
    yield [("x", "y"), ("y", "-c core.abbrev=12 version")], "x"
    yield [("x", "y"), ("y", "-P version")], "x"
    yield [("x", "-P y"), ("y", "version")], "x"
    yield [("x", "y"), ("y", "Y")], "x"
    yield [("x", "Y"), ("y", "version")], "x"
    yield [("x", "y"), ("y", "'unclosed")], "x"
    yield [("x", "y"), ("y", "")], "x"
    yield [("x", "y"), ("y", "-p")], "x"
    yield [("x", "version"), ("x", "x")], "x"
    yield [("x", "x"), ("x", "version")], "x"
    yield [("x", "log"), ("log", "x")], "x"
    yield [("x", "y")], "x"
    yield [("x", "version"), ("y", "x"), ("z", "y")], "z"
    yield [("x", "y"), ("y", "z"), ("z", "w"), ("w", "y")], "x"

if __name__ == "__main__":
    out = sys.argv[1]
    W = tempfile.mkdtemp()
    ENV["HOME"] = W
    subprocess.run([GIT, "init", "-q", "r"], cwd=W, env=ENV, check=True)
    repo = f"{W}/r"
    os.mkdir(f"{repo}/sub")
    subprocess.run([GIT, "commit", "-q", "--allow-empty", "-m", "c"], cwd=repo, env=ENV
                   | {"GIT_AUTHOR_NAME": "a", "GIT_AUTHOR_EMAIL": "a@b", "GIT_COMMITTER_NAME": "a",
                      "GIT_COMMITTER_EMAIL": "a@b"}, check=True)
    base = open(f"{repo}/.git/config").read()
    ver = subprocess.run([GIT, "--version"], capture_output=True, text=True, env=ENV).stdout.strip()
    all_cases = list(cases())
    with open(out, "w") as f:
        f.write(f"# {ver}: {len(all_cases)} cases; aliases, run, status, stdout, stderr\n")
        for aliases, run in all_cases:
            text = base + "".join(f"[alias]\n\t{n} = {quote(v)}\n" for n, v in aliases)
            open(f"{repo}/.git/config", "w").write(text)
            p = subprocess.run([GIT, run], cwd=repo, env=ENV, capture_output=True,
                               stdin=subprocess.DEVNULL, timeout=30)
            first = (p.stdout.decode(errors="replace").split("\n") + [""])[0]
            err = p.stderr.decode(errors="replace").replace(W, "W").split("\n")[:-1]
            f.write("\t".join([";".join(f"{hx(n)}={hx(v)}" for n, v in aliases), hx(run),
                               str(p.returncode), hx(first), ",".join(hx(l) for l in err)]) + "\n")
