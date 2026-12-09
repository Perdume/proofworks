#!/usr/bin/env python3
"""What does `commit.gpgSign = true` do with each signing setup?

For each case below, set up a throwaway repository, apply the case's
configuration with -c, and run `git commit --allow-empty -m s` (or the
case's command) with PATH limited to the programs the case says are
installed. gpg is the real GnuPG with a fresh key for the committer
(a <a@a>) in a temporary GNUPGHOME; ssh-keygen is a stand-in that logs
its arguments and writes FILE.sig the way `ssh-keygen -Y sign` does (no
OpenSSH here), so the ssh cases show what git does, not what ssh-keygen
would.

usage: probe.py OUT.tsv   (GIT=... selects git)
OUT.tsv: case, configuration (env: for an environment variable), installed
programs, command, exit status, git's first error line, the arguments
ssh-keygen got (- when not run), the object a tag command made (tag for
an annotated tag, commit for a lightweight one)"""
import os, shutil, subprocess, sys, tempfile
GIT = shutil.which(os.environ.get("GIT", "git"))
W = tempfile.mkdtemp()
os.makedirs(f"{W}/gnupg", mode=0o700)
env0 = {k: v for k, v in os.environ.items()
        if not k.startswith(("GIT_", "GNUPG", "SSH_"))}
if "GIT_EXEC_PATH" in os.environ:
    env0["GIT_EXEC_PATH"] = os.environ["GIT_EXEC_PATH"]
env0.update(GIT_CONFIG_NOSYSTEM="1", HOME=W, GNUPGHOME=f"{W}/gnupg", GIT_AUTHOR_NAME="a",
            GIT_AUTHOR_EMAIL="a@a", GIT_COMMITTER_NAME="a", GIT_COMMITTER_EMAIL="a@a",
            GIT_TERMINAL_PROMPT="0", LC_ALL="C")
subprocess.run(["gpg", "--batch", "--passphrase", "", "--quick-gen-key", "a <a@a>", "ed25519",
                "sign", "never"], env=env0, capture_output=True, check=True)
# Directories of programs: each case's PATH is made of some of these.
def bindir(name, programs):
    d = f"{W}/{name}"
    os.makedirs(d)
    for p, target in programs.items():
        if target.startswith("#!"):
            open(f"{d}/{p}", "w").write(target)
            os.chmod(f"{d}/{p}", 0o755)
        else:
            os.symlink(target, f"{d}/{p}")
    return d
KEYGEN_LOG = f"{W}/keygen.log"
GPG = bindir("gpg", {"gpg": shutil.which("gpg")})
GPGSM = bindir("gpgsm", {"gpgsm": shutil.which("gpgsm")})
KEYGEN = bindir("ssh-keygen", {"ssh-keygen": f"""#!/bin/sh
echo "$*" > {KEYGEN_LOG}
for a; do last="$a"; done
printf -- "-----BEGIN SSH SIGNATURE-----\\nx\\n-----END SSH SIGNATURE-----\\n" > "$last.sig"
"""})
# Programs the git commands and scripts themselves need.
BASE = bindir("base", {p: shutil.which(p) for p in ("sh", "cat", "printf", "echo")})
os.makedirs(f"{W}/.ssh")
open(f"{W}/.ssh/id.pub", "w").write("ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIx a@a\n")
LITERAL = "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIx"
COMMIT = ["commit", "-q", "--allow-empty", "-m", "s"]
# An editor that writes a tag message.
EDITOR = f"{W}/editor"
open(EDITOR, "w").write("#!/bin/sh\necho message > \"$1\"\n")
os.chmod(EDITOR, 0o755)
SIGN = ["commit.gpgSign=true"]
# name, configuration, installed, command
CASES = [
    ("openpgp", SIGN, "gpg", COMMIT),
    ("openpgp-no-gpg", SIGN, "", COMMIT),
    ("openpgp-unknown-key", SIGN + ["user.signingKey=0xDEADBEEFDEADBEEF"], "gpg", COMMIT),
    ("openpgp-email-key", SIGN + ["user.signingKey=a@a"], "gpg", COMMIT),
    ("openpgp-other-committer", SIGN + ["env:GIT_COMMITTER_EMAIL=b@b"], "gpg", COMMIT),
    ("gpg.program-then-openpgp", SIGN + ["gpg.program=no-such-gpg", "gpg.openpgp.program=gpg"],
     "gpg", COMMIT),
    ("openpgp-then-gpg.program", SIGN + ["gpg.openpgp.program=gpg", "gpg.program=no-such-gpg"],
     "gpg", COMMIT),
    ("ssh-no-key", SIGN + ["gpg.format=ssh"], "ssh-keygen", COMMIT),
    ("ssh-literal", SIGN + ["gpg.format=ssh", f"user.signingKey={LITERAL}"], "ssh-keygen",
     COMMIT),
    ("ssh-key-prefix", SIGN + ["gpg.format=ssh", f"user.signingKey=key::{LITERAL}"],
     "ssh-keygen", COMMIT),
    ("ssh-file", SIGN + ["gpg.format=ssh", "user.signingKey=~/.ssh/id.pub"], "ssh-keygen",
     COMMIT),
    ("ssh-no-keygen", SIGN + ["gpg.format=ssh", f"user.signingKey={LITERAL}"], "", COMMIT),
    ("ssh-default-key-command", SIGN + ["gpg.format=ssh",
     f"gpg.ssh.defaultKeyCommand=echo {LITERAL}"], "ssh-keygen", COMMIT),
    ("x509-no-gpgsm", SIGN + ["gpg.format=x509"], "", COMMIT),
    ("x509-no-certificate", SIGN + ["gpg.format=x509"], "gpgsm", COMMIT),
    ("format-upper-case", SIGN + ["gpg.format=SSH"], "gpg ssh-keygen", COMMIT),
    ("format-typo-sign", SIGN + ["gpg.format=shh"], "gpg", COMMIT),
    ("format-typo-commit", ["gpg.format=shh"], "gpg", COMMIT),
    ("format-typo-status", ["gpg.format=shh"], "gpg", ["status", "--short"]),
    ("format-typo-log", ["gpg.format=shh"], "gpg", ["log", "-1", "--format=%H"]),
    ("format-typo-show-signature", ["gpg.format=shh"], "gpg", ["log", "-1", "--show-signature"]),
    ("tag-gpgSign", ["tag.gpgSign=true"], "", ["tag", "-a", "v1", "-m", "m"]),
    ("tag-gpgSign-lightweight", ["tag.gpgSign=true", "env:GIT_EDITOR=" + EDITOR], "gpg",
     ["tag", "v2"]),
    ("tag-gpgSign-lightweight-no-gpg", ["tag.gpgSign=true", "env:GIT_EDITOR=" + EDITOR], "",
     ["tag", "v2"]),
    ("tag-lightweight", ["env:GIT_EDITOR=" + EDITOR], "gpg", ["tag", "v2"]),
    ("no-sign", ["commit.gpgSign=true"], "", ["commit", "-q", "--no-gpg-sign", "--allow-empty",
                                              "-m", "s"]),
]
DIRS = {"gpg": GPG, "gpgsm": GPGSM, "ssh-keygen": KEYGEN}
rows = []
for name, config, installed, cmd in CASES:
    r = tempfile.mkdtemp(dir=W)
    subprocess.run([GIT, "init", "-q", "-b", "main", r], env=env0, check=True)
    subprocess.run([GIT, "commit", "-q", "--allow-empty", "-m", "first"], cwd=r, env=env0,
                   check=True)
    env = dict(env0, PATH=":".join([BASE] + [DIRS[p] for p in installed.split()]))
    for c in config:
        if c.startswith("env:"):
            k, v = c[4:].split("=", 1)
            env[k] = v
    config_args = [c for c in config if not c.startswith("env:")]
    if os.path.exists(KEYGEN_LOG):
        os.remove(KEYGEN_LOG)
    args = [a for c in config_args for a in ("-c", c)]
    p = subprocess.run([GIT, *args, *cmd], cwd=r, env=env, capture_output=True,
                       stdin=subprocess.DEVNULL, timeout=60)
    err = p.stderr.decode(errors="replace").replace(W, "$W")
    first = next((l for l in err.splitlines()
                  if l.startswith(("fatal", "error", "warning"))), "")
    keygen = open(KEYGEN_LOG).read().strip().replace(W, "$W") if os.path.exists(KEYGEN_LOG) else "-"
    # The temporary file names git makes for the key and the payload.
    keygen = " ".join("$TMP" if "/.git_" in a or a.startswith("/tmp/") else a
                      for a in keygen.split())
    # What a tag command made: an annotated tag object or a lightweight tag.
    made = "-"
    if cmd[0] == "tag" and p.returncode == 0:
        made = subprocess.run([GIT, "cat-file", "-t", cmd[-1] if cmd[1] != "-a" else cmd[2]],
                              cwd=r, env=env0, capture_output=True).stdout.decode().strip()
    label = " ".join(c.replace(EDITOR, "$EDITOR") for c in config)
    rows.append((name, label, installed or "-", " ".join(cmd), str(p.returncode),
                 first, keygen, made))
version = subprocess.run([GIT, "--version"], capture_output=True, env=env0).stdout.decode().strip()
with open(sys.argv[1], "w") as f:
    f.write(f"# {version}: case, configuration, installed programs, command, exit status, "
            "first error line, ssh-keygen arguments, what a tag command made\n")
    for row in rows:
        f.write("\t".join(row) + "\n")
for row in rows:
    print("\t".join(row), file=sys.stderr)
