#!/usr/bin/env python3
"""Which settings make git die when they have no `=`?

probe.py records the keys git crashes on with no value. Most of the others
are booleans (no value is true) or are ignored; the rest make git stop with
an error, usually "missing value for 'KEY'" (`config_error_nonbool`). For
every key in ../keys, run probe.py's 52 commands in a fresh copy of its
fixture with the key written with no value to the global config, and
record each command whose exit status differs from the same command
without the key, unless git or a child died of a signal (probe.py's
records). The message is git's first `fatal:` or `error:` line.

usage: dies.py OUT.tsv KEYS.txt...   (GIT=... selects git, JOBS=n)
OUT.tsv: key as written, command, exit status, git's message"""
import multiprocessing, os, re, shutil, subprocess, sys, tempfile
import probe

def outcome(key):
    d = tempfile.mkdtemp(dir=probe.BASE)
    W = f"{d}/w"
    shutil.copytree(f"{probe.BASE}/fixture", W, symlinks=True)
    if key:
        open(f"{W}/home/.gitconfig", "w").write(probe.header(key))
    env = dict(probe.ENV, HOME=f"{W}/home")
    res = {}
    for name, args, cwd, stdin in probe.COMMANDS:
        try:
            p = subprocess.run([probe.GIT, *args], cwd=os.path.join(W, cwd), env=env,
                               input=stdin, capture_output=True, timeout=30)
        except subprocess.TimeoutExpired:
            res[name] = ("timeout", "")
            continue
        err = p.stderr.decode("utf-8", "replace")
        signal = p.returncode < 0 or re.search(r"died of signal \d+", err)
        msg = next((l for l in err.splitlines() if l.startswith(("fatal:", "error:"))), "")
        res[name] = ("signal" if signal else str(p.returncode), msg[:200])
    shutil.rmtree(d, ignore_errors=True)
    return key, res

if __name__ == "__main__":
    out, files = sys.argv[1], sys.argv[2:]
    probe.setup()
    _, base = outcome("")
    ks = probe.keys(files)
    ver = subprocess.run([probe.GIT, "--version"], capture_output=True, text=True).stdout.strip()
    with multiprocessing.Pool(probe.JOBS) as pool, open(out, "w") as f:
        f.write(f"# {ver}: {len(ks)} keys x {len(probe.COMMANDS)} commands; key with no value, "
                "command, exit status, git's message\n")
        for key, res in pool.imap(outcome, ks, chunksize=4):
            for name, (rc, msg) in res.items():
                if rc != base[name][0] and rc != "signal":
                    f.write(f"{key}\t{name}\t{rc}\t{msg}\n")
            f.flush()
    shutil.rmtree(probe.BASE, ignore_errors=True)
