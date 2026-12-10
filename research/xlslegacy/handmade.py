#!/usr/bin/env python3
"""Hand-made fixtures for xlslegacy, each with the cells it must read back.

    python3 handmade.py OUT_DIR            write the fixtures and expect.json
    python3 handmade.py OUT_DIR --check BIN   also run BIN --json on each and compare

The binary files are written record by record from MS-XLS and MS-CFB (a small writer
below), so each holds exactly the edge it is for:

- b8-continue.xls   BIFF8: shared strings cut by CONTINUE records inside one-byte and
                    two-byte characters, a string that turns from one-byte to two-byte
                    characters at the cut, a cut right after a string's header, rich
                    text runs and phonetic data cut across records; LABELSST, LABEL,
                    NUMBER, RK (integer, x100, float), MULRK, BOOLERR, FORMULA with
                    number, text (STRING after a SHRFMLA), boolean, error and empty
                    results, a shared formula, MERGEDCELLS, a 1904 date system with a
                    custom date FORMAT, a hidden and a very hidden sheet, a chart
                    embedded in a sheet (its records are not cells)
- b8-badpos.xls     BIFF8 whose BOUNDSHEET offsets are wrong: sheets found in order
- b8-xor.xls        BIFF8 with FILEPASS (XOR obfuscation): reported as encrypted
- b5-korean.xls     BIFF5 (Excel 5.0/95) in a "Book" stream, CODEPAGE 949: Korean sheet
                    names, labels and formula text, BIFF5 formula tokens
- bare-biff.xls     a BIFF8 record stream with no compound file around it
- bank-euckr.xls    an HTML bank statement in euc-kr: title and account lines outside the
                    table, th, rowspan, colspan, &nbsp;, <br>, mso-number-format text,
                    number and date columns, a total row, a footnote, a nested table
- excel-web.xls     HTML as Excel writes it: <x:Name>, classes with mso-number-format in
                    <style>, x:num, x:str, x:bool, x:fmla
- utf16.xls         an HTML table in UTF-16LE with a byte order mark
- ss2003.xml        Excel 2003 XML: named and custom number formats through ss:Parent and
                    Default, row and column styles, ss:Index gaps, MergeAcross/MergeDown,
                    R1C1 formulas, DateTime, Boolean, Error, rich text, a comment, a
                    hidden sheet, a very hidden sheet
- ss2003-1904.xml   Excel 2003 XML with Date1904, in euc-kr
"""
import json
import os
import struct
import subprocess
import sys

# ---------------------------------------------------------------------------------------
# MS-CFB writer (version 3, 512-byte sectors; streams padded to 4096 bytes so that none
# lives in the mini stream)

END, FREE, FATSECT, NOSTREAM = 0xFFFFFFFE, 0xFFFFFFFF, 0xFFFFFFFD, 0xFFFFFFFF


def cfb(streams):
    """streams: list of (name, bytes)."""
    S = 512
    datas = []
    for name, data in streams:
        if len(data) < 4096:
            data = data + bytes(4096 - len(data))
        datas.append((name, data))
    sectors = []  # list of bytes
    starts = []
    for name, data in datas:
        n = (len(data) + S - 1) // S
        starts.append(len(sectors))
        for i in range(n):
            sectors.append(data[i * S:(i + 1) * S].ljust(S, b"\0"))
    n_dir = (len(datas) + 1 + 3) // 4
    # layout: [FAT sectors][dir sectors][stream sectors]
    n_data = len(sectors) + n_dir
    n_fat = 1
    while n_fat * 128 < n_fat + n_data:
        n_fat += 1
    assert n_fat <= 109
    fat = [FATSECT] * n_fat
    dir0 = n_fat
    for i in range(n_dir):
        fat.append(dir0 + i + 1 if i < n_dir - 1 else END)
    base = n_fat + n_dir
    chains = []
    for (name, data), st in zip(datas, starts):
        n = (len(data) + S - 1) // S
        chains.append(base + st)
        for i in range(n):
            fat.append(base + st + i + 1 if i < n - 1 else END)
    fat += [FREE] * (n_fat * 128 - len(fat))

    def de(name, typ, left, right, child, start, size):
        n = (name + "\0").encode("utf-16-le") if name else b""
        return (n.ljust(64, b"\0") + struct.pack("<HBBIII", len(n) if name else 0, typ, 1, left, right, child)
                + bytes(16 + 4 + 16) + struct.pack("<IQ", start, size))

    # the streams hang off the root as a chain of right siblings (a valid, if lopsided,
    # red-black tree once all are black... readers walk it either way)
    d = de("Root Entry", 5, NOSTREAM, NOSTREAM, 1 if datas else NOSTREAM, END, 0)
    for i, ((name, data), ch) in enumerate(zip(datas, chains)):
        right = i + 2 if i + 1 < len(datas) else NOSTREAM
        d += de(name, 2, NOSTREAM, right, NOSTREAM, ch, len(data))
    while len(d) < n_dir * S:
        d += de("", 0, NOSTREAM, NOSTREAM, NOSTREAM, 0, 0)
    difat = list(range(n_fat)) + [FREE] * (109 - n_fat)
    hdr = bytes.fromhex("d0cf11e0a1b11ae1") + bytes(16) + struct.pack("<HHHHH6xIIIIIIIII", 0x3E, 3, 0xFFFE, 9, 6, 0, n_fat,
                                                                       dir0, 0, 4096, END, 0, END, 0)
    hdr += struct.pack("<109I", *difat)
    assert len(hdr) == 512
    return hdr + struct.pack(f"<{n_fat * 128}I", *fat) + d + b"".join(sectors)


# ---------------------------------------------------------------------------------------
# BIFF records

def rec(t, data=b""):
    return struct.pack("<HH", t, len(data)) + data


def bof(dt, biff5=False):
    if biff5:
        return rec(0x0809, struct.pack("<HHHH", 0x0500, dt, 0x0DBB, 0x07CC))
    return rec(0x0809, struct.pack("<HHHHII", 0x0600, dt, 0x0DBB, 0x07CC, 0, 0x0206))


EOF = rec(0x000A)


def u_str(s, cch_bytes=2):
    """XLUnicodeString (cch 2) or ShortXLUnicodeString (cch 1): one-byte characters when
    every character fits, otherwise UTF-16."""
    try:
        body, flag = s.encode("latin-1"), 0
    except UnicodeEncodeError:
        body, flag = s.encode("utf-16-le"), 1
    n = len(s.encode("utf-16-le")) // 2
    return struct.pack("<H" if cch_bytes == 2 else "<B", n) + bytes([flag]) + body


def xf(ifmt):
    return rec(0x00E0, struct.pack("<HHHBBBBIIH", 0, ifmt, 0x0001, 0x20, 0, 0, 0, 0, 0, 0x20C0))


def fmt8(ifmt, code):
    return rec(0x041E, struct.pack("<H", ifmt) + u_str(code))


def boundsheet(pos, state, name, biff5=False):
    if biff5:
        b = name.encode("cp949")
        return rec(0x0085, struct.pack("<IBBB", pos, state, 0, len(b)) + b)
    return rec(0x0085, struct.pack("<IBB", pos, state, 0) + u_str(name, 1))


def number(r, c, x, v):
    return rec(0x0203, struct.pack("<HHHd", r, c, x, v))


def rk_int(n):
    return ((n << 2) | 2) & 0xFFFFFFFF


def rk_cell(r, c, x, rk):
    return rec(0x027E, struct.pack("<HHHI", r, c, x, rk))


def labelsst(r, c, x, i):
    return rec(0x00FD, struct.pack("<HHHI", r, c, x, i))


def boolerr(r, c, x, v, is_err):
    return rec(0x0205, struct.pack("<HHHBB", r, c, x, v, 1 if is_err else 0))


def formula(r, c, x, value8, rgce, flags=0):
    return rec(0x0006, struct.pack("<HHH", r, c, x) + value8 + struct.pack("<HIH", flags, 0, len(rgce)) + rgce)


def fnum(v):
    return struct.pack("<d", v)


def fspecial(kind, b=0):
    return struct.pack("<BBBBHH", kind, 0, b, 0, 0, 0xFFFF)


def ptg_ref(r, c, rel_r=True, rel_c=True):
    return struct.pack("<BHH", 0x24, r, c | (0x4000 if rel_c else 0) | (0x8000 if rel_r else 0))


def ptg_area(r0, r1, c0, c1):
    return struct.pack("<BHHHH", 0x25, r0, r1, c0 | 0xC000, c1 | 0xC000)


def ptg_funcvar(n, iftab):
    return struct.pack("<BBH", 0x22, n, iftab)


def ptg_int(n):
    return struct.pack("<BH", 0x1E, n)


def ptg_str8(s):
    return b"\x17" + u_str(s, 1)


def book(globals_recs, sheets, biff5=False, fix_offsets=True, bad_offsets=False):
    """globals_recs: records after BOF and before the BOUNDSHEETs. sheets: list of
    (name, state, records between the sheet's BOF and EOF)."""
    def build(offsets):
        g = bof(5, biff5) + b"".join(globals_recs)
        g += b"".join(boundsheet(o, st, n, biff5) for o, (n, st, _) in zip(offsets, sheets))
        g += EOF
        return g

    probe = build([0] * len(sheets))
    pos = len(probe)
    offsets = []
    body = b""
    for name, st, recs in sheets:
        offsets.append(pos + len(body))
        body += bof(0x10, biff5) + b"".join(recs) + EOF
    if bad_offsets:
        offsets = [7 + 13 * i for i in range(len(sheets))]
    return build(offsets) + body


def sst(strings_parts):
    """strings_parts: list of record bodies (the SST's own after the 8-byte head, then each
    CONTINUE's), already cut where the test wants."""
    first, *rest = strings_parts
    return [rec(0x00FC, first)] + [rec(0x003C, p) for p in rest]


# ---------------------------------------------------------------------------------------

def b8_continue():
    ascii_long = "abcdefghij" * 30                 # 300 one-byte characters
    kor_long = "가나다라마바사아자차" * 20            # 200 two-byte characters
    flip = "ABCDE가나다라마"                           # starts one-byte, ends two-byte
    hdr_cut = "header-cut"                         # header ends a record
    rich = "굵게 보통"                                  # 2 runs, the runs cut
    phon = "漢字"                                    # phonetic data (ExtRst), cut
    # SST: total, unique, then the strings, cut by hand
    p = []
    # string 0: plain short
    s0 = struct.pack("<HB", 5, 0) + b"short"
    # string 1: ascii_long cut after 100 characters (the next record starts with flags 0)
    s1a = struct.pack("<HB", len(ascii_long), 0) + ascii_long[:100].encode()
    s1b = b"\x00" + ascii_long[100:].encode()
    # string 2: kor_long cut after 50 characters
    k = kor_long.encode("utf-16-le")
    s2a = struct.pack("<HB", len(kor_long), 1) + k[:100]
    s2b = b"\x01" + k[100:]
    # string 3: flip: 5 one-byte characters, then the rest two-byte in the next record
    s3a = struct.pack("<HB", len(flip), 0) + flip[:5].encode()
    s3b = b"\x01" + flip[5:].encode("utf-16-le")
    # string 4: header at the very end of a record; characters (one-byte) in the next
    s4a = struct.pack("<HB", len(hdr_cut), 0)
    s4b = b"\x00" + hdr_cut.encode()
    # string 5: rich text, 2 runs (8 bytes) cut in the middle of the runs
    r5 = rich.encode("utf-16-le")
    runs = struct.pack("<HHHH", 0, 1, 3, 0)
    s5a = struct.pack("<HBH", len(rich), 0x09, 2) + r5 + runs[:3]
    s5b = runs[3:]
    # string 6: phonetic data of 20 bytes cut after 6
    ext = bytes(range(20))
    s6a = struct.pack("<HBi", len(phon), 0x05, len(ext)) + phon.encode("utf-16-le") + ext[:6]
    s6b = ext[6:]
    s7 = struct.pack("<HB", 3, 0) + b"end"
    strings = ["short", ascii_long, kor_long, flip, hdr_cut, rich, phon, "end"]
    head = struct.pack("<II", 20, len(strings))
    parts = [head + s0 + s1a, s1b + s2a, s2b + s3a, s3b + s4a, s4b + s5a, s5b + s6a, s6b + s7]
    globals_recs = [rec(0x0042, struct.pack("<H", 1200)), rec(0x0022, struct.pack("<H", 1)),
                    fmt8(164, 'yyyy"년" m"월" d"일"'), fmt8(165, '#,##0"원"')]
    globals_recs += [xf(0)] * 15 + [xf(0), xf(164), xf(165), xf(14), xf(10)]  # XF 15.. 19
    globals_recs += sst(parts)
    cells = [labelsst(0, i, 15, i) for i in range(8)]
    cells += [
        rec(0x0204, struct.pack("<HHH", 1, 0, 15) + u_str("레이블 LABEL")),   # LABEL (BIFF8)
        number(1, 1, 15, 0.1),
        rk_cell(1, 2, 15, rk_int(-12345)),
        rk_cell(1, 3, 15, rk_int(12345) | 1),                                   # 123.45
        rk_cell(1, 4, 15, struct.unpack("<Q", struct.pack("<d", 1.5))[0] >> 32),  # float RK
        rec(0x00BD, struct.pack("<HH", 2, 0) + struct.pack("<HI", 15, rk_int(1)) + struct.pack("<HI", 17, rk_int(1234567))
            + struct.pack("<HI", 15, rk_int(3)) + struct.pack("<H", 2)),        # MULRK A3:C3
        boolerr(3, 0, 15, 1, False),
        boolerr(3, 1, 15, 0x07, True),
        number(4, 0, 16, 43844.0),     # 2024-01-15 in 1904 days, date format
        number(4, 1, 19, 0.25),        # 0.00% -> 25.00%
        number(4, 2, 18, 0.5),         # builtin 14 date (1904): 1904-01-01T12:00:00
        # formulas
        formula(5, 0, 15, fnum(3.0), ptg_ref(1, 3) + ptg_ref(1, 2) + b"\x03"),   # D2+C2
        formula(5, 1, 15, fspecial(0), ptg_str8("가") + ptg_str8("b") + b"\x08", flags=0x08),
        rec(0x04BC, struct.pack("<HHBBBBH", 5, 5, 1, 1, 0, 1, 3) + b"\x1e\x07\x00"),  # a SHRFMLA between
        rec(0x0207, u_str("가b")),
        formula(5, 2, 15, fspecial(1, 1), b"\x1d\x01"),                           # TRUE
        formula(5, 3, 15, fspecial(2, 0x2A), b"\x41\x0a\x00"),   # NA()
        formula(5, 4, 15, fspecial(3), ptg_str8("")),                              # ""
        formula(5, 5, 15, fnum(4.0), ptg_area(0, 0, 0, 3) + ptg_funcvar(1, 4)),  # SUM(A1:D1)
        # a shared formula B7:B8 = A7*2 relative (ptgRefN: row 0, col -1)
        formula(6, 1, 15, fnum(14.0), struct.pack("<BHH", 0x01, 6, 1)),
        rec(0x04BC, struct.pack("<HHBBBBH", 6, 7, 1, 1, 0, 2, 9) + struct.pack("<BHH", 0x2C, 0, 0xFF | 0xC000) + b"\x1e\x02\x00\x05"),
        number(6, 0, 15, 7.0),
        formula(7, 1, 15, fnum(16.0), struct.pack("<BHH", 0x01, 6, 1)),
        number(7, 0, 15, 8.0),
        rec(0x00E5, struct.pack("<H", 2) + struct.pack("<HHHH", 9, 10, 0, 2) + struct.pack("<HHHH", 12, 12, 1, 3)),
        rec(0x0204, struct.pack("<HHH", 9, 0, 15) + u_str("병합")),
        # an embedded chart: its records must not become cells
        bof(0x20) + number(0, 0, 15, 999.0) + labelsst(0, 1, 15, 0) + EOF,
        number(13, 0, 15, -0.0),
        number(13, 1, 15, 1e300),
        number(13, 2, 15, 123456789012345678.0),
    ]
    hidden = [rec(0x0204, struct.pack("<HHH", 0, 0, 15) + u_str("숨김"))]
    very = [number(0, 0, 15, 42.0)]
    stream = book(globals_recs, [("시트1", 0, cells), ("Hidden", 1, hidden), ("VeryHidden", 2, very)])
    expect = {
        "kind": "cfb", "date1904": True,
        "sheets": [
            {"name": "시트1", "state": "visible", "merged": [[9, 0, 10, 2], [12, 1, 12, 3]], "cells": {
                "0,0": ["s", "short"], "0,1": ["s", ascii_long], "0,2": ["s", kor_long], "0,3": ["s", flip],
                "0,4": ["s", hdr_cut], "0,5": ["s", rich], "0,6": ["s", phon], "0,7": ["s", "end"],
                "1,0": ["s", "레이블 LABEL"], "1,1": ["n", 0.1, "0.1"], "1,2": ["n", -12345.0, "-12345"],
                "1,3": ["n", 123.45, "123.45"], "1,4": ["n", 1.5, "1.5"],
                "2,0": ["n", 1.0, "1"], "2,1": ["n", 1234567.0, "1,234,567원"], "2,2": ["n", 3.0, "3"],
                "3,0": ["b", True, "TRUE"], "3,1": ["e", "#DIV/0!", "#DIV/0!"],
                "4,0": ["d", 43844.0, "2024년 1월 15일"], "4,1": ["n", 0.25, "25.00%"],
                "4,2": ["d", 0.5, "1904-01-01"],
                "5,0": ["n", 3.0, "3", "D2+C2"], "5,1": ["s", "가b", "가b", '"가"&"b"'],
                "5,2": ["b", True, "TRUE", "TRUE"], "5,3": ["e", "#N/A", "#N/A", "NA()"],
                "5,4": ["s", "", "", '""'], "5,5": ["n", 4.0, "4", "SUM(A1:D1)"],
                "6,0": ["n", 7.0, "7"], "6,1": ["n", 14.0, "14", "A7*2"],
                "7,0": ["n", 8.0, "8"], "7,1": ["n", 16.0, "16", "A8*2"],
                "9,0": ["s", "병합"],
                "13,0": ["n", 0.0, "0"], "13,1": ["n", 1e300, "1E+300"], "13,2": ["n", 123456789012345678.0, "1.23456789012346E+17"],
            }},
            {"name": "Hidden", "state": "hidden", "merged": [], "cells": {"0,0": ["s", "숨김"]}},
            {"name": "VeryHidden", "state": "veryHidden", "merged": [], "cells": {"0,0": ["n", 42.0, "42"]}},
        ]}
    return stream, expect


def b8_simple(bad_offsets=False, xor=False):
    g = [rec(0x0042, struct.pack("<H", 1200))]
    if xor:
        g.insert(0, rec(0x002F, struct.pack("<HHH", 0, 0x1234, 0x5678)))
    g += [xf(0)] * 16 + sst([struct.pack("<II", 1, 1) + struct.pack("<HB", 2, 1) + "첫째".encode("utf-16-le")])
    sheets = [("A", 0, [labelsst(0, 0, 15, 0)]), ("B", 0, [number(0, 0, 15, 2.0)]), ("C", 1, [number(1, 1, 15, 3.0)])]
    stream = book(g, sheets, bad_offsets=bad_offsets)
    expect = {"kind": "cfb", "date1904": False, "sheets": [
        {"name": "A", "state": "visible", "merged": [], "cells": {"0,0": ["s", "첫째"]}},
        {"name": "B", "state": "visible", "merged": [], "cells": {"0,0": ["n", 2.0, "2"]}},
        {"name": "C", "state": "hidden", "merged": [], "cells": {"1,1": ["n", 3.0, "3"]}}]}
    return stream, expect


def b5_korean():
    def label5(r, c, x, s):
        b = s.encode("cp949")
        return rec(0x0204, struct.pack("<HHHH", r, c, x, len(b)) + b)

    def ptg_ref5(r, c):
        return struct.pack("<BHB", 0x24, r | 0xC000, c)

    def ptg_str5(s):
        b = s.encode("cp949")
        return struct.pack("<BB", 0x17, len(b)) + b

    def fmt5(i, code):
        b = code.encode("cp949")
        return rec(0x041E, struct.pack("<HB", i, len(b)) + b)

    def xf5(ifmt):
        return rec(0x00E0, struct.pack("<HHHBBII", 0, ifmt, 1, 0x20, 0, 0, 0))

    g = [rec(0x0042, struct.pack("<H", 949)), fmt5(164, '#,##0"원"')] + [xf5(0)] * 16 + [xf5(164)]
    cells = [
        label5(0, 0, 15, "이름"), label5(0, 1, 15, "금액"),
        label5(1, 0, 15, "홍길동"), number(1, 1, 16, 15000.0),
        label5(2, 0, 15, "똠방각하"),                 # UHC extension syllables
        rk_cell(2, 1, 16, rk_int(2500)),
        formula(3, 1, 16, fnum(17500.0), ptg_ref5(1, 1) + ptg_ref5(2, 1) + b"\x03"),
        formula(3, 0, 15, fspecial(0), ptg_str5("합") + ptg_str5("계") + b"\x08"),
        rec(0x0207, struct.pack("<H", 4) + "합계".encode("cp949")),
    ]
    stream = book(g, [("거래내역", 0, cells), ("빈 시트", 1, [])], biff5=True)
    expect = {"kind": "cfb", "date1904": False, "sheets": [
        {"name": "거래내역", "state": "visible", "merged": [], "cells": {
            "0,0": ["s", "이름"], "0,1": ["s", "금액"], "1,0": ["s", "홍길동"], "1,1": ["n", 15000.0, "15,000원"],
            "2,0": ["s", "똠방각하"], "2,1": ["n", 2500.0, "2,500원"],
            "3,0": ["s", "합계", "합계", '"합"&"계"'], "3,1": ["n", 17500.0, "17,500원", "B2+B3"]}},
        {"name": "빈 시트", "state": "hidden", "merged": [], "cells": {}}]}
    return stream, expect


BANK_HTML = """<html>
<head>
<meta http-equiv="Content-Type" content="text/html; charset=euc-kr">
<title>거래내역조회</title>
<style>
td { font-size: 9pt }
.txt { mso-number-format:"\\@"; }
.amt { mso-number-format:"\\#\\,\\#\\#0"; }
.day { mso-number-format:"yyyy\\-mm\\-dd"; }
</style>
<script>var x = "<td>not a cell</td>";</script>
</head>
<body>
<h3>거래내역 조회 결과</h3>
계좌번호 : 012-34-567890 &nbsp; 예금주 : 홍길동<br>
조회기간 : 2026.03.01 ~ 2026.03.31
<table border=1>
<tr><th>번호</th><th>거래일</th><th>적요</th><th>입금액</th><th>출금액</th><th>잔액</th><th>메모</th></tr>
<tr><td>1</td><td class=day>2026-03-02</td><td>타행이체</td><td class=amt>1,000,000</td><td>&nbsp;</td><td class=amt>1,500,000</td><td class=txt>00123</td></tr>
<tr><td>2</td><td class=day>2026/03/05</td><td rowspan=2>자동이체<br>보험료</td><td></td><td class=amt>35,000</td><td class=amt>1,465,000</td><td style="mso-number-format:'\\@'">0012</td></tr>
<tr><td>3</td><td class=day>2026.03.06</td><td class=amt>10,000</td><td></td><td class=amt>1,475,000</td><td>  김 철수&amp;이영희  </td></tr>
<tr><td colspan=3>합 계</td><td class=amt>1,010,000</td><td class=amt>35,000</td><td></td><td>
<table><tr><td>안쪽</td><td>표</td></tr><tr><td>둘째 줄</td></tr></table></td></tr>
</table>
<p>※ 본 자료는 참고용입니다.</p>
<!-- <table><tr><td>주석 속 표</td></tr></table> -->
</body></html>
"""

EXCEL_WEB = """<html xmlns:o="urn:schemas-microsoft-com:office:office"
xmlns:x="urn:schemas-microsoft-com:office:excel"
xmlns="http://www.w3.org/TR/REC-html40">
<head>
<meta http-equiv=Content-Type content="text/html; charset=utf-8">
<style>
<!--table
	{mso-displayed-decimal-separator:"\\.";}
td	{mso-style-parent:style0; mso-number-format:General;}
.xl65	{mso-number-format:"\\@";}
.xl66	{mso-number-format:"\\#\\,\\#\\#0\\.00";}
.xl67	{mso-number-format:"yyyy\\\\-mm\\\\-dd";}
.xl68	{mso-number-format:Percent;}
-->
</style>
<!--[if gte mso 9]><xml>
 <x:ExcelWorkbook>
  <x:ExcelWorksheets>
   <x:ExcelWorksheet>
    <x:Name>매출 &amp; 비용</x:Name>
   </x:ExcelWorksheet>
  </x:ExcelWorksheets>
 </x:ExcelWorkbook>
</xml><![endif]-->
</head>
<body>
<table x:str border=0 cellpadding=0 cellspacing=0>
 <tr><td>품목</td><td>금액</td><td>날짜</td><td>코드</td><td>여부</td></tr>
 <tr><td>사과</td><td class=xl66 x:num="1234.5">1,234.50</td><td class=xl67 x:num="45306">2024-01-15</td><td class=xl65>007</td><td x:bool="TRUE">TRUE</td></tr>
 <tr><td>배</td><td class=xl66 x:num>2,000</td><td>15</td><td x:str="'0042">0042</td><td x:bool="FALSE">FALSE</td></tr>
 <tr><td>합계</td><td class=xl66 x:num="3234.5" x:fmla="=SUM(B2:B3)">3,234.50</td><td x:num>17</td><td>&#xAC00;&#44033;</td><td x:num="0.125" class="xl68">12.5%</td></tr>
</table>
</body>
</html>
"""

SS2003 = """<?xml version="1.0"?>
<?mso-application progid="Excel.Sheet"?>
<Workbook xmlns="urn:schemas-microsoft-com:office:spreadsheet"
 xmlns:o="urn:schemas-microsoft-com:office:office"
 xmlns:x="urn:schemas-microsoft-com:office:excel"
 xmlns:ss="urn:schemas-microsoft-com:office:spreadsheet"
 xmlns:html="http://www.w3.org/TR/REC-html40">
 <Styles>
  <Style ss:ID="Default" ss:Name="Normal"><Alignment ss:Vertical="Bottom"/></Style>
  <Style ss:ID="sAmt"><NumberFormat ss:Format="#,##0"/></Style>
  <Style ss:ID="sAmtBold" ss:Parent="sAmt"><Font ss:Bold="1"/></Style>
  <Style ss:ID="sDate"><NumberFormat ss:Format="Short Date"/></Style>
  <Style ss:ID="sFixed"><NumberFormat ss:Format="Fixed"/></Style>
  <Style ss:ID="sPct"><NumberFormat ss:Format="Percent"/></Style>
  <Style ss:ID="sText"><NumberFormat ss:Format="@"/></Style>
  <Style ss:ID="sKor"><NumberFormat ss:Format="yyyy&quot;년&quot; m&quot;월&quot; d&quot;일&quot;"/></Style>
 </Styles>
 <Worksheet ss:Name="거래 내역">
  <Table ss:ExpandedColumnCount="6" ss:ExpandedRowCount="20">
   <Column ss:Index="4" ss:StyleID="sAmt" ss:Span="1"/>
   <Row>
    <Cell ss:MergeAcross="2"><Data ss:Type="String">제목: 3월 거래</Data></Cell>
    <Cell ss:Index="5"><Data ss:Type="String">E1</Data></Cell>
   </Row>
   <Row ss:Index="3" ss:StyleID="sFixed">
    <Cell><Data ss:Type="Number">1.5</Data></Cell>
    <Cell ss:StyleID="sDate"><Data ss:Type="DateTime">2024-01-15T00:00:00.000</Data></Cell>
    <Cell ss:StyleID="sKor"><Data ss:Type="DateTime">2024-02-29T13:30:00.000</Data></Cell>
    <Cell><Data ss:Type="Number">1234567</Data></Cell>
    <Cell ss:StyleID="sAmtBold"><Data ss:Type="Number">-42</Data></Cell>
   </Row>
   <Row>
    <Cell ss:StyleID="sText"><Data ss:Type="String">00123</Data></Cell>
    <Cell><Data ss:Type="Boolean">1</Data></Cell>
    <Cell><Data ss:Type="Error">#DIV/0!</Data></Cell>
    <Cell ss:Formula="=R[-1]C*2"><Data ss:Type="Number">2469134</Data></Cell>
    <Cell ss:Formula="=SUM(R3C1:R[-1]C[-3])" ss:StyleID="sPct"><Data ss:Type="Number">1.5</Data></Cell>
    <Cell ss:Formula="='다른 시트'!R1C1&amp;&quot;R1C1&quot;"><Data ss:Type="String">x</Data></Cell>
   </Row>
   <Row ss:Span="1"/>  <!-- Span="1": this row and one more, so the next row is row 7 -->
   <Row>
    <Cell ss:MergeDown="1"><ss:Data ss:Type="String" xmlns="http://www.w3.org/TR/REC-html40"><B>굵게</B> 보통<Font html:Color="#FF0000">빨강</Font></ss:Data><Comment ss:Author="me"><ss:Data xmlns="http://www.w3.org/TR/REC-html40">메모 내용</ss:Data></Comment></Cell>
    <Cell><Data ss:Type="String">줄1&#10;줄2</Data></Cell>
    <Cell ss:Formula="=ROUND(R[-3]C[2]/7,2)"/>
   </Row>
  </Table>
  <WorksheetOptions xmlns="urn:schemas-microsoft-com:office:excel"><Selected/></WorksheetOptions>
 </Worksheet>
 <Worksheet ss:Name="다른 시트">
  <Table><Row><Cell><Data ss:Type="String">숨은 값</Data></Cell></Row></Table>
  <WorksheetOptions xmlns="urn:schemas-microsoft-com:office:excel"><Visible>SheetHidden</Visible></WorksheetOptions>
 </Worksheet>
 <Worksheet ss:Name="Macro">
  <Table/>
  <WorksheetOptions xmlns="urn:schemas-microsoft-com:office:excel"><Visible>SheetVeryHidden</Visible></WorksheetOptions>
 </Worksheet>
</Workbook>
"""

SS1904 = """<?xml version="1.0" encoding="euc-kr"?>
<Workbook xmlns="urn:schemas-microsoft-com:office:spreadsheet" xmlns:ss="urn:schemas-microsoft-com:office:spreadsheet">
 <Styles><Style ss:ID="Default"><NumberFormat ss:Format="yyyy-mm-dd"/></Style></Styles>
 <ExcelWorkbook xmlns="urn:schemas-microsoft-com:office:excel"><Date1904/></ExcelWorkbook>
 <Worksheet ss:Name="날짜">
  <Table><Row><Cell><Data ss:Type="DateTime">2024-01-15T00:00:00</Data></Cell><Cell><Data ss:Type="String">한글</Data></Cell></Row></Table>
 </Worksheet>
</Workbook>
"""


def main():
    out = sys.argv[1]
    os.makedirs(out, exist_ok=True)
    expect = {}
    stream, e = b8_continue()
    open(os.path.join(out, "b8-continue.xls"), "wb").write(cfb([("Workbook", stream)]))
    expect["b8-continue.xls"] = e
    stream, e = b8_simple(bad_offsets=True)
    open(os.path.join(out, "b8-badpos.xls"), "wb").write(cfb([("Workbook", stream)]))
    expect["b8-badpos.xls"] = e
    stream, e = b8_simple()
    open(os.path.join(out, "bare-biff.xls"), "wb").write(stream)
    e = dict(e, kind="biff")
    expect["bare-biff.xls"] = e
    stream, _ = b8_simple(xor=True)
    open(os.path.join(out, "b8-xor.xls"), "wb").write(cfb([("Workbook", stream)]))
    expect["b8-xor.xls"] = {"error": "the workbook is protected with a password (XOR obfuscation)"}
    stream, e = b5_korean()
    open(os.path.join(out, "b5-korean.xls"), "wb").write(cfb([("Book", stream)]))
    expect["b5-korean.xls"] = e
    open(os.path.join(out, "bank-euckr.xls"), "wb").write(BANK_HTML.encode("cp949"))
    expect["bank-euckr.xls"] = {"kind": "html", "charset": "cp949", "date1904": False, "sheets": [
        {"name": "거래내역조회", "state": "visible", "merged": [[5, 2, 6, 2], [7, 0, 7, 2]], "cells": {
            "0,0": ["s", "거래내역 조회 결과"],
            "1,0": ["s", "계좌번호 : 012-34-567890 \u00a0 예금주 : 홍길동"],
            "2,0": ["s", "조회기간 : 2026.03.01 ~ 2026.03.31"],
            "3,0": ["s", "번호"], "3,1": ["s", "거래일"], "3,2": ["s", "적요"], "3,3": ["s", "입금액"], "3,4": ["s", "출금액"],
            "3,5": ["s", "잔액"], "3,6": ["s", "메모"],
            "4,0": ["s", "1"], "4,1": ["d", 46083.0, "2026-03-02"], "4,2": ["s", "타행이체"], "4,3": ["n", 1000000.0, "1,000,000"],
            "4,5": ["n", 1500000.0, "1,500,000"], "4,6": ["s", "00123"],
            "5,0": ["s", "2"], "5,1": ["d", 46086.0, "2026-03-05"], "5,2": ["s", "자동이체\n보험료"], "5,4": ["n", 35000.0, "35,000"],
            "5,5": ["n", 1465000.0, "1,465,000"], "5,6": ["s", "0012"],
            "6,0": ["s", "3"], "6,1": ["d", 46087.0, "2026-03-06"], "6,3": ["n", 10000.0, "10,000"],
            "6,5": ["n", 1475000.0, "1,475,000"], "6,6": ["s", "김 철수&이영희"],
            "7,0": ["s", "합 계"], "7,3": ["n", 1010000.0, "1,010,000"], "7,4": ["n", 35000.0, "35,000"],
            "7,6": ["s", "안쪽 표\n둘째 줄"],
            "8,0": ["s", "※ 본 자료는 참고용입니다."]}}]}
    open(os.path.join(out, "excel-web.xls"), "wb").write(EXCEL_WEB.encode("utf-8"))
    expect["excel-web.xls"] = {"kind": "html", "charset": "utf-8", "date1904": False, "sheets": [
        {"name": "매출 & 비용", "state": "visible", "merged": [], "cells": {
            "0,0": ["n?", "품목"], "0,1": ["s", "금액"], "0,2": ["s", "날짜"], "0,3": ["s", "코드"], "0,4": ["s", "여부"],
            "1,0": ["s", "사과"], "1,1": ["n", 1234.5, "1,234.50"], "1,2": ["d", 45306.0, "2024-01-15"], "1,3": ["s", "007"],
            "1,4": ["b", True, "TRUE"],
            "2,0": ["s", "배"], "2,1": ["n", 2000.0, "2,000.00"], "2,2": ["n", 15.0, "15"], "2,3": ["s", "'0042"],
            "2,4": ["b", False, "FALSE"],
            "3,0": ["s", "합계"], "3,1": ["n", 3234.5, "3,234.50", "SUM(B2:B3)"], "3,2": ["n", 17.0, "17"],
            "3,3": ["s", "가각"], "3,4": ["n", 0.125, "12.50%"]}}]}
    expect["excel-web.xls"]["sheets"][0]["cells"]["0,0"] = ["s", "품목"]
    open(os.path.join(out, "utf16.xls"), "wb").write(b"\xff\xfe" + "<table><tr><td>유니코드</td><td>16</td></tr></table>".encode("utf-16-le"))
    expect["utf16.xls"] = {"kind": "html", "charset": "utf-16le", "date1904": False, "sheets": [
        {"name": "Sheet1", "state": "visible", "merged": [], "cells": {"0,0": ["s", "유니코드"], "0,1": ["s", "16"]}}]}
    open(os.path.join(out, "ss2003.xml"), "wb").write(SS2003.encode("utf-8"))
    expect["ss2003.xml"] = {"kind": "xml2003", "charset": "utf-8", "date1904": False, "sheets": [
        {"name": "거래 내역", "state": "visible", "merged": [[0, 0, 0, 2], [6, 0, 7, 0]], "cells": {
            "0,0": ["s", "제목: 3월 거래"], "0,4": ["s", "E1"],
            "2,0": ["n", 1.5, "1.50"], "2,1": ["d", 45306.0, "2024-01-15"], "2,2": ["d", 45351.5625, "2024년 2월 29일"],
            "2,3": ["n", 1234567.0, "1234567.00"], "2,4": ["n", -42.0, "-42"],
            "3,0": ["s", "00123"], "3,1": ["b", True, "TRUE"], "3,2": ["e", "#DIV/0!", "#DIV/0!"],
            "3,3": ["n", 2469134.0, "2,469,134", "D3*2"], "3,4": ["n", 1.5, "150.00%", "SUM($A$3:B3)"],
            "3,5": ["s", "x", "x", "'다른 시트'!$A$1&\"R1C1\""],
            "6,0": ["s", "굵게 보통빨강"], "6,1": ["s", "줄1\n줄2"], "6,2": ["z", None, "", "ROUND(E4/7,2)"]}},
        {"name": "다른 시트", "state": "hidden", "merged": [], "cells": {"0,0": ["s", "숨은 값"]}},
        {"name": "Macro", "state": "veryHidden", "merged": [], "cells": {}}]}
    open(os.path.join(out, "ss2003-1904.xml"), "wb").write(SS1904.encode("cp949"))
    expect["ss2003-1904.xml"] = {"kind": "xml2003", "charset": "cp949", "date1904": True, "sheets": [
        {"name": "날짜", "state": "visible", "merged": [], "cells": {"0,0": ["d", 43844.0, "2024-01-15"], "0,1": ["s", "한글"]}}]}
    with open(os.path.join(out, "expect.json"), "w", encoding="utf-8") as f:
        json.dump(expect, f, ensure_ascii=False, indent=1, sort_keys=True)
    if "--check" in sys.argv:
        sys.exit(check(out, sys.argv[sys.argv.index("--check") + 1], expect))


def check(out, binary, expect):
    bad = 0
    for name, e in sorted(expect.items()):
        p = subprocess.run([binary, "--json", os.path.join(out, name)], capture_output=True)
        if "error" in e:
            msg = p.stderr.decode("utf-8", "replace")
            if p.returncode != 1 or e["error"] not in msg:
                print(f"{name}: want error {e['error']!r}, got exit {p.returncode} {msg.strip()!r}")
                bad += 1
            continue
        if p.returncode != 0:
            print(f"{name}: exit {p.returncode} {p.stderr.decode('utf-8', 'replace').strip()}")
            bad += 1
            continue
        got = json.loads(p.stdout)
        for key in ("kind", "date1904", "charset"):
            if key in e and got.get(key) != e[key]:
                print(f"{name}: {key} {got.get(key)!r}, want {e[key]!r}")
                bad += 1
        if len(got["sheets"]) != len(e["sheets"]):
            print(f"{name}: {len(got['sheets'])} sheets, want {len(e['sheets'])}")
            bad += 1
            continue
        for gs, es in zip(got["sheets"], e["sheets"]):
            t = gs["table"]
            if gs["name"] != es["name"] or gs["state"] != es["state"]:
                print(f"{name}: sheet {gs['name']!r} {gs['state']}, want {es['name']!r} {es['state']}")
                bad += 1
            if sorted(map(tuple, t["merged"])) != sorted(map(tuple, es["merged"])):
                print(f"{name}/{gs['name']}: merged {t['merged']}, want {es['merged']}")
                bad += 1
            cells = {f"{c['r']},{c['c']}": c for c in t["cells"]}
            for k in sorted(set(cells) | set(es["cells"])):
                g, w = cells.get(k), es["cells"].get(k)
                if w is None:
                    print(f"{name}/{gs['name']} {k}: unexpected {g}")
                    bad += 1
                    continue
                if g is None:
                    print(f"{name}/{gs['name']} {k}: missing, want {w}")
                    bad += 1
                    continue
                t_, v = w[0], w[1]
                d = w[2] if len(w) > 2 else (v if isinstance(v, str) else None)
                f = w[3] if len(w) > 3 else None
                ok = g["t"] == t_ and (t_ == "z" or g["v"] == v) and (d is None or g["d"] == d) and g.get("f") == f
                if not ok:
                    print(f"{name}/{gs['name']} {k}: got {g}, want {w}")
                    bad += 1
    print(f"handmade: {len(expect)} fixtures, {bad} differences")
    return 1 if bad else 0


if __name__ == "__main__":
    main()
