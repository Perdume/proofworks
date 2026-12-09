#!/usr/bin/env python3
"""Probe the values of every key battery.py saw a command die on.

For each such key, run up to two of the commands that died with
`-c KEY=VALUE` for: the candidate words (candidates.py: the key's
documentation and the string literals near it in the sources), git's
boolean words, no value, an empty value, numbers, shapes that open-ended
values take (`format:%h`, `-refname`, `2.weeks.ago`, one character, ...),
made-up words, and then each accepted word in upper case and capitalized,
two accepted words joined by `,` and by a space, and one accepted word
joined to a made-up one. A value is rejected when the exit status differs
from the command without -c and stderr names the key or the value.

usage: GIT_SRC=git-source-dir probe.py BATTERY.tsv CANDIDATES.tsv OUT.tsv
(GIT=... selects git). Unless an open-ended shape was accepted, the string
literals within 40 lines of each accepted word in the sources are probed
too (for a word found in more than 20 places, only in files that name the
key's section), until no new one is accepted.
Output: key, commands, value (hex; - for no value), 1 rejected / 0 not."""
import os, sys, shutil
from concurrent.futures import ThreadPoolExecutor
sys.argv, args = sys.argv[:1] + ["/dev/null", "/dev/null", "/dev/null"], sys.argv[1:]
exec(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), "battery.py")).read().split("typed = {")[0])
battery_tsv, cand_tsv, out_tsv = args
BOOL = ["true", "false", "yes", "no", "on", "off", "1", "0", "TRUE", "Off"]
SHAPES = ["", "42", "-1", "0660", "format:%h", "-refname", "version:refname",
          "2.weeks.ago", "1.day", "x", "#", "a@b", "a,b", "auto", "default", "none",
          "always", "never", "all"]
MADEUP = ["nonsense", "xyzzy", "blorp"]
PREF = ["status", "log", "branch", "tag", "diff", "show", "commit", "fetch", "push", "pull",
        "checkout", "format-patch", "fsck", "clean", "notes", "gc", "repack", "cherry-pick"]
OPEN = ["format:%h", "-refname", "version:refname", "2.weeks.ago", "1.day", "x", "#", "a@b"]
import re
SRC = os.environ.get("GIT_SRC")
csrc = []
if SRC:
    for root, _, files in os.walk(SRC):
        if "/t/" in root + "/" or "Documentation" in root or "contrib" in root:
            continue
        csrc += [open(os.path.join(root, f), errors="replace").read()
                 for f in files if f.endswith(".c")]
LIT = re.compile(r'"([A-Za-z0-9][A-Za-z0-9_.+-]{0,30})"')
lower = [t.lower() for t in csrc]
where = {}  # literal -> [(file index, offset)]
for fi, text in enumerate(csrc):
    for m in LIT.finditer(text):
        where.setdefault(m.group(1), []).append((fi, m.start()))
def near(word, key):
    """String literals within 40 lines of a literal "word" in the sources;
    for a word found in more than 20 places, only in the files that name
    the key's section (`"section.`)."""
    out = []
    spots = where.get(word, [])
    if len(spots) > 20:
        sec = '"' + key.split(".")[0].lower() + "."
        spots = [(fi, i) for fi, i in spots if sec in lower[fi]]
    for fi, i in spots:
        text = csrc[fi]
        a = i
        for _ in range(40):
            a = max(0, text.rfind("\n", 0, a))
        b = i
        for _ in range(40):
            nb = text.find("\n", b + 1)
            b = nb if nb >= 0 else len(text)
        out += LIT.findall(text[a:b])
    return out
cands = {}
for line in open(cand_tsv):
    k, _, w = line.rstrip("\n").partition("\t")
    cands[k] = w.split()
todo = []
for line in open(battery_tsv):
    if line.startswith("#"):
        continue
    key, died, _ = line.rstrip("\n").split("\t")
    if died:
        cmds = sorted(died.split(","), key=lambda c: PREF.index(c) if c in PREF else 99)[:2]
        todo.append((key, cmds))
import resource
def _limit():
    resource.setrlimit(resource.RLIMIT_AS, (1 << 30, 1 << 30))
def sh(args, cwd, check=False):
    try:
        return subprocess.run(args, cwd=cwd, env=env, capture_output=True, check=check,
                              stdin=subprocess.DEVNULL, timeout=20, preexec_fn=_limit)
    except subprocess.TimeoutExpired:
        return subprocess.CompletedProcess(args, -9, b"", b"timeout")
def full(c, W, bare):
    return next(x for x in CMDS if x.split()[0] == c).format(bare=bare, W=W).split()
def work(chunk):
    W, bare, r = setup()
    base = {}
    rows = []
    def rejected(key, value, cmds):
        for c in cmds:
            if c not in base:
                base[c] = sh([GIT, *full(c, W, bare)], r).returncode
                if c.startswith(MUTATES): restore(W, r)
            arg = key if value is None else f"{key}={value}"
            p = sh([GIT, "-c", arg, *full(c, W, bare)], r)
            err = p.stderr.decode(errors="replace").lower()
            bad = p.returncode != base[c] and (key.lower() in err or (value or "\0").lower() in err
                                                 or p.returncode < 0)
            if c.startswith(MUTATES) or p.returncode != base[c]:
                restore(W, r)
            if bad:
                return 1
        return 0
    for key, cmds in chunk:
        sys.stderr.write(f"{key} {cmds}\n")
        sys.stderr.flush()
        seen = {}
        def probe(v):
            if v not in seen:
                seen[v] = rejected(key, v, cmds)
            return seen[v]
        for v in [None] + BOOL + SHAPES + MADEUP + cands.get(key, []):
            probe(v)
        # Values that take open-ended forms are not word lists: stop here.
        if not any(seen.get(v) == 0 for v in OPEN):
            # Siblings: the literals near each accepted word in the sources
            # (the rest of its strcmp chain or table), until none is new.
            done = set()
            for _ in range(4):
                new = []
                boolean = all(seen.get(v) == 0 for v in BOOL)
                seeds = [v for v, b in seen.items() if b == 0 and v
                         and v not in OPEN + MADEUP + ["42", "-1", "0660", "a,b"]
                         and not (boolean and v in BOOL)]
                for v in seeds:
                    if v.lower() in done:
                        continue
                    done.add(v.lower())
                    new += [w for w in near(v, key) if w not in seen]
                if not new:
                    break
                for w in dict.fromkeys(new):
                    probe(w)
        ok = [v for v, b in seen.items() if b == 0 and v and v not in BOOL]
        for v in ok:
            probe(v.upper()); probe(v.capitalize())
        if len(ok) >= 2:
            probe(f"{ok[0]},{ok[1]}"); probe(f"{ok[0]} {ok[1]}"); probe(f"{ok[0]},nonsense")
        for v, b in seen.items():
            vv = "-" if v is None else (v.encode().hex() or '""')
            rows.append(f"{key}\t{','.join(cmds)}\t{vv}\t{b}")
    shutil.rmtree(W, ignore_errors=True)
    return rows
n = 4
chunks = [todo[i::n] for i in range(n)]
with ThreadPoolExecutor(n) as ex:
    results = list(ex.map(work, chunks))
with open(out_tsv, "w") as o:
    o.write(f"# {sh([GIT, '--version'], '/').stdout.decode().strip()}: key, commands, value "
            "(hex, - for none), 1 if git rejected it\n")
    for rs in results:
        o.write("\n".join(rs) + "\n")
print(len(todo), "keys", file=sys.stderr)
