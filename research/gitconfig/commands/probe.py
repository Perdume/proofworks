#!/usr/bin/env python3
"""What does git do when a setting names a command that is not installed?
For each case below, run the git command that uses the setting three ways
in a throwaway repository: with a control that exists (a script that prints
a marker, proof that git runs it), with a command that does not exist, and
with the same missing command followed by an argument (`cmd --wait`, which
git hands to the shell). The outcome is `dies` (the exit status differs
from the control's), `loses-output` (on a terminal: the same status, and
what the control showed is gone), `warns` (same status, git or the shell
reports the missing command on stderr) or `silent`; `conflicts` for a
merge that stops with a conflict instead.

Then run the control twice more: with an argument after it (it runs
unless git takes the whole value for one program) and as ~/bin/<control>
(it runs where the shell or git expands ~). Every run gets a fresh
repository.

Pager cases run under a pseudo-terminal (git starts a pager only for a
terminal).

usage: probe.py OUT.tsv   (GIT=... selects git; for a build tree, also
GIT_EXEC_PATH=<tree> after `make git-daemon git-difftool--helper
git-mergetool git-mergetool--lib git-sh-setup git-sh-i18n
git-sh-i18n--envsubst`)
OUT.tsv: key, what runs it, control (ran|not-run), missing command,
missing command with an argument, git's first message, control with an
argument (ran|not-run|-), control as ~/bin/<control> (ran|not-run|-)"""
import os, pty, re, subprocess, sys, tempfile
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
# Configuration from the environment (GIT_CONFIG_COUNT/KEY_n/VALUE_n,
# GIT_CONFIG_PARAMETERS) would reach every git run.
for k in [k for k in env if k.startswith("GIT_CONFIG_") and k != "GIT_CONFIG_NOSYSTEM"]:
    env.pop(k)
env.pop("GIT_SSH_COMMAND", None)
env.pop("GIT_SSH", None)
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
# ssh: answer OpenSSH's -G probe, then run the remote command locally.
script("ctl-ssh", '[ "$1" = -G ] && exit 0; echo MARK >&2; for a; do last="$a"; done; '
       'exec sh -c "$last"\n')
# ssh-keygen -Y sign ... FILE: the signature goes to FILE.sig.
script("ctl-ssh-keygen", 'echo MARK >&2; for a; do last="$a"; done; '
       'printf -- "-----BEGIN SSH SIGNATURE-----\\nx\\n-----END SSH SIGNATURE-----\\n" '
       '> "$last.sig"\n')
script("ctl-askpass", 'echo MARK >&2; echo answer\n')
script("ctl-merge", 'echo MARK >&2; cp "$2" "$1"; exit 0\n')
script("ctl-fsmonitor", 'echo MARK >&2; printf "/\\0"; exit 0\n')
script("ctl-keycmd", 'echo MARK >&2; echo "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIx"\n')
# git://: the proxy gets host and port, and speaks to git on stdin and stdout.
script("ctl-proxy", 'echo MARK >&2; exec git daemon --inetd --export-all --base-path=/\n')
script("ctl-tool", 'echo MARK >&2; exit 0\n')
# mergetool asks "Was the merge successful?" unless MERGED is newer than
# its backup, by the shell's `test -nt` (whole seconds in dash).
script("ctl-mtool", 'echo MARK >&2; sleep 1; echo resolved > "$1"\n')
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
    ("core.sshCommand", ["ls-remote", "ssh://localhost{repo}"], "", "ctl-ssh", "{}", False),
    ("gpg.ssh.program", ["commit", "-q", "-S", "--allow-empty", "-m", "s"], "", "ctl-ssh-keygen",
     "{}", False),
    ("gpg.x509.program", ["commit", "-q", "-S", "--allow-empty", "-m", "s"], "", "ctl-gpg", "{}",
     False),
    ("core.askPass", ["credential", "fill"], "", "ctl-askpass", "{}", False),
    ("diff.x.command", ["diff"], "*.bin diff=x\n", "ctl-external", "{}", False),
    ("merge.x.driver", ["merge", "-q", "other"], "*.bin merge=x\n", "ctl-merge", "{} %A %B", False),
    ("core.fsmonitor", ["status", "--porcelain"], "", "ctl-fsmonitor", "{}", False),
    ("gpg.openpgp.program", ["commit", "-q", "-S", "--allow-empty", "-m", "s"], "", "ctl-gpg",
     "{}", False),
    ("gpg.ssh.defaultKeyCommand", ["commit", "-q", "-S", "--allow-empty", "-m", "s"], "",
     "ctl-keycmd", "{}", False),
    ("core.gitProxy", ["ls-remote", "git://localhost{repo}"], "", "ctl-proxy", "{}", False),
    ("difftool.x.cmd", ["difftool", "-y", "-t", "x"], "", "ctl-tool", "{} $LOCAL $REMOTE", False),
    ("mergetool.x.cmd", ["mergetool", "-y", "-t", "x"], "", "ctl-mtool", "{} $MERGED", False),
    ("filter.lfs", ["add", "b.bin"], "*.bin filter=lfs\n", "", "", False),
    ("filter.lfs", ["checkout", "HEAD~0", "--", "b.bin"], "*.bin filter=lfs\n", "", "", False),
]
rows = []
EXEC_PATH = git(["--exec-path"], W)[1].decode().strip()
for key, cmd, attrs, control, pattern, tty in CASES:
    required = attrs.endswith("[required]")
    attrs = attrs.replace("[required]", "")
    def setup():
        # A fresh repository for every run: a run that works (the control's
        # commit, merge or checkout) changes what the next one would see.
        r = repo()
        if attrs:
            open(f"{r}/.gitattributes", "w").write(attrs)
        if key == "sequence.editor":
            git(["commit", "-q", "-am", "second"], r)
        if key in ("merge.x.driver", "mergetool.x.cmd"):
            if attrs:
                git(["add", ".gitattributes"], r)
            git(["commit", "-q", "-m", "attributes"], r)
            git(["checkout", "-q", "-b", "other", "HEAD"], r)
            git(["commit", "-q", "-am", "other"], r)
            git(["checkout", "-q", "main"], r)
            open(f"{r}/b.bin", "w").write("main side\n")
            git(["commit", "-q", "-am", "main"], r)
        if key == "mergetool.x.cmd":
            git(["merge", "-q", "other"], r)  # a conflict for the tool
        return r
    label_cmd = cmd
    extra = ["-c", "filter.x.required=true"] if required else []
    if key == "gpg.ssh.program":
        open(f"{W}/key", "w").write("not a key\n")
        extra = ["-c", "gpg.format=ssh", "-c", f"user.signingKey={W}/key"]
    if key == "gpg.x509.program":
        extra = ["-c", "gpg.format=x509"]
    if key == "gpg.ssh.defaultKeyCommand":
        extra = ["-c", "gpg.format=ssh", "-c", "gpg.ssh.program=ctl-ssh-keygen"]
    if key == "mergetool.x.cmd":
        extra = ["-c", "mergetool.keepBackup=false"]
    def run(value):
        r = setup()
        args = [*extra, "-c", f"{key}={value}"]
        if key == "filter.lfs":  # what `git lfs install` writes, git-lfs not on PATH
            args = [] if value is None else [
                "-c", f"filter.lfs.clean={value} clean -- %f",
                "-c", f"filter.lfs.smudge={value} smudge -- %f",
                "-c", f"filter.lfs.process={value} filter-process",
                "-c", "filter.lfs.required=true"]
        if value is not None and value.startswith("/abs/"):
            args = [*extra, "-c", f"{key}={BIN}/{value[5:]}"]
        if key in ("credential.helper", "core.askPass"):
            # askPass: in a session with no terminal to fall back to.
            p = subprocess.run([GIT, *args, "credential", "fill"], cwd=r, env=env,
                               capture_output=True, input=b"protocol=https\nhost=example.com\n\n",
                               timeout=60, start_new_session=True)
            return p.returncode, p.stdout, p.stderr
        return git([c.replace("{repo}", r) for c in cmd], r, args, tty)
    if key == "filter.lfs":
        # No control: compare with no filter configured at all.
        ctl, ran = run(None), "-"
    else:
        if os.path.exists(RAN):
            os.remove(RAN)
        ctl = run(pattern.replace("{}", control))
        ran = "ran" if os.path.exists(RAN) else "not-run"
    # How git starts the value: does the control still run with an argument
    # after it (a shell or git's own word splitting) and as ~/bin/control
    # (the shell's or git's own ~ expansion)?
    def runs(value):
        if os.path.exists(RAN):
            os.remove(RAN)
        run(value)
        return "ran" if os.path.exists(RAN) else "not-run"
    if key == "filter.lfs" or not pattern.startswith(("{}", "!{}")):
        with_arg_ctl = tilde_ctl = "-"
    else:
        with_arg_ctl = runs(pattern.replace("{}", control + " --x"))
        tilde_ctl = runs(pattern.replace("{}", "~/bin/" + control))
    def outcome(got):
        if got[0] != ctl[0]:
            # A merge that stops with a conflict instead of merging.
            return "conflicts" if b"CONFLICT" in got[1] + got[2] else "dies"
        if tty and b"first" in ctl[2] and b"first" not in got[2]:
            return "loses-output"  # the log the control's pager showed is gone
        text = got[2].replace(b"MARK", b"")
        return "warns" if MISSING.encode() in text or b"not found" in text else "silent"
    plain = run(pattern.replace("{}", MISSING))
    with_arg = run(pattern.replace("{}", MISSING + " --wait"))
    first = next((l for l in plain[2].decode(errors="replace").splitlines()
                  if MISSING in l or "fatal" in l or "error" in l), "")
    label = " ".join(label_cmd).replace("{repo}", "/REPO") + (" (filter.x.required)" if required else "") + (" on a terminal" if tty else "")
    first = first.strip().replace(W, "$W").replace(EXEC_PATH, "$EXEC_PATH")
    first = re.sub(r"\.merge_file_\w+", ".merge_file_X", first)
    rows.append((key, label, ran, outcome(plain), outcome(with_arg), first, with_arg_ctl,
                 tilde_ctl))
version = git(["--version"], W)[1].decode().strip()
with open(sys.argv[1], "w") as f:
    f.write(f"# {version}: key, what runs it, control (ran|not-run), missing command, "
            "missing command with an argument, first message, control with an argument "
            "(ran|not-run), control as ~/bin/control\n")
    for row in rows:
        f.write("\t".join(row) + "\n")
for row in rows:
    print("\t".join(row), file=sys.stderr)
