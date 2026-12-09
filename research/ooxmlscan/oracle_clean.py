#!/usr/bin/env python3
"""Open every cleaned and masked fixture copy with the real readers.

For each fixture: `ooxmlscan clean` (all actions) and `ooxmlscan mask ZQ` write a
copy as a directory; this zips it ([Content_Types].xml first) and requires
  * openpyxl 3.1 to load it, with the same visible-sheet cell values as the original
    when hidden cells were not cleared (a second clean with --keep clear-hidden-cells);
  * LibreOffice headless to convert it (to CSV of the first sheet), and that CSV to
    equal the original's for the copy that keeps hidden cells.

usage: oracle_clean.py --bin target/release/ooxmlscan [--fixtures DIR] [--xlsx DIR]
"""
import argparse
import io
import os
import shutil
import subprocess
import sys
import tempfile
import zipfile

import openpyxl


def zip_dir(d, out):
    names = []
    for root, _, files in os.walk(d):
        for f in files:
            p = os.path.join(root, f)
            names.append(os.path.relpath(p, d).replace(os.sep, "/"))
    names.sort(key=lambda n: (n != "[Content_Types].xml", n))
    with zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as z:
        for n in names:
            z.write(os.path.join(d, *n.split("/")), n)


def visible_values(path):
    wb = openpyxl.load_workbook(path)
    out = {}
    for ws in wb.worksheets:
        if ws.sheet_state != "visible":
            continue
        for row in ws.iter_rows():
            for c in row:
                if c.value is not None and not isinstance(c, openpyxl.cell.cell.MergedCell):
                    out[(ws.title, c.coordinate)] = str(c.value)
    return out


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--bin", required=True)
    here = os.path.dirname(os.path.abspath(__file__))
    root = os.path.dirname(os.path.dirname(here))
    ap.add_argument("--fixtures", default=os.path.join(root, "crates/ooxmlscan/tests/fixtures"))
    ap.add_argument("--xlsx", default=os.path.join(here, "fixtures"))
    a = ap.parse_args()
    names = sorted({l.split("\t")[0] for l in open(os.path.join(a.fixtures, "manifest.tsv")) if l.strip() and not l.startswith("#")})
    work = tempfile.mkdtemp(prefix="ooxmlscan-oracle-")
    failures = []
    copies = []
    try:
        for n in names:
            src = os.path.join(a.fixtures, n)
            for kind, args in [("all", ["clean"]), ("keep", ["clean"]), ("mask", ["mask"])]:
                out = os.path.join(work, f"{n}.{kind}")
                if kind == "mask":
                    cmd = [a.bin, "mask", src, out, "ZQ", "[가림]"]
                elif kind == "keep":
                    cmd = [a.bin, "clean", src, out, "--keep", "clear-hidden-cells,remove-hidden-sheets,remove-external-cache"]
                else:
                    cmd = [a.bin, "clean", src, out]
                r = subprocess.run(cmd, capture_output=True, text=True)
                if r.returncode == 2:
                    failures.append(f"{n} {kind}: ooxmlscan failed: {r.stderr.strip()}")
                    continue
                x = out + ".xlsx"
                zip_dir(out, x)
                copies.append((n, kind, x))
        # openpyxl
        for n, kind, x in copies:
            if n == "unreadable":
                continue  # the original is broken on purpose (a malformed comments part)
            try:
                got = visible_values(x)
            except Exception as e:  # noqa: BLE001
                failures.append(f"{n} {kind}: openpyxl cannot open the copy: {e}")
                continue
            if kind == "keep":
                want = visible_values(os.path.join(a.xlsx, n + ".xlsx"))
                if got != want:
                    failures.append(f"{n} keep: visible cells differ: {sorted(set(want.items()) ^ set(got.items()))[:4]}")
        # LibreOffice: convert all copies and the originals in one run per directory.
        lo = os.path.join(work, "lo")
        os.makedirs(lo)
        profile = f"-env:UserInstallation=file://{work}/profile"
        batch = [x for _, _, x in copies]
        originals = [os.path.join(a.xlsx, n + ".xlsx") for n in names]
        for group, outdir in [(batch, os.path.join(lo, "copies")), (originals, os.path.join(lo, "orig"))]:
            os.makedirs(outdir)
            for i in range(0, len(group), 40):
                subprocess.run(["soffice", profile, "--headless", "--convert-to", "csv", "--outdir", outdir] + group[i : i + 40], capture_output=True, timeout=600)
        for n, kind, x in copies:
            csv = os.path.join(lo, "copies", os.path.basename(x)[:-5] + ".csv")
            if not os.path.exists(csv):
                failures.append(f"{n} {kind}: LibreOffice could not convert the copy")
                continue
            if kind == "keep":
                orig = os.path.join(lo, "orig", n + ".csv")
                if os.path.exists(orig) and open(orig, "rb").read() != open(csv, "rb").read():
                    failures.append(f"{n} keep: LibreOffice reads the first sheet differently after cleaning")
        print(f"oracle: {len(copies)} cleaned/masked copies of {len(names)} fixtures opened by openpyxl and LibreOffice, {len(failures)} problems")
        for f in failures:
            print("  " + f)
        sys.exit(1 if failures else 0)
    finally:
        shutil.rmtree(work, ignore_errors=True)


if __name__ == "__main__":
    main()
