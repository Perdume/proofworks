#!/usr/bin/env python3
"""Derive the checked-in conformance corpora from the upstream suites.

  WPT url/resources/urltestdata.json        -> tests/data/wpt-urltestdata.tsv
  WPT url/resources/IdnaTestV2.json, toascii.json -> tests/data/wpt-idna.tsv
  Unicode 18.0.0 idna/IdnaTestV2.txt        -> tests/data/uts46-conformance.tsv

TSV fields are escaped: \\\\ \\t \\n \\r and \\u{X} for other controls. A
JSON string with a lone surrogate becomes U+FFFD (USVString conversion, what
`new URL()` does to its argument).

usage: gen_corpus.py <download-dir> <crate-dir>
"""
import hashlib, json, os, re, sys

dl, crate = sys.argv[1], sys.argv[2]
PINS = {
    "urltestdata.json": "b0e70aba2841c8c173381b0c5298a2905188742782d2373ef7254b7f5253f13f",
    "IdnaTestV2.json": "84de621e5239676e59e5a3e68ef3e2b1acde9da5480a633d2ef446ef03238b76",
    "toascii.json": "644eba9d5b593df8095cfa307222f3014542ff9cc02d555f8e5660059d80470f",
    "urltestdata-javascript-only.json": "a8190440b57604ea04d7fe4528617eb51ecdc7e993f9a89aaa222aad43f1fdb2",
    "IdnaTestV2.txt": "0236b75c5b20dfd857b3b5cf75509887959d6ab00d6c7bda9b7dc3df518c1fde",
}
for f, h in PINS.items():
    got = hashlib.sha256(open(os.path.join(dl, f), "rb").read()).hexdigest()
    if got != h:
        sys.exit(f"{f}: sha256 {got} != pinned {h}")


def usv(s):
    return s.encode("utf-16", "surrogatepass").decode("utf-16", "replace")


def esc(s):
    if s is None:
        return "\\N"
    o = []
    for ch in usv(s):
        c = ord(ch)
        if ch == "\\":
            o.append("\\\\")
        elif ch == "\t":
            o.append("\\t")
        elif ch == "\n":
            o.append("\\n")
        elif ch == "\r":
            o.append("\\r")
        elif c < 0x20 or c == 0x7F or 0x80 <= c <= 0x9F or c in (0x2028, 0x2029, 0x85):
            o.append("\\u{%x}" % c)
        else:
            o.append(ch)
    r = "".join(o)
    # a row must never look like a "#" comment line
    return "\\u{23}" + r[1:] if r.startswith("#") else r


out = os.path.join(crate, "tests", "data")
os.makedirs(out, exist_ok=True)

# ---- urltestdata
FIELDS = ["href", "protocol", "username", "password", "host", "hostname", "port",
          "pathname", "search", "hash", "origin"]
rows = 0
with open(os.path.join(out, "wpt-urltestdata.tsv"), "w", encoding="utf-8") as w:
    w.write("# derived from WPT url/resources/urltestdata.json sha256 " + PINS["urltestdata.json"] + "\n")
    w.write("# and WPT url/resources/urltestdata-javascript-only.json sha256 " + PINS["urltestdata-javascript-only.json"] + "\n")
    w.write("# input\tbase\tFAIL | " + " ".join(FIELDS) + "  (\\N = null/absent)\n")
    entries = json.load(open(os.path.join(dl, "urltestdata.json"), encoding="utf-8"))
    entries += json.load(open(os.path.join(dl, "urltestdata-javascript-only.json"), encoding="utf-8"))
    for e in entries:
        if isinstance(e, str):
            continue
        cols = [esc(e["input"]), esc(e.get("base"))]
        if e.get("failure"):
            cols.append("FAIL")
        else:
            cols.append("OK")
            cols += [esc(e.get(k)) for k in FIELDS]
        w.write("\t".join(cols) + "\n")
        rows += 1
print("wpt-urltestdata.tsv", rows)

# ---- WPT IDNA through the URL parser (host of https://<input>/x)
rows = 0
with open(os.path.join(out, "wpt-idna.tsv"), "w", encoding="utf-8") as w:
    w.write("# derived from WPT url/resources/IdnaTestV2.json sha256 " + PINS["IdnaTestV2.json"] + "\n")
    w.write("# and WPT url/resources/toascii.json sha256 " + PINS["toascii.json"] + "\n")
    w.write("# input\texpected host of new URL('https://' + input + '/x'), \\N = must fail\n")
    for name in ("IdnaTestV2.json", "toascii.json"):
        for e in json.load(open(os.path.join(dl, name), encoding="utf-8")):
            if isinstance(e, str) or e["input"] == "":
                continue
            w.write(esc(e["input"]) + "\t" + esc(e["output"]) + "\n")
            rows += 1
print("wpt-idna.tsv", rows)

# ---- UTS #46 conformance (Unicode IdnaTestV2.txt), WHATWG option set
IGNORED = {"V2", "V3", "U1", "A4_1", "A4_2", "X4_2"}


def unesc(s):
    s = re.sub(r"\\x\{([0-9A-Fa-f]+)\}", lambda m: chr(int(m.group(1), 16)), s)
    s = re.sub(r"\\u([0-9A-Fa-f]{4})", lambda m: chr(int(m.group(1), 16)), s)
    return s


def status(s):
    s = s.strip()
    if not s:
        return None
    return set(x.strip() for x in s.strip("[]").split(",") if x.strip())


rows = skipped = 0
with open(os.path.join(out, "uts46-conformance.tsv"), "w", encoding="utf-8") as w:
    w.write("# derived from Unicode 18.0.0 idna/IdnaTestV2.txt sha256 " + PINS["IdnaTestV2.txt"] + "\n")
    w.write("# input\texpected UTS46 ToASCII (nontransitional, CheckHyphens/STD3/DnsLength off), \\N = error\n")
    for line in open(os.path.join(dl, "IdnaTestV2.txt"), encoding="utf-8"):
        line = line.split("#", 1)[0]
        if not line.strip():
            continue
        c = [x.strip() for x in line.split(";")]
        src = unesc(c[0])
        if src == '""':
            src = ""
        to_uni = src if c[1] == "" else unesc(c[1])
        if to_uni == '""':
            to_uni = ""
        uni_st = status(c[2]) or set()
        to_ascii = to_uni if c[3] == "" else unesc(c[3])
        if to_ascii == '""':
            to_ascii = ""
        st = status(c[4])
        if st is None:
            st = uni_st
        if any(0xD800 <= ord(ch) <= 0xDFFF for ch in src):
            skipped += 1
            continue
        errs = st - IGNORED
        w.write(esc(src) + "\t" + (esc(None) if errs else esc(to_ascii)) + "\n")
        rows += 1
print("uts46-conformance.tsv", rows, "skipped (lone surrogates)", skipped)
