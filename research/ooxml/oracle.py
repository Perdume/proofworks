#!/usr/bin/env python3
"""Re-read ooxml's output with openpyxl and LibreOffice (verify-full).

Usage: oracle.py DIR

DIR comes from `cargo run -p ooxml --example adversarial -- DIR ...`: DIR/wbN/ holds the parts
of workbook N, DIR/wbN.json the cells that were written. Each workbook is zipped with Python's
zipfile (DEFLATED) into DIR/xlsx/wbN.xlsx, then:

  LibreOffice  every sheet exported to CSV "as shown" (so numbers appear in the exact format
               the writer chose) must equal the written cells, text and numbers alike, except
               that LibreOffice folds a CR next to an LF inside a cell into the LF (its cells are
               paragraphs; FINDINGS.md), counted; and
               the workbook re-saved by LibreOffice as .xlsx must keep every number a number
               and every text a string (read back with openpyxl).
  openpyxl     every cell must read back as written, except where openpyxl 3.1 does not
               decode ST_Xstring escapes (control characters and literal `_xHHHH_` text,
               FINDINGS.md): those cells must read back exactly as openpyxl's own rule
               (`text.replace('x005F_', '')` on the escaped form) predicts, and are counted.

Exit status 1 on any other mismatch.
"""
import csv
import glob
import json
import os
import re
import subprocess
import sys
import zipfile
from decimal import Decimal

import openpyxl

ESC = re.compile(r"_x[0-9A-Fa-f]{4}_")


def xstring_escape(s):
    """The ST_Xstring part of ooxml's escape_text (CR is a character reference, not here)."""
    out = []
    i = 0
    while i < len(s):
        c = s[i]
        if c == "_" and ESC.match(s, i):
            out.append("_x005F_")
        elif (ord(c) < 0x20 and c not in "\t\n\r") or c in "￾￿":
            out.append("_x%04X_" % ord(c))
        else:
            out.append(c)
        i += 1
    return "".join(out)


def openpyxl_model(s):
    return xstring_escape(s).replace("x005F_", "")


def lo_model(s):
    """LibreOffice stores multi-line cell text as paragraphs: in a cell that has an LF, a CR
    next to an LF is folded into it and any other CR becomes a line break too. A cell without
    an LF keeps its CRs."""
    if "\n" not in s:
        return s
    return re.sub(r"\r\n|\n\r", "\n", s).replace("\r", "\n")


def zip_dir(src, dst):
    with zipfile.ZipFile(dst, "w", zipfile.ZIP_DEFLATED) as z:
        names = []
        for root, _, files in os.walk(src):
            for f in files:
                p = os.path.join(root, f)
                names.append(os.path.relpath(p, src).replace(os.sep, "/"))
        names.sort(key=lambda n: (n != "[Content_Types].xml", n))
        for n in names:
            z.write(os.path.join(src, n), n)


def lo(args):
    subprocess.run(["soffice", "--headless", "--norestore"] + args, check=True, capture_output=True, timeout=1800)


def main():
    d = sys.argv[1]
    books = sorted(glob.glob(os.path.join(d, "wb*.json")), key=lambda p: int(re.findall(r"\d+", os.path.basename(p))[0]))
    xdir = os.path.join(d, "xlsx")
    os.makedirs(xdir, exist_ok=True)
    expected = {}
    for jp in books:
        name = os.path.basename(jp)[:-5]
        zip_dir(os.path.join(d, name), os.path.join(xdir, name + ".xlsx"))
        expected[name] = json.load(open(jp, encoding="utf-8"))
    xlsx = sorted(glob.glob(os.path.join(xdir, "*.xlsx")))
    csvdir, resaved = os.path.join(d, "lo-csv"), os.path.join(d, "lo-xlsx")
    # token 9 = true: save cell contents as shown; token 12 = -1: every sheet to its own file
    lo(["--convert-to", "csv:Text - txt - csv (StarCalc):44,34,76,1,,0,false,true,true,false,false,-1",
        "--outdir", csvdir] + xlsx)
    lo(["--convert-to", "xlsx", "--outdir", resaved] + xlsx)

    tables = cells = 0
    bad = []
    lo_cells = 0
    opx_gap = 0
    lo_gap = 0
    type_checked = 0
    for name, sheets in expected.items():
        wb = openpyxl.load_workbook(os.path.join(xdir, name + ".xlsx"))
        wb_lo = openpyxl.load_workbook(os.path.join(resaved, name + ".xlsx"))
        for si, rows in enumerate(sheets):
            tables += 1
            ws = wb[f"T{si}"]
            ws_lo = wb_lo[f"T{si}"]
            csv_path = os.path.join(csvdir, f"{name}-T{si}.csv")
            lo_rows = list(csv.reader(open(csv_path, encoding="utf-8", newline=""))) if os.path.exists(csv_path) else []
            for r, row in enumerate(rows):
                for c, cell in enumerate(row):
                    if cell is None:
                        continue
                    cells += 1
                    kind, val = cell
                    where = f"{name} T{si} R{r + 1}C{c + 1}"
                    got = ws.cell(row=r + 1, column=c + 1).value
                    lo_val = lo_rows[r][c] if r < len(lo_rows) and c < len(lo_rows[r]) else ""
                    lo_typed = ws_lo.cell(row=r + 1, column=c + 1).value
                    if kind == "n":
                        if not isinstance(got, (int, float)) or Decimal(repr(got)) != Decimal(val):
                            bad.append(f"{where}: openpyxl read number {val} as {got!r}")
                        if lo_val != val:
                            bad.append(f"{where}: LibreOffice shows number {val} as {lo_val!r}")
                        if not isinstance(lo_typed, (int, float)):
                            bad.append(f"{where}: LibreOffice re-saved number {val} as {lo_typed!r}")
                    else:
                        if got != val:
                            if got == openpyxl_model(val):
                                opx_gap += 1
                            else:
                                bad.append(f"{where}: openpyxl read {val!r} as {got!r}")
                        if lo_val != val:
                            if lo_val == lo_model(val):
                                lo_gap += 1
                            else:
                                bad.append(f"{where}: LibreOffice read {val!r} as {lo_val!r}")
                        if not isinstance(lo_typed, str):
                            bad.append(f"{where}: LibreOffice re-saved text {val!r} as {lo_typed!r}")
                    lo_cells += 1
                    type_checked += 1
    print(f"oracle: {len(expected)} workbooks, {tables} tables, {cells} cells re-read by openpyxl "
          f"{openpyxl.__version__} and LibreOffice: {len(bad)} mismatches")
    print(f"oracle: LibreOffice CSV export equals every cell ({lo_cells}) except {lo_gap} where LibreOffice folds "
          f"CR+LF inside a cell into one line break (its paragraph model); re-save keeps number/text type of {type_checked} cells")
    print(f"oracle: openpyxl ST_Xstring gap (control characters, literal _xHHHH_): {opx_gap} cells, "
          f"each exactly as openpyxl's own rule predicts")
    for b in bad[:20]:
        print("MISMATCH", b)
    sys.exit(1 if bad else 0)


if __name__ == "__main__":
    main()
