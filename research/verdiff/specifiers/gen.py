#!/usr/bin/env python3
"""Oracle corpus for verdiff::pep440 specifiers and version ordering.

Runs Python `packaging` (pinned in requirements.txt; pip 26.3 vendors the
same 26.3) over generated PEP 440 specifier sets and candidate versions and
writes, under crates/verdiff/tests/data/:

  spec-sets.tsv      id, input, status (ok | invalid | crash:<exception>),
                     str(SpecifierSet), prereleases, is_unsatisfiable() for
                     prereleases=None/True/False, and the intersected ranges
                     in packaging's own notation (_format_intervals)
  spec-contains.tsv  id, version, contains() for prereleases=None/True/False
                     (T/F/E=raised); for a one-specifier set three more
                     characters for Specifier.contains()
  spec-filter.tsv    id, candidates, indices filter() keeps for
                     prereleases=None/True/False
  pep440-order.tsv   a, b, sign of Version(a) vs Version(b)

Deterministic: fixed seeds, no set iteration. Run with `python3 -I gen.py`.
"""
import os
import random
import sys

import packaging
from packaging import _ranges
from packaging.ranges import _format_intervals
from packaging.specifiers import InvalidSpecifier, Specifier, SpecifierSet
from packaging.version import InvalidVersion, Version

HERE = os.path.dirname(os.path.abspath(__file__))
REPO = os.path.normpath(os.path.join(HERE, "..", "..", ".."))
OUT = os.path.join(REPO, "crates", "verdiff", "tests", "data")


def esc(s):
    out = []
    for ch in s:
        o = ord(ch)
        if ch == "\\":
            out.append("\\\\")
        elif ch == "\t":
            out.append("\\t")
        elif ch == "\n":
            out.append("\\n")
        elif ch == "\r":
            out.append("\\r")
        elif o < 0x20 or o == 0x7F or o in (0x85, 0x2028, 0x2029):
            out.append("\\u{%x}" % o)
        else:
            out.append(ch)
    return "".join(out)


def uniq(xs):
    return list(dict.fromkeys(xs))


# ---------------------------------------------------------------------------
# Versions
# ---------------------------------------------------------------------------

RELEASES = [
    "0", "0.0", "0.1", "1", "1.0", "1.0.0", "1.2", "1.2.3", "1.4.5", "2", "2.0",
    "2.0.0", "10.0", "1.10", "1!1.0", "1!2.3", "2023.12.1", "0.0.1",
    "1.0.0.0", "3.12", "99999999999999999999.0",
]
SUFFIXES = [
    "", "", "", "a1", "a0", "b2", "rc1", "c1", ".post1", ".post0", ".dev0",
    ".dev3", "a1.post1", "a1.dev1", ".post1.dev2", "rc1.post2.dev3", "b1.dev0",
]
LOCALS = ["+cu121", "+local.1", "+1", "+abc.01", "+ubuntu-1", "+0", "+A.B", "+1.2.3"]
SPELLINGS = [
    "-alpha1", "_beta", "-pre2", "preview", "-r1", "-rev", "-1", ".DEV", "RC1",
    "-post.1", ".post", "alpha", "-c-3", "_dev_7",
]


def version_pool(rng, n):
    pool = []
    for r in RELEASES:
        for s in SUFFIXES:
            pool.append(r + s)
    for _ in range(n):
        v = rng.choice(RELEASES) + rng.choice(SUFFIXES + SPELLINGS)
        if rng.random() < 0.25:
            v += rng.choice(LOCALS)
        if rng.random() < 0.08:
            v = rng.choice(["v", "V"]) + v
        pool.append(v)
    return uniq(pool)


def parsed(s):
    try:
        return Version(s)
    except InvalidVersion:
        return None


def rel_str(release):
    return ".".join(str(x) for x in release)


def neighbours(v):
    """Versions just around v: its own family, pre/post/dev/local variants
    and the next release numbers, where the PEP 440 rules bite."""
    e = "%d!" % v.epoch if v.epoch else ""
    rel = v.release
    base = e + rel_str(rel)
    pub = v.public
    out = [pub, str(v), pub + "+cu121", pub + "+1", pub + "+abc.5",
           base, base + ".0", base + ".1", base + ".0.1", base + "+local",
           base + ".post0", base + ".post1", base + ".post1+l", base + ".post0.dev0",
           base + ".dev0", base + ".dev1", base + "a0", base + "a1", base + "rc1",
           base + "rc1.post1", base + "a1.dev0", base + ".post2.dev0"]
    if v.pre is not None:
        k, n = v.pre
        p = base + "%s%d" % (k, n)
        out += [p + ".post0", p + ".post3", p + ".dev0", p + "+x", base + "%s%d" % (k, n + 1),
                base + "%s%d.dev0" % (k, n + 1)]
    if v.post is not None:
        out += [base + ".post%d" % (v.post + 1), base + ".post%d.dev0" % (v.post + 1),
                base + ".post%d" % v.post + ".dev5"]
    if v.dev is not None:
        out += [pub.rsplit(".dev", 1)[0] + ".dev%d" % (v.dev + 1)]
    # next / previous release numbers, and the ~= upper edge
    for i in range(len(rel)):
        up = list(rel[: i + 1])
        up[-1] += 1
        out += [e + rel_str(up), e + rel_str(up) + ".dev0", e + rel_str(up) + "a1", e + rel_str(up) + ".post1"]
        if rel[i] > 0:
            dn = list(rel[: i + 1])
            dn[-1] -= 1
            out += [e + rel_str(dn) + ".99", e + rel_str(dn)]
    out += [rel_str(rel), "1!" + rel_str(rel), "0!" + rel_str(rel)]
    return out


# ---------------------------------------------------------------------------
# Specifiers
# ---------------------------------------------------------------------------

OPS = ["~=", "==", "!=", "<=", ">=", "<", ">", "==="]
WS = ["", "", "", " ", "  ", "\t", " ", "　", "\x0b", "\x1c"]

CRAFTED_SETS = [
    "", ",", " , ,", ">=1.0", ">=1.0,<2.0", "~=1.4", "~=1.4.5", "~=1.4.5a4", "~=1.4.5.post2",
    "~=1.4.5.dev3", "~=1!1.4", "~=0.9", "~=1.0", "==1.*", "==1.0.*", "==1.4.*", "!=1.4.*",
    "==1!2.*", "==v1.0.*", "==V1.0.*", "==1.0", "==1.0.0", "==1.0+cu121", "!=1.0", "!=1.0+cu121",
    ">1.0", ">1.0a1", ">1.0.post1", ">1.0.dev1", ">1.0.post1.dev2", "<1.0", "<1.0a1", "<1.0.dev0",
    "<0", "<0.dev0", "<0.0", "<0a0", "<=0", ">=0", ">=0.dev0", "<=1.0", "<=1.0a1", ">=1.0b2",
    ">=1.0,<1.0", ">=2,<1", "==1.0,!=1.0", "==1.0,!=1.0.0", ">1.0,<1.0.post1",
    ">1.0,<1.0.0.1", ">1.0a1,<1.0a2", ">1.0a1,<1.0a2.dev0", ">1.0a1,<=1.0a2.dev0",
    ">=1.0.dev0,<1.0", "<1.0,>=1.0a1", ">=1.0a1,<1.0", ">=1.0,!=1.0.*", "==1.0.*,!=1.0",
    "~=1.4,!=1.5.*,<1.9", ">=1.0,!=1.5,!=1.6,!=1.7,<2", "===1.0", "===1.0,>=1.0", "===foo",
    "===foo,>=1.0", "===1.0,===1.0.0", "===FOO,===foo", "===1.0a1", "===1.0a1,<2",
    "===", "====1", "=== 1.0", "===1.0 ", "===1.0)", "===1;0", "===1.0,===2.0",
    ">=1.0,>=1.0.0", "==1.00,==1.0+a,==1.0", "~=1.0,~=1.0.0", "<2.0,>=1.0,<2.0",
    " >= 1.0 , < 2.0 ", ">=1.0 ,", " >=1.0　", "== 1.0", ">=\t1.0",
    # invalid
    "~=1", "~=1.0+l", ">=1.0+cu121", "<1.0+l", "==1.0a1.*", "==1.0+l.*", "<=1.0.*", "~=1.0.*",
    "=1.0", "=>1.0", "^1.0", "~1.0", "1.0", ">= 1.0 .*", "==1.0.*.*", "== 1.0 a1", "===1.0 2",
    ">=1.0;python_version>'3'", ">=1.0)", "==1.0+", "==1.0+a..b", "==1.0+.a", ">=", "==",
    "== 1. 0", ">=1.0 <2.0", "<<1.0", ">==1.0", "!==1.0", "!1.0", ">=1.0, <2.0, ,=3",
    "~=1.0.poſt1", "~=1.0.prevıew1", "~=1.0.PREVİEW", "~=1.0.poſt1,>=1",
    ">=1.0.poſt1", "==1.0.poſt1", "~=1.0.preı", "~=1.0.ſpost",
    ">=١.0", "==1.0+K", "~=1.0a1+l", ">=v1.0", ">=V1.0", "~=v1.0", "===v1.0",
    ">=1.0\x0b", "\x1c>=1.0", ">= 1.0 ", ">=1.0​",
]


def spec_versions(rng, pool):
    vs = []
    for r in RELEASES:
        for s in SUFFIXES:
            vs.append(r + s)
    for _ in range(150):
        vs.append(rng.choice(pool))
    return uniq(vs)


def random_spec(rng, svs):
    op = rng.choice(OPS)
    r = rng.random()
    if op in ("==", "!=") and r < 0.25:
        rel = rng.choice(RELEASES)
        v = rel + ".*"
        if rng.random() < 0.1:
            v = "v" + v
        if rng.random() < 0.05:
            v = rel + rng.choice(["a1", ".post1", "+l"]) + ".*"  # invalid
    elif op in ("==", "!=") and r < 0.45:
        v = rng.choice(svs).split("+")[0] + rng.choice(LOCALS)
    elif op == "===":
        v = rng.choice(svs + ["foo", "FOO", "1.0.0", "1.0", "V1.0", "latest", "1.0-1", "2.0b1"])
        if rng.random() < 0.2:
            v = v.upper()
    else:
        v = rng.choice(svs)
        if rng.random() < 0.04:
            v += rng.choice(LOCALS)  # invalid except for ==/!=
        if op == "~=" and rng.random() < 0.15:
            v = v.split(".")[0]  # often invalid (~=1)
    return op + rng.choice(WS) + v


def family(v):
    """Versions in and around v's family, for specifiers whose boundaries
    (AFTER_LOCALS, AFTER_POSTS, .dev0 edges) meet in one intersection."""
    e = "%d!" % v.epoch if v.epoch else ""
    base = e + rel_str(v.release)
    nxt = list(v.release)
    nxt[-1] += 1
    return [base, base + ".0", base + ".post0", base + ".post1", base + ".post1.dev0", base + ".post0.dev3",
            base + ".dev0", base + ".dev1", base + "a1", base + "a1.post0", base + "a1.post1.dev0",
            base + "a1.dev0", base + "a2.dev0", base + "rc1", base + "b1.post2", e + rel_str(nxt) + ".dev0",
            e + rel_str(nxt), base + ".0.1", base + ".0.0.1.dev0", str(v)]


def family_set(rng, svs):
    v = Version(rng.choice(svs).split("+")[0])
    fam = family(v)
    k = rng.choice([2, 2, 3, 3, 4])
    parts = []
    for _ in range(k):
        op = rng.choice(OPS[:7])
        w = rng.choice(fam)
        if op in ("==", "!=") and rng.random() < 0.3:
            w = w.split("+")[0] + rng.choice(LOCALS) if rng.random() < 0.6 else rel_str(Version(w).release) + ".*"
        if op == "~=" and len(Version(w).release) < 2:
            w = w + ".0" if "." not in w.split("!")[-1] else w
        parts.append(op + w)
    return ",".join(parts)


def random_set(rng, svs):
    k = rng.choice([1, 1, 2, 2, 2, 3, 3, 4])
    parts = [random_spec(rng, svs) for _ in range(k)]
    seps = [rng.choice([",", ", ", " ,", ",,", ", "]) for _ in range(k - 1)]
    s = parts[0]
    for sep, p in zip(seps, parts[1:]):
        s += sep + p
    if rng.random() < 0.1:
        s = rng.choice(WS) + s + rng.choice(WS + [","])
    return s


# ---------------------------------------------------------------------------
# Oracle calls
# ---------------------------------------------------------------------------


def call(f):
    try:
        return "T" if f() else "F"
    except Exception:  # noqa: BLE001 - recorded as E
        return "E"


def set_record(text):
    try:
        ss = SpecifierSet(text)
    except InvalidSpecifier:
        return {"status": "invalid"}
    # Ranges first, on a fresh object (str() reorders _specs in place).
    try:
        ranges = _format_intervals(SpecifierSet(text)._get_ranges()) if len(ss) else "-"
        ss.contains("1.0")
        norm = str(ss)
        pre = repr(SpecifierSet(text).prereleases)
        unsat = "".join(call(lambda p=p: SpecifierSet(text, prereleases=p).is_unsatisfiable())
                        for p in (None, True, False))
    except Exception as e:  # noqa: BLE001
        return {"status": "crash:" + type(e).__name__}
    return {"status": "ok", "ss": ss, "str": norm, "pre": pre, "unsat": unsat, "ranges": ranges}


def candidates(rng, ss, pool):
    cands = []
    for spec in ss:
        v = parsed(spec.version.removesuffix(".*"))
        if v is not None:
            cands += neighbours(v)
        if spec.operator == "===":
            cands += [spec.version, spec.version.upper(), spec.version.lower(), " " + spec.version]
    cands = uniq(cands)
    rng.shuffle(cands)
    cands = cands[:14]
    cands += [rng.choice(pool) for _ in range(3)]
    cands += rng.sample(["foo", "", "1.0-", "1.0.*", " 1.0 ", " 1.0", "v1.0", "1.0.0", "1!0"], 2)
    return uniq(cands)


def main():
    # gen.py                      the committed corpus (tests/data)
    # gen.py --fuzz N SEED DIR    N extra random sets into DIR, same format;
    #                             VERDIFF_SPEC_FUZZ=DIR cargo test -- --ignored
    fuzz = len(sys.argv) == 5 and sys.argv[1] == "--fuzz"
    out = sys.argv[4] if fuzz else OUT
    rng = random.Random(int(sys.argv[3]) if fuzz else 440)
    pool = version_pool(rng, 600)
    svs = spec_versions(rng, pool)
    sets = [] if fuzz else list(CRAFTED_SETS)
    for _ in range(int(sys.argv[2]) if fuzz else 4200):
        sets.append(family_set(rng, svs) if rng.random() < 0.35 else random_set(rng, svs))
    sets = uniq(sets)

    os.makedirs(out, exist_ok=True)
    head = "# AUTO-GENERATED by research/verdiff/specifiers/gen.py from python packaging %s (CPython %s). Do not edit.\n" % (
        packaging.__version__, ".".join(map(str, sys.version_info[:2])))
    rows_sets, rows_contains, rows_filter = [], [], []
    stats = {"ok": 0, "invalid": 0, "crash": 0, "contains": 0, "filter": 0, "unsat": 0}
    for i, text in enumerate(sets):
        rec = set_record(text)
        st = rec["status"]
        stats[st.split(":")[0]] += 1
        if st != "ok":
            rows_sets.append("%d\t%s\t%s" % (i, esc(text), st))
            continue
        ss = rec["ss"]
        stats["unsat"] += rec["unsat"][0] == "T"
        rows_sets.append("%d\t%s\tok\t%s\t%s\t%s\t%s" % (i, esc(text), esc(rec["str"]), rec["pre"], rec["unsat"], esc(rec["ranges"])))
        single = Specifier(list(ss)[0].__str__()) if len(ss) == 1 else None
        cands = candidates(rng, ss, pool)
        for c in cands:
            code = "".join(call(lambda p=p: SpecifierSet(text).contains(c, prereleases=p)) for p in (None, True, False))
            if single is not None:
                code += "".join(call(lambda p=p: single.contains(c, prereleases=p)) for p in (None, True, False))
            rows_contains.append("%d\t%s\t%s" % (i, esc(c), code))
            stats["contains"] += 1
        fl = [c for c in cands if c and "," not in c and not any(ch.isspace() for ch in c)]
        rng.shuffle(fl)
        fl = fl[: rng.randint(3, 9)]
        outs = []
        for p in (None, True, False):
            try:
                kept = list(SpecifierSet(text).filter(fl, prereleases=p))
                idx = []
                for k in kept:
                    idx.append(str(fl.index(k)))
                outs.append(",".join(idx) if idx else "-")
            except Exception as e:  # noqa: BLE001
                outs.append("E")
        rows_filter.append("%d\t%s\t%s" % (i, ",".join(esc(c) for c in fl), "\t".join(outs)))
        stats["filter"] += 1

    # Version ordering.
    vs = [v for v in uniq(pool + [c for c in svs]) if parsed(v) is not None]
    rows_order = []
    for _ in range(12000):
        a, b = rng.choice(vs), rng.choice(vs)
        va, vb = Version(a), Version(b)
        rows_order.append("%s\t%s\t%d" % (esc(a), esc(b), (va > vb) - (va < vb)))
    # Neighbourhood pairs: the subtle part of the order.
    for v in vs[:400]:
        ns = [n for n in neighbours(Version(v)) if parsed(n) is not None]
        for _ in range(4):
            a, b = rng.choice(ns), rng.choice(ns)
            va, vb = Version(a), Version(b)
            rows_order.append("%s\t%s\t%d" % (esc(a), esc(b), (va > vb) - (va < vb)))

    def write(name, cols, rows):
        with open(os.path.join(out, name), "w", encoding="utf-8", newline="\n") as f:
            f.write(head)
            f.write("# " + cols + "\n")
            for r in rows:
                f.write(r + "\n")

    write("spec-sets.tsv", "id\tinput\tstatus\tstr\tprereleases\tunsat(None,True,False)\tranges", rows_sets)
    write("spec-contains.tsv", "id\tversion\tcontains(None,True,False)[Specifier.contains(None,True,False)]", rows_contains)
    write("spec-filter.tsv", "id\tcandidates\tkept(None)\tkept(True)\tkept(False)", rows_filter)
    write("pep440-order.tsv", "a\tb\tsign(Version(a) - Version(b))", rows_order)
    print("sets=%d ok=%d invalid=%d crash=%d unsatisfiable=%d contains=%d filter=%d order=%d" % (
        len(sets), stats["ok"], stats["invalid"], stats["crash"], stats["unsat"], stats["contains"],
        stats["filter"], len(rows_order)))


if __name__ == "__main__":
    main()
