#!/usr/bin/env python3
# Round 33 - crates/cbor corpus generator.
#
# Reads the official CBOR test vectors (RFC 8949 Appendix A, as published in
# the cbor/test-vectors repo) from research/round33/cbor/suite/appendix_a.json
# and emits crates/cbor/tests/corpus.rs.
#
# Oracle strategy (decode + deterministic encode in one check):
#   For every vector: decode(hex) MUST succeed -> value V.
#     (1) encode(V) == canon_hex  (byte-exact deterministic re-encoding)
#         - roundtrip:true  -> canon_hex == the vector's own hex (preferred form)
#         - roundtrip:false -> canon_hex == the Core-Deterministic (RFC 8949
#           §4.2) form the non-preferred input canonicalizes to (derived below).
#     (2) if an EDN (diagnostic) string is safe to compare, edn(V) == that.
#         EDN is compared only where it reflects the DECODED value: the suite's
#         `diagnostic` field for roundtrip:true items, or an EDN computed from
#         the suite's float-free `decoded` value. Floats are pinned by (1).
#
# Run from anywhere:  python3 -I research/round33/cbor/gen.py
import json, os, sys

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.join(HERE, "..", "..", "..")
SUITE = os.path.join(HERE, "suite", "appendix_a.json")
OUT = os.path.join(ROOT, "crates", "cbor", "tests", "corpus.rs")

# The 17 non-preferred (roundtrip:false) vectors and the Core-Deterministic
# (RFC 8949 §4.2.1: shortest ints/floats, definite length, bytewise-sorted map
# keys) form each canonicalizes to. Derived by hand from the spec rules and
# cross-checked against the roundtrip:true vectors that share those encodings.
FALSE_CANON = {
    "fa7f800000": "f97c00",                      # Inf  f32 -> f16
    "fa7fc00000": "f97e00",                      # NaN  f32 -> f16
    "faff800000": "f9fc00",                      # -Inf f32 -> f16
    "fb7ff0000000000000": "f97c00",              # Inf  f64 -> f16
    "fb7ff8000000000000": "f97e00",              # NaN  f64 -> f16
    "fbfff0000000000000": "f9fc00",              # -Inf f64 -> f16
    "5f42010243030405ff": "450102030405",        # indefinite bstr -> definite
    "7f657374726561646d696e67ff": "6973747265616d696e67",  # indefinite tstr "streaming"
    "9fff": "80",                                # indefinite [] -> definite
    "9f018202039f0405ffff": "8301820203820405",
    "9f01820203820405ff": "8301820203820405",
    "83018202039f0405ff": "8301820203820405",
    "83019f0203ff820405": "8301820203820405",
    "9f0102030405060708090a0b0c0d0e0f101112131415161718181819ff":
        "98190102030405060708090a0b0c0d0e0f101112131415161718181819",
    "bf61610161629f0203ffff": "a26161016162820203",       # {"a":1,"b":[2,3]}
    "826161bf61626163ff": "826161a161626163",             # ["a",{"b":"c"}]
    "bf6346756ef563416d7421ff": "a263416d74216346756ef5",  # {Amt,Fun} sorted bytewise
}

SAFE = set(range(0x20, 0x7f)) - {ord('"'), ord('\\')}


def rust_str(s):
    out = ['"']
    for ch in s:
        o = ord(ch)
        if o in SAFE:
            out.append(ch)
        elif ch == '"':
            out.append('\\"')
        elif ch == '\\':
            out.append('\\\\')
        else:
            out.append('\\u{%x}' % o)
    out.append('"')
    return "".join(out)


def has_float(v):
    if isinstance(v, float):
        return True
    if isinstance(v, list):
        return any(has_float(x) for x in v)
    if isinstance(v, dict):
        return any(has_float(x) for x in v.values())
    return False


def json_to_edn(v):
    # EDN for the float-free JSON-representable subset.
    if v is True:
        return "true"
    if v is False:
        return "false"
    if v is None:
        return "null"
    if isinstance(v, int):
        return str(v)
    if isinstance(v, str):
        out = ['"']
        for ch in v:
            if ch == '"':
                out.append('\\"')
            elif ch == '\\':
                out.append('\\\\')
            else:
                out.append(ch)
        out.append('"')
        return "".join(out)
    if isinstance(v, list):
        return "[" + ", ".join(json_to_edn(x) for x in v) + "]"
    if isinstance(v, dict):
        return "{" + ", ".join(f"{json_to_edn(k)}: {json_to_edn(val)}" for k, val in v.items()) + "}"
    raise ValueError(f"unhandled {v!r}")


def edn_of(entry):
    rt = bool(entry.get("roundtrip"))
    if "diagnostic" in entry and rt:
        return entry["diagnostic"]
    if "decoded" in entry:
        d = entry["decoded"]
        # Skip floats (pinned by byte-exact encode) and big-int bignum tags
        # (kept as tags, not integers, so their EDN differs from the int value).
        if has_float(d):
            return None
        if isinstance(d, int) and (d > 2**64 - 1 or d < -(2**64)):
            return None
        return json_to_edn(d)
    return None


def main():
    with open(SUITE, encoding="utf-8") as f:
        data = json.load(f)

    cases = []
    with_edn = 0
    false_n = 0
    for e in data:
        hexv = e["hex"]
        rt = bool(e.get("roundtrip"))
        if rt:
            canon = hexv
        else:
            false_n += 1
            if hexv not in FALSE_CANON:
                sys.exit(f"roundtrip:false vector not in FALSE_CANON: {hexv}")
            canon = FALSE_CANON[hexv]
        edn = edn_of(e)
        if edn is not None:
            with_edn += 1
        cases.append({"hex": hexv, "canon": canon, "edn": edn})

    os.makedirs(os.path.dirname(OUT), exist_ok=True)
    with open(OUT, "w", encoding="utf-8") as f:
        f.write("// @generated by research/round33/cbor/gen.py - DO NOT EDIT.\n")
        f.write("// Source: CBOR RFC 8949 Appendix A test vectors (cbor/test-vectors).\n")
        f.write(f"// {len(cases)} vectors ({false_n} non-preferred).\n")
        f.write("pub struct Case {\n")
        f.write("    pub hex: &'static str,\n")
        f.write("    pub canon: &'static str,\n")
        f.write("    pub edn: Option<&'static str>,\n")
        f.write("}\n\n")
        f.write(f"pub static CASES: [Case; {len(cases)}] = [\n")
        for c in cases:
            edn = "None" if c["edn"] is None else f"Some({rust_str(c['edn'])})"
            f.write("    Case { hex: %s, canon: %s, edn: %s },\n" % (
                rust_str(c["hex"]), rust_str(c["canon"]), edn))
        f.write("];\n")

    print(f"wrote {OUT}")
    print(f"vectors={len(cases)}  non-preferred={false_n}  with-edn-check={with_edn}")


if __name__ == "__main__":
    main()
