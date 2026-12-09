#!/usr/bin/env python3
"""Open every recommended copy with the real readers.

For each case and each ooxmlscan fixture: `sendcheck copy` (recommended: remove
what does not change visible values, mask what stays in hidden places) writes a
copy, and this requires
  * openpyxl 3.1 to load it, with the same value in every visible cell as the
    original (formulas, and the cached values a reader shows);
  * LibreOffice headless to open it and save it again, with the same visible
    cells as LibreOffice's own re-save of the original.
Visible cells are the cells of visible sheets that the check does not list in
a hidden place (`sendcheck check --json --texts`): a hidden row or column, a
`;;;` format, white or tiny text, outside the print area and so on are exactly
what a copy is meant to change. After LibreOffice, cells whose formula reads
another workbook are left out too: LibreOffice shows them from the external
link's cached values, which the copy masks on purpose (Excel shows the value
stored in the cell until links are updated).

usage: oracle_copies.py --bin target/release/sendcheck [DIR ...]
"""
import argparse
import json
import os
import shutil
import subprocess
import sys
import tempfile

import openpyxl


def hidden_cells(bin_, path):
    r = subprocess.run([bin_, "check", path, "--json", "--texts", "--year", "2026"], capture_output=True, text=True)
    d = json.loads(r.stdout)
    return {(t["sheet"], t["cell"]) for t in d.get("texts", []) if t["hidden"] and "cell" in t}


def external_formula_cells(path):
    wb = openpyxl.load_workbook(path)
    return {(ws.title, c.coordinate) for ws in wb.worksheets for row in ws.iter_rows() for c in row
            if isinstance(c.value, str) and c.value.startswith("=") and "[" in c.value}


def visible_cells(path, data_only, hidden):
    wb = openpyxl.load_workbook(path, data_only=data_only)
    out = {}
    for ws in wb.worksheets:
        if ws.sheet_state != "visible":
            continue
        for row in ws.iter_rows():
            for c in row:
                if isinstance(c, openpyxl.cell.cell.MergedCell) or c.value is None or str(c.value) == "":
                    continue
                if (ws.title, c.coordinate) in hidden:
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
    compared = 0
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
            hidden = hidden_cells(a.bin, src)
            for data_only in (False, True):
                try:
                    want = visible_cells(src, data_only, hidden)
                    got = visible_cells(out, data_only, hidden)
                except Exception as e:  # noqa: BLE001
                    failures.append(f"{name}: openpyxl: {e!r}")
                    break
                if want != got:
                    diff = sorted(set(want.items()) ^ set(got.items()))[:4]
                    failures.append(f"{name}: visible cells differ (data_only={data_only}): {diff}")
            copies.append((name, src, out, hidden))
        # LibreOffice: open every original and every copy and save them again.
        lo = os.path.join(work, "lo")
        orig = os.path.join(work, "orig")
        os.makedirs(lo)
        os.makedirs(orig)
        for i, (name, src, out, _) in enumerate(copies):
            shutil.copy(src, os.path.join(orig, os.path.basename(out)))
        for d in (orig, work):
            subprocess.run(
                ["soffice", f"-env:UserInstallation=file://{work}/profile", "--headless", "--convert-to", "xlsx:Calc MS Excel 2007 XML",
                 "--outdir", os.path.join(lo, os.path.basename(d))]
                + [os.path.join(d, os.path.basename(c[2])) for c in copies],
                capture_output=True, text=True, timeout=1800,
            )
        compared = 0
        for name, src, out, hidden in copies:
            a_ = os.path.join(lo, "orig", os.path.basename(out))
            b_ = os.path.join(lo, os.path.basename(work), os.path.basename(out))
            if not os.path.exists(b_):
                failures.append(f"{name}: LibreOffice did not open the copy")
                continue
            if not os.path.exists(a_):
                continue  # LibreOffice cannot open the original either
            try:
                skip = hidden | external_formula_cells(src)
                want = visible_cells(a_, True, skip)
                got = visible_cells(b_, True, skip)
            except Exception as e:  # noqa: BLE001
                failures.append(f"{name}: openpyxl on LibreOffice's files: {e!r}")
                continue
            compared += 1
            if want != got:
                diff = sorted(set(want.items()) ^ set(got.items()))[:4]
                failures.append(f"{name}: visible cells differ after LibreOffice: {diff}")
    finally:
        shutil.rmtree(work, ignore_errors=True)
    if failures:
        print("\n".join(failures))
        sys.exit(1)
    print(f"oracle: {len(files)} recommended copies, openpyxl reads the same visible cells (formulas and values) in {len(copies)}, "
          f"LibreOffice opens every copy and shows the same visible values as for the original in {compared}")


if __name__ == "__main__":
    main()
