#!/usr/bin/env python3
"""Open every recommended copy with the real readers.

For each case and each ooxmlscan fixture: `sendcheck copy` (recommended: remove
what does not change visible values, mask what stays in hidden places) writes a
copy, and this requires
  * openpyxl 3.1 to load it, with the same values in every visible cell of every
    visible sheet (formulas and cached values) as the original;
  * LibreOffice headless to open it and save it again, and openpyxl to read the
    same visible cells from LibreOffice's file.
A visible cell is one on a visible sheet whose row and column are not hidden.

usage: oracle_copies.py --bin target/release/sendcheck [DIR ...]
"""
import argparse
import os
import shutil
import subprocess
import sys
import tempfile

import openpyxl
from openpyxl.utils import get_column_letter


def hidden_columns(ws):
    out = set()
    for key, d in ws.column_dimensions.items():
        if d.hidden or (d.width is not None and d.width == 0 and d.customWidth):
            lo, hi = d.min or openpyxl.utils.column_index_from_string(key), d.max or openpyxl.utils.column_index_from_string(key)
            out.update(get_column_letter(i) for i in range(lo, hi + 1))
    return out


def visible_cells(path, data_only):
    wb = openpyxl.load_workbook(path, data_only=data_only)
    out = {}
    for ws in wb.worksheets:
        if ws.sheet_state != "visible":
            continue
        cols = hidden_columns(ws)
        rows = {r for r, d in ws.row_dimensions.items() if d.hidden or d.height == 0}
        for row in ws.iter_rows():
            for c in row:
                if isinstance(c, openpyxl.cell.cell.MergedCell) or c.value is None:
                    continue
                if c.row in rows or c.column_letter in cols:
                    continue
                out[(ws.title, c.coordinate)] = str(c.value)
    return out


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--bin", required=True)
    ap.add_argument("dirs", nargs="*")
    a = ap.parse_args()
    here = os.path.dirname(os.path.abspath(__file__))
    root = os.path.dirname(os.path.dirname(here))
    dirs = a.dirs or [os.path.join(here, "cases"), os.path.join(root, "research/ooxmlscan/fixtures")]
    files = sorted(os.path.join(d, f) for d in dirs for f in os.listdir(d) if f.endswith(".xlsx"))
    work = tempfile.mkdtemp(prefix="sendcheck-oracle-")
    failures = []
    copies = []
    try:
        for i, src in enumerate(files):
            out = os.path.join(work, f"{i:03d}.xlsx")
            r = subprocess.run([a.bin, "copy", src, out, "--year", "2026"], capture_output=True, text=True)
            name = os.path.relpath(src, root)
            if r.returncode != 0:
                failures.append(f"{name}: sendcheck copy exit {r.returncode}: {r.stdout}{r.stderr}")
                continue
            if os.path.basename(src) == "unreadable.xlsx":
                continue  # a damaged part on purpose: openpyxl refuses the original too
            for data_only in (False, True):
                try:
                    want = visible_cells(src, data_only)
                    got = visible_cells(out, data_only)
                except Exception as e:  # noqa: BLE001
                    failures.append(f"{name}: openpyxl: {e!r}")
                    break
                if want != got:
                    diff = sorted(set(want.items()) ^ set(got.items()))[:4]
                    failures.append(f"{name}: visible cells differ (data_only={data_only}): {diff}")
            copies.append((name, src, out))
        # LibreOffice: open every copy and save it again, in one call.
        lo = os.path.join(work, "lo")
        os.makedirs(lo)
        r = subprocess.run(
            ["soffice", f"-env:UserInstallation=file://{work}/profile", "--headless", "--convert-to", "xlsx:Calc MS Excel 2007 XML", "--outdir", lo]
            + [c[2] for c in copies],
            capture_output=True, text=True, timeout=1200,
        )
        for name, src, out in copies:
            back = os.path.join(lo, os.path.basename(out))
            if not os.path.exists(back):
                failures.append(f"{name}: LibreOffice did not open the copy")
                continue
            try:
                want = visible_cells(src, True)
                got = visible_cells(back, True)
            except Exception as e:  # noqa: BLE001
                failures.append(f"{name}: openpyxl on LibreOffice's file: {e!r}")
                continue
            # LibreOffice writes numbers its own way (1 vs 1.0) and drops empty strings.
            norm = lambda d: {k: v.rstrip("0").rstrip(".") if v.replace(".", "", 1).isdigit() else v for k, v in d.items() if v != ""}
            if norm(want) != norm(got):
                diff = sorted(set(norm(want).items()) ^ set(norm(got).items()))[:4]
                failures.append(f"{name}: visible cells differ after LibreOffice: {diff}")
    finally:
        shutil.rmtree(work, ignore_errors=True)
    if failures:
        print("\n".join(failures))
        sys.exit(1)
    print(f"oracle: {len(files)} recommended copies, openpyxl reads the same visible cells (formulas and values), "
          f"LibreOffice opens and re-saves {len(copies)} of them with the same visible values")


if __name__ == "__main__":
    main()
