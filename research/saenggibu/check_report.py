#!/usr/bin/env python3
"""Open the 생기부 점검기 reports with two independent readers.

    python3 -I research/saenggibu/check_report.py target/debug/saenggibu

For every class fixture the CLI writes a report; then
  * openpyxl: the problem cells (over the limit, 기재 금지 의심) and only those
    carry a fill and a note, red for over the limit, yellow otherwise; the
    note names the category the CLI reported; the 점검 기준 sheet is there;
  * LibreOffice (soffice --headless --convert-to csv): every original cell of
    the fixture comes back with the same text in its shifted column.
Exits 1 on the first difference. Part of `make verify-full` for saenggibu.
"""
import csv
import io
import json
import pathlib
import shutil
import subprocess
import sys
import tempfile

import openpyxl

ROOT = pathlib.Path(__file__).resolve().parents[2]
FIX = ROOT / "apps" / "saenggibu" / "tests" / "fixtures"
CASES = [
    ("class-high.xlsx", ["--level", "high", "--year", "2026"]),
    ("class-high.xlsx", ["--level", "high", "--year", "2024"]),
    ("class-middle.csv", ["--level", "middle"]),
]
RED, YELLOW = "FFFFC7CE", "FFFFEB9C"


def fail(msg):
    print("FAIL " + msg)
    sys.exit(1)


def main(cli):
    soffice = shutil.which("soffice") or shutil.which("libreoffice")
    checked = 0
    with tempfile.TemporaryDirectory() as tmp:
        tmp = pathlib.Path(tmp)
        for name, args in CASES:
            out = tmp / (name + ".report.xlsx")
            r = subprocess.run([cli, "--batch", str(FIX / name), "-o", str(out), "--json", *args], capture_output=True, text=True)
            if r.returncode not in (0, 1):
                fail(f"{name}: exit {r.returncode}: {r.stderr}")
            meta = json.loads(r.stdout.splitlines()[0])
            header = meta["header"] - 1
            checked_cols = [c["col"] for c in meta["columns"] if c["area"]]
            # output column of each input column: 2 added after each checked one
            shift = {}
            extra = 0
            for c in meta["columns"]:
                shift[c["col"]] = c["col"] + extra
                if c["area"]:
                    extra += 2
            wb = openpyxl.load_workbook(out)
            if wb.sheetnames != ["점검 결과", "점검 기준"]:
                fail(f"{name}: sheets {wb.sheetnames}")
            ws = wb["점검 결과"]
            want = {}
            for row in meta["rows"]:
                for cell in row["cells"]:
                    problem = cell["over"] or cell["findings"]
                    if problem:
                        want[(row["row"], shift[cell["col"]] + 1)] = cell
            for xrow in ws.iter_rows():
                for c in xrow:
                    key = (c.row, c.column)
                    fill = c.fill.fgColor.rgb if c.fill is not None and c.fill.fill_type == "solid" else None
                    is_text_col = any(shift[k] + 1 == c.column for k in checked_cols)
                    if key in want:
                        cell = want[key]
                        if fill != (RED if cell["over"] else YELLOW):
                            fail(f"{name}: {c.coordinate} fill {fill}")
                        if c.comment is None:
                            fail(f"{name}: {c.coordinate} has no note")
                        for f in cell["findings"]:
                            if f["category_name"] not in c.comment.text:
                                fail(f"{name}: {c.coordinate} note lacks {f['category_name']}")
                        checked += 1
                    elif is_text_col and c.row > header + 1:
                        if c.comment is not None or fill:
                            fail(f"{name}: {c.coordinate} marked without a problem")
            if soffice:
                lo = tmp / "lo"
                lo.mkdir(exist_ok=True)
                subprocess.run([soffice, "--headless", "--convert-to", "csv:Text - txt - csv (StarCalc):44,34,76", "--outdir", str(lo), str(out)],
                               capture_output=True, timeout=120, check=True)
                rows = list(csv.reader(io.StringIO((lo / (out.stem + ".csv")).read_text(encoding="utf-8"))))
                src = source_grid(FIX / name)
                for r_i, srow in enumerate(src):
                    for c_i, v in enumerate(srow):
                        got = rows[r_i][shift[c_i]] if r_i < len(rows) and shift[c_i] < len(rows[r_i]) else ""
                        if got.replace("\r\n", "\n") != v.replace("\r\n", "\n"):
                            fail(f"{name}: LibreOffice row {r_i + 1} col {shift[c_i] + 1}: {got!r} != {v!r}")
    print(f"report oracle ok: {len(CASES)} reports, {checked} problem cells coloured with notes"
          + ("" if soffice else " (LibreOffice not found: cell texts not compared)"))


def source_grid(path):
    if path.suffix == ".csv":
        return list(csv.reader(io.StringIO(path.read_bytes().decode("cp949"))))
    ws = openpyxl.load_workbook(path).worksheets[0]
    out = []
    for row in ws.iter_rows(values_only=True):
        out.append(["" if v is None else str(v) for v in row])
    return out


if __name__ == "__main__":
    if len(sys.argv) != 2:
        sys.exit(__doc__)
    main(sys.argv[1])
