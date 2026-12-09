#!/usr/bin/env python3
"""Generates crates/unorm/src/tables.rs from the Unicode Character Database.

usage: gen_tables.py DATA_DIR OUT_FILE

DATA_DIR holds the files pinned in SOURCES.sha256 (fetch.sh downloads them).
Everything the normalizer needs is derived from UnicodeData.txt (combining
classes, decomposition mappings, general category) and
DerivedNormalizationProps.txt (Full_Composition_Exclusion). The four quick
check properties are derived from the mappings too, and the script stops if
any derived value differs from the NFD_QC / NFKD_QC / NFC_QC / NFKC_QC values
published in DerivedNormalizationProps.txt, or if a combining class differs
from extracted/DerivedCombiningClass.txt. So the tables can only be generated
from a self-consistent UCD.

No third-party Python packages; the output is byte-for-byte reproducible.
"""
import os
import re
import sys

MAX = 0x110000
SHIFT = 7
BLOCK = 1 << SHIFT

S_BASE, L_BASE, V_BASE, T_BASE = 0xAC00, 0x1100, 0x1161, 0x11A7
L_COUNT, V_COUNT, T_COUNT = 19, 21, 28
N_COUNT = V_COUNT * T_COUNT
S_COUNT = L_COUNT * N_COUNT

# Order is the DecompositionTag enum order in src/lib.rs (0 = canonical).
TAGS = ["", "font", "noBreak", "initial", "medial", "final", "isolated", "circle",
        "super", "sub", "vertical", "wide", "narrow", "small", "square", "fraction", "compat"]

# Flag bits (src/lib.rs mirrors these names).
NFD_NO, NFKD_NO, NFC_NO, NFC_MAYBE, NFKC_NO, NFKC_MAYBE, COMP_EXCL, UNASSIGNED = (1 << i for i in range(8))


def data_lines(path):
    with open(path, encoding="utf-8") as f:
        for line in f:
            line = line.split("#", 1)[0].strip()
            if line:
                yield [x.strip() for x in line.split(";")]


def cp_range(field):
    if ".." in field:
        a, b = field.split("..")
        return range(int(a, 16), int(b, 16) + 1)
    return range(int(field, 16), int(field, 16) + 1)


def version_of(path):
    with open(path, encoding="utf-8") as f:
        first = f.readline()
    m = re.search(r"-(\d+)\.(\d+)\.(\d+)\.txt", first)
    if not m:
        sys.exit(f"gen_tables: no version in the first line of {path}")
    return tuple(int(x) for x in m.groups())


def load(data_dir):
    ccc = [0] * MAX
    raw = {}           # cp -> (tag index, [cps])
    assigned = [False] * MAX
    first = None
    for f in data_lines(os.path.join(data_dir, "UnicodeData.txt")):
        cp = int(f[0], 16)
        name, gc = f[1], f[2]
        if name.endswith(", First>"):
            first = cp
            continue
        if name.endswith(", Last>"):
            span = range(first, cp + 1)
        else:
            span = range(cp, cp + 1)
        for c in span:
            if gc != "Cn":
                assigned[c] = True
            ccc[c] = int(f[3])
        if f[5]:
            parts = f[5].split()
            tag = 0
            if parts[0].startswith("<"):
                tag = TAGS.index(parts[0][1:-1])
                parts = parts[1:]
            assert len(span) == 1, f"range with a decomposition at {cp:04X}"
            raw[cp] = (tag, [int(p, 16) for p in parts])

    for f in data_lines(os.path.join(data_dir, "extracted", "DerivedCombiningClass.txt")
                        if os.path.exists(os.path.join(data_dir, "extracted", "DerivedCombiningClass.txt"))
                        else os.path.join(data_dir, "DerivedCombiningClass.txt")):
        for c in cp_range(f[0]):
            if ccc[c] != int(f[1]):
                sys.exit(f"gen_tables: U+{c:04X} ccc {ccc[c]} in UnicodeData.txt, {f[1]} in DerivedCombiningClass.txt")

    excl = [False] * MAX
    published = {"NFD_QC": {}, "NFKD_QC": {}, "NFC_QC": {}, "NFKC_QC": {}}
    for f in data_lines(os.path.join(data_dir, "DerivedNormalizationProps.txt")):
        if f[1] == "Full_Composition_Exclusion":
            for c in cp_range(f[0]):
                excl[c] = True
        elif f[1] in published:
            for c in cp_range(f[0]):
                published[f[1]][c] = f[2]
    return ccc, raw, assigned, excl, published


def hangul_decompose(c):
    s = c - S_BASE
    out = [L_BASE + s // N_COUNT, V_BASE + (s % N_COUNT) // T_COUNT]
    if s % T_COUNT:
        out.append(T_BASE + s % T_COUNT)
    return out


def full_decomposition(c, raw, compat, memo):
    key = (c, compat)
    if key in memo:
        return memo[key]
    if S_BASE <= c < S_BASE + S_COUNT:
        r = hangul_decompose(c)
    elif c in raw and (compat or raw[c][0] == 0):
        r = []
        for d in raw[c][1]:
            r.extend(full_decomposition(d, raw, compat, memo))
    else:
        r = [c]
    memo[key] = r
    return r


def canonical_order(seq, ccc):
    seq = list(seq)
    # Stable sort each run of non-starters by ccc (bubble sort, as UAX #15 describes).
    i = 1
    while i < len(seq):
        a, b = seq[i - 1], seq[i]
        if ccc[b] != 0 and ccc[a] > ccc[b]:
            seq[i - 1], seq[i] = b, a
            if i > 1:
                i -= 1
                continue
        i += 1
    return seq


def derive(ccc, raw, assigned, excl, published):
    memo = {}
    canon = {}
    compat = {}
    for c in range(MAX):
        if 0xD800 <= c < 0xE000:
            continue
        d = full_decomposition(c, raw, False, memo)
        k = full_decomposition(c, raw, True, memo)
        if d != [c]:
            canon[c] = canonical_order(d, ccc)
        if k != [c]:
            compat[c] = canonical_order(k, ccc)
    # Every full decomposition must already be in canonical order (a property the UCD keeps).
    for table in (canon, compat):
        for c, d in table.items():
            assert d == canonical_order(d, ccc), f"U+{c:04X} decomposition not in canonical order"

    # Primary composites: canonical mapping of length 2, not excluded.
    comp = {}
    for c, (tag, parts) in raw.items():
        if tag == 0 and len(parts) == 2 and not excl[c]:
            a, b = parts
            assert ccc[a] == 0 and ccc[c] == 0, f"U+{c:04X}: composite or first part is a non-starter"
            assert (a, b) not in comp
            comp[(a, b)] = c
    second = set(b for (_, b) in comp)

    flags = [0] * MAX
    for c in range(MAX):
        f = 0
        hangul = S_BASE <= c < S_BASE + S_COUNT
        if c in canon:
            f |= NFD_NO
        if c in compat:
            f |= NFKD_NO
        # NFC_QC = No: the character cannot occur in NFC, i.e. it decomposes and
        # does not recompose (singleton, excluded, non-starter decomposition).
        if (c in canon and not hangul and excl[c]):
            f |= NFC_NO
        if (c in compat and not hangul and (excl[c] or raw.get(c, (0,))[0] != 0
                                           or compat[c] != canon.get(c))):
            f |= NFKC_NO
        # NFC_QC = Maybe: the character may combine with what precedes it. That is
        # true of every second half of a primary composite (Hangul V and T jamo
        # included) and, since Unicode 16.0, of composites whose own canonical
        # decomposition starts with such a character (Tulu-Tigalari AI, Gurung
        # Khema, Kirat Rai: "chained primary composites").
        is_second = (c in second or (V_BASE <= c < V_BASE + V_COUNT) or (T_BASE < c < T_BASE + T_COUNT)
                     or (c in canon and not hangul and not excl[c] and canon[c][0] in second))
        if is_second:
            f |= NFC_MAYBE
            if not (f & NFKC_NO):
                f |= NFKC_MAYBE
        if excl[c]:
            f |= COMP_EXCL
        if not assigned[c] and not (0xD800 <= c < 0xE000):
            f |= UNASSIGNED
        flags[c] = f

    # Cross-check against the published quick check values.
    names = {"NFD_QC": (NFD_NO, 0), "NFKD_QC": (NFKD_NO, 0),
             "NFC_QC": (NFC_NO, NFC_MAYBE), "NFKC_QC": (NFKC_NO, NFKC_MAYBE)}
    bad = 0
    for prop, (no, maybe) in names.items():
        for c in range(MAX):
            if 0xD800 <= c < 0xE000:
                continue
            mine = "N" if flags[c] & no else ("M" if maybe and flags[c] & maybe else "Y")
            theirs = published[prop].get(c, "Y")
            if mine != theirs:
                bad += 1
                if bad < 20:
                    print(f"gen_tables: U+{c:04X} {prop} derived {mine}, published {theirs}", file=sys.stderr)
    if bad:
        sys.exit(f"gen_tables: {bad} quick check values differ from DerivedNormalizationProps.txt")
    return canon, compat, comp, flags


def rust_char(c):
    return f"'\\u{{{c:X}}}'"


def wrap(items, per_line, indent="    "):
    out = []
    for i in range(0, len(items), per_line):
        out.append(indent + ", ".join(items[i:i + per_line]) + ",")
    return "\n".join(out)


def decomposition_table(name, table, raw, doc):
    keys = sorted(table)
    pool = []
    loc = []
    index = {}
    for c in keys:
        d = tuple(table[c])
        if d not in index:
            index[d] = len(pool)
            pool.extend(d)
        off = index[d]
        assert off < (1 << 24) and len(d) < 256
        loc.append((off << 8) | len(d))
    out = [f"/// {doc}: code points (sorted), for binary search.",
           f"pub static {name}_CP: [u32; {len(keys)}] = [",
           wrap([f"0x{c:X}" for c in keys], 12), "];",
           f"/// `(offset << 8) | length` into `{name}_POOL` for each entry of `{name}_CP`.",
           f"pub static {name}_LOC: [u32; {len(loc)}] = [",
           wrap([f"0x{x:X}" for x in loc], 10), "];",
           f"/// Decomposed sequences (canonically ordered), shared between entries.",
           f"pub static {name}_POOL: [char; {len(pool)}] = [",
           wrap([rust_char(c) for c in pool], 10), "];"]
    if name == "COMPAT":
        tags = [raw[c][0] if c in raw else 0 for c in keys]
        out += [f"/// Decomposition type of each entry's own mapping (index into `TAG_NAMES`; 0 = canonical).",
                f"pub static COMPAT_TAG: [u8; {len(tags)}] = [",
                wrap([str(t) for t in tags], 32), "];"]
    return "\n".join(out), len(keys), len(pool)


def generate(data_dir, out_file):
    version = version_of(os.path.join(data_dir, "DerivedNormalizationProps.txt"))
    ccc, raw, assigned, excl, published = load(data_dir)
    canon, compat, comp, flags = derive(ccc, raw, assigned, excl, published)

    # Two-stage tables over [0, LIMIT); everything at or above LIMIT has ccc 0 and
    # only the UNASSIGNED flag (decided separately from a range list).
    last = max(c for c in range(MAX) if ccc[c] or (flags[c] & ~UNASSIGNED))
    limit = (last // BLOCK + 1) * BLOCK
    blocks = {}
    block_list = []
    index = []
    for b in range(limit // BLOCK):
        lo = b * BLOCK
        key = tuple(ccc[lo:lo + BLOCK]) + tuple(flags[lo:lo + BLOCK])
        if key not in blocks:
            blocks[key] = len(block_list)
            block_list.append(key)
        index.append(blocks[key])
    ccc_data = []
    flag_data = []
    for key in block_list:
        ccc_data.extend(key[:BLOCK])
        flag_data.extend(key[BLOCK:])

    # Unassigned code points at or above LIMIT, as ranges.
    unassigned_hi = []
    c = limit
    while c < MAX:
        if not assigned[c] and not (0xD800 <= c < 0xE000):
            s = c
            while c + 1 < MAX and not assigned[c + 1]:
                c += 1
            unassigned_hi.append((s, c))
        c += 1

    comp_keys = sorted(comp)
    # Hangul syllables are algorithmic in src/lib.rs: keep them out of the tables.
    def not_hangul(t):
        return {c: d for c, d in t.items() if not (S_BASE <= c < S_BASE + S_COUNT)}
    canon = not_hangul(canon)
    compat = not_hangul(compat)
    canon_src, n_canon, p_canon = decomposition_table("CANON", canon, raw, "Full canonical decompositions (NFD), Hangul syllables excluded")
    compat_src, n_compat, p_compat = decomposition_table("COMPAT", compat, raw, "Full compatibility decompositions (NFKD), Hangul syllables excluded")

    src = [
        "// @generated by research/unorm/gen_tables.py from the Unicode Character Database",
        f"// {version[0]}.{version[1]}.{version[2]} (UnicodeData.txt, DerivedNormalizationProps.txt,",
        "// extracted/DerivedCombiningClass.txt; pinned in research/unorm/SOURCES.sha256).",
        "// Do not edit: run `make tables` in crates/unorm.",
        "#![allow(clippy::unreadable_literal)]",
        "",
        f"/// Unicode version of these tables.",
        f"pub const UNICODE_VERSION: (u8, u8, u8) = ({version[0]}, {version[1]}, {version[2]});",
        "",
        f"pub const SHIFT: u32 = {SHIFT};",
        f"/// Code points at or above this have combining class 0 and no flags except `UNASSIGNED`.",
        f"pub const LIMIT: u32 = 0x{limit:X};",
        f"/// Block number per {BLOCK} code points below `LIMIT`.",
        f"pub static INDEX: [u16; {len(index)}] = [",
        wrap([str(i) for i in index], 24), "];",
        f"/// Canonical_Combining_Class, {len(block_list)} distinct blocks.",
        f"pub static CCC: [u8; {len(ccc_data)}] = [",
        wrap([str(x) for x in ccc_data], 32), "];",
        "/// Quick check and property flags (bits named in src/lib.rs).",
        f"pub static FLAGS: [u8; {len(flag_data)}] = [",
        wrap([str(x) for x in flag_data], 32), "];",
        "/// Unassigned (General_Category = Cn) ranges at or above `LIMIT`.",
        f"pub static UNASSIGNED_HI: [(u32, u32); {len(unassigned_hi)}] = [",
        wrap([f"(0x{a:X}, 0x{b:X})" for a, b in unassigned_hi], 4), "];",
        "",
        canon_src,
        "",
        compat_src,
        "",
        "/// Names of the decomposition types, indexed by `COMPAT_TAG`.",
        f"pub static TAG_NAMES: [&str; {len(TAGS)}] = [",
        wrap([f'"{t}"' for t in TAGS], 9), "];",
        "",
        "/// Primary composites (excluding Hangul): `(first << 21) | second`, sorted.",
        f"pub static COMP_KEY: [u64; {len(comp_keys)}] = [",
        wrap([f"0x{(a << 21) | b:X}" for a, b in comp_keys], 8), "];",
        "/// The composite for each entry of `COMP_KEY`.",
        f"pub static COMP_VAL: [char; {len(comp_keys)}] = [",
        wrap([rust_char(comp[k]) for k in comp_keys], 10), "];",
        "",
    ]
    with open(out_file, "w", encoding="utf-8", newline="\n") as f:
        f.write("\n".join(src))
    print(f"gen_tables: Unicode {'.'.join(map(str, version))}: LIMIT 0x{limit:X}, {len(block_list)} blocks, "
          f"{n_canon} canonical ({p_canon} pool), {n_compat} compatibility ({p_compat} pool), "
          f"{len(comp_keys)} primary composites, quick checks match DerivedNormalizationProps.txt")


if __name__ == "__main__":
    if len(sys.argv) != 3:
        sys.exit(__doc__)
    generate(sys.argv[1], sys.argv[2])
