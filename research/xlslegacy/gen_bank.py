#!/usr/bin/env python3
"""The P19-style gate workbook: a bank statement shape with 2,600 rows, written with openpyxl.

    python3 gen_bank.py OUT.xlsx [SEED] [--short]

Sheet 1 "거래내역": two merged title rows, a header, 2,600 transactions (date-times,
Korean and mixed text, amounts with #,##0 and #,##0"원", balances, a memo column with
blanks, account numbers kept as text with leading zeros, a few booleans), a merged
total row with a SUM formula; long Korean and ASCII memos so that the shared string table
is cut by CONTINUE records in the middle of strings, both one-byte and two-byte ones.
Sheet 2 "숨김" is hidden; sheet 3 "요약" is visible with dates in several formats,
percentages and a 1904-free date grid. No real data: names are drawn from a fixed list.
--short writes memos of 4 to 30 repeats instead of 40 to 400 (still cut by CONTINUE
records; about a tenth of the size), for the copy kept in crates/xlslegacy/tests/data.
"""
import datetime as dt
import random
import sys

import openpyxl

NAMES = ["홍길동", "김철수(회비)", "이영희3월", "박민수 ", "ＫＩＭ", "최지우_회비", "정하늘", "강다니엘", "윤서연", "장보고",
         "Lee Min-ho", "O'Brien", "김 영 수", "주식회사 가나다", "(주)라마바", "이서연(3/4월)"]
MEMOS = ["타행이체", "급여", "모바일뱅킹", "ATM 입금", "체크카드", "자동이체 보험료", "이자", "CMS 회비", "", "현금"]


def main():
    args = [a for a in sys.argv[1:] if a != "--short"]
    short = "--short" in sys.argv
    out = args[0]
    r = random.Random(int(args[1]) if len(args) > 1 else 19)
    wb = openpyxl.Workbook()
    ws = wb.active
    ws.title = "거래내역"
    ws["A1"] = "거래내역 조회"
    ws.merge_cells("A1:G1")
    ws["A2"] = "계좌번호: 012-3456-7890-12  조회기간: 2026-03-01 ~ 2026-03-31"
    ws.merge_cells("A2:G2")
    header = ["거래일시", "적요", "입금자", "입금액", "출금액", "잔액", "메모"]
    for j, h in enumerate(header, 1):
        ws.cell(row=3, column=j, value=h)
    bal = 1_000_000
    start = dt.datetime(2026, 3, 1, 9, 0, 0)
    n = 2600
    for i in range(n):
        row = 4 + i
        when = start + dt.timedelta(minutes=17 * i, seconds=r.randrange(60))
        c = ws.cell(row=row, column=1, value=when)
        c.number_format = "yyyy-mm-dd hh:mm:ss"
        ws.cell(row=row, column=2, value=r.choice(MEMOS) or None)
        ws.cell(row=row, column=3, value=r.choice(NAMES) + str(i))
        if r.random() < 0.7:
            amt = 1000 * r.randint(1, 500)
            bal += amt
            c = ws.cell(row=row, column=4, value=amt)
            c.number_format = "#,##0"
        else:
            amt = 100 * r.randint(1, 3000)
            bal -= amt
            c = ws.cell(row=row, column=5, value=amt)
            c.number_format = '#,##0"원"'
        c = ws.cell(row=row, column=6, value=bal)
        c.number_format = "#,##0"
        k = r.randrange(12)
        if k == 0:
            # long one-byte memo: makes SST CONTINUE cut inside compressed strings
            ws.cell(row=row, column=7, value=("memo-%d " % i) * (r.randint(4, 30) if short else r.randint(40, 400)))
        elif k == 1:
            # long Korean memo: cut inside two-byte strings
            ws.cell(row=row, column=7, value=("메모%d 가나다라 " % i) * (r.randint(4, 30) if short else r.randint(40, 300)))
        elif k == 2:
            c = ws.cell(row=row, column=7, value="00%05d" % i)
            c.number_format = "@"
        elif k == 3:
            ws.cell(row=row, column=7, value=r.random() < 0.5)
        elif k == 4:
            c = ws.cell(row=row, column=7, value=round(r.uniform(-1e6, 1e6), r.randint(0, 4)))
            c.number_format = "0.00"
        elif k == 5:
            ws.cell(row=row, column=7, value="줄1\n줄2 " + str(i))
        # k >= 6: blank
    total = 4 + n
    ws.cell(row=total, column=1, value="합계")
    ws.merge_cells(start_row=total, start_column=1, end_row=total, end_column=3)
    c = ws.cell(row=total, column=4, value=f"=SUM(D4:D{total - 1})")
    c.number_format = "#,##0"
    c = ws.cell(row=total, column=5, value=f"=SUM(E4:E{total - 1})")
    c.number_format = "#,##0"

    h = wb.create_sheet("숨김")
    h.sheet_state = "hidden"
    for i in range(1, 30):
        h.cell(row=i, column=1, value=f"내부{i}")
        h.cell(row=i, column=2, value=i * 1.5)

    s = wb.create_sheet("요약")
    fmts = ["yyyy-mm-dd", 'yyyy"년" m"월" d"일"', "yy.mm.dd", "h:mm:ss", "0.0%", "#,##0.00", "@", "General"]
    for j, f in enumerate(fmts, 1):
        s.cell(row=1, column=j, value=f)
    for i in range(2, 60):
        for j, f in enumerate(fmts, 1):
            if f in ("yyyy-mm-dd", 'yyyy"년" m"월" d"일"', "yy.mm.dd"):
                v = dt.date(2020, 1, 1) + dt.timedelta(days=r.randrange(3000))
            elif f == "h:mm:ss":
                v = dt.time(r.randrange(24), r.randrange(60), r.randrange(60))
            elif f == "@":
                v = "%07d" % r.randrange(10 ** 6)
            else:
                v = r.choice([round(r.uniform(-100, 100), 3), r.randint(-10 ** 9, 10 ** 9), 0.1 + 0.2, 1 / 3])
            c = s.cell(row=i, column=j, value=v)
            c.number_format = f
    s.merge_cells("A60:C61")
    s["A60"] = "병합된 메모"
    wb.save(out)


if __name__ == "__main__":
    main()
