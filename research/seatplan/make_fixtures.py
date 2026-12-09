#!/usr/bin/env python3
"""Write the class-list fixtures in apps/seatplan/tests/fixtures (made once, committed).

  python3 research/seatplan/make_fixtures.py

- roster-openpyxl.xlsx: an Excel file written by openpyxl (a third-party writer, so the
  reader is tested on a file seatplan did not write), with a title row above the headings
  being absent, 번호/이름/성별/점수 columns, numbers stored as numbers, scores to be
  turned into 상/중/하.
- roster-cp949.csv: the same list as CSV in CP949 (옛 윈도우 한글), as NEIS-era tools write.
- roster-paste.tsv: a range copied from a spreadsheet without headings (tab-separated).
- roster-lines.txt: one name per line, UTF-8 with BOM.
"""
import pathlib

import openpyxl

OUT = pathlib.Path(__file__).resolve().parents[2] / "apps" / "seatplan" / "tests" / "fixtures"
ROWS = [
    (1, "김민준", "남", 92), (2, "이서연", "여", 85), (3, "박지호", "남", 71), (4, "최유나", "여", 64),
    (5, "정도윤", "남", 88), (6, "강하은", "여", 77), (7, "조시우", "남", 59), (8, "윤지아", "여", 95),
    (9, "장예준", "남", 81), (10, "임수아", "여", 68), (11, "한주원", "남", 73), (12, "오채원", "여", 90),
]


def main():
    OUT.mkdir(parents=True, exist_ok=True)
    wb = openpyxl.Workbook()
    ws = wb.active
    ws.title = "3학년 2반"
    ws.append(["번호", "이름", "성별", "점수"])
    for r in ROWS:
        ws.append(list(r))
    wb.save(OUT / "roster-openpyxl.xlsx")
    csv = "번호,이름,성별,점수\r\n" + "".join(f"{a},{b},{c},{d}\r\n" for a, b, c, d in ROWS)
    (OUT / "roster-cp949.csv").write_bytes(csv.encode("cp949"))
    tsv = "".join(f"{a}\t{b}\t{'남자' if c == '남' else '여자'}\r\n" for a, b, c, _ in ROWS)
    (OUT / "roster-paste.tsv").write_bytes(tsv.encode("utf-8"))
    lines = "﻿" + "".join(f"{b}\n" for _, b, _, _ in ROWS)
    (OUT / "roster-lines.txt").write_bytes(lines.encode("utf-8"))
    print("wrote", ", ".join(sorted(p.name for p in OUT.iterdir())))


if __name__ == "__main__":
    main()
