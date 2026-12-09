"""Roster files the fairdraw tests read, written the way organizers' files are written.

    python3 -I research/fairdraw/make_fixtures.py     (needs openpyxl)

apps/fairdraw/tests/fixtures/
  roster-openpyxl.xlsx  a sheet '신청자' with 번호, 이름, 연락처, 동, 호 (made-up people and numbers),
                        and a hidden first sheet '안내' that must be skipped
  roster-cp949.csv      이름,연락처 in CP949 (Excel's Korean CSV)
  roster-dongho.csv     동,호 columns only (UTF-8 with BOM)
"""
import os

import openpyxl

HERE = os.path.dirname(os.path.abspath(__file__))
OUT = os.path.normpath(os.path.join(HERE, '..', '..', 'apps', 'fairdraw', 'tests', 'fixtures'))
NAMES = ['김민수', '이서연', '박지훈', '최유진', '정하은', '강도윤', '조서윤', '윤지호', '장하준', '임수아', '한예준', '오지민']
DONG = [101, 101, 102, 102, 103, 103, 101, 102, 103, 101, 102, 103]
HO = [1203, 704, 1501, 302, 905, 1102, 201, 802, 1404, 1001, 603, 207]


def phone(i):
    return '010-0000-%04d' % (1001 + i * 37)


def main():
    os.makedirs(OUT, exist_ok=True)
    wb = openpyxl.Workbook()
    guide = wb.active
    guide.title = '안내'
    guide['A1'] = '이 시트는 숨김: 신청자 명단은 다음 시트'
    guide.sheet_state = 'hidden'
    ws = wb.create_sheet('신청자')
    ws.append(['번호', '이름', '연락처', '동', '호'])
    for i, n in enumerate(NAMES):
        ws.append([i + 1, n, phone(i), DONG[i], HO[i]])
    wb.save(os.path.join(OUT, 'roster-openpyxl.xlsx'))

    csv = '이름,연락처\r\n' + ''.join('%s,%s\r\n' % (n, phone(i)) for i, n in enumerate(NAMES))
    open(os.path.join(OUT, 'roster-cp949.csv'), 'wb').write(csv.encode('cp949'))

    dongho = '﻿동,호\r\n' + ''.join('%d,%d\r\n' % (d, h) for d, h in zip(DONG, HO))
    open(os.path.join(OUT, 'roster-dongho.csv'), 'wb').write(dongho.encode('utf-8'))
    print('fixtures written to', os.path.relpath(OUT))


main()
