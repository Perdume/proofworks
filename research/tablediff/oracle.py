#!/usr/bin/env python3
"""pandas oracle for tablediff's keyed diff.

Generates random old/new table pairs (duplicate keys, blank keys, reordered, renamed, added
and dropped columns, moved rows, cell values that differ only by spacing, case, width or
thousands separators) and records what pandas says the keyed diff is:

  rows pair by  A.merge(B, on=[normalized key, occurrence of that key], how="outer",
                indicator=True)
  removed     = left_only, added = right_only,
  changed     = cells of `both` rows whose normalized values differ,
  duplicates  = groupby(normalized key) groups with more than one row,
  moved count = matched rows minus the longest run that keeps its order.

A blank key (every key cell white space) is replaced by the row's normalized shared cells,
so blank-key rows pair only with equal blank-key rows. The rules for normalization and
header matching are re-implemented here from the crate's documentation, not shared code.

  oracle.py gen   --cases N --seed S --out FILE   write cases with pandas expectations
  oracle.py check FILE --cases N --seed S         regenerate and compare byte for byte

The Rust side (crates/tablediff/tests/oracle.rs) reads FILE and checks diff_keyed.
"""
import argparse
import random
import re
import sys

import pandas as pd

WS = {chr(c) for c in [9, 10, 11, 12, 13, 32, 0x85, 0xA0, 0x1680, *range(0x2000, 0x200B), 0x2028, 0x2029, 0x202F, 0x205F, 0x3000]}
NUM = re.compile(r"([+-]?)([0-9]{1,3}(?:,[0-9]{3})+|[0-9]+)(?:\.([0-9]+))?")
OPEN = set("([{<【〔〈《「『")
CLOSE = set(")]}>】〕〉》」』")


def fold_width(c):
    o = ord(c)
    if 0xFF01 <= o <= 0xFF5E:
        return chr(o - 0xFEE0)
    return " " if o == 0x3000 else c


def norm(s, o):
    if not any(o[k] for k in ("spaces", "ignore_case", "numbers", "width")):
        return s
    out, pending, started = [], False, False
    for c in s:
        if o["width"]:
            c = fold_width(c)
        if o["spaces"] and c in WS:
            pending = started
            continue
        if pending:
            out.append(" ")
            pending = False
        started = True
        out.append(c.lower() if o["ignore_case"] else c)
    s = "".join(out)
    if o["numbers"]:
        m = NUM.fullmatch(s)
        if m:
            sign, whole, frac = m.group(1), m.group(2).replace(",", ""), (m.group(3) or "").rstrip("0")
            zero = set(whole) == {"0"} and not frac
            s = ("-" if sign == "-" and not zero else "") + whole + ("." + frac if frac else "")
    return s


def blank(s):
    return all(c in WS for c in s)


def header_key(name):
    out, depth = [], 0
    for c in name:
        c = fold_width(c)
        if c in OPEN:
            depth += 1
        elif c in CLOSE:
            depth = max(0, depth - 1)
        elif depth == 0 and c.isalnum():
            out.append(c.lower())
    if not out:
        out = [fold_width(c).lower() for c in name if fold_width(c).isalnum()]
    return "".join(out)


def align(ha, hb):
    """b_to_a: exact text first, then the same header key, first free column of a."""
    used = [False] * len(ha)
    b_to_a = [None] * len(hb)
    for cb, h in enumerate(hb):
        for ca in range(len(ha)):
            if not used[ca] and ha[ca] == h:
                used[ca], b_to_a[cb] = True, ca
                break
    for cb, h in enumerate(hb):
        k = header_key(h)
        if b_to_a[cb] is not None or not k:
            continue
        for ca in range(len(ha)):
            if not used[ca] and header_key(ha[ca]) == k:
                used[ca], b_to_a[cb] = True, ca
                break
    return b_to_a


def lis_len(v):
    import bisect
    tails = []
    for x in v:
        i = bisect.bisect_left(tails, x)
        if i == len(tails):
            tails.append(x)
        else:
            tails[i] = x
    return len(tails)


def expected(ha, ra, hb, rb, key, o):
    b_to_a = align(ha, hb)
    a_to_b = [None] * len(ha)
    for cb, ca in enumerate(b_to_a):
        if ca is not None:
            a_to_b[ca] = cb
    shared = [(ca, a_to_b[ca]) for ca in range(len(ha)) if a_to_b[ca] is not None]
    key_b = [a_to_b[c] for c in key]

    def keys(rows, kcols, scols):
        out, blanks = [], []
        for r in rows:
            if all(blank(r[c]) for c in kcols):
                out.append("B:" + "\x1f".join(norm(r[c], o) for c in scols))
                blanks.append(True)
            else:
                out.append("K:" + "\x1f".join(norm(r[c], o) for c in kcols))
                blanks.append(False)
        return out, blanks

    ka, blank_a = keys(ra, key, [p[0] for p in shared])
    kb, blank_b = keys(rb, key_b, [p[1] for p in shared])
    A = pd.DataFrame({"_k": pd.Series(ka, dtype=object), "_row_a": pd.Series(range(len(ka)), dtype="int64")})
    B = pd.DataFrame({"_k": pd.Series(kb, dtype=object), "_row_b": pd.Series(range(len(kb)), dtype="int64")})
    A["_occ"] = A.groupby("_k").cumcount().astype("int64")
    B["_occ"] = B.groupby("_k").cumcount().astype("int64")
    M = A.merge(B, on=["_k", "_occ"], how="outer", indicator=True, sort=False)
    removed = sorted(int(x) for x in M.loc[M["_merge"] == "left_only", "_row_a"])
    added = sorted(int(x) for x in M.loc[M["_merge"] == "right_only", "_row_b"])
    both = M.loc[M["_merge"] == "both", ["_row_a", "_row_b"]]
    pairs = sorted((int(x), int(y)) for x, y in zip(both["_row_a"], both["_row_b"]))
    changes = []
    for x, y in pairs:
        for ca, cb in shared:
            if norm(ra[x][ca], o) != norm(rb[y][cb], o):
                changes.append((x, y, ca, cb))
    changes.sort(key=lambda c: (c[1], c[3]))

    def dups(K, blanks, col):
        K = K[[not b for b in blanks]] if len(K) else K
        groups = [sorted(int(r) for r in g[col]) for _, g in K.groupby("_k") if len(g) > 1]
        return sorted(groups)

    moved = 0 if o["ignore_order"] else len(pairs) - lis_len([y for _, y in pairs])
    return {
        "added": added,
        "removed": removed,
        "changes": changes,
        "dupa": dups(A, blank_a, "_row_a"),
        "dupb": dups(B, blank_b, "_row_b"),
        "blanka": [i for i, b in enumerate(blank_a) if b],
        "blankb": [i for i, b in enumerate(blank_b) if b],
        "moved": moved,
    }


HEADERS = ["사번", "이름", "부서", "연락처", "금액(원)", "비고", "수량", "단가", "날짜", "코드", "Name", "e-mail"]
VALUES = ["", " ", "a", "A", " a", "a ", "a  b", "a b", "1,000", "1000", "1000.0", "+1000", "-0", "0", "007", "7",
          "1.50", "1.5", "가", "나", "Ａｂ", "ab", "x\ty", "\u3000", "다,라", '"q"', "줄\n바꿈", "12,34", "\\", "Ä", "ä"]


def variant(rng, s):
    t = rng.randrange(6)
    if t == 0:
        return " " + s + "  "
    if t == 1:
        return s.upper() if s.lower() == s else s.lower()
    if t == 2:
        return "".join(chr(ord(c) + 0xFEE0) if "!" <= c <= "~" else c for c in s)
    if t == 3:
        return s + "*"
    if t == 4:
        return rng.choice(VALUES)
    return s.replace("0", "0,") if s.isdigit() and len(s) == 4 else s + " "


def gen_case(rng):
    w = rng.randint(1, 6)
    n = rng.choice([0, 1, 2, 3, 5, 8, 13, 21, 40, 80])
    ha = rng.sample(HEADERS, w)
    if w > 2 and rng.random() < 0.1:
        ha[-1] = ha[0]
    if w > 1 and rng.random() < 0.05:
        ha[-1] = ""
    key = [rng.randrange(w)]
    if w > 1 and rng.random() < 0.25:
        key = sorted(rng.sample(range(w), 2))
    span = max(1, int(n * rng.choice([0.5, 1.0, 1.5, 3.0])))

    def kval():
        r = rng.random()
        if r < 0.05:
            return rng.choice(["", " ", "\u3000"])
        v = f"K{rng.randrange(span)}"
        return variant(rng, v) if r < 0.15 else v

    def row():
        return [kval() if c in key else rng.choice(VALUES + [f"v{rng.randrange(4)}"]) for c in range(w)]

    ra = [row() for _ in range(n)]
    rb = []
    p_del, p_chg = rng.choice([0, 0.05, 0.2]), rng.choice([0, 0.05, 0.2, 0.5])
    for r in ra:
        if rng.random() < p_del:
            continue
        r = list(r)
        for c in range(w):
            if rng.random() < p_chg:
                r[c] = variant(rng, r[c])
        rb.append(r)
    for _ in range(rng.choice([0, 0, 1, 3, n // 3 + 1])):
        rb.insert(rng.randint(0, len(rb)), row())
    for _ in range(rng.choice([0, 0, 1, 3])):
        if len(rb) > 1:
            i, j = rng.randrange(len(rb)), rng.randrange(len(rb))
            rb[i], rb[j] = rb[j], rb[i]
    # Columns of b: maybe drop a non-key column, add one, rename to a normalized-equal form,
    # and reorder.
    cols = list(range(w))
    names = list(ha)
    if rng.random() < 0.2:
        # A repeated name pairs by occurrence, so dropping one copy would shift the others.
        droppable = [c for c in cols if c not in key and names.count(names[c]) == 1]
        if droppable:
            cols.remove(rng.choice(droppable))
    hb = [names[c] for c in cols]
    rb = [[r[c] for c in cols] for r in rb]
    if rng.random() < 0.2:
        i = rng.randrange(len(hb))
        if hb[i]:
            hb[i] = rng.choice([hb[i] + " ", " " + hb[i], hb[i].upper(), "".join(chr(ord(c) + 0xFEE0) if "!" <= c <= "~" else c for c in hb[i])])
    if rng.random() < 0.2:
        extra = [h for h in HEADERS if h not in hb and h not in ha] or ["new"]
        at = rng.randint(0, len(hb))
        hb.insert(at, rng.choice(extra))
        for r in rb:
            r.insert(at, rng.choice(VALUES))
    if rng.random() < 0.5:
        perm = list(range(len(hb)))
        rng.shuffle(perm)
        hb = [hb[i] for i in perm]
        rb = [[r[i] for i in perm] for r in rb]
    o = {k: rng.random() < 0.4 for k in ("spaces", "ignore_case", "numbers", "width")}
    o["ignore_order"] = rng.random() < 0.15
    return ha, ra, hb, rb, key, o


def esc(s):
    return s.replace("\\", "\\\\").replace("\t", "\\t").replace("\n", "\\n").replace("\r", "\\r")


def render(i, ha, ra, hb, rb, key, o, e):
    out = [f"case {i}"]
    out.append("opts " + " ".join(f"{k}={int(o[k])}" for k in ("spaces", "ignore_case", "numbers", "width", "ignore_order")))
    out.append("key " + " ".join(map(str, key)))
    out.append("ha\t" + "\t".join(map(esc, ha)))
    out += ["ra\t" + "\t".join(map(esc, r)) for r in ra]
    out.append("hb\t" + "\t".join(map(esc, hb)))
    out += ["rb\t" + "\t".join(map(esc, r)) for r in rb]
    out.append(" ".join(["added", *map(str, e["added"])]))
    out.append(" ".join(["removed", *map(str, e["removed"])]))
    out += ["change " + " ".join(map(str, c)) for c in e["changes"]]
    out += [" ".join(["dupa", *map(str, g)]) for g in e["dupa"]]
    out += [" ".join(["dupb", *map(str, g)]) for g in e["dupb"]]
    out.append(" ".join(["blanka", *map(str, e["blanka"])]))
    out.append(" ".join(["blankb", *map(str, e["blankb"])]))
    out.append(f"moved {e['moved']}")
    out.append("end")
    return "\n".join(out) + "\n"


def generate(cases, seed):
    rng = random.Random(seed)
    parts = [f"# tablediff pandas oracle: {cases} cases, seed {seed}, pandas {pd.__version__.split('.')[0]}.x\n"]
    stats = {"changes": 0, "dups": 0, "blanks": 0, "added": 0, "removed": 0}
    for i in range(cases):
        ha, ra, hb, rb, key, o = gen_case(rng)
        e = expected(ha, ra, hb, rb, key, o)
        stats["changes"] += len(e["changes"])
        stats["dups"] += len(e["dupa"]) + len(e["dupb"])
        stats["blanks"] += len(e["blanka"]) + len(e["blankb"])
        stats["added"] += len(e["added"])
        stats["removed"] += len(e["removed"])
        parts.append(render(i, ha, ra, hb, rb, key, o, e))
    return "".join(parts), stats


def main():
    ap = argparse.ArgumentParser()
    sub = ap.add_subparsers(dest="cmd", required=True)
    g = sub.add_parser("gen")
    g.add_argument("--cases", type=int, required=True)
    g.add_argument("--seed", type=int, required=True)
    g.add_argument("--out", required=True)
    c = sub.add_parser("check")
    c.add_argument("file")
    c.add_argument("--cases", type=int, required=True)
    c.add_argument("--seed", type=int, required=True)
    a = ap.parse_args()
    text, stats = generate(a.cases, a.seed)
    if a.cmd == "gen":
        with open(a.out, "w", encoding="utf-8", newline="\n") as f:
            f.write(text)
        print(f"oracle: {a.cases} cases (seed {a.seed}) from pandas {pd.__version__}: "
              + ", ".join(f"{v} {k}" for k, v in stats.items()) + f" -> {a.out}")
        return 0
    with open(a.file, encoding="utf-8", newline="") as f:
        old = f.read()
    if old != text:
        print(f"oracle drift: {a.file} differs from a fresh pandas {pd.__version__} run", file=sys.stderr)
        return 1
    print(f"oracle-check: {a.file} is byte-identical to a fresh pandas {pd.__version__} run ({a.cases} cases)")
    return 0


if __name__ == "__main__":
    sys.exit(main())
