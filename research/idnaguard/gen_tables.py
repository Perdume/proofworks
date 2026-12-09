#!/usr/bin/env python3
"""Generate crates/idnaguard/src/tables/*.rs from the pinned upstream data.

Usage: gen_tables.py DATA_DIR OUT_DIR

DATA_DIR holds the files listed in SOURCES.sha256 (fetch.sh downloads them and
checks the hashes). The output is deterministic: running this twice gives the
same bytes, and `make tables-check` diffs a fresh run against the checked-in
tables.

Everything is taken from the official files, never from the Python runtime's
own Unicode database (which is older than the IDNA tables):

  Unicode 18.0.0  IdnaMappingTable.txt, Idna2008.txt, UnicodeData.txt,
                  DerivedNormalizationProps.txt, DerivedCombiningClass.txt,
                  DerivedBidiClass.txt, DerivedJoiningType.txt,
                  DerivedGeneralCategory.txt, Scripts.txt
  Unicode 3.2.0   UnicodeData-3.2.0.txt, CompositionExclusions-3.2.0.txt
                  (the normalization version that IDNA2003 / RFC 3491 pins)
  RFC 3454        stringprep tables A.1, B.1, B.2, C.*, D.1, D.2
"""
import hashlib
import os
import re
import sys

MAX = 0x110000


def data_lines(path):
    for raw in open(path, encoding="utf-8"):
        line = raw.split("#", 1)[0].strip()
        if line:
            yield [f.strip() for f in line.split(";")]


def cp_range(field):
    if ".." in field:
        a, b = field.split("..")
        return int(a, 16), int(b, 16)
    v = int(field, 16)
    return v, v


def parse_property(path, default, aliases=None):
    """Per-code-point property from a UCD property file, honouring @missing."""
    vals = [default] * MAX
    # @missing lines first (they appear in comments)
    for raw in open(path, encoding="utf-8"):
        m = re.match(r"#\s*@missing:\s*([0-9A-F.]+)\s*;\s*(\S+)", raw)
        if m:
            a, b = cp_range(m.group(1))
            v = m.group(2)
            if aliases:
                v = aliases.get(v, v)
            for c in range(a, b + 1):
                vals[c] = v
    for f in data_lines(path):
        a, b = cp_range(f[0])
        v = f[1]
        if aliases:
            v = aliases.get(v, v)
        for c in range(a, b + 1):
            vals[c] = v
    return vals


def sha256(path):
    return hashlib.sha256(open(path, "rb").read()).hexdigest()


# ---------------------------------------------------------------- emitters

def to_ranges(vals):
    """Run-length: list of (start, value) covering 0..MAX."""
    out = []
    prev = object()
    for c, v in enumerate(vals):
        if v != prev:
            out.append((c, v))
            prev = v
    return out


def fmt_u32_array(name, xs, per_line=12, vis="pub(crate) "):
    s = [f"{vis}static {name}: [u32; {len(xs)}] = ["]
    for i in range(0, len(xs), per_line):
        s.append("    " + ", ".join(f"0x{x:X}" for x in xs[i:i + per_line]) + ",")
    s.append("];")
    return "\n".join(s)


def fmt_u8_array(name, xs, per_line=24, vis="pub(crate) "):
    s = [f"{vis}static {name}: [u8; {len(xs)}] = ["]
    for i in range(0, len(xs), per_line):
        s.append("    " + ", ".join(str(x) for x in xs[i:i + per_line]) + ",")
    s.append("];")
    return "\n".join(s)


def fmt_u64_array(name, xs, per_line=6, vis="pub(crate) "):
    s = [f"{vis}static {name}: [u64; {len(xs)}] = ["]
    for i in range(0, len(xs), per_line):
        s.append("    " + ", ".join(f"0x{x:X}" for x in xs[i:i + per_line]) + ",")
    s.append("];")
    return "\n".join(s)


def rust_str(name, s, vis="pub(crate) "):
    out = [f"{vis}static {name}: &str = \""]
    line = ""
    for ch in s:
        c = ord(ch)
        if 0x20 < c < 0x7F and ch not in '"\\':
            piece = ch
        else:
            piece = f"\\u{{{c:X}}}"
        line += piece
        if len(line) > 90:
            out.append(line + "\\")
            line = ""
    out.append(line + "\";")
    # join: first line ends with opening quote; continuation lines use `\` newline escapes
    text = out[0] + "\\\n" + "\n".join(out[1:])
    return text


def block_index(name, starts, shift=8):
    """BLOCK[b] = index of the range holding code point b << shift; a lookup
    binary-searches only STARTS[BLOCK[b] ..= BLOCK[b + 1]]."""
    import bisect
    n = (MAX >> shift) + 1
    idx = [bisect.bisect_right(starts, b << shift) - 1 for b in range(n)]
    assert max(idx) < 65536
    s = [f"// Block index (shift {shift}): {n} entries.",
         f"pub(crate) static {name}: [u16; {n}] = ["]
    for i in range(0, n, 16):
        s.append("    " + ", ".join(str(x) for x in idx[i:i + 16]) + ",")
    s.append("];")
    return "\n".join(s) + "\n"


def value_table(prefix, vals, enc, doc):
    """Range table: STARTS (u32) + VALUES (u8)."""
    rs = to_ranges(vals)
    starts = [r[0] for r in rs]
    values = [enc[r[1]] for r in rs]
    return (f"// {doc}: {len(rs)} ranges.\n"
            + fmt_u32_array(f"{prefix}_STARTS", starts) + "\n"
            + fmt_u8_array(f"{prefix}_VALUES", values) + "\n")


def set_table(name, member, doc):
    """Boundary list: code point c is in the set iff the number of entries <= c is odd."""
    bounds = []
    inside = False
    for c in range(MAX):
        m = member[c]
        if m != inside:
            bounds.append(c)
            inside = m
    return f"// {doc}: {len(bounds) // 2 + len(bounds) % 2} ranges.\n" + fmt_u32_array(name, bounds) + "\n"


class Pool:
    """A string pool addressed by (byte offset, byte length)."""

    def __init__(self):
        self.buf = []
        self.size = 0
        self.index = {}

    def add(self, s):
        if s in self.index:
            return self.index[s]
        off = self.size
        b = s.encode("utf-8")
        self.buf.append(s)
        self.size += len(b)
        self.index[s] = (off, len(b))
        return self.index[s]

    def text(self):
        return "".join(self.buf)


HEADER = """// @generated by research/idnaguard/gen_tables.py -- do not edit.
// Sources (sha256):
{sources}
// Regenerate with `make tables` in crates/idnaguard; `make tables-check` diffs.
#![allow(clippy::unreadable_literal)]
"""


def header(srcs, data_dir):
    lines = []
    for s in srcs:
        lines.append(f"//   {s}  {sha256(os.path.join(data_dir, s))}")
    return HEADER.format(sources="\n".join(lines))


# ---------------------------------------------------------------- Unicode 18 NFC

def load_unicode_data(path):
    """name/category/ccc/decomposition per code point (ranges expanded)."""
    gc = {}
    ccc = {}
    dec = {}
    first = None
    for f in data_lines(path):
        cp = int(f[0], 16)
        name = f[1]
        if name.endswith(", First>"):
            first = (cp, f)
            continue
        if name.endswith(", Last>"):
            a, ff = first
            for c in range(a, cp + 1):
                gc[c] = ff[2]
                ccc[c] = int(ff[3])
            continue
        gc[cp] = f[2]
        ccc[cp] = int(f[3])
        if f[5]:
            parts = f[5].split()
            compat = parts[0].startswith("<")
            if compat:
                parts = parts[1:]
            dec[cp] = (compat, [int(p, 16) for p in parts])
    return gc, ccc, dec


S_BASE, L_BASE, V_BASE, T_BASE = 0xAC00, 0x1100, 0x1161, 0x11A7
L_COUNT, V_COUNT, T_COUNT = 19, 21, 28
N_COUNT = V_COUNT * T_COUNT
S_COUNT = L_COUNT * N_COUNT


def full_decomp(cp, dec, compat):
    if S_BASE <= cp < S_BASE + S_COUNT:
        s = cp - S_BASE
        out = [L_BASE + s // N_COUNT, V_BASE + (s % N_COUNT) // T_COUNT]
        t = T_BASE + s % T_COUNT
        if t != T_BASE:
            out.append(t)
        return out
    d = dec.get(cp)
    if d is None or (d[0] and not compat):
        return [cp]
    out = []
    for c in d[1]:
        out.extend(full_decomp(c, dec, compat))
    return out


def gen_ucd(data_dir, out_dir):
    gc, ccc, dec = load_unicode_data(os.path.join(data_dir, "UnicodeData.txt"))
    # Cross-check ccc against DerivedCombiningClass.
    dccc = parse_property(os.path.join(data_dir, "DerivedCombiningClass.txt"), "0", {"Not_Reordered": "0"})
    ccc_vals = [int(v) for v in dccc]
    for c, v in ccc.items():
        assert ccc_vals[c] == v, hex(c)

    # Full_Composition_Exclusion and NFC_Quick_Check != Yes
    fce = [False] * MAX
    nfc_qc_not_yes = [False] * MAX
    for f in data_lines(os.path.join(data_dir, "DerivedNormalizationProps.txt")):
        if f[1] == "Full_Composition_Exclusion":
            a, b = cp_range(f[0])
            for c in range(a, b + 1):
                fce[c] = True
        if f[1] == "NFC_QC":
            a, b = cp_range(f[0])
            assert f[2] in ("N", "M")
            for c in range(a, b + 1):
                nfc_qc_not_yes[c] = True

    # canonical full decompositions (not Hangul: algorithmic in code)
    pool = Pool()
    decomp = []
    for cp in sorted(dec):
        compat, _ = dec[cp]
        if compat:
            continue
        d = full_decomp(cp, dec, False)
        off, ln = pool.add("".join(map(chr, d)))
        assert off < (1 << 16) and ln < 256
        decomp.append((cp, off, ln))
    comps = []
    for cp in sorted(dec):
        compat, parts = dec[cp]
        if compat or len(parts) != 2 or fce[cp]:
            continue
        comps.append(((parts[0] << 21) | parts[1], cp))
    comps.sort()

    # General_Category=Mark
    dgc = parse_property(os.path.join(data_dir, "DerivedGeneralCategory.txt"), "Cn")
    mark = [v in ("Mn", "Mc", "Me") for v in dgc]

    # Bidi_Class
    bidi_names = ["L", "R", "AL", "AN", "EN", "ES", "CS", "ET", "ON", "BN", "NSM",
                  "B", "S", "WS", "LRE", "LRO", "RLE", "RLO", "PDF", "LRI", "RLI", "FSI", "PDI"]
    long_to_short = {
        "Left_To_Right": "L", "Right_To_Left": "R", "Arabic_Letter": "AL", "Arabic_Number": "AN",
        "European_Number": "EN", "European_Separator": "ES", "Common_Separator": "CS",
        "European_Terminator": "ET", "Other_Neutral": "ON", "Boundary_Neutral": "BN",
        "Nonspacing_Mark": "NSM", "Paragraph_Separator": "B", "Segment_Separator": "S",
        "White_Space": "WS", "Left_To_Right_Embedding": "LRE", "Left_To_Right_Override": "LRO",
        "Right_To_Left_Embedding": "RLE", "Right_To_Left_Override": "RLO",
        "Pop_Directional_Format": "PDF", "Left_To_Right_Isolate": "LRI",
        "Right_To_Left_Isolate": "RLI", "First_Strong_Isolate": "FSI", "Pop_Directional_Isolate": "PDI",
    }
    bidi = parse_property(os.path.join(data_dir, "DerivedBidiClass.txt"), "L", long_to_short)
    bidi_enc = {n: i for i, n in enumerate(bidi_names)}

    # Joining_Type
    jt_long = {"Non_Joining": "U", "Join_Causing": "C", "Dual_Joining": "D", "Left_Joining": "L",
               "Right_Joining": "R", "Transparent": "T"}
    jt = parse_property(os.path.join(data_dir, "DerivedJoiningType.txt"), "U", jt_long)
    jt_enc = {"U": 0, "C": 1, "D": 2, "L": 3, "R": 4, "T": 5}

    # Scripts used by CONTEXTO rules
    scripts = parse_property(os.path.join(data_dir, "Scripts.txt"), "Unknown")
    sc_enc = {"Greek": 1, "Hebrew": 2, "Hiragana": 3, "Katakana": 4, "Han": 5}
    sc_vals = [s if s in sc_enc else "Other" for s in scripts]
    sc_enc["Other"] = 0

    srcs = ["UnicodeData.txt", "DerivedNormalizationProps.txt", "DerivedCombiningClass.txt",
            "DerivedGeneralCategory.txt", "DerivedBidiClass.txt", "DerivedJoiningType.txt", "Scripts.txt"]
    out = [header(srcs, data_dir)]
    out.append("//! Unicode 18.0.0 character properties: NFC data, General_Category=Mark,\n"
               "//! Bidi_Class, Joining_Type and the scripts the CONTEXTO rules name.\n")
    out.append(value_table("CCC", ccc_vals, {v: v for v in set(ccc_vals)}, "Canonical_Combining_Class"))
    out.append(f"// Full canonical decompositions (Hangul is algorithmic): {len(decomp)} entries.\n")
    out.append(fmt_u32_array("DECOMP_CP", [d[0] for d in decomp]))
    out.append(fmt_u32_array("DECOMP_LOC", [(d[1] << 8) | d[2] for d in decomp]))
    out.append(rust_str("DECOMP_POOL", pool.text()))
    out.append(f"// Primary composites, key = first << 21 | second: {len(comps)} pairs.\n")
    out.append(fmt_u64_array("COMP_KEY", [k for k, _ in comps]))
    out.append(fmt_u32_array("COMP_VAL", [v for _, v in comps]))
    out.append(set_table("NFC_QC_NOT_YES", nfc_qc_not_yes, "NFC_Quick_Check = No or Maybe"))
    nfc_unsafe = [nfc_qc_not_yes[c] or ccc_vals[c] != 0 for c in range(MAX)]
    out.append(set_table("NFC_UNSAFE", nfc_unsafe, "NFC_Quick_Check != Yes or Canonical_Combining_Class != 0"))
    out.append(set_table("MARK", mark, "General_Category=Mark (Mn, Mc, Me)"))
    out.append("// Bidi_Class order: " + ", ".join(bidi_names) + "\n")
    out.append(value_table("BIDI", bidi, bidi_enc, "Bidi_Class"))
    out.append("// Joining_Type order: U, C, D, L, R, T\n")
    out.append(value_table("JT", jt, jt_enc, "Joining_Type"))
    out.append("// Script: 0 other, 1 Greek, 2 Hebrew, 3 Hiragana, 4 Katakana, 5 Han\n")
    out.append(value_table("SCRIPT", sc_vals, sc_enc, "Script (CONTEXTO subset)"))
    write(out_dir, "ucd.rs", "\n".join(out))
    return {"ccc": ccc_vals, "dec": dec, "fce": fce}


# ---------------------------------------------------------------- UTS-46 mapping

def gen_uts46(data_dir, out_dir):
    path = os.path.join(data_dir, "IdnaMappingTable.txt")
    status = [None] * MAX
    mapping = [None] * MAX
    for f in data_lines(path):
        a, b = cp_range(f[0])
        st = f[1]
        m = None
        if len(f) > 2 and f[2] != "":
            m = "".join(chr(int(x, 16)) for x in f[2].split())
        elif st in ("mapped", "deviation"):
            m = ""
        for c in range(a, b + 1):
            assert status[c] is None
            status[c] = st
            mapping[c] = m
    assert all(s is not None for s in status), "mapping table must cover every code point"

    # Encode: tag in bits 0..2
    #   0 valid, 1 ignored, 2 deviation (pool mapping), 3 disallowed,
    #   4 mapped (pool mapping: offset << 8 | len << 3),
    #   5 mapped single code point with constant delta (delta in bits 3.., two's complement)
    pool = Pool()
    entries = []  # (start, data)

    def enc(c):
        st = status[c]
        if st == "valid":
            return 0
        if st == "ignored":
            return 1
        if st == "disallowed":
            return 3
        m = mapping[c]
        off, ln = pool.add(m)
        assert ln < 256 and off < (1 << 21)
        return (off << 11) | (ln << 3) | (2 if st == "deviation" else 4)

    c = 0
    while c < MAX:
        st = status[c]
        e_same = c + 1
        while e_same < MAX and status[e_same] == st and mapping[e_same] == mapping[c]:
            e_same += 1
        if st == "mapped" and len(mapping[c]) == 1:
            delta = ord(mapping[c]) - c
            e_delta = c + 1
            while (e_delta < MAX and status[e_delta] == "mapped"
                   and len(mapping[e_delta]) == 1 and ord(mapping[e_delta]) - e_delta == delta):
                e_delta += 1
            if e_delta >= e_same:
                entries.append((c, ((delta & ((1 << 29) - 1)) << 3) | 5))
                c = e_delta
                continue
        entries.append((c, enc(c)))
        c = e_same
    # merge identical adjacent entries
    merged = []
    for s, d in entries:
        if merged and merged[-1][1] == d and (d & 7) != 5:
            continue
        merged.append((s, d))

    out = [header(["IdnaMappingTable.txt"], data_dir)]
    out.append("//! UTS #46 18.0.0 IDNA mapping table (section 5).\n"
               "//! DATA tag (bits 0..2): 0 valid, 1 ignored, 2 deviation, 3 disallowed,\n"
               "//! 4 mapped (pool offset << 11 | byte length << 3), 5 mapped by a constant\n"
               "//! code point delta (signed, bits 3..32).\n")
    out.append(f"// {len(merged)} ranges, string pool {pool.size} bytes.\n")
    out.append(fmt_u32_array("STARTS", [m[0] for m in merged]))
    out.append(block_index("BLOCK", [m[0] for m in merged]))
    out.append(fmt_u32_array("DATA", [m[1] for m in merged]))
    out.append(rust_str("POOL", pool.text()))
    write(out_dir, "uts46.rs", "\n".join(out))
    return status, mapping


# ---------------------------------------------------------------- IDNA2008

def gen_idna2008(data_dir, out_dir):
    cat = parse_property(os.path.join(data_dir, "Idna2008.txt"), "UNASSIGNED")
    enc = {"PVALID": 0, "CONTEXTJ": 1, "CONTEXTO": 2, "DISALLOWED": 3, "UNASSIGNED": 4}
    out = [header(["Idna2008.txt"], data_dir)]
    out.append("//! RFC 5892 derived property (IDNA2008_Category) for Unicode 18.0.0.\n"
               "//! 0 PVALID, 1 CONTEXTJ, 2 CONTEXTO, 3 DISALLOWED, 4 UNASSIGNED.\n")
    out.append(value_table("CAT", cat, enc, "IDNA2008_Category"))
    write(out_dir, "idna2008.rs", "\n".join(out))


# ---------------------------------------------------------------- IDNA2003 (Unicode 3.2 + RFC 3454)

def rfc3454_tables(path):
    tables = {}
    cur = None
    for raw in open(path, encoding="utf-8"):
        m = re.match(r"\s*----- Start Table (\S+) -----", raw)
        if m:
            cur = m.group(1)
            tables[cur] = []
            continue
        if re.match(r"\s*----- End Table", raw):
            cur = None
            continue
        if cur is None:
            continue
        m = re.match(r"^   ([0-9A-F]{4,6})(?:-([0-9A-F]{4,6}))?(?:;\s*([0-9A-F ]*);)?", raw)
        if not m:
            continue
        a = int(m.group(1), 16)
        b = int(m.group(2), 16) if m.group(2) else a
        mp = None
        if m.group(3) is not None:
            mp = [int(x, 16) for x in m.group(3).split()]
        tables[cur].append((a, b, mp))
    return tables


def gen_idna2003(data_dir, out_dir):
    t = rfc3454_tables(os.path.join(data_dir, "rfc3454.txt"))
    for name in ["A.1", "B.1", "B.2", "C.1.2", "C.2.2", "C.3", "C.4", "C.5", "C.6", "C.7", "C.8", "C.9", "D.1", "D.2"]:
        assert t.get(name), name
    gc32, ccc32, dec32 = load_unicode_data(os.path.join(data_dir, "UnicodeData-3.2.0.txt"))
    excl = set()
    for f in data_lines(os.path.join(data_dir, "CompositionExclusions-3.2.0.txt")):
        excl.add(int(f[0], 16))

    def member(names):
        m = [False] * MAX
        for n in names:
            for a, b, _ in t[n]:
                for c in range(a, b + 1):
                    m[c] = True
        return m

    b1 = member(["B.1"])
    b2 = {}
    for a, b, mp in t["B.2"]:
        assert a == b and mp is not None
        b2[a] = mp

    def nfkd32(cps):
        out = []
        for c in cps:
            out.extend(full_decomp(c, dec32, True))
        return out

    # per code point: X(cp) = NFKD_3.2(B2(cp)), or "" for B.1
    pool = Pool()
    entries = []
    for c in range(MAX):
        if 0xD800 <= c < 0xE000:
            continue
        if b1[c]:
            x = []
        else:
            x = nfkd32(b2.get(c, [c]))
        if x == [c]:
            continue
        if S_BASE <= c < S_BASE + S_COUNT:
            continue  # Hangul: algorithmic in code
        off, ln = pool.add("".join(map(chr, x)))
        assert off < (1 << 24) and ln < 256
        entries.append((c, (off << 8) | ln))

    ccc_vals = [0] * MAX
    for c, v in ccc32.items():
        ccc_vals[c] = v

    # composition pairs for 3.2: canonical 2-decompositions minus exclusions,
    # singletons, and non-starter decompositions.
    comps = []
    for cp in sorted(dec32):
        compat, parts = dec32[cp]
        if compat or len(parts) != 2 or cp in excl:
            continue
        if ccc32.get(cp, 0) != 0 or ccc32.get(parts[0], 0) != 0:
            continue
        comps.append(((parts[0] << 21) | parts[1], cp))
    comps.sort()

    prohibited = member(["C.1.2", "C.2.2", "C.3", "C.4", "C.5", "C.6", "C.7", "C.8", "C.9"])
    unassigned = member(["A.1"])
    randal = member(["D.1"])
    lcat = member(["D.2"])

    out = [header(["rfc3454.txt", "UnicodeData-3.2.0.txt", "CompositionExclusions-3.2.0.txt"], data_dir)]
    out.append("//! IDNA2003 data: RFC 3454 stringprep tables (nameprep profile, RFC 3491)\n"
               "//! and Unicode 3.2.0 normalization data.\n")
    out.append(f"// Nameprep map composed with NFKD 3.2: X(cp) = NFKD(B.2(cp)), B.1 -> empty.\n"
               f"// {len(entries)} entries (Hangul syllables are algorithmic), pool {pool.size} bytes.\n")
    out.append(fmt_u32_array("MAP_CP", [e[0] for e in entries]))
    out.append(fmt_u32_array("MAP_LOC", [e[1] for e in entries]))
    out.append(rust_str("MAP_POOL", pool.text()))
    out.append(value_table("CCC32", ccc_vals, {v: v for v in set(ccc_vals)}, "Canonical_Combining_Class 3.2"))
    out.append(f"// Unicode 3.2 primary composites: {len(comps)} pairs.\n")
    out.append(fmt_u64_array("COMP32_KEY", [k for k, _ in comps]))
    out.append(fmt_u32_array("COMP32_VAL", [v for _, v in comps]))
    out.append(set_table("PROHIBITED", prohibited, "Tables C.1.2, C.2.2, C.3-C.9"))
    out.append(set_table("UNASSIGNED32", unassigned, "Table A.1 (unassigned in Unicode 3.2)"))
    out.append(set_table("RANDAL", randal, "Table D.1 (RandALCat)"))
    out.append(set_table("LCAT", lcat, "Table D.2 (LCat)"))
    write(out_dir, "idna2003.rs", "\n".join(out))


def write(out_dir, name, text):
    if not text.endswith("\n"):
        text += "\n"
    with open(os.path.join(out_dir, name), "w", encoding="utf-8", newline="\n") as fh:
        fh.write(text)
    print(f"wrote {name}: {len(text.encode())} bytes")


def main():
    data_dir, out_dir = sys.argv[1], sys.argv[2]
    gen_ucd(data_dir, out_dir)
    gen_uts46(data_dir, out_dir)
    gen_idna2008(data_dir, out_dir)
    gen_idna2003(data_dir, out_dir)


if __name__ == "__main__":
    main()
