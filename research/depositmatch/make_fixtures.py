#!/usr/bin/env python3
"""Fixtures for depositmatch: one month of a class's 회비 deposits, rendered as the files
banks and people really hand over.

Every file is rendered from TRUTH below: the roster (PEOPLE) and the statement (TX), each
deposit with the verdict a careful person would give it. expected/*.tsv are written from
TRUTH directly, never from the rendered files, so the gate checks that every format and
layout reads back to the same deposits and the same pairing.

  statement.xlsx          openpyxl, layout A: title rows (one merged), date-time cells,
                          number cells, a 합계 row
  statement-biff.xls      statement.xlsx saved by LibreOffice as Excel 97-2003 (BIFF8)
  statement-html.xls      layout A as an HTML table in euc-kr named .xls (what many bank
                          sites export), amounts as "30,000"
  statement-2003.xls      layout A as Excel 2003 XML (SpreadsheetML), DateTime cells
  statement-cp949.csv     layout A as CP949 CSV, title lines, quoted "30,000" amounts
  statement-signed.csv    layout B, UTF-8 with BOM: 거래일자 + 거래시간, 구분, signed
                          거래금액, 내용, 메모
  statement-utf16.txt     layout C, UTF-16LE with BOM, tab separated: 거래일 (y/m/d), 시간,
                          기재내용, 찾으신금액, 맡기신금액
  roster.xlsx             title row, 번호, 이름, 반, 보호자, 회비, 비고, a 합계 row
  roster-cp949.csv        the same people as CP949 CSV, header first, a 합계 row
  roster-paste.txt        the same as text pasted from a spreadsheet (TSV, UTF-8)
  roster-names.txt        names only, one per line (no header; due from --amount)
  expected/deposits.tsv   deposit number, who, amount, verdict, to, suggest (person numbers)
  expected/people.tsv     person number, name, status, paid
  expected/decided.tsv    the same after taking every suggestion (statement.xlsx rows)

usage: make_fixtures.py [out dir]     (crates/depositmatch/tests/data)
LibreOffice (soffice) makes statement-biff.xls; without it that file is left as it is.
"""
import datetime, os, shutil, subprocess, sys, tempfile

import openpyxl

OUT = sys.argv[1] if len(sys.argv) > 1 else 'crates/depositmatch/tests/data'

# name, class, guardian (depositor name), due, remark
PEOPLE = [
    ('김철수', '3반', '', 50000, ''),
    ('이영희', '1반', '', 50000, ''),
    ('박민준', '2반', '박지영', 50000, ''),
    ('최서연', '2반', '최정희', 30000, '남매'),
    ('최서준', '1반', '최정희', 30000, '남매'),
    ('김민수', '3반', '', 50000, ''),
    ('김민수', '5반', '', 50000, ''),
    ('이하은', '1반', '', 40000, ''),
    ('남궁민서', '2반', '', 30000, ''),
    ('윤지호', '3반', '', 30000, ''),
    ('강도윤', '1반', '', 30000, ''),
    ('강서아', '2반', '', 30000, ''),
    ('조은별', '3반', '', 30000, ''),
    ('한유진', '1반', '', 30000, ''),
    ('오승민', '2반', '', 30000, ''),
    ('신예준', '3반', '', 50000, '분납 약속'),
    ('서지우', '1반', '', 25000, '형제 할인'),
    ('이수', '2반', '', 30000, ''),
    ('문하린', '1반', '', 30000, ''),
    ('문시우', '2반', '', 30000, ''),
    ('배서윤', '3반', '', 30000, ''),
    ('정민재', '1반', '', 30000, ''),
]

# (month, day, h, mi, s), 적요, who, memo, out, in, expected
# expected for a deposit: (verdict, to, suggest, decided to) with person numbers (0-based)
TX = [
    ((3, 2, 9, 12, 33), '타행이체', '김철수', '', 0, 30000, ('sure', [0], [], None)),
    ((3, 2, 11, 40, 2), '체크카드', '편의점 역삼점', '', 3500, 0, None),
    ((3, 3, 10, 5, 41), '타행이체', '이영희3월', '', 0, 50000, ('sure', [1], [], None)),
    ((3, 3, 13, 22, 10), '타행이체', '박지영', '', 0, 50000, ('sure', [2], [], None)),  # guardian
    ((3, 4, 8, 30, 0), '인터넷뱅킹', '최정희', '', 0, 60000, ('sure', [3, 4], [], None)),  # siblings
    ((3, 4, 15, 0, 12), '타행이체', '김민수3반', '', 0, 50000, ('sure', [5], [], None)),  # told apart
    ((3, 5, 9, 45, 30), '모바일', '김민수', '', 0, 50000, ('check', [], [6], [6])),  # same name
    ((3, 5, 18, 20, 5), '타행이체', '하은맘', '', 0, 40000, ('check', [], [7], [7])),  # given name
    ((3, 6, 10, 10, 10), '타행이체', '남궁민', '', 0, 30000, ('check', [], [8], [8])),  # cut name
    ((3, 6, 12, 0, 0), '자동이체', '관리비', '', 150000, 0, None),
    ((3, 7, 9, 0, 45), '타행이체', '윤지후', '', 0, 30000, ('check', [], [9], [9])),  # one jamo off
    ((3, 7, 20, 15, 0), '모바일', '강도윤외1', '', 0, 60000, ('check', [], [10, 11], [10, 11])),  # 외N
    ((3, 9, 10, 30, 0), '타행이체', '조은별', '3개월분', 0, 90000, ('sure', [12], [], None)),  # 3 months
    ((3, 9, 14, 0, 0), '타행이체', '한유진', '', 0, 45000, ('check', [], [13], [13])),  # odd amount
    ((3, 10, 11, 11, 11), '타행이체', '신예준', '', 0, 20000, ('sure', [15], [], None)),  # part
    ((3, 10, 16, 45, 0), 'ATM', '현금입금', '', 0, 25000, ('check', [], [16], [16])),  # amount only
    ((3, 11, 9, 20, 0), '타행이체', '이수진', '', 0, 30000, ('check', [], [17], [])),  # 이수 + 진?
    ((3, 11, 19, 0, 0), '타행이체', '문하린문시우', '', 0, 60000, ('sure', [18, 19], [], None)),
    ((3, 12, 10, 0, 0), '타행이체', '박도현', '배서윤 회비', 0, 30000, ('sure', [20], [], None)),  # memo
    ((3, 12, 13, 30, 0), '타행이체', '홍길동', '', 0, 30000, ('none', [], [], None)),
    ((3, 13, 9, 0, 0), '타행이체', '김철수', '', 0, 20000, ('sure', [0], [], None)),  # second part
    ((3, 14, 0, 0, 0), '이자', '결산이자', '', 0, 12, ('none', [], [], None)),
    ((3, 15, 13, 0, 0), '체크카드', '생활용품점', '', 12000, 0, None),
]

TITLE = ['거래내역 조회', '계좌번호: 123-456-789012 (보통예금)', '조회기간: 2026.03.01 ~ 2026.03.31']
HEAD_A = ['거래일시', '적요', '보낸분/받는분', '송금메모', '출금액(원)', '입금액(원)', '잔액(원)', '거래점']
HEAD_B = ['거래일자', '거래시간', '구분', '거래금액', '거래후잔액', '내용', '메모']
HEAD_C = ['거래일', '시간', '적요', '기재내용', '찾으신금액', '맡기신금액', '거래후잔액', '메모']
START = 1_250_000


def rows():
    """Each transaction with its date-time and the balance after it."""
    bal = START
    for t in TX:
        (m, d, h, mi, s), kind, who, memo, out, inc, exp = t
        bal += inc - out
        yield datetime.datetime(2026, m, d, h, mi, s), kind, who, memo, out, inc, bal, exp


def comma(n):
    return f'{n:,}'


def path(name):
    return os.path.join(OUT, name)


def statement_xlsx():
    wb = openpyxl.Workbook()
    ws = wb.active
    ws.title = '거래내역'
    for t in TITLE:
        ws.append([t])
    ws.merge_cells('A1:H1')
    ws.append([])
    ws.append(HEAD_A)
    total_in = total_out = 0
    for dt, kind, who, memo, out, inc, bal, _ in rows():
        ws.append([dt, kind, who, memo, out, inc, bal, '역삼동'])
        ws.cell(ws.max_row, 1).number_format = 'yyyy-mm-dd hh:mm:ss'
        for c in (5, 6, 7):
            ws.cell(ws.max_row, c).number_format = '#,##0'
        total_in += inc
        total_out += out
    ws.append(['합계', '', '', '', total_out, total_in, '', ''])
    wb.properties.creator = 'depositmatch fixtures'
    wb.properties.created = wb.properties.modified = datetime.datetime(2026, 12, 18)
    wb.save(path('statement.xlsx'))


def statement_biff():
    soffice = shutil.which('soffice') or shutil.which('libreoffice')
    if not soffice:
        print('soffice not found: statement-biff.xls left as it is')
        return
    with tempfile.TemporaryDirectory() as tmp:
        subprocess.run([soffice, '--headless', '-env:UserInstallation=file:///tmp/lo-depositmatch',
                        '--convert-to', 'xls', '--outdir', tmp, path('statement.xlsx')],
                       check=True, capture_output=True)
        shutil.copyfile(os.path.join(tmp, 'statement.xls'), path('statement-biff.xls'))


def esc(s):
    return s.replace('&', '&amp;').replace('<', '&lt;').replace('>', '&gt;')


def statement_html():
    o = ['<html><head><meta http-equiv="Content-Type" content="text/html; charset=euc-kr">',
         '<title>거래내역</title></head><body>', '<table border="1">']
    for t in TITLE + ['']:
        o.append(f'<tr><td colspan="8">{esc(t)}</td></tr>')
    o.append('<tr>' + ''.join(f'<th>{h}</th>' for h in HEAD_A) + '</tr>')
    total_in = total_out = 0
    for dt, kind, who, memo, out, inc, bal, _ in rows():
        cells = [dt.strftime('%Y.%m.%d %H:%M:%S'), kind, who, memo, comma(out), comma(inc), comma(bal), '역삼동']
        o.append('<tr>' + ''.join(f'<td style="mso-number-format:\'\\@\'">{esc(c)}</td>' for c in cells) + '</tr>')
        total_in += inc
        total_out += out
    o.append(f'<tr><td>합계</td><td></td><td></td><td></td><td>{comma(total_out)}</td><td>{comma(total_in)}</td><td></td><td></td></tr>')
    o.append('</table></body></html>')
    open(path('statement-html.xls'), 'wb').write('\r\n'.join(o).encode('cp949'))


def statement_2003():
    def cell(v, style=None, kind='String', across=None):
        a = f' ss:StyleID="{style}"' if style else ''
        a += f' ss:MergeAcross="{across}"' if across else ''
        return f'<Cell{a}><Data ss:Type="{kind}">{esc(str(v))}</Data></Cell>'
    o = ['<?xml version="1.0" encoding="UTF-8"?>', '<?mso-application progid="Excel.Sheet"?>',
         '<Workbook xmlns="urn:schemas-microsoft-com:office:spreadsheet" '
         'xmlns:ss="urn:schemas-microsoft-com:office:spreadsheet">',
         '<Styles><Style ss:ID="d"><NumberFormat ss:Format="yyyy\\-mm\\-dd\\ hh:mm:ss"/></Style>'
         '<Style ss:ID="n"><NumberFormat ss:Format="#,##0"/></Style></Styles>',
         '<Worksheet ss:Name="거래내역"><Table>']
    o.append('<Row>' + cell(TITLE[0], across=7) + '</Row>')
    for t in TITLE[1:]:
        o.append('<Row>' + cell(t) + '</Row>')
    o.append('<Row ss:Index="5">' + ''.join(cell(h) for h in HEAD_A) + '</Row>')
    for dt, kind, who, memo, out, inc, bal, _ in rows():
        o.append('<Row>' + cell(dt.strftime('%Y-%m-%dT%H:%M:%S.000'), 'd', 'DateTime') + cell(kind) + cell(who)
                 + (cell(memo) if memo else '<Cell/>') + cell(out, 'n', 'Number') + cell(inc, 'n', 'Number')
                 + cell(bal, 'n', 'Number') + cell('역삼동') + '</Row>')
    o.append('</Table></Worksheet></Workbook>')
    open(path('statement-2003.xls'), 'w', encoding='utf-8', newline='\n').write('\n'.join(o) + '\n')


def csv_line(cells):
    out = []
    for c in cells:
        c = str(c)
        out.append('"' + c.replace('"', '""') + '"' if any(x in c for x in ',"\n') else c)
    return ','.join(out)


def statement_cp949():
    o = [TITLE[0], TITLE[2], '', csv_line(HEAD_A)]
    for dt, kind, who, memo, out, inc, bal, _ in rows():
        o.append(csv_line([dt.strftime('%Y.%m.%d %H:%M:%S'), kind, who, memo, comma(out), comma(inc), comma(bal), '역삼동']))
    open(path('statement-cp949.csv'), 'wb').write(('\r\n'.join(o) + '\r\n').encode('cp949'))


def statement_signed():
    o = [csv_line(HEAD_B)]
    for dt, kind, who, memo, out, inc, bal, _ in rows():
        o.append(csv_line([dt.strftime('%Y-%m-%d'), dt.strftime('%H:%M:%S'), '입금' if inc else '출금',
                           inc if inc else -out, bal, who, memo]))
    open(path('statement-signed.csv'), 'wb').write(b'\xef\xbb\xbf' + ('\n'.join(o) + '\n').encode('utf-8'))


def statement_utf16():
    o = ['\t'.join(HEAD_C)]
    for dt, kind, who, memo, out, inc, bal, _ in rows():
        o.append('\t'.join([dt.strftime('%Y/%m/%d'), dt.strftime('%H:%M'), kind, who, str(out), str(inc), str(bal), memo]))
    open(path('statement-utf16.txt'), 'wb').write(b'\xff\xfe' + ('\r\n'.join(o) + '\r\n').encode('utf-16-le'))


def roster_xlsx():
    wb = openpyxl.Workbook()
    ws = wb.active
    ws.title = '3월 회비'
    ws.append(['2026년 3월 회비 명단'])
    ws.merge_cells('A1:F1')
    ws.append([])
    ws.append(['번호', '이름', '반', '보호자', '회비', '비고'])
    for i, (name, cls, guard, due, note) in enumerate(PEOPLE, 1):
        ws.append([i, name, cls, guard or None, due, note or None])
    last = ws.max_row
    ws.append([None, '합계', None, None, f'=SUM(E4:E{last})', None])
    wb.properties.creator = 'depositmatch fixtures'
    wb.properties.created = wb.properties.modified = datetime.datetime(2026, 12, 18)
    wb.save(path('roster.xlsx'))


def roster_text():
    o = [csv_line(['번호', '이름', '반', '보호자', '회비', '비고'])]
    for i, (name, cls, guard, due, note) in enumerate(PEOPLE, 1):
        o.append(csv_line([i, name, cls, guard, comma(due), note]))
    o.append(csv_line(['', '합계', '', '', comma(sum(p[3] for p in PEOPLE)), '']))
    open(path('roster-cp949.csv'), 'wb').write(('\r\n'.join(o) + '\r\n').encode('cp949'))
    o = ['\t'.join(['이름', '반', '보호자', '회비'])]
    for name, cls, guard, due, note in PEOPLE:
        o.append('\t'.join([name, cls, guard, str(due)]))
    open(path('roster-paste.txt'), 'w', encoding='utf-8', newline='\n').write('\n'.join(o) + '\n')
    names = []
    for name, *_ in PEOPLE:
        if name not in names:
            names.append(name)
    open(path('roster-names.txt'), 'w', encoding='utf-8', newline='\n').write('\n'.join(names) + '\n')


def expected():
    os.makedirs(path('expected'), exist_ok=True)
    nums = lambda v: '+'.join(str(x) for x in v)
    dep = ['#\twho\tamount\tverdict\tto\tsuggest']
    paid = [0] * len(PEOPLE)
    decided = [0] * len(PEOPLE)
    k = 0
    for _, _, who, _, _, inc, _, exp in rows():
        if exp is None:
            continue
        verdict, to, suggest, choice = exp
        dep.append(f'{k}\t{who}\t{inc}\t{verdict}\t{nums(to)}\t{nums(suggest)}')
        for target, people in ((paid, to), (decided, to if choice is None else choice)):
            left = inc
            for j, p in enumerate(people):
                share = left if j == len(people) - 1 else min(PEOPLE[p][3], left)
                target[p] += share
                left -= share
        k += 1
    open(path('expected/deposits.tsv'), 'w', encoding='utf-8', newline='\n').write('\n'.join(dep) + '\n')

    def status(p, got):
        due = PEOPLE[p][3]
        return 'unpaid' if got == 0 else 'paid' if got == due else 'short' if got < due else 'over'
    for name, got in (('people', paid), ('decided', decided)):
        o = ['#\tname\tstatus\tpaid']
        for p, (pname, cls, *_rest) in enumerate(PEOPLE):
            o.append(f'{p}\t{pname}\t{status(p, got[p])}\t{got[p]}')
        open(path(f'expected/{name}.tsv'), 'w', encoding='utf-8', newline='\n').write('\n'.join(o) + '\n')


def main():
    os.makedirs(OUT, exist_ok=True)
    statement_xlsx()
    statement_biff()
    statement_html()
    statement_2003()
    statement_cp949()
    statement_signed()
    statement_utf16()
    roster_xlsx()
    roster_text()
    expected()
    print('fixtures written to', OUT)


main()
