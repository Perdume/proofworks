#!/usr/bin/env python3
"""The xlslegacy oracle: LibreOffice saves each workbook as Excel 97-2003 (.xls) and again
as .xlsx; xlslegacy reads the .xls, xlsxread reads LibreOffice's .xlsx and openpyxl reads
the original, and every cell must agree.

    python3 oracle.py XLSLEGACY XLSXREAD CORPUS_DIR WORK_DIR [--record OUT_DIR]

Two comparisons per workbook:

1. **original** (the P19 gate): every value openpyxl reads from the original .xlsx (not
   formulas) equals xlslegacy's from the .xls: text exactly, numbers exactly (the .xls
   keeps the IEEE double), dates and times as serials, booleans, error values; sheet
   names and states; merged ranges.
2. **xlsxread**: every cell of LibreOffice's own .xlsx re-save, read by the workspace's
   xlsxread, equals xlslegacy's cell: kind, value, shown text, formula text.

Documented differences, counted and allowed:
- `lo-15-digits`: LibreOffice's .xlsx keeps 15 significant digits of a number
  (0.333333333333333) while its .xls keeps all 17 (0.3333333333333333); the value from
  the .xls is the original's (comparison 1 checks it exactly).
- `bool-constant`: LibreOffice writes a TRUE/FALSE cell as a formula; in .xlsx as
  `TRUE()`, in .xls as the constant token, which reads back as `TRUE`.
- `lo-veryhidden`: LibreOffice has no "very hidden" sheets; it saves them as hidden.
Any other difference fails the run (exit 1).

With --record OUT_DIR, the .xls files are copied to OUT_DIR and every cell as comparison
2's xlsxread side has it (after the documented differences) is written to
OUT_DIR/expected.tsv, which crates/xlslegacy/tests/oracle.rs checks in the quick gate:

    W <tab> file.xls <tab> date1904 (0/1)
    S <tab> sheet name <tab> state <tab> merged ranges "r0,c0,r1,c1" separated by spaces
    C <tab> row <tab> col <tab> type (s n b e d z) <tab> value <tab> raw or iso <tab> shown text <tab> =formula

Text is escaped as \\t \\n \\r \\\\; numbers are Python's shortest repr; a cell
with no formula has an empty last field; the shown text of a text cell that shows its
value is written \\=.
"""
import collections
import datetime as dt
import json
import os
import re
import shutil
import subprocess
import sys

import warnings

import openpyxl
from openpyxl.utils.datetime import CALENDAR_MAC_1904


HERE = os.path.dirname(os.path.abspath(__file__))


def lo_save(out, targets, files):
    """lo_batch.py: one LibreOffice process, formulas recalculated before saving."""
    for i in range(0, len(files), 300):
        subprocess.run([sys.executable, os.path.join(HERE, "lo_batch.py"), out] + targets + ["--"] + files[i:i + 300],
                       check=False, timeout=3600)


def run_json(binary, path):
    p = subprocess.run([binary, "--json", path], capture_output=True, timeout=120)
    if p.returncode != 0:
        return None, p.stderr.decode("utf-8", "replace").strip()
    return json.loads(p.stdout), None


def esc(s):
    return s.replace("\\", "\\\\").replace("\t", "\\t").replace("\n", "\\n").replace("\r", "\\r")


def cell_fields(c):
    t, v = c["t"], c.get("v")
    if t in ("n", "d"):
        vs = repr(float(v))
    elif t == "b":
        vs = "1" if v else "0"
    elif t == "z":
        vs = ""
    else:
        vs = esc(v)
    extra = c.get("raw") if t == "n" else c.get("iso") if t == "d" else ""
    f = c.get("f")
    d = esc(c.get("d", ""))
    if d == vs and t == "s":
        d = "\\="  # shown as its value (esc never writes a backslash before '=')
    return [str(c["r"]), str(c["c"]), t, vs, esc(extra or ""), d, "" if f is None else "=" + esc(f)]


def close15(x, y):
    """Equal, or equal once x is cut to 15 significant digits (LibreOffice's .xlsx)."""
    if x == y:
        return True
    try:
        x, y = float(x), float(y)
    except (TypeError, ValueError):
        return False
    return abs(x - y) <= 1e-14 * max(abs(x), abs(y))


def last_digit_apart(a, b):
    """Two shown numbers that differ only in their last digit, by one (rounding of a
    number cut to 15 digits)."""
    if len(a) != len(b) or a == b:
        return False
    i = next(k for k in range(len(a)) if a[k] != b[k])
    if not (a[i].isdigit() and b[i].isdigit() and abs(int(a[i]) - int(b[i])) == 1):
        # a carry: 0.30000000000000 vs 0.29999999999999
        return a[i:].strip("0123456789") == b[i:].strip("0123456789") and a[:i] == b[:i]
    return a[i + 1:] == b[i + 1:] or all(c in "09" for c in a[i + 1:] + b[i + 1:])


def unescape_x(s):
    """Excel's _xHHHH_ escapes, which openpyxl leaves as written and Excel, LibreOffice and
    xlsxread decode."""
    return re.sub(r"_x([0-9A-Fa-f]{4})_", lambda m: chr(int(m.group(1), 16)), s)


def is_date_format(f):
    return bool(re.search(r"[ymdhs]", re.sub(r'"[^"]*"|\\.|\[[^]]*\]', "", f or "").lower()))


def serial(v, epoch1904):
    if isinstance(v, dt.datetime):
        base = dt.datetime(1904, 1, 1) if epoch1904 else dt.datetime(1899, 12, 30)
        d = v - base
        s = d.days + d.seconds / 86400 + d.microseconds / 86400e6
        if not epoch1904 and 0 < s < 61:
            s -= 1
        return s
    if isinstance(v, dt.date):
        return serial(dt.datetime(v.year, v.month, v.day), epoch1904)
    if isinstance(v, dt.time):
        return (v.hour * 3600 + v.minute * 60 + v.second + v.microsecond / 1e6) / 86400
    if isinstance(v, dt.timedelta):
        return v.days + v.seconds / 86400 + v.microseconds / 86400e6
    return None


class Report:
    def __init__(self):
        self.kinds = collections.Counter()
        self.examples = {}
        self.bad = 0

    def add(self, kind, documented, example):
        self.kinds[kind] += 1
        self.examples.setdefault(kind, example)
        if not documented:
            self.bad += 1


def compare_original(rep, name, orig_path, mine):
    wb = openpyxl.load_workbook(orig_path)
    epoch1904 = wb.epoch == CALENDAR_MAC_1904
    sheets = mine["sheets"]
    if [s.title for s in wb.worksheets] != [s["name"] for s in sheets]:
        rep.add("original:sheet-names", False, (name, [s.title for s in wb.worksheets], [s["name"] for s in sheets]))
        return 0
    n = 0
    for ws, ms in zip(wb.worksheets, sheets):
        state = ws.sheet_state
        if state != ms["state"]:
            documented = state == "veryHidden" and ms["state"] == "hidden"
            rep.add("lo-veryhidden" if documented else "original:state", documented, (name, ws.title, state, ms["state"]))
        cells = {(c["r"], c["c"]): c for c in ms["table"]["cells"]}
        merged = sorted(tuple(m) for m in ms["table"]["merged"])
        theirs = sorted((m.min_row - 1, m.min_col - 1, m.max_row - 1, m.max_col - 1) for m in ws.merged_cells.ranges)
        if merged != theirs:
            rep.add("original:merged", False, (name, ws.title, theirs, merged))
        for row in ws.iter_rows():
            for c in row:
                v = c.value
                if isinstance(v, str) and v.startswith("="):
                    # the formula text, as typed
                    m = cells.get((c.row - 1, c.column - 1))
                    n += 1
                    if m is None or m.get("f") != v[1:]:
                        rep.add("original:formula", False, (name, ws.title, c.coordinate, v, m and m.get("f")))
                    continue
                if v is None or c.data_type == "f":
                    continue
                n += 1
                k = (c.row - 1, c.column - 1)
                m = cells.get(k)
                ok = False
                if m is None:
                    ok = isinstance(v, str) and v == ""
                elif isinstance(v, bool):
                    ok = m["t"] == "b" and m["v"] == v
                elif c.data_type == "e":
                    ok = m["t"] == "e" and m["v"] == v
                elif isinstance(v, str):
                    ok = m["t"] == "s" and m["v"] == v
                elif isinstance(v, (int, float)):
                    ok = m["t"] in ("n", "d") and float(m["v"]) == float(v)
                else:
                    s = serial(v, epoch1904)
                    # openpyxl reads times to the millisecond
                    ok = s is not None and m["t"] in ("n", "d") and abs(float(m["v"]) - s) < 1e-8
                if not ok and isinstance(v, str) and m is not None and m["t"] == "s" and m["v"] == unescape_x(v):
                    rep.add("openpyxl-xhhhh", True, (name, ws.title, c.coordinate, v, m["v"]))
                    continue
                if not ok and c.data_type == "e" and is_date_format(c.number_format) and m is not None \
                        and m["t"] in ("n", "d"):
                    rep.add("openpyxl-date-limit", True, (name, ws.title, c.coordinate, v, m["v"]))
                    continue
                if not ok:
                    rep.add("original:value", False, (name, ws.title, c.coordinate, repr(v), m))
    return n


def compare_xlsxread(rep, name, mine, theirs, recorded):
    if [s["name"] for s in mine["sheets"]] != [s["name"] for s in theirs["sheets"]]:
        rep.add("xlsxread:sheet-names", False, (name,))
        return 0
    n = 0
    for ms, ts in zip(mine["sheets"], theirs["sheets"]):
        if ms["state"] != ts["state"]:
            rep.add("xlsxread:state", False, (name, ms["name"], ms["state"], ts["state"]))
        mt, tt = ms["table"], ts["table"]
        if "error" in mt or "error" in tt:
            rep.add("xlsxread:error", False, (name, ms["name"], mt.get("error"), tt.get("error")))
            continue
        if sorted(map(tuple, mt["merged"])) != sorted(map(tuple, tt["merged"])):
            rep.add("xlsxread:merged", False, (name, ms["name"], mt["merged"], tt["merged"]))
        mc = {(c["r"], c["c"]): c for c in mt["cells"]}
        tc = {(c["r"], c["c"]): c for c in tt["cells"]}
        exp_cells = []
        for k in sorted(set(mc) | set(tc)):
            n += 1
            x, y = mc.get(k), tc.get(k)
            want = dict(y) if y else None
            if x != y:
                if x is None or y is None:
                    rep.add("xlsxread:missing", False, (name, ms["name"], k, x, y))
                else:
                    fields = sorted(set(x) | set(y))
                    bad = []
                    for f in fields:
                        a, b = x.get(f), y.get(f)
                        if a == b:
                            continue
                        if f in ("v", "raw") and x["t"] in ("n", "d") and close15(a, b):
                            rep.add("lo-15-digits", True, (name, ms["name"], k, a, b))
                            want[f] = a
                            continue
                        if f == "d" and x["t"] == y["t"] and x["t"] in ("n", "d") and x["v"] != y["v"] \
                                and close15(x["v"], y["v"]):
                            # the shown text of a number LibreOffice's .xlsx cut to 15 digits
                            # (xlslegacy's numfmt is xlsxread's, so the text follows the value)
                            rep.add("lo-15-digits-shown", True, (name, ms["name"], k, a, b))
                            want[f] = a
                            continue
                        if f in ("t", "v", "raw", "iso", "d") and y["t"] == "s" and x["t"] in ("n", "d") \
                                and x["v"] == 0.0 and x.get("f") is not None and x.get("f") == y.get("f"):
                            # LibreOffice's .xls stores 0 as the result of a text formula in a
                            # cell with a number format (its .xlsx keeps the text)
                            rep.add("lo-formatted-text-formula", True, (name, ms["name"], k, x, y))
                            want = dict(x)
                            continue
                        if f == "f" and a == "#N/A" and x["t"] == y["t"] == "e" and b == y["v"]:
                            # LibreOffice saves an error value as a formula: in .xls always the
                            # token #N/A (the cached error is right), in .xlsx the error itself
                            rep.add("lo-error-formula", True, (name, ms["name"], k, a, b))
                            want[f] = a
                            continue
                        if f == "f" and a and b and a == b.replace("TRUE()", "TRUE").replace("FALSE()", "FALSE"):
                            # LibreOffice's .xlsx writes the constants TRUE and FALSE as TRUE() and
                            # FALSE(); its .xls keeps them as constants
                            rep.add("lo-bool-function", True, (name, ms["name"], k, a, b))
                            want[f] = a
                            continue
                        if f == "f" and b in ("TRUE()", "FALSE()") and a in (b[:-2], None) and x["t"] == "b":
                            rep.add("bool-constant", True, (name, ms["name"], k, a, b))
                            if a is None:
                                want.pop("f", None)
                            else:
                                want[f] = a
                            continue
                        bad.append(f)
                    if bad:
                        rep.add("xlsxread:" + ",".join(bad), False, (name, ms["name"], k, x, y))
            if want is not None:
                exp_cells.append(want)
        if recorded is not None:
            recorded.append({"name": ms["name"], "state": ts["state"], "merged": tt["merged"], "cells": exp_cells})
    return n


def main():
    # openpyxl warns about every out-of-range date (counted below as openpyxl-date-limit)
    warnings.filterwarnings("ignore", category=UserWarning, module="openpyxl")
    args = sys.argv[1:]
    record = None
    if "--record" in args:
        i = args.index("--record")
        record = args[i + 1]
        del args[i:i + 2]
    mine_bin, theirs_bin, corpus, work = [os.path.abspath(a) for a in args[:4]]
    files = sorted(f for f in os.listdir(corpus) if f.endswith(".xlsx"))
    lo_out = os.path.join(work, "lo")
    shutil.rmtree(lo_out, ignore_errors=True)
    os.makedirs(lo_out)
    lo_xls = lo_xlsx = lo_out
    lo_save(lo_out, ["xls:MS Excel 97", "xlsx:Calc MS Excel 2007 XML"], [os.path.join(corpus, f) for f in files])
    rep = Report()
    n_orig = n_cells = 0
    tsv = ["# xlslegacy oracle subset, written by research/xlslegacy/oracle.py --record"]
    if record:
        os.makedirs(record, exist_ok=True)
    for f in files:
        stem = f[:-5]
        xls, xlsx = os.path.join(lo_xls, stem + ".xls"), os.path.join(lo_xlsx, stem + ".xlsx")
        if not os.path.exists(xls) or not os.path.exists(xlsx):
            rep.add("libreoffice-did-not-convert", False, (f,))
            continue
        mine, err = run_json(mine_bin, xls)
        if mine is None:
            rep.add("xlslegacy-failed", False, (f, err))
            continue
        theirs, err = run_json(theirs_bin, xlsx)
        if theirs is None:
            rep.add("xlsxread-failed", False, (f, err))
            continue
        n_orig += compare_original(rep, f, os.path.join(corpus, f), mine)
        recorded = [] if record else None
        n_cells += compare_xlsxread(rep, f, mine, theirs, recorded)
        if record:
            shutil.copy(xls, os.path.join(record, stem + ".xls"))
            tsv.append(f"W\t{stem}.xls\t{int(bool(theirs['date1904']))}")
            for sh in recorded:
                merged = " ".join(",".join(str(x) for x in m) for m in sh["merged"])
                tsv.append(f"S\t{esc(sh['name'])}\t{sh['state']}\t{merged}")
                for c in sh["cells"]:
                    tsv.append("C\t" + "\t".join(cell_fields(c)))
    if record:
        with open(os.path.join(record, "expected.tsv"), "w", encoding="utf-8", newline="\n") as fh:
            fh.write("\n".join(tsv) + "\n")
    print(f"xlslegacy oracle: {len(files)} workbooks, {n_orig} original values, {n_cells} cells against xlsxread")
    for k, v in sorted(rep.kinds.items()):
        print(f"  {k}: {v}  e.g. {rep.examples[k]}"[:400])
    if rep.bad:
        print(f"xlslegacy oracle: {rep.bad} undocumented differences")
        sys.exit(1)
    print("xlslegacy oracle: every difference is a documented kind")


if __name__ == "__main__":
    main()
