#!/usr/bin/env python3
"""What does a newer git do instead, for the keys an older one crashes on?
For each key in OLD.tsv (probe.py's records for the older git) that NEW.tsv
(the newer git's) does not list, run the commands that crashed, under the
newer git, in a fresh copy of probe.py's fixture with the key set with no
value, and compare with the same commands without it.

usage: fixed.py OUT.tsv OLD.tsv NEW.tsv   (GIT=... selects the newer git)
OUT.tsv: key, `dies: MESSAGE` (a command's exit status differs), `warns:
MESSAGE` (a new warning) or `ignores`"""
import os, shutil, subprocess, sys, tempfile
import probe

out, old, new = sys.argv[1:4]

def read(path):
    keys = {}
    for line in open(path, encoding="utf-8"):
        if not line.startswith("#"):
            key, cmd = line.split("\t")[:2]
            keys.setdefault(key, []).append(cmd)
    return keys

def run(key, names):
    d = tempfile.mkdtemp(dir=probe.BASE)
    W = f"{d}/w"
    shutil.copytree(f"{probe.BASE}/fixture", W, symlinks=True)
    if key:
        open(f"{W}/home/.gitconfig", "w").write(probe.header(key))
    env = dict(probe.ENV, HOME=f"{W}/home")
    res = {}
    for name, args, cwd, stdin in probe.COMMANDS:
        if name in names:
            p = subprocess.run([probe.GIT, *args], cwd=os.path.join(W, cwd), env=env,
                               input=stdin, capture_output=True, timeout=30)
            res[name] = (p.returncode, p.stderr)
    shutil.rmtree(d, ignore_errors=True)
    return res

a, b = read(old), read(new)
probe.setup()
with open(out, "w") as f:
    ver = subprocess.run([probe.GIT, "--version"], capture_output=True, text=True).stdout.strip()
    f.write(f"# {ver}: key, what it does with no value where {old} crashed\n")
    for key in sorted(set(a) - set(b)):
        base, got = run("", a[key]), run(key, a[key])
        what = "ignores"
        for name in a[key]:
            rc, err = got[name]
            lines = [l for l in err.decode("utf-8", "replace").splitlines()
                     if l.startswith(("fatal:", "error:", "warning:"))]
            msg = next((l for l in lines if not l.startswith("warning:")), lines[0] if lines else "")
            if rc != base[name][0]:
                what = f"dies: {msg}"
                break
            if any(l.startswith("warning:") and l.encode() not in base[name][1] for l in lines):
                what = f"warns: {msg}"
        f.write(f"{key}\t{what}\n")
        print(key, what, flush=True)
shutil.rmtree(probe.BASE, ignore_errors=True)
