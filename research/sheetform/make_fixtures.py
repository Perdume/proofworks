#!/usr/bin/env python3
"""Fixtures for sheetform: three order-sheet shapes x two target forms.

Every fixture is rendered from one list of true orders (TRUTH below). Each shape renders
the orders the messy way a real export does (titles above the header, merged cells, a lost
leading zero, CP949, phone numbers as numbers, dates as 1904 serials, duplicate rows,
several products in one cell, a cancelled order). The expected outputs are computed from
TRUTH directly, never from the rendered files, so the gate checks that the recipes undo
each shape's mess and arrive at the same table.

  sources/a-mall.xlsx        openpyxl: one row per product line, status column with a
                             cancelled order, phone as text, postal code a number with
                             format 00000, order time a datetime cell
  sources/a-mall-next.xlsx   the next day's export in the same shape (the app's e2e test
                             drops it with the saved recipe)
  sources/b-legacy.csv       CP949 CSV from an older admin page: a title line above the
                             header, phone numbers in every spelling (+82, digits only),
                             postal codes that lost their leading zero, address already
                             joined, "1개" quantities, single-quantity lines of one order
                             in one cell ("A / B"), an emoji the encoding cannot hold
  sources/c-merged.xlsx      hand-written SpreadsheetML: a hidden first sheet, a merged
                             title row, recipient cells merged down an order's lines, rich
                             text with phonetic runs, inline strings, 010 numbers stored as
                             numbers (1012345678), 1904 date system, rows and cells
                             without r attributes, an export glitch duplicating a line
  forms/invoice-form.xlsx    courier invoice upload form (sheet 송장업로드 + a notes sheet)
  forms/upload-form.csv      a market upload form, header only, UTF-8 with BOM
  recipes/<shape>-<form>.json    the recipe a person would build for that pair
  expected/<shape>-<form>.tsv    the output table
  expected/<shape>-<form>.warnings.tsv   kind, row, col, value

usage: make_fixtures.py <out dir>     (crates/sheetform/tests/data)
"""
import datetime, io, json, os, sys, zipfile

import openpyxl
from openpyxl.styles import Font

OUT = sys.argv[1] if len(sys.argv) > 1 else 'crates/sheetform/tests/data'

# order_no, (y,m,d,h,mi), recipient, phone, zip, addr1, addr2, memo, status, lines[(product, option, qty)]
TRUTH = [
    ('20261209-0001', (2026, 12, 9, 9, 15), '김민준', '010-1234-5678', '06236', '서울특별시 강남구 테헤란로 152', '강남파이낸스센터 21층',
     '부재 시 경비실에 맡겨 주세요', '결제완료', [('유기농 사과 2kg', '', 1)]),
    ('20261209-0002', (2026, 12, 9, 10, 2), '이서연', '010-9876-5432', '48058', '부산광역시 해운대구 센텀중앙로 97', 'A동 1203호',
     '', '결제완료', [('제주 감귤 5kg', '중과', 2), ('한라봉 3kg', '', 1)]),
    ('20261209-0003', (2026, 12, 9, 11, 40), '박지호', '02-312-4567', '03187', '서울특별시 종로구 세종대로 175', '',
     '문 앞에 놓아주세요 🙏', '결제완료', [('햇밤 1kg', '', 1)]),
    ('20261209-0004', (2026, 12, 9, 13, 5), '최하은', '031-123-4567', '16455', '경기도 수원시 팔달구 효원로 241', '3층',
     '배송 전 연락 바랍니다', '취소', [('고구마 3kg', '', 1)]),
    ('20261209-0005', (2026, 12, 9, 14, 30), '정우진', '0504-1234-5678', '61945', '광주광역시 서구 내방로 111', '201호',
     '', '결제완료', [('배 7.5kg', '선물용', 1), ('사과즙 30포', '', 3)]),
    ('20261209-0006', (2026, 12, 9, 15, 45), '강예린', '010-123-456', '35242', '대전광역시 서구 둔산로 100', '',
     '', '결제완료', [('곶감 1박스', '', 1)]),
    ('20261209-0007', (2026, 12, 9, 16, 20), '윤도현', '', '01411', '서울특별시 도봉구 마들로 656', '101동 202호',
     '경비실', '결제완료', [('쌀 10kg', '', 1)]),
    ('20261209-0008', (2026, 12, 9, 17, 0), ' 한지민 ', '010-5555-0001', '63122', '제주특별자치도 제주시 문연로 6', '',
     '', '결제완료', [('땅콩 500g', '', 1), ('호두 500g', '', 1)]),
]

# the next day's export in shape a (the e2e test drops it with the saved recipe)
TRUTH_NEXT = [
    ('20261210-0001', (2026, 12, 10, 8, 50), '오세훈', '010-2222-3333', '04524', '서울특별시 중구 세종대로 110', '본관 1층',
     '', '결제완료', [('유기농 사과 2kg', '', 2)]),
    ('20261210-0002', (2026, 12, 10, 9, 30), '서지우', '010-4444-5555', '07236', '서울특별시 영등포구 의사당대로 1', '',
     '오후 배송 부탁드려요', '취소', [('햇밤 1kg', '', 1)]),
    ('20261210-0003', (2026, 12, 10, 11, 5), '문가영', '011-234-5678', '22382', '인천광역시 중구 신포로 27', '2층',
     '', '결제완료', [('제주 감귤 5kg', '대과', 1), ('곶감 1박스', '', 2)]),
]

PHONE_B = {  # how the legacy admin page spells each phone
    '010-1234-5678': '01012345678',
    '010-9876-5432': '+82 10-9876-5432',
    '02-312-4567': '02-312-4567',
    '031-123-4567': '031.123.4567',
    '0504-1234-5678': '0504-1234-5678',
    '010-123-456': '010-123-456',
    '': '',
    '010-5555-0001': '010 5555 0001',
}


def digits(p):
    return ''.join(c for c in p if c.isdigit())


def valid_phone(p):
    return p not in ('010-123-456', '')


def live():
    return [o for o in TRUTH if o[8] != '취소']


def cp949_safe(s):
    return s.encode('cp949', errors='replace').decode('cp949')


def addr(o):
    return ' '.join(x for x in (o[5].strip(), o[6].strip()) if x)


# ---------------- expected outputs ----------------

INVOICE = ['받는분성명', '받는분전화번호', '받는분우편번호', '받는분주소(전체)', '품목명', '내품수량', '배송메세지', '운임구분', '주문번호']
UPLOAD = ['주문일자', '수취인', '휴대폰', '우편번호', '주소', '상품', '수량', '배송요청사항']


def expected(shape, form):
    rows, warns = [], []
    for o in live():
        memo = cp949_safe(o[7]) if shape == 'b' else o[7]
        for (prod, opt, qty) in o[9]:
            r = len(rows)
            if form == 'invoice':
                phone = o[3] if valid_phone(o[3]) else (PHONE_B[o[3]] if shape == 'b' else o[3])
                row = [o[2].strip(), phone, o[4], addr(o), ' / '.join(x for x in (prod, opt) if x), str(qty), memo, '선불', o[0]]
                if o[3] and not valid_phone(o[3]):
                    warns.append(('phone', r, 1, row[1]))
                if not o[3]:
                    warns.append(('required', r, 1, ''))
            else:
                phone = digits(o[3]) if valid_phone(o[3]) else (PHONE_B[o[3]] if shape == 'b' else o[3])
                y, m, d = o[1][:3]
                row = ['%04d%02d%02d' % (y, m, d), o[2].strip(), phone, o[4], addr(o), prod, str(qty), memo or '-']
                if o[3] and not valid_phone(o[3]):
                    warns.append(('phone', r, 2, row[2]))
                if not o[3]:
                    warns.append(('required', r, 2, ''))
                if any(not can_cp949(ch) for ch in row[7]):
                    warns.append(('cp949', r, 7, row[7]))
            rows.append(row)
    warns.sort(key=lambda w: (w[1], w[2]))
    return (INVOICE if form == 'invoice' else UPLOAD), rows, warns


def can_cp949(ch):
    try:
        ch.encode('cp949')
        return True
    except UnicodeEncodeError:
        return False


# ---------------- recipes ----------------

def col(c):
    return {'op': 'col', 'col': c}


def plan(title, sheet, fmt, csv, required, columns, rows=(), source_sheet=None, header_row=None):
    return {
        'sheetform': 1, 'title': title,
        'source': {'sheet': source_sheet, 'header_row': header_row},
        'target': {'sheet': sheet, 'format': fmt, 'csv': csv, 'required': required},
        'map': {'version': 1, 'columns': [{'name': n, 'steps': s} for n, s in columns], 'rows': list(rows)},
    }


SRC = {  # shape -> source column names
    'a': dict(no='주문번호', date='주문일시', name='수령인', phone='수령인연락처1', zip='우편번호', addr='배송지', addr2='상세주소',
              prod='상품명', opt='옵션정보', qty='수량', memo='배송메세지'),
    'b': dict(no='주문번호', date='주문일자', name='받는분', phone='받는분 핸드폰', zip='우편번호', addr='주소', addr2=None,
              prod='상품명', opt='옵션', qty='수량', memo='배송메모'),
    'c': dict(no='주문번호', date='주문일', name='받는 사람', phone='연락처', zip='우편', addr='주소', addr2='상세',
              prod='상품', opt='옵션', qty='수량', memo='요청사항'),
}

ROWS = {
    'a': [{'op': 'filter', 'col': '주문상태', 'test': 'ne', 'value': '취소'}],
    'b': [{'op': 'explode', 'col': '상품명', 'sep': '/'}],
    'c': [{'op': 'dedupe', 'cols': ['주문번호', '상품']}],
}


def recipe(shape, form):
    s = SRC[shape]
    address = [{'op': 'join', 'cols': [s['addr'], s['addr2']], 'sep': ' '}] if s['addr2'] else [col(s['addr']), {'op': 'trim'}]
    qty = [col(s['qty'])] + ([{'op': 'replace', 'find': '개', 'with': ''}] if shape == 'b' else []) + [{'op': 'number'}]
    if form == 'invoice':
        cols = [
            ('받는분성명', [col(s['name']), {'op': 'trim'}]),
            ('받는분전화번호', [col(s['phone']), {'op': 'phone', 'style': 'hyphen'}]),
            ('받는분우편번호', [col(s['zip']), {'op': 'zip5'}]),
            ('받는분주소(전체)', address),
            ('품목명', [{'op': 'join', 'cols': [s['prod'], s['opt']], 'sep': ' / '}]),
            ('내품수량', qty),
            ('배송메세지', [col(s['memo'])]),
            ('운임구분', [{'op': 'const', 'value': '선불'}]),
            ('주문번호', [col(s['no'])]),
        ]
        return plan(f'{shape} 주문서 → 택배 송장', '송장업로드', 'xlsx', 'utf-8-bom', ['받는분성명', '받는분전화번호', '받는분주소(전체)'],
                    cols, ROWS[shape], source_sheet='주문내역' if shape == 'c' else None)
    cols = [
        ('주문일자', [col(s['date']), {'op': 'date', 'from': [], 'to': 'YYYYMMDD'}]),
        ('수취인', [col(s['name']), {'op': 'trim'}]),
        ('휴대폰', [col(s['phone']), {'op': 'phone', 'style': 'digits'}]),
        ('우편번호', [col(s['zip']), {'op': 'zip5'}]),
        ('주소', address),
        ('상품', [col(s['prod']), {'op': 'trim'}]),
        ('수량', qty),
        ('배송요청사항', [col(s['memo']), {'op': 'if_empty', 'value': '-'}]),
    ]
    return plan(f'{shape} 주문서 → 마켓 업로드', 'Sheet1', 'csv', 'cp949', ['수취인', '휴대폰', '주소'], cols, ROWS[shape],
                header_row=2 if shape == 'b' else None)


# ---------------- sources ----------------

def shape_a(path, orders=None):
    orders = TRUTH if orders is None else orders
    wb = openpyxl.Workbook()
    ws = wb.active
    ws.title = '주문목록'
    head = ['주문번호', '주문일시', '주문상태', '수령인', '수령인연락처1', '우편번호', '배송지', '상세주소', '상품명', '옵션정보', '수량', '배송메세지', '결제금액']
    ws.append(head)
    for c in ws[1]:
        c.font = Font(bold=True)
    price = 12000
    for o in orders:
        for (prod, opt, qty) in o[9]:
            ws.append([o[0], datetime.datetime(*o[1]), o[8], o[2], o[3] or None, int(o[4]), o[5], o[6] or None, prod, opt or None, qty,
                       o[7] or None, price * qty])
            r = ws.max_row
            ws.cell(r, 2).number_format = 'yyyy-mm-dd hh:mm'
            ws.cell(r, 6).number_format = '00000'
            ws.cell(r, 13).number_format = '#,##0"원"'
            price += 1500
    wb.save(path)


def shape_b(path):
    lines = ['주문 목록 (조회일 2026-12-09),,,,,,,,', '주문일자,주문번호,받는분,받는분 핸드폰,우편번호,주소,상품명,옵션,수량,배송메모']

    def q(v):
        return '"' + v.replace('"', '""') + '"' if any(c in v for c in ',"\r\n') else v
    for o in live():
        date = '%04d.%02d.%02d' % o[1][:3]
        zipc = o[4].lstrip('0') if o[4].startswith('0') else o[4]
        base = [date, o[0], o[2], PHONE_B[o[3]], zipc, addr(o)]
        groups = [o[9]] if len(o[9]) > 1 and all(q_ == 1 and not opt for (_, opt, q_) in o[9]) else [[l] for l in o[9]]
        for g in groups:
            prod = ' / '.join(p for (p, _, _) in g)
            opt = g[0][1] if len(g) == 1 else ''
            lines.append(','.join(q(v) for v in base + [prod, opt, f'{g[0][2]}개', cp949_safe(o[7])]))
    data = ('\r\n'.join(lines) + '\r\n').encode('cp949')
    open(path, 'wb').write(data)


def esc(s):
    return s.replace('&', '&amp;').replace('<', '&lt;').replace('>', '&gt;')


def colname(i):
    s = ''
    i += 1
    while i:
        i, r = divmod(i - 1, 26)
        s = chr(65 + r) + s
    return s


def shape_c(path):
    """Hand-written SpreadsheetML with the quirks listed in the module doc."""
    shared = []

    def ss(xml_si):
        shared.append(xml_si)
        return len(shared) - 1

    def plain(s):
        sp = ' xml:space="preserve"' if s != s.strip() else ''
        return ss(f'<si><t{sp}>{esc(s)}</t></si>')

    head = ['주문번호', '주문일', '받는 사람', '연락처', '우편', '주소', '상세', '상품', '옵션', '수량', '요청사항']
    epoch = datetime.datetime(1904, 1, 1)
    rows = []  # list of (r or None, [cell xml])
    merges = ['A1:K1']
    rows.append((1, [f'<c r="A1" t="s" s="1"><v>{plain("12월 9일 주문 내역 (보관용)")}</v></c>']))
    rows.append((2, [f'<c r="{colname(i)}2" t="s" s="1"><v>{plain(h)}</v></c>' for i, h in enumerate(head)]))
    r = 3
    for oi, o in enumerate(live()):
        first = r
        lines = list(o[9])
        if oi == 0:
            lines = lines + lines  # export glitch: the first line twice
        for li, (prod, opt, qty) in enumerate(lines):
            cells = []
            top = li == 0
            dt = datetime.datetime(*o[1])
            serial = (dt - epoch).total_seconds() / 86400
            if top:
                cells.append(f'<c r="A{r}" t="s"><v>{plain(o[0])}</v></c>')
                cells.append(f'<c r="B{r}" s="2"><v>{serial!r}</v></c>')
                name = o[2]
                if name.strip() == '김민준':
                    idx = ss('<si><r><t>김</t></r><r><rPr><b/></rPr><t>민준</t></r><rPh sb="0" eb="1"><t>キム</t></rPh><phoneticPr fontId="1"/></si>')
                else:
                    idx = plain(name)
                cells.append(f'<c r="C{r}" t="s"><v>{idx}</v></c>')
                p = o[3]
                if p.startswith('010-') and len(digits(p)) == 11:
                    cells.append(f'<c r="D{r}"><v>{int(digits(p))}</v></c>')  # 1012345678: the zero is lost
                elif p:
                    cells.append(f'<c r="D{r}" t="inlineStr"><is><t>{esc(p)}</t></is></c>')
                cells.append(f'<c r="E{r}"><v>{int(o[4])}</v></c>')
                cells.append(f'<c r="F{r}" t="s"><v>{plain(o[5])}</v></c>')
                if o[6]:
                    cells.append(f'<c r="G{r}" t="s"><v>{plain(o[6])}</v></c>')
            else:
                # the order number repeats on every line (the key); dates and recipient are merged
                cells.append(f'<c r="A{r}" t="s"><v>{plain(o[0])}</v></c>')
            cells.append(f'<c r="H{r}" t="s"><v>{plain(prod)}</v></c>')
            if opt:
                # I and J without r: each follows the cell before it
                cells.append(f'<c t="inlineStr"><is><r><t>{esc(opt)}</t></r></is></c>')
                cells.append(f'<c><v>{qty}</v></c>')
            else:
                cells.append(f'<c r="J{r}"><v>{qty}</v></c>')
            if top and o[7]:
                cells.append(f'<c r="K{r}" t="inlineStr"><is><t>{esc(o[7])}</t></is></c>')
            rows.append((r if (r % 2) else None, cells))  # every other row without r
            r += 1
        if r - 1 > first:
            for c in 'BCDEFGK':
                merges.append(f'{c}{first}:{c}{r - 1}')
    sheet = ['<?xml version="1.0" encoding="UTF-8" standalone="yes"?>\n',
             '<x:worksheet xmlns:x="http://schemas.openxmlformats.org/spreadsheetml/2006/main" '
             'xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><x:sheetData>']
    for rn, cells in rows:
        attr = f' r="{rn}"' if rn else ''
        body = ''.join(cells).replace('<c ', '<x:c ').replace('<c>', '<x:c>').replace('</c>', '</x:c>').replace('<v>', '<x:v>').replace('</v>', '</x:v>')
        body = body.replace('<is>', '<x:is>').replace('</is>', '</x:is>').replace('<t>', '<x:t>').replace('</t>', '</x:t>')
        body = body.replace('<r>', '<x:r>').replace('</r>', '</x:r>')
        sheet.append(f'<x:row{attr}>{body}</x:row>')
    sheet.append('</x:sheetData><x:mergeCells count="%d">' % len(merges))
    sheet += [f'<x:mergeCell ref="{m}"/>' for m in merges]
    sheet.append('</x:mergeCells></x:worksheet>')
    hidden = ('<?xml version="1.0" encoding="UTF-8"?><worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">'
              f'<sheetData><row r="1"><c r="A1" t="s"><v>{plain("택배사 코드")}</v></c><c r="B1"><v>4</v></c></row></sheetData></worksheet>')
    sst = ('<?xml version="1.0" encoding="UTF-8" standalone="yes"?>\n<sst xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" '
           f'count="{len(shared)}" uniqueCount="{len(shared)}">' + ''.join(shared) + '</sst>')
    styles = ('<?xml version="1.0" encoding="UTF-8" standalone="yes"?>\n<styleSheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">'
              '<numFmts count="1"><numFmt numFmtId="164" formatCode="yyyy\\-mm\\-dd"/></numFmts>'
              '<fonts count="2"><font><sz val="11"/><name val="Apple SD Gothic Neo"/></font><font><b/><sz val="11"/><name val="Apple SD Gothic Neo"/></font></fonts>'
              '<fills count="2"><fill><patternFill patternType="none"/></fill><fill><patternFill patternType="gray125"/></fill></fills>'
              '<borders count="1"><border/></borders><cellStyleXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/></cellStyleXfs>'
              '<cellXfs count="3"><xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0"/><xf numFmtId="0" fontId="1" fillId="0" borderId="0" xfId="0"/>'
              '<xf numFmtId="164" fontId="0" fillId="0" borderId="0" xfId="0" applyNumberFormat="1"/></cellXfs></styleSheet>')
    workbook = ('<?xml version="1.0" encoding="UTF-8" standalone="yes"?>\n<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" '
                'xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><workbookPr date1904="1"/>'
                '<sheets><sheet name="코드표" sheetId="2" state="hidden" r:id="rId2"/><sheet name="주문내역" sheetId="1" r:id="rId1"/></sheets></workbook>')
    wbrels = ('<?xml version="1.0" encoding="UTF-8" standalone="yes"?>\n<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">'
              '<Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="/xl/worksheets/orders.xml"/>'
              '<Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/codes.xml"/>'
              '<Relationship Id="rId3" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/>'
              '<Relationship Id="rId4" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/sharedStrings" Target="sharedStrings.xml"/></Relationships>')
    rels = ('<?xml version="1.0" encoding="UTF-8" standalone="yes"?>\n<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">'
            '<Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/></Relationships>')
    ct = ('<?xml version="1.0" encoding="UTF-8" standalone="yes"?>\n<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">'
          '<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/>'
          '<Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/>'
          '<Override PartName="/xl/worksheets/orders.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/>'
          '<Override PartName="/xl/worksheets/codes.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/>'
          '<Override PartName="/xl/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml"/>'
          '<Override PartName="/xl/sharedStrings.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sharedStrings+xml"/></Types>')
    with zipfile.ZipFile(path, 'w', zipfile.ZIP_DEFLATED) as z:
        for name, data in [('[Content_Types].xml', ct), ('_rels/.rels', rels), ('xl/workbook.xml', workbook), ('xl/_rels/workbook.xml.rels', wbrels),
                           ('xl/worksheets/orders.xml', ''.join(sheet)), ('xl/worksheets/codes.xml', hidden), ('xl/styles.xml', styles),
                           ('xl/sharedStrings.xml', sst)]:
            info = zipfile.ZipInfo(name, (1980, 1, 1, 0, 0, 0))
            info.compress_type = zipfile.ZIP_DEFLATED
            z.writestr(info, data)


def forms(dirp):
    wb = openpyxl.Workbook()
    ws = wb.active
    ws.title = '송장업로드'
    ws.append(INVOICE)
    for c in ws[1]:
        c.font = Font(bold=True)
    notes = wb.create_sheet('작성요령')
    notes.append(['받는분전화번호는 010-0000-0000 꼴로 적어 주세요.'])
    wb.save(os.path.join(dirp, 'invoice-form.xlsx'))
    open(os.path.join(dirp, 'upload-form.csv'), 'wb').write(('﻿' + ','.join(UPLOAD) + '\r\n').encode('utf-8'))


def main():
    for d in ('sources', 'forms', 'recipes', 'expected'):
        os.makedirs(os.path.join(OUT, d), exist_ok=True)
    shape_a(os.path.join(OUT, 'sources', 'a-mall.xlsx'))
    shape_a(os.path.join(OUT, 'sources', 'a-mall-next.xlsx'), TRUTH_NEXT)
    shape_b(os.path.join(OUT, 'sources', 'b-legacy.csv'))
    shape_c(os.path.join(OUT, 'sources', 'c-merged.xlsx'))
    forms(os.path.join(OUT, 'forms'))
    n = 0
    for shape in 'abc':
        for form in ('invoice', 'upload'):
            name = f'{shape}-{form}'
            text = json.dumps(recipe(shape, form), ensure_ascii=False, separators=(',', ':'))
            open(os.path.join(OUT, 'recipes', name + '.json'), 'w', encoding='utf-8').write(text + '\n')
            head, rows, warns = expected(shape, form)
            with open(os.path.join(OUT, 'expected', name + '.tsv'), 'w', encoding='utf-8') as f:
                for r in [head] + rows:
                    assert not any('\t' in v or '\n' in v for v in r)
                    f.write('\t'.join(r) + '\n')
            with open(os.path.join(OUT, 'expected', name + '.warnings.tsv'), 'w', encoding='utf-8') as f:
                for w in warns:
                    f.write('%s\t%d\t%d\t%s\n' % w)
            n += 1
    print(f'sheetform fixtures: 3 sources, 2 forms, {n} recipes and expected tables in {OUT}')


main()
