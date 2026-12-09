#!/usr/bin/env python3
"""Write the table fixtures of apps/renamer/tests/fixtures with openpyxl 3.1.5 (Excel's own
writer is not here; LibreOffice re-saves them in research/renamer/oracle.py).

    python3 -I research/renamer/make_fixtures.py

- 명단.xlsx: a class list as a school exports it: a title row, then 번호, 학번, 성명, 별명;
  two namesakes (김서연), a short name inside a longer one (이민, 이민수), an alias (Yerin).
- 대응표.xlsx: an old -> new table typed by hand: a header row, old names with and without
  their extension, an empty new name.
- 대응표-cp949.csv: the same pairs saved by Korean Excel as "CSV (쉼표로 분리)", CP949.
"""
import csv
import io
import pathlib

import openpyxl

OUT = pathlib.Path(__file__).resolve().parents[2] / "apps" / "renamer" / "tests" / "fixtures"
ROSTER = [
    (1, "10201", "이민", ""),
    (2, "10202", "이민수", ""),
    (3, "10203", "김서연", ""),
    (4, "10204", "김서연", ""),
    (5, "10205", "박지호", ""),
    (6, "10206", "최예린", "Yerin"),
    (7, "10207", "정하은", ""),
]
PAIRS = [
    ("옛 이름", "새 이름"),
    ("스캔0001.pdf", "가정통신문_3월"),
    ("스캔0002", "가정통신문_4월.pdf"),
    ("IMG_0001.JPG", "현장학습_01.jpg"),
    ("없는파일.hwp", "무엇.hwp"),
    ("스캔0003.pdf", ""),
]


def main():
    OUT.mkdir(parents=True, exist_ok=True)
    wb = openpyxl.Workbook()
    ws = wb.active
    ws.title = "1학년 2반"
    ws.append(["1학년 2반 명렬표"])
    ws.append(["번호", "학번", "성명", "별명"])
    for row in ROSTER:
        ws.append(list(row))
    wb.save(OUT / "명단.xlsx")

    wb = openpyxl.Workbook()
    ws = wb.active
    ws.title = "대응표"
    for a, b in PAIRS:
        ws.append([a, b or None])
    wb.save(OUT / "대응표.xlsx")

    buf = io.StringIO()
    w = csv.writer(buf, lineterminator="\r\n")
    for a, b in PAIRS:
        w.writerow([a, b])
    (OUT / "대응표-cp949.csv").write_bytes(buf.getvalue().encode("cp949"))
    for p in sorted(OUT.iterdir()):
        print(p.name, p.stat().st_size)


if __name__ == "__main__":
    main()
