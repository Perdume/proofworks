#!/usr/bin/env python3
"""Generate crates/urlguard/src/tables.rs and src/models/py_tables.rs.

Inputs (pinned by sha256; fetch with research/urlguard/fetch.sh):
  Unicode 18.0.0 UCD + UTS #46 IdnaMappingTable 18.0.0 — the version the
  WPT URL suite (url/resources/IdnaTestV2.json) is generated from.
The Python-model tables are taken from the running interpreter itself
(CPython 3.13, unicodedata 15.1.0), because they model *that* interpreter.

usage: gen_tables.py <ucd-dir> <crate-dir>
"""
import hashlib, os, sys, unicodedata

PINS = {
    "IdnaMappingTable.txt": "a03b1eb38032268c696406a83f0972d6a815acd2c8d4151d42ec0fda70ffced1",
    "UnicodeData.txt": "0736451de439ae7baf1425136617da495e09ee5afbe6e394374db7009ea08950",
    "DerivedNormalizationProps.txt": "98ac7f67d985fe781e317f6182e885e94cabb0c314769e6dd73e48b226931ccd",
    "DerivedJoiningType.txt": "e2408ff2c92b175b0f7bf62c989bbb54c7b077528fe31f8d69b96fa09e7d61ed",
    "DerivedBidiClass.txt": "d9e23222522551348ea1ccfbb4f62efbf98982afb95840f8959c08ed992c5607",
}

ucd, crate = sys.argv[1], sys.argv[2]
for f, h in PINS.items():
    got = hashlib.sha256(open(os.path.join(ucd, f), "rb").read()).hexdigest()
    if got != h:
        sys.exit(f"{f}: sha256 {got} != pinned {h}")


def lines(name):
    for raw in open(os.path.join(ucd, name), encoding="utf-8"):
        raw = raw.split("#", 1)[0].strip()
        if raw:
            yield [x.strip() for x in raw.split(";")]


def rng(s):
    if ".." in s:
        a, b = s.split("..")
        return int(a, 16), int(b, 16)
    return int(s, 16), int(s, 16)


def emit_list(out, name, ty, items, per_line=8):
    out.append(f"pub(crate) static {name}: [{ty}; {len(items)}] = [")
    for i in range(0, len(items), per_line):
        out.append("    " + " ".join(f"{x}," for x in items[i:i + per_line]))
    out.append("];")


def rs_str(s):
    o = []
    for ch in s:
        c = ord(ch)
        if ch == '"' or ch == "\\":
            o.append("\\" + ch)
        elif 0x20 <= c < 0x7F:
            o.append(ch)
        else:
            o.append("\\u{%x}" % c)
    return '"' + "".join(o) + '"'


# ---------------------------------------------------------------- IDNA map
ST = {"valid": 0, "mapped": 1, "deviation": 2, "disallowed": 3, "ignored": 4}
idna = []  # (start, end, status, mapping-string)
for f in lines("IdnaMappingTable.txt"):
    a, b = rng(f[0])
    st = f[1]
    m = ""
    if st == "mapped":
        m = "".join(chr(int(x, 16)) for x in f[2].split())
    idna.append((a, b, ST[st], m))
idna.sort()
assert idna[0][0] == 0 and idna[-1][1] == 0x10FFFF
for (a1, b1, *_), (a2, *_r) in zip(idna, idna[1:]):
    assert b1 + 1 == a2, hex(a2)
# merge adjacent ranges with the same status and mapping (deviation keeps
# its code point under nontransitional processing: no mapping needed)
merged = []
for a, b, st, m in idna:
    if merged and merged[-1][2] == st and merged[-1][3] == m and st != 1:
        merged[-1] = (merged[-1][0], b, st, m)
    elif merged and st == 1 and merged[-1][2] == 1 and merged[-1][3] == m:
        merged[-1] = (merged[-1][0], b, st, m)
    else:
        merged.append((a, b, st, m))
blob = []
blob_index = {}
blob_len = 0
starts, vals = [], []
for a, b, st, m in merged:
    off, ln = 0, 0
    if st == 1:
        if m not in blob_index:
            blob_index[m] = blob_len
            blob.append(m)
            blob_len += len(m.encode("utf-8"))
        off, ln = blob_index[m], len(m.encode("utf-8"))
    assert off < (1 << 21) and ln < 256
    starts.append(f"0x{a:X}")
    vals.append(f"0x{(st << 29) | (off << 8) | ln:08X}")

# ---------------------------------------------------------------- UnicodeData
ccc = {}
decomp = {}
marks = set()
cats = {}
for f in lines("UnicodeData.txt"):
    pass
ud = []
for raw in open(os.path.join(ucd, "UnicodeData.txt"), encoding="utf-8"):
    f = raw.rstrip("\n").split(";")
    ud.append(f)
i = 0
while i < len(ud):
    f = ud[i]
    cp = int(f[0], 16)
    name = f[1]
    if name.endswith(", First>"):
        end = int(ud[i + 1][0], 16)
        cps = range(cp, end + 1)
        i += 2
    else:
        cps = [cp]
        i += 1
    for c in cps:
        if f[3] != "0":
            ccc[c] = int(f[3])
        if f[2] in ("Mn", "Mc", "Me"):
            marks.add(c)
        if f[5] and not f[5].startswith("<"):
            decomp[c] = [int(x, 16) for x in f[5].split()]

excl = set()
for f in lines("DerivedNormalizationProps.txt"):
    if f[1] == "Full_Composition_Exclusion":
        a, b = rng(f[0])
        excl.update(range(a, b + 1))

compose = []
for c, d in decomp.items():
    if len(d) == 2 and c not in excl:
        compose.append((d[0], d[1], c))
compose.sort()


def ranges_of(pred_map):
    """pred_map: dict cp->value (value != default). -> [(start,end,value)]"""
    out = []
    for c in sorted(pred_map):
        v = pred_map[c]
        if out and out[-1][1] + 1 == c and out[-1][2] == v:
            out[-1] = (out[-1][0], c, v)
        else:
            out.append((c, c, v))
    return out


ccc_r = ranges_of(ccc)
mark_r = ranges_of({c: 1 for c in marks})

# joining type
jt = {}
JT = {"L": 1, "D": 2, "T": 3, "R": 4}
for f in lines("DerivedJoiningType.txt"):
    if f[1] in JT:
        a, b = rng(f[0])
        for c in range(a, b + 1):
            jt[c] = JT[f[1]]
jt_r = ranges_of(jt)

# bidi class (full coverage incl. defaults for unassigned)
BIDI = ["L", "R", "AL", "AN", "EN", "ES", "CS", "ET", "ON", "BN", "NSM",
        "B", "S", "WS", "LRE", "LRO", "RLE", "RLO", "PDF", "LRI", "RLI", "FSI", "PDI"]
bidi = [0] * 0x110000  # default L
for f in lines("DerivedBidiClass.txt"):
    a, b = rng(f[0])
    v = BIDI.index(f[1])
    for c in range(a, b + 1):
        bidi[c] = v
bidi_starts = []
for c in range(0x110000):
    if c == 0 or bidi[c] != bidi[c - 1]:
        bidi_starts.append((c, bidi[c]))

out = ["// @generated by research/urlguard/gen_tables.py from Unicode 18.0.0.",
       "// Do not edit. Inputs are pinned by sha256 in the generator.",
       "#![allow(clippy::unreadable_literal)]",
       "",
       "/// UTS #46 status in the top 3 bits, mapping offset (21 bits) and length (8 bits).",
       "/// Lookup: last entry of IDNA_START <= code point."]
emit_list(out, "IDNA_START", "u32", starts, 10)
emit_list(out, "IDNA_VAL", "u32", vals, 8)
out.append("pub(crate) static IDNA_MAP: &str = concat!(")
for k in range(0, len(blob), 16):
    out.append("    " + " ".join(rs_str(s) + "," for s in blob[k:k + 16]))
out.append(");")
out.append("/// Canonical combining class != 0: (first, last, class).")
emit_list(out, "CCC", "(u32, u32, u8)", [f"(0x{a:X}, 0x{b:X}, {v})" for a, b, v in ccc_r], 5)
dec = sorted(decomp.items())
out.append("/// Canonical decompositions (not Hangul): (cp, first, second-or-0).")
emit_list(out, "DECOMP", "(u32, u32, u32)",
          [f"(0x{c:X}, 0x{d[0]:X}, 0x{(d[1] if len(d) > 1 else 0):X})" for c, d in dec], 5)
out.append("/// Primary composites: (first, second, composite), sorted.")
emit_list(out, "COMPOSE", "(u32, u32, u32)",
          [f"(0x{a:X}, 0x{b:X}, 0x{c:X})" for a, b, c in compose], 5)
out.append("/// General_Category = Mark (Mn | Mc | Me).")
emit_list(out, "MARK", "(u32, u32)", [f"(0x{a:X}, 0x{b:X})" for a, b, _ in mark_r], 6)
out.append("/// Joining_Type L=1 D=2 T=3 R=4 (others absent).")
emit_list(out, "JOINING", "(u32, u32, u8)", [f"(0x{a:X}, 0x{b:X}, {v})" for a, b, v in jt_r], 5)
out.append("/// Bidi_Class run starts: (first, class index into bidi::Class).")
emit_list(out, "BIDI", "(u32, u8)", [f"(0x{a:X}, {v})" for a, v in bidi_starts], 8)
os.makedirs(os.path.join(crate, "src"), exist_ok=True)
open(os.path.join(crate, "src", "tables.rs"), "w").write("\n".join(out) + "\n")

# ---------------------------------------------------------------- Python model
assert sys.version_info[:2] == (3, 13), sys.version
assert unicodedata.unidata_version == "15.1.0"
low = []
for c in range(0x110000):
    if 0xD800 <= c <= 0xDFFF:
        continue
    s = chr(c)
    l = s.lower()
    if l != s:
        low.append((c, l))
danger = []
for c in range(0x80, 0x110000):
    if 0xD800 <= c <= 0xDFFF:
        continue
    n = unicodedata.normalize("NFKC", chr(c))
    if any(x in n for x in "/?#@:"):
        danger.append(c)
# Final_Sigma context of str.lower(): U+03A3 lowers to U+03C2 when preceded
# by cased (skipping case-ignorable) and not followed by cased (same skip).
# CPython does not expose Cased / Case_Ignorable, so probe them through
# lower() itself:  T1 = ("A"+c+"\u03a3") ends in final sigma <=> CI or Cased,
# T2 = (c+"\u03a3") ends in final sigma <=> !CI and Cased.
# Cased only matters for code points that are not case-ignorable.
ci, cased = [], []
for c in range(0x110000):
    if 0xD800 <= c <= 0xDFFF:
        continue
    ch = chr(c)
    t1 = ("A" + ch + "\u03a3").lower().endswith("\u03c2")
    t2 = (ch + "\u03a3").lower().endswith("\u03c2")
    if t1 and not t2:
        ci.append(c)
    elif t2:
        cased.append(c)


def runs(cps):
    out = []
    for c in cps:
        if out and out[-1][1] + 1 == c:
            out[-1][1] = c
        else:
            out.append([c, c])
    return out


# multi-char lowercase results are rare; store simple ones as delta runs
py = ["// @generated by research/urlguard/gen_tables.py from CPython "
      f"{sys.version.split()[0]} (unicodedata {unicodedata.unidata_version}).",
      "// Do not edit. These model the interpreter itself, not the current Unicode.",
      "#![allow(clippy::unreadable_literal)]", ""]
single = [(c, l) for c, l in low if len(l) == 1]
multi = [(c, l) for c, l in low if len(l) != 1]
py.append("/// str.lower() for code points that lower to one code point: (cp, lower).")
emit_list(py, "PY_LOWER1", "(u32, u32)", [f"(0x{c:X}, 0x{ord(l):X})" for c, l in single], 6)
py.append("/// str.lower() that expands: (cp, lower string).")
emit_list(py, "PY_LOWERN", "(u32, &str)", [f"(0x{c:X}, {rs_str(l)})" for c, l in multi], 4)
py.append("/// Case_Ignorable as CPython's Final_Sigma rule sees it.")
emit_list(py, "PY_CASE_IGNORABLE", "(u32, u32)", [f"(0x{a:X}, 0x{b:X})" for a, b in runs(ci)], 6)
py.append("/// Cased (among code points that are not case-ignorable).")
emit_list(py, "PY_CASED", "(u32, u32)", [f"(0x{a:X}, 0x{b:X})" for a, b in runs(cased)], 6)
py.append("/// Non-ASCII code points whose NFKC contains one of / ? # @ : (urllib _checknetloc).")
emit_list(py, "PY_NFKC_DELIM", "u32", [f"0x{c:X}" for c in danger], 10)
os.makedirs(os.path.join(crate, "src", "models"), exist_ok=True)
open(os.path.join(crate, "src", "models", "py_tables.rs"), "w").write("\n".join(py) + "\n")
print(f"idna ranges {len(starts)} (from {len(idna)}), map blob {blob_len} B; ccc {len(ccc_r)}; "
      f"decomp {len(dec)}; compose {len(compose)}; marks {len(mark_r)}; joining {len(jt_r)}; "
      f"bidi runs {len(bidi_starts)}; py lower {len(single)}+{len(multi)}; py nfkc-delim {len(danger)}; "
      f"py case-ignorable runs {len(runs(ci))}; py cased runs {len(runs(cased))}")
