#!/usr/bin/env python3
"""Workbooks full of formulas, for the formula text of xlslegacy's BIFF8 reader.

    python3 gen_formulas.py OUT_DIR COUNT [SEED]

Each workbook has a data sheet ("자료", "My Data" or "2024") and a formula sheet, plus a
defined name. Formulas draw on many of Excel's functions (fixed and variable argument
counts), relative and absolute references, areas, whole columns and rows, references to
the other sheet (names that need quotes and names that do not), the defined name, text
with quotes, unary minus, percent, comparison and concatenation, nested parentheses,
constant arrays, and runs of the same relative formula (which LibreOffice saves as one
shared formula). LibreOffice computes every result before saving (lo_batch.py).
"""
import os
import random
import re
import sys

import openpyxl
from openpyxl.workbook.defined_name import DefinedName

FUNCS1 = ["ABS", "INT", "SQRT", "LN", "EXP", "SIGN", "LEN", "UPPER", "LOWER", "TRIM", "ISNUMBER", "ISTEXT", "ISBLANK",
          "NOT", "DAY", "MONTH", "YEAR", "FACT", "EVEN", "ODD", "CHAR", "CODE", "N", "T", "PROPER", "CLEAN", "VALUE",
          "ISERROR", "ISNA", "ISLOGICAL", "ISREF", "RADIANS", "DEGREES", "SIN", "COS", "ATAN", "LOG10", "TYPE", "ROWS",
          "COLUMNS"]
FUNCS2 = ["ROUND", "MOD", "POWER", "ROUNDUP", "ROUNDDOWN", "REPT", "EXACT", "COUNTIF", "LARGE", "SMALL", "FLOOR",
          "CEILING", "ATAN2", "COMBIN", "TEXT", "PERCENTILE", "QUARTILE"]
VAR = ["SUM", "AVERAGE", "MIN", "MAX", "COUNT", "COUNTA", "PRODUCT", "STDEV", "VAR", "MEDIAN", "AND", "OR",
       "CONCATENATE", "SUMPRODUCT", "AVEDEV", "DEVSQ", "SUMSQ", "MAXA", "MINA"]
SHEETS = ["자료", "My Data", "2024", "Data_1", "매출 표"]


def col(c):
    return openpyxl.utils.get_column_letter(c)


# references without a sheet name point to constants in columns K.. of the formula sheet,
# so that no formula depends on another (no circular references)
LOCAL = 10


def ref(r, rows, cols, sheet=None):
    c = r.randint(1, cols) + (0 if sheet else LOCAL)
    rr = r.randint(1, rows)
    a = r.choice(["", "$"]) + col(c) + r.choice(["", "$"]) + str(rr)
    if sheet:
        q = sheet if re.fullmatch(r"[A-Za-z_가-힣][A-Za-z0-9_가-힣]*", sheet) else "'" + sheet + "'"
        return q + "!" + a
    return a


def area(r, rows, cols, sheet=None):
    off = 0 if sheet else LOCAL
    c0 = r.randint(1, cols) + off
    c1 = r.randint(c0, cols + off)
    r0 = r.randint(1, rows)
    r1 = r.randint(r0, rows)
    a = f"{col(c0)}{r0}:{col(c1)}{r1}"
    if r.random() < 0.2:
        a = f"${col(c0)}${r0}:${col(c1)}${r1}"
    if r.random() < 0.1:
        a = f"{col(c0)}:{col(c1)}"
    if sheet:
        q = sheet if re.fullmatch(r"[A-Za-z_가-힣][A-Za-z0-9_가-힣]*", sheet) else "'" + sheet + "'"
        return q + "!" + a
    return a


def expr(r, data, rows, cols, depth=0):
    k = r.randrange(16 if depth < 3 else 6)
    sheet = data if r.random() < 0.5 else None
    if k == 0:
        return str(r.choice([1, 2, 10, 100, 0.5, 2.25, 1e-3, 123456]))
    if k == 1:
        return ref(r, rows, cols, sheet)
    if k == 2:
        return '"' + r.choice(["a", "가나", 'say ""hi""', "", "x y"]) + '"'
    if k == 3:
        return r.choice(["TRUE", "FALSE"])
    if k == 4:
        return "총액"
    if k == 5:
        return f"-{ref(r, rows, cols, sheet)}"
    if k == 6:
        return f"{r.choice(FUNCS1)}({expr(r, data, rows, cols, depth + 1)})"
    if k == 7:
        return f"{r.choice(FUNCS2)}({expr(r, data, rows, cols, depth + 1)},{r.randint(1, 3)})"
    if k == 8:
        args = [area(r, rows, cols, sheet) if r.random() < 0.6 else expr(r, data, rows, cols, depth + 1)
                for _ in range(r.randint(1, 4))]
        return f"{r.choice(VAR)}({','.join(args)})"
    if k == 9:
        op = r.choice(["+", "-", "*", "/", "^", "&", "=", "<>", "<", ">=", ">", "<="])
        return f"{expr(r, data, rows, cols, depth + 1)}{op}{expr(r, data, rows, cols, depth + 1)}"
    if k == 10:
        return f"({expr(r, data, rows, cols, depth + 1)})"
    if k == 11:
        return f"IF({expr(r, data, rows, cols, depth + 1)}>{r.randint(0, 9)},{expr(r, data, rows, cols, depth + 1)},{expr(r, data, rows, cols, depth + 1)})"
    if k == 12:
        return f"VLOOKUP({ref(r, rows, cols, sheet)},{area(r, rows, cols, sheet)},{r.randint(1, 2)},FALSE)"
    if k == 13:
        return f"{expr(r, data, rows, cols, depth + 1)}%"
    if k == 14:
        return r.choice(["{1,2,3}", "{1;2}", '{"a","b";"c","d"}', "{TRUE,FALSE}"])
    return f"INDEX({area(r, rows, cols, sheet)},{r.randint(1, 2)},{r.randint(1, 2)})"


def workbook(r, path):
    wb = openpyxl.Workbook()
    data = r.choice(SHEETS)
    ds = wb.active
    ds.title = data
    rows, cols = r.randint(5, 20), r.randint(2, 6)
    for i in range(1, rows + 1):
        for j in range(1, cols + 1):
            ds.cell(row=i, column=j, value=r.choice([r.randint(-50, 500), round(r.uniform(0, 99), 2), "텍스트", "abc", None]))
    fs = wb.create_sheet("수식")
    for i in range(1, rows + 1):
        for j in range(1, cols + 1):
            fs.cell(row=i, column=j + LOCAL, value=r.choice([r.randint(-50, 500), round(r.uniform(0, 99), 2), "글자", None]))
    wb.defined_names["총액"] = DefinedName("총액", attr_text=f"'{data}'!$A$1")
    for i in range(1, r.randint(10, 40)):
        for j in range(1, r.randint(2, 5)):
            fs.cell(row=i, column=j, value="=" + expr(r, data, rows, cols))
    # a run of one relative formula: LibreOffice writes it as a shared formula
    n = r.randint(3, 12)
    for i in range(1, n + 1):
        fs.cell(row=i, column=8, value=f"={col(LOCAL + 1)}{i}*2+{col(LOCAL + 2)}{i}")
        fs.cell(row=i, column=9, value=f"=SUM(${col(LOCAL + 1)}$1:{col(LOCAL + 1)}{i})")
    wb.save(path)


def main():
    out, count = sys.argv[1], int(sys.argv[2])
    seed = int(sys.argv[3]) if len(sys.argv) > 3 else 1
    os.makedirs(out, exist_ok=True)
    for i in range(count):
        workbook(random.Random(seed * 7_000_003 + i), os.path.join(out, f"f{i:04d}.xlsx"))


if __name__ == "__main__":
    main()
