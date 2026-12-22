#!/usr/bin/env python3
"""Read depositmatch's workbooks with other programs and compare them with its --json report.

  out.xlsx     result workbook: 명단별 has one row per person (상태, 낸 돈), 입금별 one row
               per deposit (판정, 금액), 요약 the counts
  roster.xlsx  the roster copy: every person still there, the learned names in 입금자명

Readers: openpyxl 3.1 (cell values) and, unless DEPOSITMATCH_NO_SOFFICE=1, LibreOffice
headless (every sheet exported to CSV "as shown").

usage: check_readers.py <dir>   (<dir> holds out.xlsx, roster.xlsx, report.json, learned.txt)
Exit 0 when every reader agrees; a missing optional reader is reported, not failed.
"""
import csv, glob, json, os, shutil, subprocess, sys, tempfile

d = sys.argv[1]
rep = json.load(open(os.path.join(d, 'report.json'), encoding='utf-8'))
learned = [l.rstrip('\n').split('\t') for l in open(os.path.join(d, 'learned.txt'), encoding='utf-8') if l.strip()]
STATUS = {'paid': '냄', 'short': '덜 냄', 'over': '더 냄', 'unpaid': '안 냄', 'unknown': '모름'}
VERDICT = {'sure': '확실', 'check': '확인 필요', 'none': '모르는 입금', 'skip': '관계없음'}
fails, readers = [], []


def num(v):
    if v is None or v == '':
        return None
    return int(float(str(v).replace(',', '')))


def check(reader, sheets):
    """sheets: name -> list of rows (lists of values)."""
    readers.append(reader)
    people, deposits = rep['people'], rep['deposits']
    by = sheets.get('명단별')
    if by is None or len(by) != len(people) + 1:
        fails.append(f'{reader}: 명단별 has {None if by is None else len(by)} rows, want {len(people) + 1}')
    else:
        head = [str(h) for h in by[0]]
        si, pi, ni = head.index('상태'), head.index('낸 돈'), head.index('이름')
        for p, row in zip(people, by[1:]):
            if row[si] != STATUS[p['status']] or num(row[pi]) != p['paid'] or row[ni] != p['name']:
                fails.append(f'{reader}: 명단별 {p["name"]}: {row[ni]} {row[si]} {row[pi]}')
    dep = sheets.get('입금별')
    if dep is None or len(dep) != len(deposits) + 1:
        fails.append(f'{reader}: 입금별 has {None if dep is None else len(dep)} rows, want {len(deposits) + 1}')
    else:
        head = [str(h) for h in dep[0]]
        vi, ai, wi = head.index('판정'), head.index('금액'), head.index('입금자명')
        for x, row in zip(deposits, dep[1:]):
            if row[vi] != VERDICT[x['verdict']] or num(row[ai]) != x['amount'] or (row[wi] or '') != x['who']:
                fails.append(f'{reader}: 입금별 row {x["row"]}: {row[wi]} {row[vi]} {row[ai]}')
    summ = sheets.get('요약')
    if summ is None or not any(r and r[0] == '확인 필요' and num(r[1]) == rep['summary']['check'] for r in summ):
        fails.append(f'{reader}: 요약 lacks 확인 필요 = {rep["summary"]["check"]}')


def check_roster(reader, rows):
    # the titles of the roster stand above its header
    at = next((i for i, r in enumerate(rows) if '입금자명' in r and '이름' in r), None)
    if at is None:
        fails.append(f'{reader}: roster copy lacks 입금자명')
        return
    head, rows = rows[at], rows[at:]
    ci, ni = head.index('입금자명'), head.index('이름')
    for name, text in learned:
        if not any(r[ni] == name and text in str(r[ci] or '') for r in rows[1:]):
            fails.append(f'{reader}: roster copy: {name} lacks {text}')
    names = [r[ni] for r in rows[1:] if r[ni] and r[ni] != '합계']
    if len(names) != len(rep['people']):
        fails.append(f'{reader}: roster copy has {len(names)} people, want {len(rep["people"])}')


try:
    import openpyxl
    wb = openpyxl.load_workbook(os.path.join(d, 'out.xlsx'))
    check('openpyxl ' + openpyxl.__version__, {ws.title: [list(r) for r in ws.iter_rows(values_only=True)] for ws in wb})
    ws = openpyxl.load_workbook(os.path.join(d, 'roster.xlsx')).active
    check_roster('openpyxl', [list(r) for r in ws.iter_rows(values_only=True)])
except ImportError:
    print('depositmatch readers: openpyxl not installed, skipped')

soffice = shutil.which('soffice') or shutil.which('libreoffice')
if os.environ.get('DEPOSITMATCH_NO_SOFFICE') != '1' and soffice:
    with tempfile.TemporaryDirectory() as tmp:
        # -1: every sheet to its own CSV (LibreOffice 7.2+), UTF-8, cells as shown
        flt = 'csv:Text - txt - csv (StarCalc):44,34,76,1,,0,false,true,false,false,false,-1'
        for f in ('out.xlsx', 'roster.xlsx'):
            subprocess.run([soffice, '--headless', '-env:UserInstallation=file:///tmp/lo-depositmatch-readers',
                            '--convert-to', flt, '--outdir', tmp, os.path.join(d, f)], check=True, capture_output=True)
        sheets = {}
        for p in glob.glob(os.path.join(tmp, 'out-*.csv')):
            name = os.path.basename(p)[len('out-'):-len('.csv')]
            sheets[name] = [[c if c != '' else None for c in r] for r in csv.reader(open(p, encoding='utf-8'))]
        check('LibreOffice', sheets)
        rp = glob.glob(os.path.join(tmp, 'roster*.csv'))
        if rp:
            check_roster('LibreOffice', [[c if c != '' else None for c in r] for r in csv.reader(open(rp[0], encoding='utf-8'))])
        else:
            fails.append('LibreOffice: roster copy not converted')
elif os.environ.get('DEPOSITMATCH_NO_SOFFICE') != '1':
    print('depositmatch readers: LibreOffice not installed, skipped')

if fails:
    print('\n'.join(fails[:40]))
    sys.exit(1)
if not readers:
    print('depositmatch readers: no reader installed (openpyxl, LibreOffice), skipped')
    sys.exit(0)
print(f'depositmatch readers: {", ".join(readers)} read both workbooks as the report says '
      f'({len(rep["people"])} people, {len(rep["deposits"])} deposits, {len(learned)} learned names)')
