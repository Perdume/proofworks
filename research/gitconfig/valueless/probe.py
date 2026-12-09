#!/usr/bin/env python3
"""Which settings crash git when they have no `=`?

A line `name` with no `=` under a section is a valueless variable: git
hands its callbacks a NULL value, and a callback that compares or copies
the value without checking dies of SIGSEGV. For every key git documents or
its sources name (../keys), write the key with no value to the global
config of a fresh copy of a small fixture (a clone with an origin, a side
branch, an alternate, a modified file, .gitattributes naming a driver) and
run the commands below. Placeholders such as `remote.<name>` are filled
with names the fixture uses (origin, main, drv), so the key applies.
Record every command that git kills with a signal, or whose child process
dies of one.

usage: probe.py OUT.tsv KEYS.txt...   (GIT=... selects git, JOBS=n)
OUT.tsv: key as written, command, signal, git's last message"""
import multiprocessing, os, re, shutil, subprocess, sys, tempfile

GIT = os.environ.get("GIT", "git")
JOBS = int(os.environ.get("JOBS", "2"))
BASE = tempfile.mkdtemp()
ENV = dict(os.environ, GIT_CONFIG_NOSYSTEM="1", GIT_AUTHOR_NAME="a",
           GIT_AUTHOR_EMAIL="a@a", GIT_COMMITTER_NAME="a", GIT_COMMITTER_EMAIL="a@a",
           GIT_EDITOR="true", GIT_SEQUENCE_EDITOR="true", GIT_PAGER="cat", PAGER="cat",
           GIT_TERMINAL_PROMPT="0", GIT_ADVICE="0", TZ="UTC")
for k in list(ENV):
    if k.startswith("GIT_CONFIG_") or k in ("GIT_DIR", "GIT_WORK_TREE", "GIT_ASKPASS",
                                            "SSH_ASKPASS", "VISUAL", "EDITOR"):
        ENV.pop(k)

# Placeholder -> a name the fixture uses, by section.
FILL = {"remote": "origin", "branch": "main", "remotes": "grp", "submodule": "sub",
        "bitmappseudomerge": "pm", "diff": "drv", "filter": "drv", "merge": "drv",
        "difftool": "t", "mergetool": "t", "man": "t", "browser": "t", "guitool": "t",
        "gc": "refs/heads/*", "maintenance": "gc", "notes": "commits", "pager": "log",
        "pretty": "p", "protocol": "file", "trailer": "t", "uploadpackfilter": "blob:none",
        "url": "https://example.invalid/", "fetch": "badDate", "gpg": "ssh",
        "credential": "https://example.invalid", "http": "https://example.invalid/",
        "bundle": "b", "alias": "zz", "sendemail": "id"}
# notes.rewrite.<command>, mergetool.<variant>
SPECIAL = {"notes.rewrite.<command>": "notes.rewrite.amend",
           "mergetool.<variant>.layout": "mergetool.vimdiff.layout"}

def keys(files):
    """`S.<x>.*` becomes each two-level `S.n` under the filled subsection;
    `S.*` becomes `S.zz` for alias and is dropped otherwise."""
    raw = []
    for f in files:
        raw += [l.strip() for l in open(f) if l.strip()]
    two = {}
    for k in raw:
        p = k.split(".")
        if len(p) == 2 and "<" not in k and "*" not in k:
            two.setdefault(p[0].lower(), set()).add(p[1])
    out, seen = [], set()
    def add(k):
        sec, _, rest = k.partition(".")
        name = rest.rsplit(".", 1)[-1]
        sub = rest[: -len(name) - 1] if "." in rest else None
        canon = (sec.lower(), sub, name.lower())
        if canon not in seen:
            seen.add(canon)
            out.append(k)
    for k in raw:
        if k.startswith(("includeIf", "hasconfig")) or k.lower().startswith(("extensions.", "feature.*")):
            continue
        if k in SPECIAL:
            add(SPECIAL[k]); continue
        sec = k.split(".")[0]
        fill = FILL.get(sec.lower(), "x")
        if k.endswith(".*"):
            if k.count(".") == 1:
                if sec.lower() == "alias":
                    add("alias.zz")
                elif sec.lower() == "bundle":
                    for n in ("version", "mode", "heuristic"):
                        add(f"bundle.{n}")
                continue
            names = two.get(sec.lower(), set())
            if sec.lower() == "bundle":
                names = {"uri", "creationToken"}
            for n in sorted(names):
                add(f"{sec}.{fill}.{n}")
            continue
        add(re.sub(r"<[^>]*>", fill, k))
    return out

def git(args, cwd, stdin=b""):
    try:
        p = subprocess.run([GIT, *args], cwd=cwd, env=ENV, input=stdin,
                           capture_output=True, timeout=30)
    except subprocess.TimeoutExpired:
        return "timeout", b""
    sig = -p.returncode if p.returncode < 0 else 0
    m = re.search(rb"died of signal (\d+)", p.stderr)
    if not sig and m:
        sig = int(m.group(1))
    return sig, p.stderr

def setup():
    W = f"{BASE}/fixture"
    os.makedirs(f"{W}/home")
    env = dict(ENV, HOME=f"{W}/home")
    def run(*a, cwd=W):
        subprocess.run([GIT, *a], cwd=cwd, env=env, check=True, capture_output=True)
    run("init", "-q", "-b", "main", "work")
    w = f"{W}/work"
    open(f"{w}/f", "w").write("line one\nline two\nline three\n")
    open(f"{w}/.gitattributes", "w").write("f diff=drv merge=drv filter=drv\n")
    run("add", ".", cwd=w); run("commit", "-qm", "one", cwd=w)
    for i in (2, 3):
        open(f"{w}/f", "a").write(f"line {i}0\n")
        run("commit", "-qam", f"commit {i}\n\nSigned-off-by: a <a@a>", cwd=w)
    run("clone", "-q", "--bare", "work", "upstream.git")
    run("clone", "-q", "upstream.git", "repo")
    r = f"{W}/repo"
    run("switch", "-qc", "side", cwd=r)
    open(f"{r}/g", "w").write("side\n")
    run("add", "g", cwd=r); run("commit", "-qm", "side", cwd=r)
    run("switch", "-q", "main", cwd=r)
    open(f"{r}/.git/objects/info/alternates", "w").write("../../../upstream.git/objects\n")
    # Relative paths, so that each copy of the fixture fetches from and
    # pushes to its own upstream.git.
    run("remote", "set-url", "origin", "../upstream.git", cwd=r)
    run("config", "remotes.grp", "origin", cwd=r)
    open(f"{W}/patch", "wb").write(subprocess.run(
        [GIT, "diff", "HEAD~1", "HEAD"], cwd=r, env=env, capture_output=True).stdout)
    open(f"{r}/f", "a").write("changed\n")
    shutil.rmtree(w)
    return W

# (name, args, cwd relative to the copy, stdin)
COMMANDS = [
    ("status", ["status"], "repo", b""),
    ("log", ["log", "-3", "-p", "--stat", "--decorate", "--graph"], "repo", b""),
    ("show", ["show", "HEAD"], "repo", b""),
    ("diff", ["diff", "HEAD~1"], "repo", b""),
    ("grep", ["grep", "-n", "line"], "repo", b""),
    ("blame", ["blame", "f"], "repo", b""),
    ("branch", ["branch", "-a", "-vv"], "repo", b""),
    ("tag", ["tag", "-l"], "repo", b""),
    ("remote", ["remote", "-v"], "repo", b""),
    ("describe", ["describe", "--always"], "repo", b""),
    ("shortlog", ["shortlog", "-s", "HEAD"], "repo", b""),
    ("for-each-ref", ["for-each-ref"], "repo", b""),
    ("format-patch", ["format-patch", "-1", "--stdout"], "repo", b""),
    ("rev-list --alternate-refs", ["rev-list", "--alternate-refs"], "repo", b""),
    ("fsck", ["fsck"], "repo", b""),
    ("worktree list", ["worktree", "list"], "repo", b""),
    ("submodule status", ["submodule", "status"], "repo", b""),
    ("archive", ["archive", "HEAD"], "repo", b""),
    ("add -p", ["add", "-p"], "repo", b"n\n"),
    ("stash", ["stash"], "repo", b""),
    ("commit", ["commit", "--allow-empty", "-qm", "msg"], "repo", b""),
    ("fetch", ["fetch", "origin"], "repo", b""),
    ("pull", ["pull", "--no-rebase", "origin", "main"], "repo", b""),
    ("rebase -i", ["rebase", "-i", "HEAD~2"], "repo", b""),
    ("cherry-pick", ["cherry-pick", "side"], "repo", b""),
    ("merge", ["merge", "--no-edit", "side"], "repo", b""),
    ("notes", ["notes", "add", "-m", "n", "HEAD"], "repo", b""),
    ("switch", ["switch", "-c", "new"], "repo", b""),
    ("reflog expire", ["reflog", "expire", "--all"], "repo", b""),
    ("commit-graph", ["commit-graph", "write"], "repo", b""),
    ("gc", ["gc", "-q"], "repo", b""),
    ("push", ["push", "origin", "HEAD:refs/heads/pushed"], "repo", b""),
    ("clone", ["clone", "-q", "upstream.git", "clone2"], ".", b""),
    ("rev-parse in a bare repository", ["rev-parse", "--git-dir"], "upstream.git", b""),
    ("repack -adb in a bare repository", ["repack", "-adbq"], "upstream.git", b""),
    ("interpret-trailers", ["interpret-trailers"], "repo", b"subject\n\nbody\n"),
    ("fetch (remote group)", ["fetch", "--multiple", "grp"], "repo", b""),
    ("fetch --all", ["fetch", "--all"], "repo", b""),
    ("pull --rebase", ["pull", "--rebase", "origin", "main"], "repo", b""),
    ("ls-remote", ["ls-remote", "origin"], "repo", b""),
    ("log --pretty", ["log", "-1", "--pretty=p"], "repo", b""),
    ("apply --check", ["apply", "--check", "--cached", "-R", "../patch"], "repo", b""),
    ("credential fill", ["credential", "fill"], "repo",
     b"protocol=https\nhost=example.invalid\n\n"),
    ("maintenance run", ["maintenance", "run"], "repo", b""),
    ("hash-object", ["hash-object", "-w", "f"], "repo", b""),
    ("status with color", ["-c", "color.ui=always", "status"], "repo", b""),
    ("log with color", ["-c", "color.ui=always", "log", "-2", "-p", "--decorate", "--graph"], "repo", b""),
    ("grep with color", ["-c", "color.ui=always", "grep", "-n", "line"], "repo", b""),
    ("branch with color", ["-c", "color.ui=always", "branch", "-vv"], "repo", b""),
    ("blame with color", ["-c", "color.ui=always", "blame", "f"], "repo", b""),
    ("add -p with color", ["-c", "color.ui=always", "add", "-p"], "repo", b"n\n"),
    ("add -i with color", ["-c", "color.ui=always", "add", "-i"], "repo", b"q\n"),
]

def header(key):
    sec, _, rest = key.partition(".")
    name = rest.rsplit(".", 1)[-1]
    sub = rest[: -len(name) - 1] if "." in rest else None
    if sub is None:
        return f"[{sec}]\n\t{name}\n"
    sub = sub.replace("\\", "\\\\").replace('"', '\\"')
    return f'[{sec} "{sub}"]\n\t{name}\n'

def probe(key):
    d = tempfile.mkdtemp(dir=BASE)
    W = f"{d}/w"
    shutil.copytree(f"{BASE}/fixture", W, symlinks=True)
    if key:
        open(f"{W}/home/.gitconfig", "w").write(header(key))
    ENV["HOME"] = f"{W}/home"
    rows = []
    for name, args, cwd, stdin in COMMANDS:
        sig, err = git(args, os.path.join(W, cwd), stdin)
        if sig:
            last = err.strip().splitlines()[-1:] or [b""]
            rows.append((key, name, str(sig), last[0].decode("utf-8", "replace")[:200]))
    shutil.rmtree(d, ignore_errors=True)
    return rows

if __name__ == "__main__":
    out, files = sys.argv[1], sys.argv[2:]
    setup()
    base = probe("")
    if base:
        sys.exit(f"the fixture crashes without any setting: {base}")
    ks = keys(files)
    with multiprocessing.Pool(JOBS) as pool, open(out, "w") as f:
        ver = subprocess.run([GIT, "--version"], capture_output=True, text=True).stdout.strip()
        f.write(f"# {ver}: {len(ks)} keys x {len(COMMANDS)} commands; key with no value, "
                "command, signal, git's last message\n")
        for rows in pool.imap(probe, ks, chunksize=4):
            for r in rows:
                f.write("\t".join(r) + "\n")
                f.flush()
                print("\t".join(r[:3]), flush=True)
    shutil.rmtree(BASE, ignore_errors=True)
