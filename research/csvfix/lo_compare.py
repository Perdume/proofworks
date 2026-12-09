#!/usr/bin/env python3
"""csvfix against a real spreadsheet program (LibreOffice Calc, headless) and openpyxl.

after   Every fixture is converted by the csvfix CLI to .xlsx; LibreOffice opens each workbook
        and writes every sheet back to CSV "as shown", and openpyxl reads the cells. Both must
        give back exactly the values the web CSV output holds (the same values, written plain),
        numbers as numbers. The only allowed differences are the two reader gaps measured for
        ooxml (research/ooxml, FINDINGS.md): openpyxl keeps _xHHHH_ escapes, LibreOffice folds
        CR next to LF in multi-line cells; each is predicted exactly by a model of that reader.

before  Every value of the fixtures, plus the probe values of tests/excel.rs, goes into one CSV
        that LibreOffice opens the way a double-click opens it (US English, special numbers
        detected, formulas evaluated). csvfix's prediction for each value (excel::reading,
        through `csvfix check --json` on one-value files) is compared with what LibreOffice
        did: kept as text, or turned into a number, date, time, truth value or formula. Where
        the two programs differ the difference must be one of the Excel behaviours listed in
        EXCEL_ONLY below, each with the Microsoft document that states it.

usage: lo_compare.py CSVFIX_BINARY FIXTURE_DIR WORK_DIR
"""
import csv, io, json, os, re, shutil, subprocess, sys
from decimal import Decimal

import openpyxl

def lo(args):
    subprocess.run(['soffice', '--headless', '--norestore'] + args, check=True, capture_output=True, timeout=1800)

def xstring_escape(s):
    out = []
    i = 0
    while i < len(s):
        ch = s[i]
        if re.match(r'_x[0-9A-Fa-f]{4}_', s[i:i + 7]):
            out.append('_x005F_'); i += 1; continue
        o = ord(ch)
        if (o < 0x20 and ch not in '\t\n\r') or o in (0xFFFE, 0xFFFF):
            out.append('_x%04X_' % o)
        else:
            out.append(ch)
        i += 1
    return ''.join(out)

def openpyxl_model(s):
    return xstring_escape(s).replace('x005F_', '')

def lo_model(s):
    if '\n' not in s:
        return s
    return re.sub(r'\r\n|\n\r', '\n', s).replace('\r', '\n')

def run(cli, args):
    p = subprocess.run([cli] + args, capture_output=True)
    if p.returncode not in (0, 1):
        raise SystemExit(f'csvfix {" ".join(args)}: {p.stderr.decode()}')
    return p.stdout

# ---- after -----------------------------------------------------------------------------
def after(cli, fixtures, work):
    xdir, wdir = os.path.join(work, 'xlsx'), os.path.join(work, 'web')
    for d in (xdir, wdir):
        os.makedirs(d, exist_ok=True)
    names = sorted(n for n in os.listdir(fixtures) if not n.endswith('.expect') and os.path.getsize(os.path.join(fixtures, n)))
    books = []
    for i, n in enumerate(names):
        x, w = os.path.join(xdir, f'f{i}.xlsx'), os.path.join(wdir, f'f{i}.csv')
        run(cli, ['convert', '--to', 'xlsx', '-o', x, os.path.join(fixtures, n)])
        run(cli, ['convert', '--to', 'web-csv', '-o', w, os.path.join(fixtures, n)])
        books.append((n, x, w))
    csvdir = os.path.join(work, 'lo-csv')
    lo(['--convert-to', 'csv:Text - txt - csv (StarCalc):44,34,76,1,,0,false,true,true,false,false,-1',
        '--outdir', csvdir] + [b[1] for b in books])
    cells = numbers = opx_gap = lo_gap = 0
    bad = []
    for i, (n, x, w) in enumerate(books):
        want = list(csv.reader(io.StringIO(open(w, encoding='utf-8', newline='').read())))
        wb = openpyxl.load_workbook(x)
        ws = wb.worksheets[0]
        lo_csv = [p for p in os.listdir(csvdir) if p.startswith(f'f{i}-') or p == f'f{i}.csv']
        lo_rows = list(csv.reader(open(os.path.join(csvdir, lo_csv[0]), encoding='utf-8', newline=''))) if lo_csv else []
        for r, row in enumerate(want):
            for c, val in enumerate(row):
                if val == '':
                    continue
                cells += 1
                where = f'{n} {openpyxl.utils.get_column_letter(c + 1)}{r + 1}'
                got = ws.cell(row=r + 1, column=c + 1).value
                shown = lo_rows[r][c] if r < len(lo_rows) and c < len(lo_rows[r]) else ''
                if isinstance(got, (int, float)) and not isinstance(got, bool):
                    numbers += 1
                    if Decimal(repr(got)) != Decimal(val):
                        bad.append(f'{where}: number {val} read back as {got!r}')
                elif got != val:
                    if got == openpyxl_model(val):
                        opx_gap += 1
                    else:
                        bad.append(f'{where}: openpyxl read {val!r} as {got!r}')
                if shown != val:
                    if shown == lo_model(val):
                        lo_gap += 1
                    else:
                        bad.append(f'{where}: LibreOffice shows {val!r} as {shown!r}')
    print(f'after: {len(books)} workbooks, {cells} cells ({numbers} numbers) read back by openpyxl and shown by '
          f'LibreOffice exactly as written; reader gaps as predicted: openpyxl {opx_gap}, LibreOffice {lo_gap}; '
          f'unexplained {len(bad)}')
    return bad

# ---- before ----------------------------------------------------------------------------
PROBES = ['abc', '010-1234-5678', '2020.01.01', '1.2.3', '-', 'yes', '123', '0', '-5', '1.5', '0.25', '1,000', '50%',
          'TRUE', '2024-01-05', '10:30', '99999999999', '007', '06236', '01012345678', '0880123456789',
          '1234567812345678', '4111111111111111', '123456789012', '202412090001', '8801234567890', '3.14159265358979',
          '1-2', '3/4', 'SEP1', 'MARCH1', '2026-12', 'Jan-2026', '1-Sep', '2026/1/5', '2026-12-09 10:30', '1:2', '09:05',
          '1E5', '(123)', '123-', '.5', '1.50', '+1', ' 42', '=1+1', '+82 10-1234-5678', '@SUM(1)', '-2+3', 'true', 'False']

# Where Excel and LibreOffice part ways, by rule: (pattern on csvfix's change code and the value,
# what LibreOffice does instead, the Microsoft source for what Excel does).
EXCEL_ONLY = [
    ('date', re.compile(r'^[A-Za-z]{3,9}-?\d{1,2}$'), 'text',
     'Excel turns month-name-and-day text such as SEP1 or MARCH1 into dates (Ziemann et al. 2016, '
     'Genome Biology 17:177; Microsoft 365 "Stop automatically changing numbers to dates" / '
     'Data > Data options > Automatic data conversion)'),
    ('date', re.compile(r'^\d{1,2}-[A-Za-z]{3,9}$'), 'text', 'same: 1-Sep is a date in Excel'),
    ('date', re.compile(r'^[A-Za-z]{3,9}-\d{4}$'), 'text', 'same: Jan-2026 is a month in Excel'),
    ('date', re.compile(r'^\d{4}-\d{1,2}$'), 'text',
     'Excel reads yyyy-mm as the first of that month (Microsoft, "Format a date the way you want")'),
    ('date', re.compile(r'^\d{1,2}-\d{1,2}$'), 'text',
     'Excel reads m-d as a date in the current year (Microsoft, "Stop automatically changing numbers to dates")'),
    ('formula', re.compile(r'^[+@-]'), 'text',
     'Excel runs a CSV value that starts with + - @ as a formula (Microsoft, "Overview of formulas"; '
     'OWASP "CSV Injection"); LibreOffice only evaluates values that start with ='),
    ('bool', re.compile(r'^(?i:true|false)$'), 'text', 'Excel reads TRUE/FALSE in any case as truth values'),
    ('number', re.compile(r'^\(\d+\)$'), 'text',
     'Excel reads (123) as -123, accounting style (Microsoft, "Display negative numbers in parentheses")'),
    ('number', re.compile(r'^\d+-$'), 'text', 'Excel reads a trailing minus (123-) as a negative number'),
    ('time', re.compile(r'^\d{1,2}:\d{1,2}$'), 'text', 'Excel reads h:m with one-digit parts as a time'),
    ('typed', re.compile(r'^[₩￦]'), 'text',
     'Korean Excel reads an amount with the won sign as a number in currency format (Microsoft, '
     '"Format numbers as currency"; the symbol comes from the Windows regional settings)'),
]

def lo_kind(v):
    if v is None:
        return 'empty'
    if isinstance(v, bool):
        return 'bool'
    if isinstance(v, (int, float)):
        return 'number'
    if hasattr(v, 'year') or hasattr(v, 'hour'):
        return 'date'
    if isinstance(v, str):
        return 'formula' if v.startswith('=') else 'text'
    return type(v).__name__

def before(cli, fixtures, work):
    values = []
    for n in sorted(os.listdir(fixtures)):
        if n.endswith('.expect'):
            continue
        p = os.path.join(fixtures, n)
        rows = json.loads(run(cli, ['check', '--json', p]))['preview']
        hr = json.loads(run(cli, ['check', '--json', p]))['header_rows']
        for pr in rows:
            if pr['row'] <= hr:
                continue
            values += [v for v in pr['cells'] if v and '\n' not in v and '\r' not in v and '\t' not in v]
    values += PROBES
    seen, uniq = set(), []
    for v in values:
        if v not in seen:
            seen.add(v); uniq.append(v)
    # csvfix's prediction for each value: one value per file, header row off
    pdir = os.path.join(work, 'probe')
    os.makedirs(pdir, exist_ok=True)
    pred = []
    for i, v in enumerate(uniq):
        p = os.path.join(pdir, f'{i}.csv')
        with open(p, 'w', encoding='utf-8', newline='') as f:
            csv.writer(f, lineterminator='\r\n').writerow([v, 'x'])
        a = json.loads(run(cli, ['check', '--json', '--header', 'no', p]))
        changes = a['columns'][0]['changes']
        pred.append(next(iter(changes)) if changes else 'none')
    src = os.path.join(work, 'values.csv')
    with open(src, 'w', encoding='utf-8-sig', newline='') as f:
        w = csv.writer(f, lineterminator='\r\n')
        for v in uniq:
            w.writerow([v])
    kinds = []
    for lang, tag in ((1042, 'ko'), (1033, 'en')):
        out = os.path.join(work, f'lo-import-{tag}')
        # special numbers detected, formulas evaluated: what a double-click does
        lo([f'--infilter=Text - txt - csv (StarCalc):44,34,76,1,,{lang},false,true,,,false,,true',
            '--convert-to', 'xlsx', '--outdir', out, src])
        ws = openpyxl.load_workbook(os.path.join(out, 'values.xlsx')).worksheets[0]
        kinds.append([lo_kind(ws.cell(row=i + 1, column=1).value) for i in range(len(uniq))])
    converts = {'typed', 'leading-zero', 'digits-lost', 'exponent', 'rounded', 'number', 'date', 'time', 'bool'}
    agree, explained, bad = 0, [], []
    table = {}

    def consistent(v, p, k):
        if p == 'none':
            return k == 'text'
        if p in converts:
            return k in ('number', 'date', 'bool', 'timedelta')
        if p == 'formula':
            return k != 'text'
        return True

    for i, (v, p) in enumerate(zip(uniq, pred)):
        ks = (kinds[0][i], kinds[1][i])
        k = ks[0] if consistent(v, p, ks[0]) or not consistent(v, p, ks[1]) else ks[1]
        table.setdefault(p, {}).setdefault(k, 0)
        table[p][k] += 1
        if consistent(v, p, k):
            agree += 1
            continue
        rule = next((r for r in EXCEL_ONLY if r[0] == p and r[1].match(v) and r[2] in ks), None)
        if rule:
            explained.append((v, p, k, rule[3]))
        else:
            bad.append(f'{v!r}: csvfix predicts {p}, LibreOffice made it {k}')
    print(f'before: {len(uniq)} values; LibreOffice (Korean or US settings) agrees with csvfix on {agree}; '
          f'{len(explained)} differ by a documented Excel-only rule; unexplained {len(bad)}')
    for p in sorted(table):
        print(f'  predicted {p:13} -> LibreOffice ' + ', '.join(f'{k} {n}' for k, n in sorted(table[p].items())))
    rules = {}
    for v, p, k, why in explained:
        rules.setdefault(why, []).append(v)
    for why, vs in rules.items():
        print(f'  Excel-only: {", ".join(repr(v) for v in vs[:6])}{" …" if len(vs) > 6 else ""}: {why}')
    return bad

def main():
    cli, fixtures, work = sys.argv[1:4]
    if not shutil.which('soffice'):
        print('lo_compare: soffice not found, skipped')
        return 0
    shutil.rmtree(work, ignore_errors=True)
    os.makedirs(work)
    bad = after(cli, fixtures, work) + before(cli, fixtures, work)
    for b in bad[:40]:
        print('  ' + b)
    return 1 if bad else 0

if __name__ == '__main__':
    sys.exit(main())
