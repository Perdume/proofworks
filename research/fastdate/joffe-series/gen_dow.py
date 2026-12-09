#!/usr/bin/env python3
"""Transcribe Ben Joffe's 280 day-of-week functions into data.

Input : weekday/algorithms/benjoffe.hpp from github.com/benjoffe/fast-world-calendars
        (pinned commit in SOURCES.md; fetch.sh clones it to /tmp/joffe-src).
Output: dow_functions.tsv (this directory) and crates/fastdate/src/series/dow_table.rs.

Every function is one of six shapes. The script recognises each statement of the body
literally (no C evaluation) and refuses anything it does not know, so a new or edited
function in the header makes it fail instead of guessing.

  affine  v = (x*M + Z + sum(x >> s)) mod 2^w,  out = v >> (w-3)
          (x is rd sign- or zero-extended per the parameter type; "(rd - k)*M" and
          "(uint64_t(rd) + k)*M" are folded into Z = k*M mod 2^w)
  hilo    w64 = x*M mod 2^64, a = w64 >> 32, b = w64 mod 2^32, out = (b + 4a + Z) mod 2^32 >> 29
  mulsub  a = x*M + Z, b = (x*N) >> 32 (unsigned), out = (a - b) mod 2^32 >> 29
  muladd  a = x*M + Z, b = (x*N) >> 32 (signed, N an int32), out = (a + b) mod 2^32 >> 29

Usage: python3 -I gen_dow.py /tmp/joffe-src/fast-world-calendars [repo_root]
"""
import os, re, sys

TYPES = {"int8_t": (8, True), "uint8_t": (8, False), "int16_t": (16, True), "uint16_t": (16, False),
         "int32_t": (32, True), "uint32_t": (32, False), "int64_t": (64, True), "uint64_t": (64, False)}

M_EXPR = {
    "256 / 7": 36, "65536 / 7": 9362,
    "(1ull << 32) / 7": (1 << 32) // 7, "(1ull << 32) / 7 + 1": (1 << 32) // 7 + 1,
    "uint64_t(-1) / 7": ((1 << 64) - 1) // 7, "uint64_t(-1) / 7 + 1": ((1 << 64) - 1) // 7 + 1,
    "((1ull << 40) / 7 + 1) << 24": (((1 << 40) // 7 + 1) << 24) & ((1 << 64) - 1),
}


def num(s):
    s = s.strip()
    m = re.fullmatch(r"0x([0-9A-Fa-f]+)ull << (\d+)", s)
    if m:
        return int(m.group(1), 16) << int(m.group(2))
    if re.fullmatch(r"0x[0-9A-Fa-f]+", s):
        return int(s, 16)
    if re.fullmatch(r"\d+", s):
        return int(s)
    raise ValueError("constant " + s)


def parse(path):
    text = open(path, encoding="utf-8").read()
    blocks = re.findall(r"((?://[^\n]*\n)+)inline uint8_t (\w+)\((\w+) rd\) \{\n(.*?)\n\}", text, re.S)
    out = []
    for comments, name, ptype, body in blocks:
        meta = {}
        for line in comments.splitlines():
            m = re.match(r"// (\w[\w ]*?): (.*)", line)
            if m:
                meta[m.group(1)] = m.group(2).strip()
        bits, signed = TYPES[ptype]
        stmts = [re.sub(r"\s+", " ", re.sub(r"//.*", "", l)).strip() for l in body.splitlines()]
        stmts = [s for s in stmts if s]
        e = dict(name=name, ptype=ptype, bits=bits, signed=signed, M=None, Z=0, N=0, shifts=[], width=None, form=None)
        cty = None
        for s in stmts:
            m = re.fullmatch(r"const (u?int\d+_t) +M = (.*);", s)
            if m:
                cty = m.group(1)
                if m.group(2) in M_EXPR:
                    e["M"] = M_EXPR[m.group(2)]
                    continue
                raise ValueError(name + ": M " + m.group(2))
            m = re.fullmatch(r"const (u?int\d+_t) +Z = (.*);", s)
            if m:
                e["Z"] = num(m.group(2))
                continue
            m = re.fullmatch(r"const (u?int32_t) +N = (.*);", s)
            if m:
                expr = m.group(2)
                if expr == "((3 << 16) / 7) << 16":
                    e["N"] = ((3 << 16) // 7) << 16
                elif expr == "((4 << 16) / 7) << 16":
                    e["N"] = (((4 << 16) // 7) << 16) & 0xFFFFFFFF
                elif expr == "int32_t(M * 4)":
                    e["N"] = (e["M"] * 4) & 0xFFFFFFFF
                else:
                    raise ValueError(name + ": N " + expr)
                continue
            m = re.fullmatch(r"const (u?int\d+_t) a = (?:u?int\d+_t\(rd\)|rd) \* M( \+ Z| \+ N)?;", s)
            if m:
                e["a"] = m.group(2) or ""
                e["width"] = int(re.search(r"\d+", m.group(1)).group(0))
                continue
            m = re.fullmatch(r"const (u?int\d+_t) b = \(rd >> (\d+)\) \+ \(rd >> (\d+)\);", s)
            if m:
                e["shifts"] = [int(m.group(2)), int(m.group(3))]
                continue
            m = re.fullmatch(r"const uint32_t b = rd >> (\d+);", s)
            if m:
                e["shifts"] = [int(m.group(1))]
                continue
            if s == "const uint64_t w = uint64_t(rd) * M;":
                e["form"] = "hilo"
                continue
            if s in ("const uint32_t a = uint32_t(w >> 32);", "const uint32_t b = uint32_t(w);"):
                continue
            if s == "const uint32_t b = (uint64_t(rd) * N) >> 32;":
                e["form"] = "mulsub"
                continue
            if s == "const int32_t b = (int64_t(rd) * N) >> 32;":
                e["form"] = "muladd"
                continue
            m = re.fullmatch(r"return (?:uint(\d+)_t\(a \+ b\)|a) >> (\d+);", s)
            if m:
                e["form"] = e["form"] or "affine"
                w = int(m.group(1)) if m.group(1) else e["width"]
                assert int(m.group(2)) == w - 3, name
                e["width"] = w
                continue
            m = re.fullmatch(r"return uint32_t\(a - b\) >> 29;", s)
            if m:
                assert e["form"] == "mulsub", name
                e["width"] = 32
                continue
            m = re.fullmatch(r"return \(b \+ \(a << 2\) \+ (Z|4)\) >> 29;", s)
            if m:
                assert e["form"] == "hilo", name
                if m.group(1) == "4":
                    e["Z"] = 4
                e["width"] = 32
                continue
            m = re.fullmatch(r"return \(\((rd|uint64_t\(rd\)) ([+-]) (\d+)\) \* M\) >> (\d+);", s)
            if m:
                w = int(m.group(4)) + 3
                k = int(m.group(3)) * (1 if m.group(2) == "+" else -1)
                e.update(form="affine", width=w, Z=(k * e["M"]) % (1 << w))
                continue
            m = re.fullmatch(r"return \((rd|uint64_t\(rd\)) \* M\) >> (\d+);", s)
            if m:
                e.update(form="affine", width=int(m.group(2)) + 3, Z=0)
                continue
            raise ValueError(name + ": statement " + s)
        if e["form"] in ("mulsub", "muladd") and e.get("a") == " + N":
            e["Z"] = e["N"]
        assert e["M"] is not None and e["width"] in (8, 16, 32, 64), name
        if e["form"] == "affine" and e["width"] == 64 and cty == "uint64_t" and bits == 32:
            pass  # widened 32-bit input
        # reference: ((rd + e) MOD 7) + o
        c = meta["Compute"]
        m = re.fullmatch(r"Day of week: (\(?)(?:\(rd \+ (\d)\)|rd) (POS_MOD|MOD) 7(\)?)(?: \+ 1)?", c)
        if not m:
            raise ValueError(name + ": compute " + c)
        e["add"] = int(m.group(2) or 0)
        e["plus"] = 1 if c.endswith("+ 1") else 0
        assert (m.group(3) == "POS_MOD") == signed, name
        lo, hi = (-(1 << (bits - 1)), (1 << (bits - 1)) - 1) if signed else (0, (1 << bits) - 1)
        e["dom_lo"], e["dom_hi"] = lo, hi
        if "Range" in meta:
            assert meta["Range"].startswith("Full " + ("signed" if signed else "unsigned") + " %d-bit" % bits), name
            e["claim_lo"], e["claim_hi"] = lo, hi
        else:
            m = re.fullmatch(r"(-?[\d,]+) to (-?[\d,]+)", meta["Input"])
            e["claim_lo"], e["claim_hi"] = (int(g.replace(",", "")) for g in m.groups())
        e["min_date"] = meta.get("Min Date", "")
        e["max_date"] = meta.get("Max Date", "")
        e["years"] = meta.get("Years", "")
        e["ref"] = meta.get("Optional Ref", "")
        out.append(e)
    return out


COLS = ["name", "ptype", "width", "form", "M", "Z", "N", "shifts", "add", "plus", "dom_lo", "dom_hi",
        "claim_lo", "claim_hi", "min_date", "max_date", "years"]


def main():
    src = sys.argv[1]
    root = sys.argv[2] if len(sys.argv) > 2 else os.path.join(os.path.dirname(os.path.abspath(__file__)), "../../..")
    es = parse(os.path.join(src, "weekday/algorithms/benjoffe.hpp"))
    assert len(es) == 280, len(es)
    here = os.path.dirname(os.path.abspath(__file__))
    with open(os.path.join(here, "dow_functions.tsv"), "w", encoding="utf-8") as f:
        f.write("\t".join(COLS) + "\n")
        for e in es:
            row = dict(e, shifts=",".join(map(str, e["shifts"])) or "-")
            f.write("\t".join(str(row[c]) for c in COLS) + "\n")
    rs = ["// @generated by research/fastdate/joffe-series/gen_dow.py from fast-world-calendars",
          "// weekday/algorithms/benjoffe.hpp (pinned commit in research/fastdate/joffe-series/SOURCES.md).",
          "// Constants by Ben Joffe, MIT License, Copyright (c) 2026 Ben Joffe.",
          "// Do not edit by hand.",
          "use crate::dow::{DowFn, Form};",
          "use super::DowEntry;", "",
          "pub static DOW_TABLE: [DowEntry; %d] = [" % len(es)]
    for e in es:
        sh = e["shifts"] + [0] * (2 - len(e["shifts"]))
        rs.append("    DowEntry { name: %r, f: DowFn { width: %d, form: Form::%s, m: %d, z: %d, n: %d, shifts: [%d, %d], signed: %s }, "
                  "bits: %d, add: %d, plus: %d, claim: (%d, %d) },"
                  % (e["name"], e["width"], e["form"].capitalize(), e["M"], e["Z"], e["N"], sh[0], sh[1],
                     "true" if e["signed"] else "false", e["bits"], e["add"], e["plus"], e["claim_lo"], e["claim_hi"]))
    rs.append("];")
    out = os.path.join(root, "crates/fastdate/src/series/dow_table.rs")
    os.makedirs(os.path.dirname(out), exist_ok=True)
    with open(out, "w", encoding="utf-8") as f:
        f.write("\n".join(rs).replace("'", '"') + "\n")
    forms = {}
    for e in es:
        forms[(e["form"], e["width"], e["bits"])] = forms.get((e["form"], e["width"], e["bits"]), 0) + 1
    for k in sorted(forms):
        print("%-7s width %2d input %2d-bit: %3d" % (k[0], k[1], k[2], forms[k]))


if __name__ == "__main__":
    main()
