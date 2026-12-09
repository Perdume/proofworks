#!/usr/bin/env python3
"""Turn the measurements into lint's key table and its test data.

usage: gen.py KEYS.tsv RUST_OUT VERSION=PROBED.tsv=TESTDATA_OUT...
KEYS.tsv:   extract.py over git 2.52's sources (key, type, accepted words)
PROBED.tsv: probe.py against git VERSION (does git reject KEY=VALUE?)

Only keys that some everyday command reads (battery.sh) are probed. A key
goes into the table when the model below (type + words) predicts every
probe; the others are listed and left out."""
import sys

keys_tsv, rust_out = sys.argv[1:3]
runs = [a.split("=") for a in sys.argv[3:]]

# Where git's code does more than the extracted type says.
OVERRIDES = {
    # environment.c: "auto", then git_parse_maybe_bool_text's false words
    # (the empty string included), then git_config_int.
    "core.abbrev": ("int", ["i:auto", "i:false", "i:no", "i:off", ""]),
    # pack-objects reads it as an int; fast-import (not in the battery) as
    # an unsigned long.
    "pack.depth": ("int", []),
}

def cstr(v):
    return v.split(b"\0")[0]

def unit(end):
    return {b"": 1, b"k": 1 << 10, b"m": 1 << 20, b"g": 1 << 30}.get(end.lower())

def strtoimax(s):
    i = 0
    while i < len(s) and s[i] in b" \t\n\v\f\r":
        i += 1
    neg = False
    if i < len(s) and s[i] in b"+-":
        neg = s[i] == ord("-")
        i += 1
    base = 10
    if s[i:i + 2].lower() == b"0x" and i + 2 < len(s) and chr(s[i + 2]) in "0123456789abcdefABCDEF":
        base, i = 16, i + 2
    elif s[i:i + 1] == b"0":
        base = 8
    j = i
    while j < len(s) and chr(s[j]).lower() in "0123456789abcdef"[:base]:
        j += 1
    if j == i:
        return None, s
    n = int(s[i:j], base)
    return (-n if neg else n), s[j:]

def signed_value(v, mx):
    if v is None or not cstr(v):
        return None
    n, rest = strtoimax(cstr(v))
    f = None if n is None else unit(rest)
    return n * f if f is not None and -mx - 1 <= n * f <= mx else None

def signed(v, mx):
    return signed_value(v, mx) is not None

def unsigned(v, mx):
    if v is None or not cstr(v) or b"-" in cstr(v):
        return False
    n, rest = strtoimax(cstr(v))
    f = None if n is None else unit(rest)
    return f is not None and n * f <= mx

def btext(v):
    if v is None:
        return True
    v = cstr(v).lower()
    return v in (b"", b"true", b"yes", b"on", b"false", b"no", b"off")

I32, I64, U64 = 2**31 - 1, 2**63 - 1, 2**64 - 1
def accepts(kind, words, v):
    if v is not None:
        for w in words:
            if w.startswith("i:") and cstr(v).lower() == w[2:].lower().encode():
                return True
            if not w.startswith("i:") and cstr(v) == w.encode():
                return True
    return {
        "bool": lambda: btext(v) or signed(v, I32),
        "bool_or_int": lambda: btext(v) or signed(v, I32),
        "int": lambda: signed(v, I32),
        "int64": lambda: signed(v, I64),
        "ulong": lambda: unsigned(v, U64),
        "int,ulong": lambda: signed(v, I32) and unsigned(v, U64),
    }[kind]()

# Range checks after parsing (the error does not come from the parser).
LOWEST, HIGHEST = -(2**63), 2**63 - 1
RANGES = {
    "core.abbrev": (4, 40),             # minimum_abbrev .. the SHA-1 hex length
    "core.compression": (-1, 9),        # zlib levels, -1 for the default
    "core.loosecompression": (-1, 9),
    "pack.compression": (-1, 9),
    "diff.context": (0, HIGHEST),
    "diff.interhunkcontext": (0, HIGHEST),
    "fetch.parallel": (0, HIGHEST),
    "grep.threads": (0, HIGHEST),
    "pack.threads": (0, HIGHEST),
    "merge.summary": (0, HIGHEST),      # as a number; the boolean words are fine
    "pack.indexversion": (0, 2),
}
# merge-ort.c's merge_start() asserts these; merges, rebases, cherry-picks
# and reverts abort and leave .git/index.lock behind.
ABORTS = {
    "merge.verbosity": (0, 5),
    "merge.renamelimit": (-1, HIGHEST),
    "diff.renamelimit": (-1, HIGHEST),
    # every tree walk fails; in a cherry-pick, merge-ort's error path then
    # trips assert(opt->priv == NULL) (git 2.43)
    "core.maxtreedepth": (0, HIGHEST),
}

# What later releases changed. lint keeps the older, stricter reading: a
# config that breaks an older git is worth a finding.
SINCE = {
    "2.52": {
        "ranges": {"core.abbrev": (4, HIGHEST)},           # no upper bound any more
        "aborts": {"core.maxtreedepth": (LOWEST, HIGHEST)},  # fails cleanly
    },
}

def predict(key, kind, words, v, version="2.43"):
    """1: git's parser rejects the value; 2: git aborts; 3: git parses it
    and then refuses it (a range check); 0: fine."""
    if not accepts(kind, words, v):
        return 1
    n = signed_value(v, I64)
    if n is None or btext(v) or any(cstr(v).lower() == w.split(":")[-1].lower().encode() for w in words):
        return 0
    later = SINCE.get(version, {})
    lo, hi = later.get("aborts", {}).get(key, ABORTS.get(key, (LOWEST, HIGHEST)))
    if not lo <= n <= hi:
        return 2
    lo, hi = later.get("ranges", {}).get(key, RANGES.get(key, (LOWEST, HIGHEST)))
    if not lo <= n <= hi:
        return 3
    return 0

model = {}
for line in open(keys_tsv):
    k, t, w, _flags, _files = line.rstrip("\n").split("\t")
    model[k] = OVERRIDES.get(k, (t, [] if w == "-" else w.split(" ")))

def load(path):
    probes, cmds = {}, {}
    for line in open(path):
        if line.startswith("#"):
            continue
        k, c, v, bad = line.rstrip("\n").split("\t")
        probes.setdefault(k, []).append((v, int(bad)))
        cmds[k] = c
    return probes, cmds

def parse_value(v):
    return None if v == "-" else (b"" if v == '""' else bytes.fromhex(v))

measured = {version: load(path) for version, path, _ in runs}
keys = sorted({k for probes, _ in measured.values() for k in probes})
table, left_out = [], []
for k in keys:
    kind, words = model[k]
    wrong = [(version, parse_value(v), bad)
             for version, (probes, _) in measured.items()
             for v, bad in probes.get(k, [])
             if predict(k, kind, words, parse_value(v), version) != bad]
    (left_out if wrong else table).append((k, kind, words, wrong))

for version, _, data_out in runs:
    probes, cmds = measured[version]
    values = [v for v, _ in min(probes.values(), key=len)]
    numbers = [v for v, _ in max(probes.values(), key=len)][len(values):]
    with open(data_out, "w") as f:
        f.write(f"# research/gitconfig/typed: git {version} on KEY=VALUE for each typed key that\n"
                "# an everyday command reads. `values` lists the probes (hex; - is a variable\n"
                "# without '=', \"\" the empty string), `numbers` the extra probes of the\n"
                "# keys read as numbers; each key line has one digit per probe: 1 where\n"
                "# git's parser rejected the value (an error naming the key), 2 where git\n"
                "# was killed by a signal (an assertion), 3 where git parsed the number and\n"
                "# then refused it (a range check), 0 otherwise.\n")
        f.write("values " + " ".join(values) + "\n")
        f.write("numbers " + " ".join(numbers) + "\n")
        for k in sorted(probes):
            got = [v for v, _ in probes[k]]
            assert got == values or got == values + numbers, k
            f.write(f"{k} {cmds[k]} {''.join(str(b) for _, b in probes[k])}\n")

# (no measured key is an int64; lint.rs's Kind would need the variant)
KIND = {"bool": "Bool", "bool_or_int": "BoolOrInt", "int": "Int", "int64": "Int64",
        "ulong": "Ulong", "int,ulong": "IntAndUlong"}
def lit(w):
    return 'b"' + w.replace("\\", "\\\\").replace('"', '\\"') + '"'
with open(rust_out, "w") as f:
    f.write("//! Generated by research/gitconfig/typed/gen.py: the keys git reads with a\n"
            "//! parser that dies on a bad value (git 2.52's sources), restricted to the\n"
            "//! ones an everyday command reads and whose every probe on git 2.43 this\n"
            "//! model predicts (tests/data/typed-keys-git-2.43.txt). Do not edit.\n\n"
            "use super::{Kind, Known};\n\n")
    f.write(f"pub(super) const KNOWN: [Known; {len(table)}] = [\n")
    for k, kind, words, _ in table:
        exact = [w for w in words if not w.startswith("i:")]
        icase = [w[2:].lower() for w in words if w.startswith("i:")]
        def bound(b):
            return {LOWEST: "i64::MIN", HIGHEST: "i64::MAX"}.get(b, str(b))
        rng = RANGES.get(k, (LOWEST, HIGHEST))
        abort = ABORTS.get(k, (LOWEST, HIGHEST))
        f.write(f"    Known {{ key: {lit(k)}, kind: Kind::{KIND[kind]}, "
                f"words: &[{', '.join(lit(w) for w in exact)}], "
                f"words_icase: &[{', '.join(lit(w) for w in icase)}], "
                f"range: ({bound(rng[0])}, {bound(rng[1])}), "
                f"no_abort: ({bound(abort[0])}, {bound(abort[1])}) }},\n")
    f.write("];\n")

print(f"{len(keys)} keys probed, {len(table)} in the table, {len(left_out)} left out")
for k, kind, words, wrong in left_out:
    print(f"  left out {k} ({kind} {words}): " +
          ", ".join(f"{ver} {v!r} {['accepted', 'rejected', 'aborted', 'out of range'][b]}"
                    for ver, v, b in wrong[:6]))
