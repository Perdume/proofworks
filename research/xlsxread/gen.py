#!/usr/bin/env python3
"""Random workbooks for the xlsxread oracle, written with openpyxl.

    python3 gen.py OUT_DIR COUNT [SEED]

Each workbook has 1-3 sheets (some hidden or very hidden), about 20 x 8 cells drawn from
numbers of every size and rounding edge, dates and times (1900 and, in one workbook of
five, 1904 date system), Korean and other text with spaces, line breaks, emoji and
`_xHHHH_`-looking runs, rich text, booleans, error values and formulas, each through a
number format from FORMATS; plus merged ranges. The same COUNT and SEED give the same files
(openpyxl 3.1.5).
"""
import datetime as dt
import os
import random
import re
import sys

import openpyxl
from openpyxl.cell.rich_text import CellRichText, TextBlock
from openpyxl.cell.text import InlineFont
from openpyxl.utils.datetime import CALENDAR_MAC_1904

FORMATS = [
    'General', '0', '0.00', '#,##0', '#,##0.00', '0%', '0.00%', '0.00E+00', '##0.0E+0',
    '# ?/?', '# ??/??', '?/8', '# ?/100',
    'yyyy-mm-dd', 'yyyy-mm-dd h:mm', 'yyyy-mm-dd hh:mm:ss', 'm/d/yyyy', 'd-mmm-yy', 'mmm-yy',
    'mmmm d, yyyy', 'dddd', 'ddd, mmm d', 'h:mm', 'h:mm:ss', 'h:mm AM/PM', 'hh:mm:ss AM/PM',
    '[h]:mm:ss', 'mm:ss.0', '[mm]:ss', 'yyyy"년" m"월" d"일"', 'yy.mm.dd', 'hh:mm:ss.000',
    '00000', '000-0000', '0000000000000', '@', '#,##0"원"', '"₩"#,##0', '[$₩-412]#,##0',
    '#,##0;[Red]-#,##0', '#,##0.00_);(#,##0.00)', '0;-0;"zero"', '0.0,,"M"', '#,##0,"K"',
    '_-* #,##0_-;-* #,##0_-;_-* "-"_-;_-@_-', '0.0#', '0.000', '[>=1000]#,##0,"K";0',
    '"Total: "0.00', 'General"개"', '+0;-0;0', '0.00;(0.00);"-"', '0;-0;0;"<"@">"',
    '#,##0.00\\ "EUR"', '[Blue]0.0;[Red]-0.0', '0.0%;-0.0%;"none"',
]

WORDS = ['서울', '부산', '홍길동', '합계', '가나다', '주문번호', 'Apple', 'total', 'naïve', '東京',
         '😀', 'ẞ', '0012', '010-1234-5678', '2024-01-15', 'TRUE', '#N/A?', '  공백  ', 'a\nb',
         'tab\there', 'x & y < z', '"quoted"', "it's", '_x0041_', 'é', '', ' ']


def rnd_number(r):
    k = r.randrange(12)
    if k == 0:
        return r.randint(-1000, 1000)
    if k == 1:
        return r.randint(0, 10 ** r.randint(1, 15))
    if k == 2:
        return round(r.uniform(-1e4, 1e4), r.randint(0, 6))
    if k == 3:
        return r.choice([0.1 + 0.2, 1 / 3, 2 / 3, 2.675, 1.005, 0.125, 0.5, 1.5, 2.5, -0.5, 1e-7,
                         123456.789, 99.995, 0.045, 1234.5, 9.995])
    if k == 4:
        return r.uniform(0, 1) * 10 ** r.randint(-12, -1)
    if k == 5:
        return r.uniform(1, 10) * 10 ** r.randint(10, 22) * r.choice([1, -1])
    if k == 6:
        return r.randint(1000000000, 9999999999)       # phone-like
    if k == 7:
        return r.randint(1000000000000, 9999999999999)  # 13 digits
    if k == 8:
        return round(r.uniform(0, 60000), r.randint(0, 5))  # date-like serials
    if k == 9:
        return r.randint(0, 100) + r.choice([0.25, 0.5, 0.75, 0.125, 0.3, 0.999])
    if k == 10:
        return r.choice([0, -0.0, 1, -1, 100, 1000, 999.9999, 0.0001])
    return r.uniform(-1, 1) * 10 ** r.randint(-3, 8)


def rnd_value(r, epoch1904):
    k = r.randrange(20)
    if k < 9:
        f = r.choice(FORMATS)
        if re.search(r'[ymdhs]', re.sub(r'"[^"]*"', '', f)) and r.random() < 0.8:
            return round(r.uniform(0, 80000), r.choice([0, 3, 6, 10])), f  # a date or time
        return rnd_number(r), f
    if k < 12:
        lo = dt.datetime(1904 if epoch1904 else 1900, 1, 1)
        span = (dt.datetime(2100, 1, 1) - lo).days
        d = lo + dt.timedelta(days=r.randrange(span))
        kind = r.randrange(4)
        if kind == 0:
            return d.date(), r.choice(['yyyy-mm-dd', 'yyyy"년" m"월" d"일"', 'd-mmm-yy', 'mmmm d, yyyy', 'yy.mm.dd', 'dddd'])
        if kind == 1:
            d = d + dt.timedelta(seconds=r.randrange(86400))
            return d, r.choice(['yyyy-mm-dd h:mm', 'yyyy-mm-dd hh:mm:ss', 'm/d/yyyy', 'h:mm AM/PM'])
        if kind == 2:
            return dt.time(r.randrange(24), r.randrange(60), r.randrange(60)), r.choice(['h:mm', 'h:mm:ss', 'hh:mm:ss AM/PM', 'mm:ss.0'])
        return dt.timedelta(hours=r.randrange(200), minutes=r.randrange(60), seconds=r.randrange(60)), '[h]:mm:ss'
    if k < 15:
        w = r.choice(WORDS)
        if r.random() < 0.3:
            w = w + r.choice(WORDS)
        return w, r.choice(['General', '@', '0;-0;0;"<"@">"', '_-* #,##0_-;-* #,##0_-;_-* "-"_-;_-@_-'])
    if k == 15:
        return r.choice([True, False]), 'General'
    if k == 16:
        return r.choice(['#N/A', '#DIV/0!', '#VALUE!', '#REF!', '#NAME?', '#NUM!', '#NULL!']), 'General'
    if k == 17:
        return CellRichText([TextBlock(InlineFont(b=True), r.choice(WORDS[:8])), ' ',
                             TextBlock(InlineFont(i=True, color='FF0000'), r.choice(WORDS[:8]))]), 'General'
    return None, 'General'


def formula(r, row, col):
    refs = [f'{openpyxl.utils.get_column_letter(c)}{rr}' for rr in range(1, row) for c in range(1, 4)] or ['1']
    a, b = r.choice(refs), r.choice(refs)
    return r.choice([f'={a}*2', f'=1/3+{row}', f'=ROUND({row}/7,4)', '=1/0', f'="n"&{row}',
                     f'=IF({row}>5,"big","small")', f'={row}>3', f'=DATE(2024,1,{row})', '=NA()',
                     f'=SQRT(2)*{row}', f'=10^{row}'])


def workbook(r, path):
    wb = openpyxl.Workbook()
    epoch1904 = r.random() < 0.2
    if epoch1904:
        wb.epoch = CALENDAR_MAC_1904
    nsheets = r.randint(1, 3)
    for s in range(nsheets):
        ws = wb.active if s == 0 else wb.create_sheet()
        ws.title = r.choice(['Sheet', '시트', '데이터', 'Data', '집계 표']) + str(s + 1)
        rows, cols = r.randint(1, 25), r.randint(1, 8)
        for i in range(1, rows + 1):
            for j in range(1, cols + 1):
                if r.random() < 0.15:
                    continue
                if r.random() < 0.08:
                    c = ws.cell(row=i, column=j, value=formula(r, i, j))
                    c.number_format = r.choice(['General', '0.00', 'yyyy-mm-dd', '#,##0'])
                    continue
                v, f = rnd_value(r, epoch1904)
                c = ws.cell(row=i, column=j, value=v)
                c.number_format = f
        taken = set()
        for _ in range(r.randint(0, 3)):
            r0, c0 = r.randint(1, rows), r.randint(1, cols)
            r1, c1 = r0 + r.randint(0, 2), c0 + r.randint(0, 2)
            box = {(a, b) for a in range(r0, r1 + 1) for b in range(c0, c1 + 1)}
            if (r1, c1) != (r0, c0) and not box & taken:
                taken |= box
                ws.merge_cells(start_row=r0, start_column=c0, end_row=r1, end_column=c1)
        if s > 0 and r.random() < 0.4:
            ws.sheet_state = r.choice(['hidden', 'veryHidden'])
    wb.save(path)


def main():
    out, count = sys.argv[1], int(sys.argv[2])
    seed = int(sys.argv[3]) if len(sys.argv) > 3 else 1
    os.makedirs(out, exist_ok=True)
    for old in os.listdir(out):
        if re.fullmatch(r'w\d{4}\.xlsx', old):
            os.remove(os.path.join(out, old))
    for i in range(count):
        workbook(random.Random(seed * 1_000_003 + i), os.path.join(out, f'w{i:04d}.xlsx'))


if __name__ == '__main__':
    main()
