"""LibreOffice opens what the page downloaded (verify-full).

    python3 -I office.py DIR

DIR holds page.xlsx and page.docx, downloaded by the browser test
(apps/pseudocheck/tests/e2e.js with PSEUDOCHECK_KEEP=DIR). LibreOffice
(headless soffice) converts
  * the .xlsx's first sheet (자료) to CSV: as many data rows as the 처리 내역
    sheet's 남은 행 수 (read with openpyxl), no identifier column;
  * the .docx to text: the 처리 내역 numbers (원본 행 수, 지운 행 수, 남은 행 수,
    k, l, 기준일) appear in it, and no verdict.
LibreOffice has no .hwpx filter; the .hwpx is checked by hwpxwrite's package
rules and read back by doctext in `cargo test`, and its text by oracle.py.
Exit 77 when soffice is missing (the caller reports the skip).
"""
import csv
import os
import shutil
import subprocess
import sys
import tempfile


def main():
    d = sys.argv[1]
    soffice = shutil.which("soffice") or shutil.which("libreoffice")
    if not soffice:
        sys.exit(77)
    import openpyxl
    wb = openpyxl.load_workbook(os.path.join(d, "page.xlsx"), read_only=True)
    items = {str(r[0]): str(r[1]) for r in wb["처리 내역"].iter_rows(values_only=True) if r and r[0] is not None and len(r) > 1 and r[1] is not None}
    left = int(items["남은 행 수"].replace(",", ""))
    with tempfile.TemporaryDirectory() as t:
        prof = "file://" + os.path.join(t, "profile")
        for src, conv in (("page.xlsx", "csv:Text - txt - csv (StarCalc):44,34,76,1"), ("page.docx", "txt:Text (encoded):UTF8")):
            shutil.copy(os.path.join(d, src), os.path.join(t, src))
            subprocess.run([soffice, f"-env:UserInstallation={prof}", "--headless", "--convert-to", conv, "--outdir", t, os.path.join(t, src)],
                           check=True, capture_output=True, timeout=180)
        with open(os.path.join(t, "page.csv"), encoding="utf-8") as f:
            rows = list(csv.reader(f))
        text = open(os.path.join(t, "page.txt"), encoding="utf-8-sig").read()
    fails = []
    if len(rows) - 1 != left:
        fails.append(f"LibreOffice reads {len(rows) - 1} data rows, 처리 내역 says {left}")
    if any(h in rows[0] for h in ("이름", "주민등록번호", "휴대전화")):
        fails.append(f"identifier column in {rows[0]}")
    lines = [l.strip() for l in text.splitlines()]
    for key in ("원본 행 수", "지운 행 수", "남은 행 수", "k (무리 최소 인원)", "l (무리 안 민감 정보 종류 수)", "기준일 (생년월일→나이)"):
        if key not in lines or lines[lines.index(key) + 1] != items[key]:
            fails.append(f"report {key}: {lines[lines.index(key) + 1] if key in lines else 'missing'} != {items[key]}")
    if "적정하" in text or "부적정" in text:
        fails.append("the report states a verdict")
    if fails:
        sys.exit("pseudocheck office: " + "; ".join(fails))
    print(f"pseudocheck office: LibreOffice reads the page's .xlsx ({left:,} rows, no identifier column) and .docx (처리 내역 numbers, no verdict)")


if __name__ == "__main__":
    main()
