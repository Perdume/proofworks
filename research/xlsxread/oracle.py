#!/usr/bin/env python3
"""Cell-by-cell comparison of xlsxread with openpyxl and LibreOffice.

    python3 oracle.py XLSXREAD_BIN CORPUS_DIR WORK_DIR [--max-show N] [--record DIR]

For every workbook A in CORPUS_DIR:

1. values: `xlsxread --json A` against openpyxl's reading of A (formulas as written,
   strings, numbers, booleans, error values, dates and times as serials, merged ranges,
   sheet states, the date system);
2. shown text: xlsxread's `display` of every cell against LibreOffice's "as shown" CSV
   export of A (all sheets; LibreOffice computes the formulas, so formula cells are
   compared through 3);
3. LibreOffice re-saves A as B.xlsx (cached formula results, its own style and string
   tables): xlsxread's values of B against openpyxl's cached values of B (data_only), and
   B's `display` against the CSV of A.

Differences are sorted into the known kinds below (each a documented difference between
LibreOffice or openpyxl and Excel, see the crate README) or reported as unexplained; any
unexplained difference fails (exit 1). A summary line per kind goes to stdout.

--record DIR (only when nothing is unexplained) copies A and B into DIR/a and DIR/b and
writes DIR/expected.tsv, one line per compared cell: file, sheet index, row, column,
LibreOffice's text, xlsxread's text, and the kind of difference (empty when they agree).
The quick gate (tests/oracle.rs) checks xlsxread against these lines without LibreOffice.
"""
import collections
import csv
import datetime as dt
import glob
import json
import os
import re
import subprocess
import sys
import warnings

import openpyxl
from openpyxl.styles.numbers import is_date_format
from openpyxl.utils.datetime import CALENDAR_MAC_1904, to_excel

# openpyxl warns for every date-formatted number it cannot represent; oracle.py classifies those
warnings.filterwarnings('ignore', category=UserWarning, module='openpyxl')

LO_PROFILE = 'file:///tmp/xlsxread-lo-profile'
CSV_FILTER = 'csv:Text - txt - csv (StarCalc):44,34,76,1,,0,false,true,true,false,false,-1'
# numFmtId whose meaning depends on the locale; openpyxl names them by their en-US codes
LOCALE_BUILTINS = {'mm-dd-yy', 'm/d/yy h:mm', '"$"#,##0_);("$"#,##0)', '"$"#,##0_);[Red]("$"#,##0)',
                   '"$"#,##0.00_);("$"#,##0.00)', '"$"#,##0.00_);[Red]("$"#,##0.00)',
                   '_(* #,##0_);_(* \\(#,##0\\);_(* "-"_);_(@_)', '_("$"* #,##0_);_("$"* \\(#,##0\\);_("$"* "-"_);_(@_)',
                   '_(* #,##0.00_);_(* \\(#,##0.00\\);_(* "-"??_);_(@_)',
                   '_("$"* #,##0.00_)_("$"* \\(#,##0.00\\)_("$"* "-"??_)_(@_)'}


def soffice(args, cwd):
    subprocess.run(['soffice', f'-env:UserInstallation={LO_PROFILE}', '--headless'] + args, cwd=cwd,
                   stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=3600, check=False)


def mine(bin_, path):
    p = subprocess.run([bin_, path, '--json'], capture_output=True, timeout=60)
    if p.returncode != 0:
        raise SystemExit(f'xlsxread failed on {path}: {p.stderr.decode()}')
    return json.loads(p.stdout)


def read_csv(path):
    with open(path, newline='', encoding='utf-8') as f:
        return list(csv.reader(f))


def sig_digits(s):
    return len(re.sub(r'\D', '', s).lstrip('0').rstrip('0'))


def lo_norm(s):
    # LibreOffice writes General exponents with three digits (1E+016) and sometimes pads
    # the mantissa (1.00000000000000E+21); Excel writes 1E+16 and 1E+21
    s = re.sub(r'E([+-])0(\d\d)\b', r'E\1\2', s)
    return re.sub(r'(\d)\.?(\d*?)0*E', lambda m: m.group(1) + ('.' + m.group(2) if m.group(2) else '') + 'E', s)


NUM = re.compile(r'-?[\d,]*\.?\d+(?:E[+-]\d+)?')


def last_digit_apart(a, b):
    """Whether a and b show numbers one unit of the last shown place or of the 15th
    significant digit apart (and are otherwise alike)."""
    from decimal import Decimal
    da, db = re.sub(r'\D', '', a).lstrip('0'), re.sub(r'\D', '', b).lstrip('0')
    if da and len(da) == len(db) and re.sub(r'\d', '', a) == re.sub(r'\d', '', b):
        diff = abs(int(da) - int(db))
        if diff in (1, 10 ** max(0, len(da) - 15)):
            return True
    ma, mb = NUM.search(a), NUM.search(b)
    if not ma or not mb or NUM.sub('#', a) != NUM.sub('#', b):
        return False
    x, y = Decimal(ma.group(0).replace(',', '')), Decimal(mb.group(0).replace(',', ''))
    if x == y:
        return False
    places = max(-x.as_tuple().exponent, -y.as_tuple().exponent, 0)
    mag = max(abs(x), abs(y)).adjusted()
    unit = max(Decimal(10) ** -places, Decimal(10) ** (mag - 14))
    return abs(x - y) <= unit * Decimal('1.000001')


def numerators_one_apart(a, b):
    na, nb = re.search(r'(\d+)/', a), re.search(r'(\d+)/', b)
    if not na or not nb or a[:na.start()] != b[:nb.start()] or a[na.end():] != b[nb.end():]:
        return False
    return abs(int(na.group(1)) - int(nb.group(1))) == 1


def one_unit_apart(a, b):
    da, db = re.sub(r'\D', '', a), re.sub(r'\D', '', b)
    if not da or not db or re.sub(r'\d', '#', a).replace('#', '') != re.sub(r'\d', '#', b).replace('#', ''):
        return False
    return abs(int(da) - int(db)) == 1


Diff = collections.namedtuple('Diff', 'file sheet cell what mine other fmt')


class Report:
    def __init__(self):
        self.kinds = collections.Counter()
        self.unexplained = []
        self.compared = collections.Counter()
        self.records = []

    def add(self, kind, d):
        if kind:
            self.kinds[kind] += 1
        else:
            self.unexplained.append(d)


def cell_name(r, c):
    return f'{openpyxl.utils.get_column_letter(c + 1)}{r + 1}'


def py_serial(v, epoch):
    if isinstance(v, dt.timedelta):
        return v.total_seconds() / 86400
    return to_excel(v, epoch)


def compare_values(rep, name, m, wb, data_only):
    """xlsxread's values (m) against openpyxl's (wb)."""
    epoch1904 = wb.epoch == CALENDAR_MAC_1904
    if m['date1904'] != epoch1904:
        rep.add(None, Diff(name, '', '', 'date1904', m['date1904'], epoch1904, ''))
    if [s['name'] for s in m['sheets']] != wb.sheetnames:
        rep.add(None, Diff(name, '', '', 'sheet names', [s['name'] for s in m['sheets']], wb.sheetnames, ''))
        return
    for s, ws in zip(m['sheets'], wb.worksheets):
        if s['state'] != ws.sheet_state:
            rep.add(None, Diff(name, s['name'], '', 'state', s['state'], ws.sheet_state, ''))
        t = s['table']
        if 'error' in t:
            rep.add(None, Diff(name, s['name'], '', 'error', t['error'], '', ''))
            continue
        merged = sorted(tuple(x) for x in t['merged'])
        theirs = sorted((g.min_row - 1, g.min_col - 1, g.max_row - 1, g.max_col - 1) for g in ws.merged_cells.ranges)
        if merged != theirs:
            rep.add(None, Diff(name, s['name'], '', 'merged', merged, theirs, ''))
        cells = {(c['r'], c['c']): c for c in t['cells']}
        keys = set(cells)
        for row in ws.iter_rows():
            for oc in row:
                if oc.value is not None:
                    keys.add((oc.row - 1, oc.column - 1))
        for k in sorted(keys):
            rep.compared['values'] += 1
            c = cells.get(k)
            oc = ws.cell(row=k[0] + 1, column=k[1] + 1)
            v = oc.value
            fmt = oc.number_format
            d = Diff(name, s['name'], cell_name(*k), 'value', c, repr(v), fmt)
            kind = value_kind(c, v, oc, data_only, wb.epoch)
            if kind != 'same':
                rep.add(kind, d)


def value_kind(c, v, oc, data_only, epoch):
    """'same', a known difference kind, or None (unexplained)."""
    if c is None:
        return 'same' if v is None else None
    if not data_only and isinstance(v, str) and oc.data_type == 'f':
        return 'same' if c.get('f') is not None and '=' + c['f'] == v else None
    if hasattr(v, 'text') and hasattr(v, 'ref'):  # ArrayFormula
        return 'same' if c.get('f') == v.text.lstrip('=') else None
    t = c['t']
    if v is None:
        return 'same' if t == 'z' else None
    if isinstance(v, bool):
        return 'same' if t == 'b' and c['v'] == v else None
    if oc.data_type == 'e':
        if t == 'e' and c['v'] == v:
            return 'same'
        if t == 'n' and v == '#VALUE!' and is_date_format(oc.number_format):
            return 'openpyxl: a date outside its range is #VALUE!'
        return None
    if isinstance(v, str) or hasattr(v, '__iter__'):
        s = str(v)
        if t == 's' and c['v'] == s:
            return 'same'
        if t == 's' and re.search(r'_x[0-9A-Fa-f]{4}_', s):
            return 'openpyxl keeps _xHHHH_ escapes'
        return None
    if isinstance(v, (dt.datetime, dt.date, dt.time, dt.timedelta)):
        theirs = py_serial(v, epoch)
        if t == 'd' and abs(c['v'] - theirs) < 0.5 / 86400 * 2:
            return 'same'
        if t == 'd' and epoch != CALENDAR_MAC_1904 and c['v'] < 61:
            return 'openpyxl: 1900 dates before March'
        if t == 'n' and c['v'] < 0:
            return 'negative date or time (Excel: ####; xlsxread: the number)'
        if t == 'n' and c['v'] >= 2958466:
            return 'date outside 1900..9999 (Excel: ####; xlsxread: the number)'
        if t == 'n' and abs(c['v'] - theirs) < 1e-9:
            return 'openpyxl reads a number as a date'
        return None
    if isinstance(v, (int, float)):
        if t == 'n' and c['v'] == float(v):
            return 'same'
        if t == 'd' and c['v'] == float(v):
            return 'openpyxl reads a date as a number'
        return None
    return None


def compare_shown(rep, name, m, csvs, label, skip_formulas, fmts, values_a=None):
    for si, s in enumerate(m['sheets']):
        t = s['table']
        if 'error' in t:
            continue
        rows = csvs.get(s['name'])
        if rows is None:
            rep.add(None, Diff(name, s['name'], '', label + ': no CSV', '', '', ''))
            continue
        cells = {(c['r'], c['c']): c for c in t['cells']}
        keys = set(cells)
        for r, row in enumerate(rows):
            for col, x in enumerate(row):
                if x != '':
                    keys.add((r, col))
        for k in sorted(keys):
            c = cells.get(k)
            if skip_formulas and c is not None and 'f' in c:
                continue
            theirs = rows[k[0]][k[1]] if k[0] < len(rows) and k[1] < len(rows[k[0]]) else ''
            if skip_formulas and c is None and theirs != '':
                # a formula LibreOffice calculated that xlsxread sees without a cached value
                continue
            rep.compared['shown ' + label] += 1
            ours = c['d'] if c else ''
            rec = [f'{label.lower()}/{name.replace("(LO)", "")}', si, k[0], k[1], theirs, ours, '']
            rep.records.append(rec)
            if ours == theirs:
                continue
            fmt = fmts.get((s['name'], k), '')
            d = Diff(name, s['name'], cell_name(*k), 'shown ' + label, ours, theirs, fmt)
            kind = shown_kind(c, ours, theirs, fmt, m['date1904'])
            if kind is None and values_a is not None and c is not None and 'v' in c:
                a = values_a.get((s['name'], k))
                if a and isinstance(a[0], float) and a[0] != c['v']:
                    kind = 'LibreOffice re-saved the number with 15 significant digits'
                elif a and a[1].startswith('-') and a[0] == 0:
                    kind = 'negative zero (Excel has none; LibreOffice shows -0)'
            rec[6] = kind or '?'
            rep.add(kind, d)


def shown_kind(c, ours, theirs, fmt, date1904):
    if lo_norm(theirs) == ours:
        return 'LibreOffice writes General exponents with 3 digits'
    if c is None:
        return None
    t = c['t']
    v = c.get('v')
    if fmt in LOCALE_BUILTINS:
        return 'locale-dependent built-in format (xlsxread: Korean)'
    if theirs == '#FMT' or (t == 'n' and isinstance(v, float) and (v < 0 or v >= 2958466) and re.search(r'[ymdhs]', fmt or '', re.I)):
        return 'date outside 1900..9999 (Excel: ####; xlsxread: the number)'
    if t == 'd' and not date1904 and v < 61:
        return 'LibreOffice counts 1900 dates without 1900-02-29'
    if t == 's' and '\n' in v and theirs == v:
        return 'LibreOffice ignores a text format on text with line breaks'
    if t == 'd' and 0.5 - 1e-6 <= (v * 86400) % 1 < 1 - 1e-9 or t == 'd' and one_unit_apart(ours, theirs):
        return 'LibreOffice truncates to the second (Excel rounds)'
    if t in ('n', 'd') and sig_digits(theirs) > 15:
        return 'LibreOffice shows digits past the 15th'
    if t == 'n' and fmt == '@':
        return 'LibreOffice shows a number in a text-format (@) cell in full; Excel as General'
    if t == 'n' and c.get('raw', '').startswith('-') and v == 0:
        return 'negative zero (Excel has none; LibreOffice shows -0)'
    if t == 'n' and re.search(r'\?/', fmt) and numerators_one_apart(ours, theirs):
        return 'fraction at a half: LibreOffice rounds half to even'
    if t == 'n' and last_digit_apart(ours, theirs):
        return 'last-digit rounding: xlsxread rounds the 15-digit decimal half up, LibreOffice the binary value'
    if t == 'n' and re.search(r'General.*"|"[^"]*"General|General\\', fmt) and 'E' in ours and 'E' not in theirs:
        return "LibreOffice's General next to literal text writes small numbers without exponent"
    if t == 'n' and fmt == 'General' and 'DATE(' in (c.get('f') or ''):
        return 'LibreOffice formats a DATE() result as a date though the file says General'
    return None


def main():
    bin_, corpus, work = sys.argv[1], sys.argv[2], sys.argv[3]
    max_show = int(sys.argv[sys.argv.index('--max-show') + 1]) if '--max-show' in sys.argv else 30
    files = sorted(glob.glob(os.path.join(corpus, '*.xlsx')))
    os.makedirs(work, exist_ok=True)
    lo_x = os.path.join(work, 'lo-xlsx')
    lo_c = os.path.join(work, 'lo-csv')
    for d in (lo_x, lo_c):
        os.makedirs(d, exist_ok=True)
        for f in glob.glob(os.path.join(d, '*')):
            os.remove(f)
    absfiles = [os.path.abspath(f) for f in files]
    for i in range(0, len(absfiles), 200):
        soffice(['--convert-to', 'xlsx', '--outdir', lo_x] + absfiles[i:i + 200], work)
        soffice(['--convert-to', CSV_FILTER, '--outdir', lo_c] + absfiles[i:i + 200], work)
    rep = Report()
    for f in files:
        name = os.path.basename(f)
        base = name[:-5]
        m = mine(bin_, f)
        wb = openpyxl.load_workbook(f, rich_text=False)
        compare_values(rep, name, m, wb, False)
        fmts = {(ws.title, (c.row - 1, c.column - 1)): c.number_format for ws in wb.worksheets for row in ws.iter_rows() for c in row}
        csvs = {}
        for s in wb.sheetnames:
            p = os.path.join(lo_c, f'{base}-{s}.csv')
            if len(wb.sheetnames) == 1 and not os.path.exists(p):
                p = os.path.join(lo_c, f'{base}.csv')
            if os.path.exists(p):
                csvs[s] = read_csv(p)
        compare_shown(rep, name, m, csvs, 'A', True, fmts)
        b = os.path.join(lo_x, name)
        if not os.path.exists(b):
            rep.add(None, Diff(name, '', '', 'LibreOffice did not convert', '', '', ''))
            continue
        mb = mine(bin_, b)
        wbb = openpyxl.load_workbook(b, data_only=True)
        compare_values(rep, name + '(LO)', mb, wbb, True)
        fmtb = {(ws.title, (c.row - 1, c.column - 1)): c.number_format for ws in wbb.worksheets for row in ws.iter_rows() for c in row}
        values_a = {(sh['name'], (c['r'], c['c'])): (c.get('v'), c.get('raw', '')) for sh in m['sheets'] for c in sh['table'].get('cells', [])}
        compare_shown(rep, name + '(LO)', mb, csvs, 'B', False, fmtb, values_a)
    print(f'xlsxread oracle: {len(files)} workbooks; compared ' +
          ', '.join(f'{n:,} {k}' for k, n in sorted(rep.compared.items())))
    for k, n in rep.kinds.most_common():
        print(f'  known difference: {n:6,}  {k}')
    print(f'  unexplained:      {len(rep.unexplained):6,}')
    for d in rep.unexplained[:max_show]:
        print(f'    {d.file} {d.sheet}!{d.cell} {d.what}: xlsxread {d.mine!r} / other {d.other!r}  [{d.fmt}]')
    if rep.unexplained:
        sys.exit(1)
    if '--record' in sys.argv:
        record(sys.argv[sys.argv.index('--record') + 1], files, lo_x, rep.records)


def esc(x):
    return str(x).replace('\\', '\\\\').replace('\t', '\\t').replace('\n', '\\n').replace('\r', '\\r')


def record(out, files, lo_x, records):
    import shutil
    for d in ('a', 'b'):
        os.makedirs(os.path.join(out, d), exist_ok=True)
    for f in files:
        shutil.copy(f, os.path.join(out, 'a', os.path.basename(f)))
        shutil.copy(os.path.join(lo_x, os.path.basename(f)), os.path.join(out, 'b', os.path.basename(f)))
    with open(os.path.join(out, 'expected.tsv'), 'w', encoding='utf-8', newline='\n') as w:
        w.write('# file\tsheet\trow\tcol\tlibreoffice\txlsxread\tknown difference (empty: equal)\n')
        for r in records:
            w.write('\t'.join(esc(x) for x in r) + '\n')
    print(f'recorded {len(records):,} cells of {len(files)} workbooks into {out}')


if __name__ == '__main__':
    main()
