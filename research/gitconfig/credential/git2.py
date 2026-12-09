#!/usr/bin/env python3
"""Replay the credential cases of a git record through git2-rs, as cargo
asks it for a password: `git2::Cred::credential_helper(config, url,
user name in the URL)`, which runs the helpers `git2::CredentialHelper`
finds (cargo's git fetches use it unless net.git-fetch-with-cli is set).

usage: git2.py RECORD.tsv OUT.tsv HARNESS
  RECORD.tsv  a probe.py record (its entries and URLs are replayed), then
              EXTRA below: IP hosts, repeated keys, path and port forms
  HARNESS     the program built from git2-harness.rs.txt: HARNESS CONFIG URL
OUT.tsv, one case per line, as probe.py's record: entries, url, `0` (the
harness ran) or `1`, the helper calls (same format), and the harness's
output lines (the user name CredentialHelper read from the config, and
whether a credential came back)."""
import os, subprocess, sys, tempfile

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from probe import config, hx  # noqa: E402

H, U = "helper", "useHttpPath"
EXTRA = [
    ([("https://192.168.0.1", H, "h0"), (None, H, "h1")], "https://192.168.0.1/repo"),
    ([("https://127.1", H, "h0"), (None, H, "h1")], "https://127.1/repo"),
    ([("https://[::1]", H, "h0"), (None, H, "h1")], "https://[::1]/repo"),
    ([("https://example.com", H, "h0"), ("https://example.com", H, "h1")], "https://example.com/r"),
    ([("https://example.com", H, "h0"), ("https://example.com", H, None)], "https://example.com/r"),
    ([("https://example.com", H, "h0"), ("https://example.com", H, "")], "https://example.com/r"),
    ([(None, H, "h0"), ("https://example.com", H, "h1"), ("https://example.com/r", H, "h2")],
     "https://example.com"),
    ([("https://example.com", H, "h0"), ("https://example.com/r", H, "h1")], "https://example.com/r"),
    ([("https://user@example.com/r", H, "h0"), ("https://example.com", H, "h1")],
     "https://user@example.com/r"),
    ([("HTTPS://Example.COM:443/r", H, "h0"), ("https://example.com", H, "h1"), (None, U, "true")],
     "HTTPS://Example.COM:443/a b/../c/./d?x#y"),
    ([(None, H, "h0"), (None, U, "true")], "https://example.com/a%2fb/"),
    ([(None, H, "h0"), (None, U, "true")], "https://example.com"),
    ([(None, H, "h0"), (None, U, "true")], "https://example.com/x/%2e%2e/y/."),
    ([(None, H, "h0"), (None, U, None)], "https://example.com/r"),
    ([(None, H, "h0"), ("https://example.com/r", U, "maybe"), ("https://example.com", U, "on")],
     "https://example.com/r"),
    ([(None, H, "h0"), (None, U, "2")], "https://example.com/r"),
    ([(None, H, "h0"), (None, U, "OFF"), ("https://example.com", U, "yes")], "https://example.com/r"),
    ([("https://example.com", H, "h0")], "https://example.com:08443/r"),
    ([("http://example.com", H, "h0")], "http://example.com:80/r"),
    ([("https://exa_mple.com", H, "h0")], "https://exa_mple.com/r"),
    ([("https://example.com", H, "h0"), (None, "username", "alice")], "https://example.com/r"),
    ([("https://example.com", H, "h0"), ("https://example.com", "username", "alice")],
     "https://bob@example.com/r"),
]

def unhex(h):
    return bytes.fromhex(h).decode()

if __name__ == "__main__":
    record, out, harness = sys.argv[1:4]
    W = tempfile.mkdtemp()
    env = {k: v for k, v in os.environ.items() if not k.startswith("GIT_")}
    env.update(HOME=W, XDG_CONFIG_HOME=W, CRED_LOG=f"{W}/log")
    with open(f"{W}/h.sh", "w") as f:
        f.write('#!/bin/sh\nline="$1"\nwhile IFS= read -r l; do case "$l" in '
                'protocol=*|host=*|path=*|username=*) line="$line\t$l";; esac; done\n'
                'printf "%s\\n" "$line" >>"$CRED_LOG"\n')
    os.chmod(f"{W}/h.sh", 0o755)
    rows = [l.rstrip("\n").split("\t") for l in open(record) if not l.startswith("#")]
    for entries, url in EXTRA:
        rows.append([";".join(f"{'-' if p is None else hx(p)}:{hx(n)}:{'-' if v is None else hx(v)}"
                              for p, n, v in entries), hx(url)])
    with open(out, "w") as f:
        f.write(f"# git2 0.21.0 (libgit2 1.9.x) via git2::Cred::credential_helper: "
                f"{len(rows) - len(EXTRA)} cases of {os.path.basename(record)} and "
                f"{len(EXTRA)} more; entries, url, status, "
                "calls, output\n")
        for r in rows:
            entries = []
            for e in r[0].split(";"):
                p, n, v = e.split(":")
                entries.append((None if p == "-" else unhex(p), unhex(n),
                                None if v == "-" else unhex(v)))
            url = unhex(r[1])
            open(f"{W}/config", "w").write(config(entries, f"{W}/h.sh"))
            open(f"{W}/log", "w").close()
            p = subprocess.run([harness, f"{W}/config", url], env=env, capture_output=True,
                               timeout=30)
            calls = ["+".join(hx(x) for x in line.split("\t"))
                     for line in open(f"{W}/log").read().split("\n")[:-1]]
            lines = p.stdout.decode().split("\n")[:-1]
            f.write("\t".join([r[0], r[1], "0" if p.returncode == 0 else "1",
                               ",".join(calls), ",".join(hx(l) for l in lines)]) + "\n")
