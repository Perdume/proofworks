#!/usr/bin/env python3
"""Which credential helpers does git run for a URL, and what does it tell
them?

git reads `credential.*` and `credential.<url>.*` (helper, username,
useHttpPath) for the URL it needs a password for. Every entry whose URL
matches applies, in config order (not just the best match, as for
`http.<url>.*`): helpers add up, an empty helper clears the list, the last
username wins unless the URL names one. A `<url>` git cannot normalize is
read as a partial URL (`example.com`, `https://`, `user@host`) and compared
field by field instead.

Cases (a fixed seed): first every single pattern against every URL, then
random configs of up to six entries. Each case writes the config as the
global config and runs

  printf 'url=URL\\n\\n' | git credential fill

with helpers that log their name and the protocol/host/path/username lines
git sends them, and terminal prompts off (so git ends by failing to prompt).

usage: probe.py OUT.tsv [N]   (GIT=... selects git; N random cases, default 3000)
OUT.tsv, one case per line, every string in hex:
  entries   pattern (`-` for none, else hex), name, value (`-` for no value):
            `pattern:name:value`, `;`-joined; a helper value `hK` is helper K
  url       the URL given to git credential fill
  status    git's exit status
  calls     one per helper run: name then its input lines, `,`-joined
            (`name+line+line`, each part hex)
  stderr    git's stderr lines (the temporary directory as `W`), `,`-joined"""
import os, random, subprocess, sys, tempfile

GIT = os.environ.get("GIT", "git")
PATTERNS = [None, "https://example.com", "https://example.com/", "https://example.com/repo",
            "https://example.com/repo/", "https://example.com/rep", "https://example.com/repo.git",
            "https://example.com/Repo", "https://example.com/other", "https://*.example.com",
            "https://*.com", "https://user@example.com", "https://other@example.com",
            "http://example.com", "https://example.com:8443", "https://example.com:443",
            "https://EXAMPLE.COM", "HTTPS://example.com", "https://example.org",
            "https://sub.example.com", "https://exa%6Dple.com", "https://example.com/re%70o",
            "https://user:pw@example.com", "ftp://example.com", "https://example.com/repo/sub",
            "example.com", "EXAMPLE.COM", "example.com:8443", "https://", "http://", "ftp://",
            "user@example.com", "other@example.com", "/repo", "repo", "example.com/repo",
            "example.com/repo/", "*.example.com", "https:", "", "sub.example.com",
            "https://example.com?x", "//example.com", "https://user@", "user@", "@example.com",
            "https://example.com/repo?x", "example.com/Repo", "https://example.com:8443/repo"]
URLS = ["https://example.com/repo", "https://example.com/repo.git", "https://example.com/",
        "https://example.com", "https://user@example.com/repo", "https://other@example.com/repo",
        "https://sub.example.com/repo", "https://a.b.example.com/repo", "http://example.com/repo",
        "https://example.com:8443/repo", "https://example.com:443/repo",
        "https://EXAMPLE.COM/repo", "https://example.com/Repo", "https://example.com/repo/sub",
        "https://example.org/repo", "https://example.com/re%70o", "https://us%65r@example.com/repo",
        "ftp://example.com/repo", "https://example.com/repo/", "https://example.com//repo",
        "https://user:pw@example.com/repo", "https://example.com/a%20b",
        "https://example.com?q=1", "https://example.com/repo#f"]
NAMES = ["helper"] * 6 + ["username", "username", "usehttppath", "useHttpPath", "other"]
USERS = ["user", "other", "alice", ""]
BOOLS = ["true", "false", "1", "0", "yes", "", "maybe"]
ENV = {k: v for k, v in os.environ.items()
       if not k.startswith("GIT_") and "ASKPASS" not in k}
ENV.update(GIT_CONFIG_NOSYSTEM="1", GIT_TERMINAL_PROMPT="0")
if "GIT_EXEC_PATH" in os.environ:
    ENV["GIT_EXEC_PATH"] = os.environ["GIT_EXEC_PATH"]

def hx(s):
    return s.encode().hex()

def quote(v):
    return '"' + v.replace("\\", "\\\\").replace('"', '\\"') + '"'

def value(rng, name, k):
    if rng.random() < 0.03:
        return None
    if name == "helper":
        return "" if rng.random() < 0.15 else f"h{k}"
    if name == "username":
        return rng.choice(USERS)
    if name.lower() == "usehttppath":
        return rng.choice(BOOLS[:-1]) if rng.random() < 0.95 else "maybe"
    return "x"

def config(entries, script):
    out = []
    for pat, name, val in entries:
        out.append("[credential]\n" if pat is None else f"[credential {quote(pat)}]\n")
        if val is None:
            out.append(f"\t{name}\n")
        else:
            if name == "helper" and val:
                val = f"!{script} {val}"
            out.append(f"\t{name} = {quote(val)}\n")
    return "".join(out)

def run(entries, url, W):
    open(f"{W}/global", "w").write(config(entries, f"{W}/h.sh"))
    open(f"{W}/log", "w").close()
    p = subprocess.run([GIT, "credential", "fill"], cwd=W, env=ENV, capture_output=True,
                       input=f"url={url}\n\n".encode(), timeout=30)
    calls = []
    for line in open(f"{W}/log").read().split("\n")[:-1]:
        calls.append("+".join(hx(x) for x in line.split("\t")))
    err = p.stderr.decode().replace(W, "W").split("\n")[:-1]
    row = [";".join(f"{'-' if pt is None else hx(pt)}:{hx(n)}:{'-' if v is None else hx(v)}"
                    for pt, n, v in entries),
           hx(url), str(p.returncode), ",".join(calls), ",".join(hx(l) for l in err)]
    return "\t".join(row) + "\n"

if __name__ == "__main__":
    out = sys.argv[1]
    n = int(sys.argv[2]) if len(sys.argv) > 2 else 3000
    W = tempfile.mkdtemp()
    ENV.update(HOME=W, XDG_CONFIG_HOME=W, GIT_CONFIG_GLOBAL=f"{W}/global",
               GIT_CEILING_DIRECTORIES=os.path.dirname(W), CRED_LOG=f"{W}/log")
    with open(f"{W}/h.sh", "w") as f:
        f.write('#!/bin/sh\nline="$1"\nwhile IFS= read -r l; do case "$l" in '
                'protocol=*|host=*|path=*|username=*) line="$line\t$l";; esac; done\n'
                'printf "%s\\n" "$line" >>"$CRED_LOG"\n')
    os.chmod(f"{W}/h.sh", 0o755)
    rng = random.Random(20261210)
    ver = subprocess.run([GIT, "--version"], capture_output=True, text=True, env=ENV).stdout.strip()
    with open(out, "w") as f:
        f.write(f"# {ver}: {len(PATTERNS) * len(URLS)} single-pattern cases, {n} random; "
                "entries, url, status, calls, stderr\n")
        for pat in PATTERNS:
            for url in URLS:
                f.write(run([(pat, "helper", "h0")], url, W))
        for _ in range(n):
            entries = []
            for k in range(rng.randint(1, 6)):
                name = rng.choice(NAMES)
                entries.append((rng.choice(PATTERNS), name, value(rng, name, k)))
            f.write(run(entries, rng.choice(URLS), W))
