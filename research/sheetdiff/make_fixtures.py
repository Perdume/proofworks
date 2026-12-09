#!/usr/bin/env python3
"""Write the sheetdiff fixture pairs into apps/sheetdiff/tests/fixtures/.

    python3 research/sheetdiff/make_fixtures.py

Needs openpyxl (3.1). Each pair is an old and a new version of one list:

  roster   직원 명단, .xlsx: title row above the header, merged title, a hidden
           sheet, numbers in 00000 / #,##0 formats, dates; key 사번 found
           automatically; one change only in spaces (ignored by default)
  memo     회의 메모, .xlsx: no column is unique, so rows are compared in order
  stock    재고, .xlsx: 품번 A-103 appears twice in the old version (duplicate key)
  vendors  거래처, .xlsx: header order differs, 단가(원) renamed to 단가,
           팩스 dropped, 이메일 added, 1,000 vs 1000
  students 학생 명단, CSV: old in CP949, new in UTF-8 with BOM
  mixed    학생 명단, old CP949 CSV, new .xlsx with 학번 as text (leading zero)

The files are committed; rerunning changes only the timestamps openpyxl
writes into docProps/core.xml, which the tests do not read.
"""
import datetime as dt
import pathlib

import openpyxl
from openpyxl.styles import Font

OUT = pathlib.Path(__file__).resolve().parents[2] / "apps" / "sheetdiff" / "tests" / "fixtures"


def book(sheets):
    wb = openpyxl.Workbook()
    wb.remove(wb.active)
    for spec in sheets:
        ws = wb.create_sheet(spec["name"])
        if spec.get("hidden"):
            ws.sheet_state = "hidden"
        r0 = 1
        if spec.get("title"):
            ws.cell(1, 1, spec["title"]).font = Font(bold=True, size=14)
            ws.merge_cells(start_row=1, start_column=1, end_row=1, end_column=len(spec["header"]))
            r0 = 3
        for c, h in enumerate(spec["header"], 1):
            ws.cell(r0, c, h).font = Font(bold=True)
        fmts = spec.get("formats", {})
        for i, row in enumerate(spec["rows"], r0 + 1):
            for c, v in enumerate(row, 1):
                cell = ws.cell(i, c, v)
                f = fmts.get(spec["header"][c - 1])
                if f:
                    cell.number_format = f
    return wb


def save(wb, name):
    wb.save(OUT / name)


def roster():
    header = ["사번", "이름", "부서", "입사일", "연봉", "내선"]
    fm = {"사번": "00000", "입사일": "yyyy-mm-dd", "연봉": "#,##0", "내선": "@"}
    d = dt.datetime
    old = [
        [101, "김민준", "영업팀", d(2015, 3, 2), 52000000, "2101"],
        [102, "이서연", "총무팀", d(2016, 7, 1), 48000000, "2102"],
        [105, "박지호", "개발팀", d(2018, 1, 15), 61000000, "3105"],
        [108, "최수아", "개발팀", d(2019, 9, 2), 58000000, "3108"],
        [110, "정우진", "기획팀", d(2020, 2, 3), 50500000, "2110"],
        [113, "강하은", "영업팀", d(2021, 4, 1), 45000000, "2113"],
        [117, "조도윤", "인사팀", d(2021, 11, 22), 47000000, "2117"],
        [120, "윤서준", "개발팀", d(2022, 6, 7), 55000000, "3120"],
        [124, "장예린", "총무팀", d(2023, 3, 6), 43000000, "2124"],
        [129, "임시우", "기획팀", d(2024, 1, 2), 44000000, "2129"],
    ]
    new = [list(r) for r in old]
    new[2][2] = "플랫폼팀"            # 박지호 moved
    new[4][4] = 53000000              # 정우진 raise
    new[5][1] = "강하은 "             # trailing space only: same with trim
    del new[6]                         # 조도윤 left
    new.append([131, "한지민", "개발팀", d(2026, 12, 1), 46000000, "3131"])
    new.append([132, "오준서", "영업팀", d(2026, 12, 1), 42000000, "2132"])
    memo = {"name": "메모", "hidden": True, "header": ["작성자", "내용"], "rows": [["인사팀", "12월 명단"]]}
    save(book([memo, {"name": "명단", "title": "2026년 11월 직원 명단", "header": header, "rows": old, "formats": fm}]), "roster-old.xlsx")
    save(book([{"name": "명단", "title": "2026년 12월 직원 명단", "header": header, "rows": new, "formats": fm}]), "roster-new.xlsx")


def memo():
    header = ["날짜", "내용", "담당"]
    d = dt.date
    old = [
        [d(2026, 12, 1), "주간 회의", "기획팀"],
        [d(2026, 12, 1), "거래처 방문", "영업팀"],
        [d(2026, 12, 2), "주간 회의", "개발팀"],
        [d(2026, 12, 3), "예산 검토", "총무팀"],
        [d(2026, 12, 3), "거래처 방문", "영업팀"],
        [d(2026, 12, 4), "교육", "인사팀"],
    ]
    new = [list(r) for r in old]
    new.insert(2, [d(2026, 12, 2), "보안 점검", "개발팀"])
    new[4][1] = "예산 검토 (2차)"
    del new[5]
    fm = {"날짜": "yyyy-mm-dd"}
    save(book([{"name": "일정", "header": header, "rows": old, "formats": fm}]), "memo-old.xlsx")
    save(book([{"name": "일정", "header": header, "rows": new, "formats": fm}]), "memo-new.xlsx")


def stock():
    header = ["품번", "품명", "수량", "단가"]
    old = [
        ["A-101", "육각 볼트 M6", 1200, 35],
        ["A-102", "육각 너트 M6", 1500, 20],
        ["A-103", "평와셔 6mm", 800, 8],
        ["A-104", "스프링 와셔", 300, 12],
        ["A-103", "평와셔 6mm (반품)", 20, 8],
        ["B-201", "케이블 타이 200mm", 5000, 3],
    ]
    new = [
        ["A-101", "육각 볼트 M6", 1100, 35],
        ["A-102", "육각 너트 M6", 1500, 22],
        ["A-103", "평와셔 6mm", 750, 8],
        ["A-104", "스프링 와셔", 300, 12],
        ["B-201", "케이블 타이 200mm", 5000, 3],
        ["B-202", "케이블 타이 300mm", 2000, 4],
    ]
    fm = {"수량": "#,##0", "단가": "#,##0"}
    save(book([{"name": "재고", "header": header, "rows": old, "formats": fm}]), "stock-old.xlsx")
    save(book([{"name": "재고", "header": header, "rows": new, "formats": fm}]), "stock-new.xlsx")


def vendors():
    old_h = ["거래처코드", "상호", "대표자", "전화", "팩스", "단가(원)"]
    old = [
        ["V-0001", "한빛상사", "김한빛", "02-555-0101", "02-555-0102", "1,000"],
        ["V-0002", "대한철물", "이대한", "031-777-0202", "031-777-0203", "2,500"],
        ["V-0003", "미래포장", "박미래", "032-888-0303", "", "800"],
        ["V-0004", "서울문구", "최서울", "02-333-0404", "02-333-0405", "1,200"],
    ]
    new_h = ["상호", "거래처코드", "대표자", "단가", "전화", "이메일"]
    new = [
        ["한빛상사", "V-0001", "김한빛", "1000", "02-555-0101", "hanbit@example.com"],
        ["대한철물", "V-0002", "이대한", "2,700", "031-777-0202", "daehan@example.com"],
        ["미래포장", "V-0003", "박미래", "800", "032-888-0399", ""],
        ["서울문구", "V-0004", "최서울", "1,200", "02-333-0404", "seoul@example.com"],
        ["부산유통", "V-0005", "정부산", "1,500", "051-222-0505", "busan@example.com"],
    ]
    save(book([{"name": "거래처", "header": old_h, "rows": old}]), "vendors-old.xlsx")
    save(book([{"name": "거래처", "header": new_h, "rows": new}]), "vendors-new.xlsx")


STUDENTS_OLD = [
    ["학번", "이름", "반", "연락처", "비고"],
    ["0101", "김가은", "1반", "010-1111-0101", ""],
    ["0102", "나도현", "1반", "010-1111-0102", "방과후"],
    ["0201", "문서윤", "2반", "010-1111-0201", ""],
    ["0202", "배지안", "2반", "010-1111-0202", "전학 예정"],
    ["0301", "손하준", "3반", "010-1111-0301", ""],
]
STUDENTS_NEW = [
    ["학번", "이름", "반", "연락처", "비고"],
    ["0101", "김가은", "1반", "010-2222-0101", ""],
    ["0102", "나도현", "1반", "010-1111-0102", "방과후, 돌봄"],
    ["0201", "문서윤", "2반", "010-1111-0201", ""],
    ["0301", "손하준", "3반", "010-1111-0301", ""],
    ["0302", "엄시윤", "3반", "010-1111-0302", "전입"],
]


def csv_text(rows):
    def q(v):
        return '"' + v.replace('"', '""') + '"' if any(c in v for c in ',"\n') else v
    return "".join(",".join(q(v) for v in r) + "\r\n" for r in rows)


def students():
    (OUT / "students-old.csv").write_bytes(csv_text(STUDENTS_OLD).encode("cp949"))
    (OUT / "students-new.csv").write_bytes(b"\xef\xbb\xbf" + csv_text(STUDENTS_NEW).encode("utf-8"))
    # the new version kept in Excel instead: 학번 typed as text
    wb = openpyxl.Workbook()
    ws = wb.active
    ws.title = "학생"
    for r, row in enumerate(STUDENTS_NEW, 1):
        for c, v in enumerate(row, 1):
            cell = ws.cell(r, c, v)
            if c == 1:
                cell.number_format = "@"
    wb.save(OUT / "mixed-new.xlsx")


if __name__ == "__main__":
    OUT.mkdir(parents=True, exist_ok=True)
    roster()
    memo()
    stock()
    vendors()
    students()
    for p in sorted(OUT.iterdir()):
        print(p.name, p.stat().st_size)
