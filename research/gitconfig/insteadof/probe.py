#!/usr/bin/env python3
"""How does git rewrite URLs with `url.<base>.insteadOf` and
`url.<base>.pushInsteadOf`, and which URLs does a remote end up with?

Random cases (a fixed seed): up to four rewrite rules over a small set of
bases and prefixes (the empty one too), and a remote `origin` with up to
two `url` and two `pushurl` lines (empty values too), written to a
repository's config. For each case record what git prints for

  git remote get-url --all origin          (the fetch URLs)
  git remote get-url --push --all origin   (the push URLs)
  git ls-remote --get-url URL              (a URL rewritten for fetching)

usage: probe.py OUT.tsv [N]   (GIT=... selects git; N cases, default 4000)
OUT.tsv, one case per line, every string in hex:
  rules      `i` (insteadOf) or `p` (pushInsteadOf), base, prefix: `k:base:prefix`, `;`-joined
  remote     `u` (url) or `p` (pushurl) and the value: `k:value`, `;`-joined
  url        the URL given to ls-remote --get-url
  then for each of the three commands: the exit status, `=`, the number of
  lines it printed, `=`, the lines (`,`-joined)"""
import os, random, subprocess, sys, tempfile

GIT = os.environ.get("GIT", "git")
BASES = ["X:", "Y/", "https://z/", "git@z:", "", "https://a/", "ssh://git@z/"]
PREFIXES = ["", "h", "https:", "https://", "https://a", "https://a/", "https://a/b",
            "git@a:", "git@a:b", "ssh://", "ssh://a/", "HTTPS://", "a/", "a", "X:",
            "https://a/b/c", "git@"]
URLS = ["https://a/b", "https://a/b/c", "git@a:b", "ssh://a/b", "a/b", "HTTPS://a/b",
        "https://a", "X:q", "git@z:r", ""]
ENV = {k: v for k, v in os.environ.items() if not k.startswith("GIT_") or k == "GIT_EXEC_PATH"}
ENV.update(GIT_CONFIG_NOSYSTEM="1", GIT_TERMINAL_PROMPT="0")

def hx(s):
    return s.encode().hex()

def quote(v):
    return '"' + v.replace("\\", "\\\\").replace('"', '\\"') + '"'

def case(rng):
    rules = [(rng.choice("iiip"), rng.choice(BASES), rng.choice(PREFIXES))
             for _ in range(rng.randint(0, 4))]
    remote = []
    for _ in range(rng.randint(0, 2)):
        remote.append(("u", rng.choice(URLS)))
    for _ in range(rng.choice([0, 0, 1, 2])):
        remote.append(("p", rng.choice(URLS)))
    rng.shuffle(remote)
    if not remote:
        remote = [("f", "+refs/heads/*:refs/remotes/origin/*")]  # configured, no URL
    url = rng.choice(URLS[:-1])
    return rules, remote, url

def config(rules, remote):
    out = []
    for k, base, prefix in rules:
        name = "insteadOf" if k == "i" else "pushInsteadOf"
        out.append(f"[url {quote(base)}]\n\t{name} = {quote(prefix)}\n")
    out.append('[remote "origin"]\n')
    for k, v in remote:
        name = {"u": "url", "p": "pushurl", "f": "fetch"}[k]
        out.append(f"\t{name} = {quote(v)}\n")
    return "".join(out)

def run(args, cwd):
    p = subprocess.run([GIT, *args], cwd=cwd, env=ENV, capture_output=True, timeout=30)
    lines = p.stdout.decode().split("\n")[:-1]
    return f"{p.returncode}={len(lines)}=" + ",".join(hx(l) for l in lines)

if __name__ == "__main__":
    out = sys.argv[1]
    n = int(sys.argv[2]) if len(sys.argv) > 2 else 4000
    W = tempfile.mkdtemp()
    ENV["HOME"] = W
    subprocess.run([GIT, "init", "-q", "r"], cwd=W, env=ENV, check=True)
    repo = f"{W}/r"
    base = open(f"{repo}/.git/config").read()
    rng = random.Random(20261209)
    ver = subprocess.run([GIT, "--version"], capture_output=True, text=True).stdout.strip()
    with open(out, "w") as f:
        f.write(f"# {ver}: {n} cases; rules, remote, url, get-url --all, "
                "get-url --push --all, ls-remote --get-url\n")
        for _ in range(n):
            rules, remote, url = case(rng)
            open(f"{repo}/.git/config", "w").write(base + config(rules, remote))
            row = [";".join(f"{k}:{hx(b)}:{hx(p)}" for k, b, p in rules),
                   ";".join(f"{k}:{hx(v)}" for k, v in remote),
                   hx(url),
                   run(["remote", "get-url", "--all", "origin"], repo),
                   run(["remote", "get-url", "--push", "--all", "origin"], repo),
                   run(["ls-remote", "--get-url", url], repo)]
            f.write("\t".join(row) + "\n")
