#!/usr/bin/env python3
"""What does git do when a setting names a command that is not installed?
For each case below, run the git command that uses the setting three ways
in a throwaway repository: with a control that exists (a script that prints
a marker, proof that git runs it), with a command that does not exist, and
with the same missing command followed by an argument (`cmd --wait`, which
git hands to the shell). The outcome is `dies` (the exit status differs
from the control's), `loses-output` (on a terminal: the same status, and
what the control showed is gone), `warns` (same status, git or the shell
reports the missing command on stderr) or `silent`.

Pager cases run under a pseudo-terminal (git starts a pager only for a
terminal).

usage: probe.py OUT.tsv   (GIT=... selects git)
OUT.tsv: key, what runs it, control (ran|not-run), missing command,
missing command with an argument, git's first message"""
import os, pty, subprocess, sys, tempfile
GIT = os.environ.get("GIT", "git")
W = tempfile.mkdtemp()
BIN = f"{W}/bin"
os.makedirs(BIN)
env = dict(os.environ, GIT_CONFIG_NOSYSTEM="1", HOME=W, GIT_AUTHOR_NAME="a",
           GIT_AUTHOR_EMAIL="a@a", GIT_COMMITTER_NAME="a", GIT_COMMITTER_EMAIL="a@a",
           GIT_TERMINAL_PROMPT="0", PATH=f"{BIN}:{os.environ['PATH']}", TERM="dumb")
for k in ("GIT_EDITOR", "VISUAL", "EDITOR", "GIT_PAGER", "PAGER", "GIT_SEQUENCE_EDITOR",
          "GIT_ASKPASS", "SSH_ASKPASS", "LESS"):
    env.pop(k, None)
RAN = f"{W}/control-ran"
def script(name, body):
    p = f"{BIN}/{name}"
    open(p, "w").write(f"#!/bin/sh\ntouch {RAN}\n" + body)
    os.chmod(p, 0o755)
# Controls: each prints MARK on stderr and does its job.
script("ctl-editor", 'echo MARK >&2; [ -n "$1" ] && echo "edited" > "$1"; exit 0\n')
script("ctl-seq-editor", 'echo MARK >&2; exit 0\n')
script("ctl-pager", 'echo MARK >&2; cat\n')
script("ctl-helper", 'echo MARK >&2; exit 0\n')
script("git-credential-ctlname", 'echo MARK >&2; exit 0\n')
script("ctl-gpg", 'cat >/dev/null; echo MARK >&2; echo "[GNUPG:] SIG_CREATED D 1 8 00 0 0" >&2; '
       'printf -- "-----BEGIN PGP SIGNATURE-----\\n\\nx\\n-----END PGP SIGNATURE-----\\n"\n')
script("ctl-textconv", 'echo MARK >&2; cat "$1"\n')
script("ctl-filter", 'echo MARK >&2; cat\n')
script("ctl-external", 'echo MARK >&2; exit 0\n')
def git(args, cwd, extra=(), tty=False):
    cmd = [GIT, *extra, *args]
    if not tty:
        p = subprocess.run(cmd, cwd=cwd, env=env, capture_output=True,
                           stdin=subprocess.DEVNULL, timeout=60)
        return p.returncode, p.stdout, p.stderr
    # stdout and stderr on a terminal: what a person sees, together.
    pid, fd = pty.fork()
    if pid == 0:
        os.chdir(cwd)
        os.execvpe(cmd[0], cmd, env)
    out = b""
    while True:
        try:
            chunk = os.read(fd, 4096)
        except OSError:
            break
        if not chunk:
            break
        out += chunk
    _, status = os.waitpid(pid, 0)
    return os.waitstatus_to_exitcode(status), b"", out
def repo():
    r = tempfile.mkdtemp(dir=W)
    git(["init", "-q", "-b", "main"], r)
    open(f"{r}/a.txt", "w").write("one\n")
    open(f"{r}/b.bin", "w").write("binary\n")
    git(["add", "."], r)
    git(["commit", "-q", "-m", "first"], r)
    open(f"{r}/a.txt", "w").write("two\n")
    open(f"{r}/b.bin", "w").write("changed\n")
    return r
MISSING = "no-such-command-xyz"
# key, git command, setup (attributes and extra config), control value,
# value pattern ({} is the command), runs on a terminal
CASES = [
    ("core.editor", ["commit", "-q", "-a"], "", "ctl-editor", "{}", False),
    ("sequence.editor", ["rebase", "-q", "-i", "HEAD~1"], "", "ctl-seq-editor", "{}", False),
    ("core.pager", ["log", "-1"], "", "ctl-pager", "{}", True),
    ("pager.log", ["log", "-1"], "", "ctl-pager", "{}", True),
    ("credential.helper", ["credential", "fill"], "", "ctlname", "{}", False),
    ("credential.helper", ["credential", "fill"], "", "ctl-helper", "/abs/{}", False),
    ("credential.helper", ["credential", "fill"], "", "ctl-helper", "!{}", False),
    ("gpg.program", ["commit", "-q", "-S", "--allow-empty", "-m", "s"], "", "ctl-gpg", "{}", False),
    ("diff.external", ["diff"], "", "ctl-external", "{}", False),
    ("diff.x.textconv", ["diff"], "*.bin diff=x\n", "ctl-textconv", "{}", False),
    ("filter.x.clean", ["add", "b.bin"], "*.bin filter=x\n", "ctl-filter", "{}", False),
    ("filter.x.clean", ["add", "b.bin"], "*.bin filter=x\n[required]", "ctl-filter", "{}", False),
    ("filter.x.smudge", ["checkout", "HEAD", "--", "b.bin"], "*.bin filter=x\n[required]", "ctl-filter", "{}", False),
    ("filter.lfs", ["add", "b.bin"], "*.bin filter=lfs\n", "", "", False),
    ("filter.lfs", ["checkout", "HEAD~0", "--", "b.bin"], "*.bin filter=lfs\n", "", "", False),
]
rows = []
for key, cmd, attrs, control, pattern, tty in CASES:
    r = repo()
    required = attrs.endswith("[required]")
    attrs = attrs.replace("[required]", "")
    if attrs:
        open(f"{r}/.gitattributes", "w").write(attrs)
    if key == "sequence.editor":
        git(["commit", "-q", "-am", "second"], r)
    extra = ["-c", "filter.x.required=true"] if required else []
    if key == "credential.helper":
        cmd = cmd  # input below
    def run(value):
        args = [*extra, "-c", f"{key}={value}"]
        if key == "filter.lfs":  # what `git lfs install` writes, git-lfs not on PATH
            args = [] if value is None else [
                "-c", f"filter.lfs.clean={value} clean -- %f",
                "-c", f"filter.lfs.smudge={value} smudge -- %f",
                "-c", f"filter.lfs.process={value} filter-process",
                "-c", "filter.lfs.required=true"]
        if value is not None and value.startswith("/abs/"):
            args = [*extra, "-c", f"{key}={BIN}/{value[5:]}"]
        if key == "credential.helper":
            p = subprocess.run([GIT, *args, "credential", "fill"], cwd=r, env=env,
                               capture_output=True, input=b"protocol=https\nhost=example.com\n\n",
                               timeout=60)
            return p.returncode, p.stdout, p.stderr
        if key == "sequence.editor":
            git(["rebase", "--abort"], r)
            return git(["rebase", "-q", "-i", "HEAD~1"], r, args, tty)
        return git(cmd, r, args, tty)
    if key == "filter.lfs":
        # No control: compare with no filter configured at all.
        ctl, ran = run(None), "-"
    else:
        if os.path.exists(RAN):
            os.remove(RAN)
        ctl = run(pattern.replace("{}", control))
        ran = "ran" if os.path.exists(RAN) else "not-run"
    def outcome(got):
        if got[0] != ctl[0]:
            return "dies"
        if tty and b"first" in ctl[2] and b"first" not in got[2]:
            return "loses-output"  # the log the control's pager showed is gone
        text = got[2].replace(b"MARK", b"")
        return "warns" if MISSING.encode() in text or b"not found" in text else "silent"
    plain = run(pattern.replace("{}", MISSING))
    with_arg = run(pattern.replace("{}", MISSING + " --wait"))
    first = next((l for l in plain[2].decode(errors="replace").splitlines()
                  if MISSING in l or "fatal" in l or "error" in l), "")
    label = " ".join(cmd) + (" (filter.x.required)" if required else "") + (" on a terminal" if tty else "")
    rows.append((key, label, ran, outcome(plain), outcome(with_arg), first.strip().replace(W, "$W")))
version = git(["--version"], W)[1].decode().strip()
with open(sys.argv[1], "w") as f:
    f.write(f"# {version}: key, what runs it, control (ran|not-run), missing command, "
            "missing command with an argument, first message\n")
    for row in rows:
        f.write("\t".join(row) + "\n")
for row in rows:
    print("\t".join(row), file=sys.stderr)
