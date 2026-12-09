#!/usr/bin/env python3
"""Fixture bundle for sheetmerge, and the expected result of each merge.

Each scenario is a folder under crates/sheetmerge/tests/data/<scenario>/:

  in/            the files a person would drop (merged in name order)
  opts.json      the options the page would send (column joins by name)
  expect.tsv     the merged table: header, then rows; cells with tab/line breaks never occur
  expect.json    counts: tables, input_rows, rows, duplicates, blank_rows, total_rows

The expected table is built here from the records this script writes, not by running
sheetmerge: the column order follows the rule "first table's columns, then new columns in
the order met", with the joins of opts.json applied, and the rows are the records in file
and sheet order, total and blank rows left out, duplicates removed when asked.

Workbooks are written with openpyxl (3.1.5 here); text files in UTF-8 (with and without
BOM), CP949 and UTF-16; the archive is written byte by byte so that one name is CP949
without the UTF-8 flag (as Korean Windows writes it) and one is decomposed Hangul with the
flag (as macOS writes it).

  make_fixtures.py [OUT]     (default: crates/sheetmerge/tests/data)
"""
import datetime as dt
import json
import os
import shutil
import struct
import sys
import unicodedata
import zlib

import openpyxl
from openpyxl.styles import Font

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.normpath(os.path.join(HERE, '..', '..'))
OUT = sys.argv[1] if len(sys.argv) > 1 else os.path.join(ROOT, 'crates', 'sheetmerge', 'tests', 'data')
FIXED = dt.datetime(2024, 1, 1, 0, 0, 0)
TOTALS = {'합계', '소계', '총계', '누계', '총합계', '계', '합', 'total', 'subtotal', 'grandtotal'}


def fix_xlsx(path):
    """openpyxl stamps the current time into docProps/core.xml and the ZIP entries; rewrite
    the package with fixed times so the fixture bytes do not change between runs."""
    import zipfile
    with zipfile.ZipFile(path) as z:
        items = [(i.filename, z.read(i.filename)) for i in z.infolist()]
    with zipfile.ZipFile(path, 'w', zipfile.ZIP_DEFLATED) as z:
        for name, data in items:
            if name == 'docProps/core.xml':
                import re
                data = re.sub(rb'<dcterms:(created|modified)([^>]*)>[^<]*<', rb'<dcterms:\1\2>2024-01-01T00:00:00Z<', data)
            zi = zipfile.ZipInfo(name, date_time=(2024, 1, 1, 0, 0, 0))
            zi.compress_type = zipfile.ZIP_DEFLATED
            z.writestr(zi, data)


class Scenario:
    def __init__(self, name, opts):
        self.name, self.opts = name, opts
        self.dir = os.path.join(OUT, name)
        self.inp = os.path.join(self.dir, 'in')
        os.makedirs(self.inp, exist_ok=True)
        # tables in merge order: (label, header names as written, data rows as written,
        # data rows as sheetmerge reads them)
        self.tables = []

    def table(self, label, header, rows, shown=None):
        self.tables.append((label, header, rows, shown if shown is not None else rows))

    def expect(self, union, source='출처'):
        """union: the merged column names after the joins, each a list of the header
        spellings that feed it (as written in the files)."""
        dedupe = self.opts.get('dedupe', False)
        out, seen = [], set()
        counts = dict(tables=len(self.tables), input_rows=0, rows=0, duplicates=0, blank_rows=0, total_rows=0)
        for label, header, rows, shown in self.tables:
            counts['input_rows'] += len(rows)
            # a column feeds the union column that lists its spelling (one per table)
            col = {}
            for c, h in enumerate(header):
                for u, names in enumerate(union):
                    if h in names and u not in col.values():
                        col[c] = u
                        break
            for r in shown:
                cells = [str(x) if x is not None else '' for x in r] + [''] * (len(header) - len(r))
                if all(c.strip() == '' for c in cells):
                    counts['blank_rows'] += 1
                    continue
                first = next(c for c in cells if c.strip())
                key = ''.join(first.split()).lower().strip('[]()')
                if key in TOTALS:
                    counts['total_rows'] += 1
                    continue
                merged = [''] * len(union)
                for c, u in col.items():
                    merged[u] = cells[c]
                if dedupe:
                    k = tuple(merged)
                    if k in seen:
                        counts['duplicates'] += 1
                        continue
                    seen.add(k)
                out.append(([label] if source else []) + merged)
        counts['rows'] = len(out)
        head = ([source] if source else []) + [names[0] for names in union]
        with open(os.path.join(self.dir, 'expect.tsv'), 'w', encoding='utf-8', newline='\n') as f:
            for r in [head] + out:
                f.write('\t'.join(r) + '\n')
        with open(os.path.join(self.dir, 'expect.json'), 'w', encoding='utf-8') as f:
            json.dump(counts, f, ensure_ascii=False, sort_keys=True)
            f.write('\n')
        with open(os.path.join(self.dir, 'opts.json'), 'w', encoding='utf-8') as f:
            json.dump(self.opts, f, ensure_ascii=False, sort_keys=True)
            f.write('\n')

    def path(self, name):
        return os.path.join(self.inp, name)


def write_csv(path, rows, encoding, delim=',', bom=False, eol='\r\n'):
    def q(v):
        v = '' if v is None else str(v)
        return '"' + v.replace('"', '""') + '"' if any(ch in v for ch in (delim, '"', '\r', '\n')) else v
    text = eol.join(delim.join(q(v) for v in r) for r in rows) + eol
    data = text.encode(encoding)
    if bom:
        data = {'utf-8': b'\xef\xbb\xbf', 'utf-16-le': b'\xff\xfe'}[encoding] + data
    open(path, 'wb').write(data)
    return data


def sheet(ws, rows, fmts=None, bold_row=None):
    for r in rows:
        ws.append(list(r))
    for (col, fmt) in (fmts or {}).items():
        for row in ws.iter_rows(min_col=col, max_col=col):
            for c in row:
                if isinstance(c.value, (int, float, dt.date)):
                    c.number_format = fmt
    if bold_row:
        for c in ws[bold_row]:
            c.font = Font(bold=True)


def save(wb, path):
    wb.properties.created = FIXED
    wb.properties.modified = FIXED
    wb.save(path)
    fix_xlsx(path)


# ---------------------------------------------------------------- branches
def branches():
    s = Scenario('branches', {'sheets': 'first', 'joins': [['연락처', '전화번호']]})
    H = ['주문번호', '주문일', '상품명', '수량', '금액', '연락처', '송장번호']
    seoul = [
        ['000101', dt.date(2024, 3, 1), '볼펜 세트', 3, 4500, '010-1234-5678', '6012345678901234'],
        ['000102', dt.date(2024, 3, 2), '스테이플러', 1, 12000, '010-2222-3333', '6012345678901235'],
        ['000103', dt.date(2024, 3, 2), 'A4 용지', 10, 45000, '02-123-4567', '6012345678901236'],
    ]
    wb = openpyxl.Workbook()
    ws = wb.active
    ws.title = '주문'
    sheet(ws, [H] + seoul, fmts={2: 'yyyy-mm-dd', 5: '#,##0'}, bold_row=1)
    wb.create_sheet('메모').append(['서울 지점 담당: 김민수'])
    save(wb, s.path('1-서울.xlsx'))
    shown = [[r[0], r[1].isoformat(), r[2], str(r[3]), str(r[4]), r[5], r[6]] for r in seoul]
    s.table('1-서울.xlsx', H, seoul, shown)

    # title rows, columns in another order, a blank row inside, subtotal and total rows
    HB = ['상품명', '주문번호', '연락처', '수량', '금액', '주문일', '송장번호']
    busan = [
        ['클립', '000201', '010-5555-6666', 5, 2500, dt.date(2024, 3, 3), '6012345678909991'],
        [None] * 7,
        ['수정테이프', '000202', '051-987-6543', 2, 3000, dt.date(2024, 3, 4), '6012345678909992'],
        ['소계', None, None, 7, 5500, None, None],
        ['합계', None, None, 7, 5500, None, None],
    ]
    wb = openpyxl.Workbook()
    ws = wb.active
    ws.title = '3월'
    ws.append(['부산 지점 3월 주문 내역'])
    ws.merge_cells('A1:E1')
    ws.append([])
    sheet(ws, [HB] + busan, fmts={5: '#,##0', 6: 'yyyy-mm-dd'}, bold_row=3)
    save(wb, s.path('2-부산.xlsx'))
    shown = [['' if v is None else (v.isoformat() if isinstance(v, dt.date) else str(v)) for v in r] for r in busan]
    s.table('2-부산.xlsx', HB, busan, shown)

    # UTF-8 with BOM, a blank spacer column, 금액(원) and 전화번호
    HD = ['주문번호', '주문일', '상품명', '수량', '금액(원)', '', '전화번호', '송장번호']
    daegu = [
        ['000301', '2024-03-05', '형광펜', '4', '6000', '', '010-7777-8888', '6012345678905551'],
        ['000302', '2024-03-06', '포스트잇 "대"', '2', '3800', '', '053-111-2222', '6012345678905552'],
    ]
    write_csv(s.path('3-대구.csv'), [HD] + daegu, 'utf-8', bom=True)
    s.table('3-대구.csv', [h for h in HD if h], [[v for i, v in enumerate(r) if i != 5] for r in daegu])

    # CP949, "주문 번호" with a space, a 비고 column, an amount with a comma (text in a CSV)
    HG = ['주문 번호', '주문일', '상품명', '수량', '금액', '연락처', '송장번호', '비고']
    gwangju = [
        ['000401', '2024-03-07', '화이트보드 마커', '6', '1,500', '010-3333-4444', '6012345678907771', '㈜광주상사'],
        ['000402', '2024-03-08', '파일철', '3', '2700', '062-555-6666', '6012345678907772', ''],
    ]
    write_csv(s.path('4-광주.csv'), [HG] + gwangju, 'cp949')
    s.table('4-광주.csv', HG, gwangju)
    s.expect([['주문번호', '주문 번호'], ['주문일'], ['상품명'], ['수량'], ['금액', '금액(원)'],
              ['연락처', '전화번호'], ['송장번호'], ['비고']])


# ---------------------------------------------------------------- months (all sheets)
def months():
    s = Scenario('months', {'sheets': 'all', 'dedupe': False})
    H = ['날짜', '품목', '수량', '단가', '금액']
    data = {
        '1월': [[dt.date(2024, 1, 3), '복사지', 5, 4200, 21000], [dt.date(2024, 1, 15), '토너', 1, 89000, 89000]],
        '2월': [[dt.date(2024, 2, 2), '복사지', 3, 4200, 12600]],
        '3월': [[dt.date(2024, 3, 9), '바인더', 10, 1250.5, 12505, '이영희']],
    }
    wb = openpyxl.Workbook()
    wb.remove(wb.active)
    for name, rows in data.items():
        ws = wb.create_sheet(name)
        head = H + (['담당자'] if name == '3월' else [])
        sheet(ws, [head] + rows, fmts={1: 'yyyy-mm-dd', 4: '#,##0.00', 5: '#,##0'}, bold_row=1)
        shown = [[r[0].isoformat(), r[1], str(r[2]), ('%g' % r[3]), str(r[4])] + r[5:] for r in rows]
        s.table(f'2024.xlsx / {name}', head, rows, shown)
    wb.create_sheet('4월')  # empty: left out
    memo = wb.create_sheet('메모')
    memo.append(['숨긴 메모'])
    memo.sheet_state = 'hidden'
    save(wb, s.path('2024.xlsx'))
    s.expect([['날짜'], ['품목'], ['수량'], ['단가'], ['금액'], ['담당자']])


# ---------------------------------------------------------------- same sheet name
def same_sheet():
    s = Scenario('same-sheet', {'sheets': 'same', 'source_col': '파일'})
    H = ['사번', '이름', '부서', '입사일']
    books = [
        ('가-본사.xlsx', ['요약', '명단'], [['0012', '김하나', '총무', dt.date(2019, 4, 1)], ['0013', '박두리', '인사', dt.date(2021, 9, 13)]], 0),
        ('나-공장.xlsx', ['명단', '메모'], [['0101', '최세나', '생산', dt.date(2020, 1, 2)]], 1),
        ('다-연구소.xlsx', ['안내', '명단', '요약'], [['0201', '정다섯', '연구', dt.date(2022, 7, 1)], ['0202', '한여섯', '연구', dt.date(2023, 3, 2)]], 0),
    ]
    for fname, sheets, rows, notes in books:
        wb = openpyxl.Workbook()
        wb.remove(wb.active)
        for sh in sheets:
            ws = wb.create_sheet(sh)
            if sh != '명단':
                ws.append([f'{sh} 시트'])
                ws.append(['항목', '값'])
                ws.append(['인원', len(rows)])
                continue
            if notes:
                ws.append(['※ 회색 칸은 고치지 마세요'])
            sheet(ws, [H] + rows, fmts={4: 'yyyy"년" m"월" d"일"'})
        save(wb, s.path(fname))
        # sheet 0012 as text stays 0012; dates in a custom format show as ISO dates
        shown = [[r[0], r[1], r[2], r[3].isoformat()] for r in rows]
        s.table(fname, H, rows, shown)
    s.expect([['사번'], ['이름'], ['부서'], ['입사일']], source='파일')


# ---------------------------------------------------------------- duplicates
def dupes():
    s = Scenario('dupes', {'sheets': 'first', 'dedupe': True, 'source_col': False,
                           'joins': [['이름', '성명']]})
    H = ['반', '번호', '이름', '연락처']
    one = [['1', '1', '강가람', '010-1000-0001'], ['1', '2', '고나래', '010-1000-0002'], ['1', '2', '고나래', '010-1000-0002']]
    two = [['2', '1', '구다솜', '010-2000-0001'], ['2', '2', '권라온', '010-2000-0002']]
    write_csv(s.path('1반.csv'), [H] + one, 'utf-8')
    s.table('1반.csv', H, one)
    write_csv(s.path('2반.csv'), [H] + two, 'cp949')
    s.table('2반.csv', H, two)
    # a later list that repeats rows of both, with 성명 for 이름 and the columns reordered
    HA = ['반', '번호', '연락처', '성명']
    allr = [['1', '1', '010-1000-0001', '강가람'], ['2', '3', '010-2000-0003', '김마루'], ['2', '2', '010-2000-0002', '권라온']]
    wb = openpyxl.Workbook()
    ws = wb.active
    ws.title = '명단'
    for r in [HA] + allr:
        ws.append(r)
    save(wb, s.path('3-추가.xlsx'))
    s.table('3-추가.xlsx', HA, allr)
    s.expect([['반'], ['번호'], ['이름', '성명'], ['연락처']], source=None)


# ---------------------------------------------------------------- encodings
def encodings():
    s = Scenario('encodings', {'sheets': 'first'})
    H = ['지역', '매장', '매출', '비고']
    a = [['서울', '강남점', '1200000', '리뉴얼 😀'], ['서울', '홍대점', '980000', '']]
    b = [['부산', '서면점', '870000', '똠방각하']]  # 똠 is CP949-only (outside KS X 1001's 2,350)
    c = [['대구', '동성로점', '650000', '']]
    d = [['광주', '충장점', '540000', 'é']]
    write_csv(s.path('a-utf8.csv'), [H] + a, 'utf-8')
    s.table('a-utf8.csv', H, a)
    write_csv(s.path('b-cp949.csv'), [H] + b, 'cp949')
    s.table('b-cp949.csv', H, b)
    # Excel's "유니코드 텍스트": UTF-16 LE with BOM, tabs, columns in another order
    HC = ['매장', '지역', '비고', '매출']
    write_csv(s.path('c-unicode.txt'), [HC] + [[r[1], r[0], r[3], r[2]] for r in c], 'utf-16-le', delim='\t', bom=True)
    s.table('c-unicode.txt', HC, [[r[1], r[0], r[3], r[2]] for r in c])
    write_csv(s.path('d-tab.tsv'), [H] + d, 'utf-8', delim='\t', eol='\n')
    s.table('d-tab.tsv', H, d)
    s.expect([['지역'], ['매장'], ['매출'], ['비고']])


# ---------------------------------------------------------------- archive
def zip_bytes(entries):
    """entries: (name bytes, data, utf8 flag). Deflate, fixed times, no extra fields."""
    local, central, off = b'', b'', 0
    dos_time, dos_date = 0, (2024 - 1980) << 9 | 1 << 5 | 1
    for name, data, utf8 in entries:
        comp = zlib.compressobj(6, zlib.DEFLATED, -15)
        cdata = comp.compress(data) + comp.flush()
        crc = zlib.crc32(data) & 0xffffffff
        flags = 0x800 if utf8 else 0
        lh = struct.pack('<IHHHHHIIIHH', 0x04034b50, 20, flags, 8, dos_time, dos_date, crc, len(cdata), len(data), len(name), 0)
        central += struct.pack('<IHHHHHHIIIHHHHHII', 0x02014b50, 20, 20, flags, 8, dos_time, dos_date, crc, len(cdata),
                               len(data), len(name), 0, 0, 0, 0, 0, off) + name
        local += lh + name + cdata
        off += len(lh) + len(name) + len(cdata)
    eocd = struct.pack('<IHHHHIIH', 0x06054b50, 0, 0, len(entries), len(entries), len(central), off, 0)
    return local + central + eocd


def archive():
    s = Scenario('archive', {'sheets': 'first'})
    H = ['성명', '소속', '연락처']
    seoul = [['임하늘', '서울', '010-9000-0001']]
    busan = [['장바다', '부산', '010-9000-0002'], ['조산들', '부산', '010-9000-0003']]
    daejeon = [['차온새', '대전', '010-9000-0004']]
    tmp = os.path.join(OUT, '_tmp.xlsx')
    wb = openpyxl.Workbook()
    for r in [H] + daejeon:
        wb.active.append(r)
    save(wb, tmp)
    xl = open(tmp, 'rb').read()
    os.remove(tmp)
    seoul_csv = ('\r\n'.join(','.join(r) for r in [H] + seoul) + '\r\n').encode('cp949')
    busan_csv = ('\r\n'.join(','.join(r) for r in [H] + busan) + '\r\n').encode('utf-8')
    entries = [
        ('서울.csv'.encode('cp949'), seoul_csv, False),  # Korean Windows: CP949, no flag
        (unicodedata.normalize('NFD', '부산.csv').encode('utf-8'), busan_csv, True),  # macOS: NFD
        ('__MACOSX/._부산.csv'.encode('utf-8'), b'\x00\x05\x16\x07junk', True),
        ('.DS_Store'.encode(), b'\x00\x00\x00\x01Bud1', False),
        ('하위/대전.xlsx'.encode('utf-8'), xl, True),
        ('하위/설명.hwp'.encode('utf-8'), b'not a table', True),
    ]
    open(s.path('명단 묶음.zip'), 'wb').write(zip_bytes(entries))
    s.table('서울.csv', H, seoul)
    s.table('부산.csv', H, busan)
    s.table('대전.xlsx', H, daejeon)
    s.expect([['성명'], ['소속'], ['연락처']])


# ---------------------------------------------------------------- many (twenty files, the e2e set)
def many():
    s = Scenario('many', {'sheets': 'first', 'joins': [['연락처', '전화번호']]})
    H = ['주문번호', '주문일', '고객명', '연락처', '수량', '금액']
    items = ['김', '이', '박', '최', '정', '강', '조', '윤', '장', '임']
    for k in range(1, 21):
        name = f'지점{k:02d}'
        head = list(H)
        if k == 7:
            head[3] = '전화번호'
        rows = []
        for j in range(1, 3 + k % 3):
            rows.append([f'{k:02d}{j:04d}', f'2024-04-{(k + j) % 28 + 1:02d}', items[(k + j) % 10] + '고객',
                         f'010-{k:04d}-{j:04d}', str(j), str(1000 * k + j * 10)])
        if k == 18:
            rows.insert(1, [''] * 6)
        if k == 12:
            rows.append(['합계', '', '', '', str(sum(int(r[4]) for r in rows)), ''])
        order = list(range(6))
        if k == 15:
            order = [2, 0, 5, 1, 4, 3]
        hd = [head[i] for i in order]
        rw = [[r[i] for i in order] for r in rows]
        if k % 2:
            wb = openpyxl.Workbook()
            ws = wb.active
            ws.title = '주문'
            if k % 5 == 0 or k in (3, 9):
                ws.append([f'{name} 4월 주문'])
                ws.append([])
            for r in [hd] + rw:
                ws.append([None if v == '' else v for v in r])
            save(wb, s.path(f'{name}.xlsx'))
            s.table(f'{name}.xlsx', hd, rw)
        else:
            enc = ['utf-8', 'cp949'][k % 4 // 2]
            write_csv(s.path(f'{name}.csv'), [hd] + rw, enc, bom=(k % 8 == 0))
            s.table(f'{name}.csv', hd, rw)
    s.expect([['주문번호'], ['주문일'], ['고객명'], ['연락처', '전화번호'], ['수량'], ['금액']])


def main():
    if os.path.isdir(OUT):
        for name in os.listdir(OUT):
            p = os.path.join(OUT, name)
            if os.path.isdir(p) and os.path.exists(os.path.join(p, 'expect.tsv')):
                shutil.rmtree(p)
    os.makedirs(OUT, exist_ok=True)
    for f in (branches, months, same_sheet, dupes, encodings, archive, many):
        f()
    print(f'sheetmerge fixtures: {OUT}')


main()
