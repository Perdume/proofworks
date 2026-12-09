#!/usr/bin/env python3
"""verify-full oracle: the .xlsx reports open in openpyxl and LibreOffice and
say what the comparison found.

    python3 research/sheetdiff/open_reports.py target/release/sheetdiff

For every fixture case in apps/sheetdiff/tests/golden.json it writes the
report with the CLI, then
  * openpyxl reads it: five sheets, the marked cells of 새 판(표시) have the
    green or yellow fill the comparison says, 추가된 줄 / 삭제된 줄 / 바뀐 칸 have
    one row per result;
  * LibreOffice (soffice --headless --convert-to csv) converts 새 판(표시)
    without complaint, and its cells match openpyxl's text.
Exit 2 when openpyxl or soffice is missing.
"""
import csv
import json
import pathlib
import shutil
import subprocess
import sys
import tempfile

ROOT = pathlib.Path(__file__).resolve().parents[2]
TESTS = ROOT / "apps" / "sheetdiff" / "tests"
GREEN, YELLOW, RED = "FFC6EFCE", "FFFFEB9C", "FFFFC7CE"


def cli_args(opts):
    a = []
    if "key" in opts:
        a += ["--order"] if opts["key"] == [] else ["--key", ",".join(opts["key"])]
    if opts.get("trim") is False and opts.get("commas") is False:
        a.append("--exact")
    elif opts.get("trim") is False or opts.get("commas") is False:
        return None  # one of the two only: not a CLI switch
    if opts.get("case"):
        a.append("--ignore-case")
    if opts.get("order"):
        a.append("--any-order")
    return a


def text(v):
    if v is None:
        return ""
    if isinstance(v, float) and v.is_integer():
        return str(int(v))
    return str(v)


def main():
    try:
        import openpyxl
    except ImportError:
        print("openpyxl missing")
        return 2
    soffice = shutil.which("soffice")
    if not soffice:
        print("soffice missing")
        return 2
    exe = pathlib.Path(sys.argv[1]).resolve()
    golden = json.loads((TESTS / "golden.json").read_text(encoding="utf-8"))
    bad = 0
    checked = 0
    with tempfile.TemporaryDirectory() as tmp:
        tmp = pathlib.Path(tmp)
        for case in golden["cases"]:
            args = cli_args(case["opts"])
            if args is None:
                continue
            out = tmp / f"{case['name']}.xlsx"
            subprocess.run([exe, TESTS / "fixtures" / case["old"], TESTS / "fixtures" / case["new"], "--xlsx", out, *args],
                           check=False, capture_output=True)
            s = case["compare"]["summary"]
            wb = openpyxl.load_workbook(out)
            names = wb.sheetnames
            problems = []
            if names != ["요약", "새 판(표시)", "바뀐 칸", "추가된 줄", "삭제된 줄"]:
                problems.append(f"sheets {names}")
            ws = wb["새 판(표시)"]
            fills = {}
            for row in ws.iter_rows():
                for c in row:
                    if c.fill is not None and c.fill.fill_type == "solid":
                        fills[(c.row, c.column)] = c.fill.fgColor.rgb
            width = len(case["compare"]["b"]["columns"])
            header = case["compare"]["b"]["header"]
            want = {}
            for r in case["compare"]["rows"]:
                if r["t"] == "add":
                    row = r["b"] - header
                    for col in range(1, width + 2):
                        want[(row, col)] = GREEN
                elif r["t"] == "chg":
                    row = r["b"] - header
                    cols = case["compare"]["columns"]
                    bcols = case["compare"]["b"]["columns"]
                    for oc, _old in r["c"]:
                        if oc < len(bcols):
                            want[(row, bcols.index(cols[oc]) + 1 if cols[oc] in bcols else oc + 1)] = YELLOW
                    want[(row, width + 1)] = YELLOW
            if fills != want:
                problems.append(f"fills {sorted(fills.items())} != {sorted(want.items())}")
            counts = {"추가된 줄": s["added"], "삭제된 줄": s["removed"], "바뀐 칸": s["changed_cells"]}
            for sheet, n in counts.items():
                if wb[sheet].max_row - 1 != n and not (n == 0 and wb[sheet].max_row <= 1):
                    problems.append(f"{sheet}: {wb[sheet].max_row - 1} rows, want {n}")
            for row in wb["삭제된 줄"].iter_rows(min_row=2):
                for c in row[1:]:
                    if c.fill.fill_type == "solid" and c.fill.fgColor.rgb != RED:
                        problems.append("삭제된 줄 not red")
            # LibreOffice: the marked sheet converts and reads the same
            lo = tmp / "lo"
            lo.mkdir(exist_ok=True)
            r = subprocess.run([soffice, "--headless", "--convert-to", "csv:Text - txt - csv (StarCalc):44,34,76,1,,0,false,true,false,false,false,2",
                                "--outdir", lo, out], capture_output=True, text=True, timeout=180)
            conv = lo / f"{case['name']}-새 판(표시).csv"
            if r.returncode != 0 or not conv.exists():
                problems.append(f"LibreOffice could not convert: {r.stderr.strip()[:200]} {sorted(p.name for p in lo.iterdir())}")
            else:
                lo_rows = list(csv.reader(conv.read_text(encoding="utf-8-sig").splitlines()))
                py_rows = [[text(c.value) for c in row] for row in ws.iter_rows()]
                for i, (a, b) in enumerate(zip(lo_rows, py_rows)):
                    a = [x for x in a]
                    while a and a[-1] == "":
                        a.pop()
                    while b and b[-1] == "":
                        b.pop()
                    if a != b:
                        problems.append(f"LibreOffice row {i + 1}: {a} != openpyxl {b}")
                        break
                if len(lo_rows) != len(py_rows):
                    problems.append(f"LibreOffice {len(lo_rows)} rows, openpyxl {len(py_rows)}")
            checked += 1
            if problems:
                bad += 1
                print(f"FAIL {case['name']}")
                for p in problems:
                    print("   ", p)
            else:
                print(f"ok   {case['name']}: openpyxl fills and counts, LibreOffice cells")
    print(f"{checked} reports opened, {bad} failed")
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
