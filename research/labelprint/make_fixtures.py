#!/usr/bin/env python3
"""Write the address lists the labelprint tests read (apps/labelprint/tests/fixtures/), the
way offices and schools have them:

  주소록.xlsx          openpyxl 3.1: headings 번호·받는 분·직함·소속·우편번호·도로명주소·상세주소·연락처,
                       a postcode stored as a number (its leading 0 gone), an old 6-digit code,
                       a postcode of another 시·도, 군위군 under 경북, 인천 중구 영종, the same
                       person twice, a row without an address, a postcode inside the address,
                       a long address
  주소록.xls           the same workbook saved by LibreOffice as Excel 97-2003 (BIFF8)
  학부모-cp949.csv     30 rows in CP949 (학생명·보호자·우편번호·주소·상세주소), as Excel saves a CSV
  붙여넣기-utf16.txt   rows copied from a spreadsheet without headings, UTF-16LE with BOM
  은행-html.xls        an HTML table saved with an .xls name in euc-kr, as bank and school
                       systems export
  거래처-2003.xls      Excel 2003 XML (SpreadsheetML)

Every name is made up; the addresses are those of public offices (시청·도청), with the
postcodes their sites list. Run from anywhere:

  python3 research/labelprint/make_fixtures.py [OUT_DIR]     (needs openpyxl, soffice)
"""
import os
import shutil
import subprocess
import sys
import tempfile

import openpyxl

ROOT = os.path.normpath(os.path.join(os.path.dirname(os.path.abspath(__file__)), '..', '..'))
OUT = sys.argv[1] if len(sys.argv) > 1 else os.path.join(ROOT, 'apps', 'labelprint', 'tests', 'fixtures')

OFFICES = [
    ('04524', '서울특별시 중구 세종대로 110', '서울시청'),
    ('03171', '서울특별시 종로구 세종대로 209', '정부서울청사'),
    ('47545', '부산광역시 연제구 중앙대로 1001', '부산시청'),
    ('41911', '대구광역시 중구 공평로 88', '대구시청'),
    ('21554', '인천광역시 남동구 정각로 29', '인천시청'),
    ('61945', '광주광역시 서구 내방로 111', '광주시청'),
    ('35242', '대전광역시 서구 둔산로 100', '대전시청'),
    ('44675', '울산광역시 남구 중앙로 201', '울산시청'),
    ('30151', '세종특별자치시 한누리대로 2130', '세종시청'),
    ('16508', '경기도 수원시 영통구 도청로 30', '경기도청'),
    ('24266', '강원특별자치도 춘천시 중앙로 1', '강원도청'),
    ('28515', '충청북도 청주시 상당구 상당로 82', '충북도청'),
    ('32255', '충청남도 홍성군 홍북읍 충남대로 21', '충남도청'),
    ('54968', '전북특별자치도 전주시 완산구 효자로 225', '전북도청'),
    ('58564', '전라남도 무안군 삼향읍 오룡길 1', '전남도청'),
    ('36759', '경상북도 안동시 풍천면 도청대로 455', '경북도청'),
    ('51154', '경상남도 창원시 의창구 중앙대로 300', '경남도청'),
    ('63122', '제주특별자치도 제주시 문연로 6', '제주도청'),
]
SURNAMES = '김이박최정강조윤장임한오서신권황안송류홍'
GIVEN = ['민준', '서연', '도윤', '하은', '시우', '지우', '예준', '수아', '주원', '지호', '하준', '서윤', '은우', '지민', '건우', '채원']


def name(i):
    return SURNAMES[i * 7 % len(SURNAMES)] + GIVEN[i * 5 % len(GIVEN)]


def main_rows():
    """(번호, 받는 분, 직함, 소속, 우편번호, 도로명주소, 상세주소, 연락처); 우편번호 may be an int."""
    rows = []
    for i, (code, addr, office) in enumerate(OFFICES[:10]):
        rows.append([i + 1, name(i), '주무관' if i % 3 == 0 else '', office, code, addr, f'{i + 2}층 민원실', f'010-{1000 + i:04d}-{2000 + i:04d}'])
    n = len(rows)
    extra = [
        [name(20), '', '', 4524, '서울특별시 중구 세종대로 110', '본관 1층', ''],                 # lost zero (a number)
        [name(21), '과장', '', '100-744', '서울특별시 중구 세종대로 110', '', ''],                 # old 6-digit code
        [name(22), '', '', '04524', '부산광역시 연제구 중앙대로 1001', '', ''],                     # another 시·도
        [name(23), '', '군위군청', '39009', '경상북도 군위군 군위읍 군청로 200', '', ''],            # 군위 under 경북
        [name(24), '', '', '22382', '인천광역시 중구 영종대로 85', '', ''],                         # 영종, new postcodes
        [name(0), '주무관', '서울시청', '04524', '서울특별시 중구 세종대로 110', '2층 민원실', ''],  # the same person twice
        [name(25), '', '', '', '', '', '010-0000-0000'],                                          # no address
        ['', '', '경남도청 민원실', '', '(51154) 경상남도 창원시 의창구 중앙대로 300', '', ''],      # code inside the address
        [name(26), '팀장', '제주도청', '63122', '제주특별자치도 제주시 문연로 6 제주특별자치도청 제2청사 별관 3층 대회의실 옆 민원 안내실 (연동)', '', ''],
    ]
    for j, r in enumerate(extra):
        rows.append([n + j + 1] + r)
    return rows


def write_xlsx(path):
    wb = openpyxl.Workbook()
    ws = wb.active
    ws.title = '주소록'
    ws.append(['번호', '받는 분', '직함', '소속', '우편번호', '도로명주소', '상세주소', '연락처'])
    for r in main_rows():
        ws.append(r)
    wb.save(path)


def write_xls(xlsx, out_dir):
    tmp = tempfile.mkdtemp()
    try:
        subprocess.run(['soffice', '--headless', '--convert-to', 'xls', '--outdir', tmp, xlsx], check=True,
                       stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        src = os.path.join(tmp, os.path.splitext(os.path.basename(xlsx))[0] + '.xls')
        shutil.copyfile(src, os.path.join(out_dir, '주소록.xls'))
    finally:
        shutil.rmtree(tmp, ignore_errors=True)


def parents():
    rows = []
    for i in range(30):
        code, addr, _ = OFFICES[i % len(OFFICES)]
        rows.append([name(i), name(i + 40)[0] + name(i + 41)[1:], code, addr, f'{101 + i % 7}동 {1001 + i}호'])
    return rows


def write_csv(path):
    lines = ['학생명,보호자,우편번호,주소,상세주소']
    for r in parents():
        lines.append(','.join(f'"{c}"' if ',' in c else c for c in r))
    with open(path, 'wb') as f:
        f.write(('\r\n'.join(lines) + '\r\n').encode('cp949'))


def write_utf16(path):
    lines = []
    for i, (code, addr, office) in enumerate(OFFICES[10:]):
        lines.append(f'{name(i + 60)}\t{code}\t{addr} {office}')
    with open(path, 'wb') as f:
        f.write(b'\xff\xfe' + ('\r\n'.join(lines) + '\r\n').encode('utf-16-le'))


def write_html(path):
    cells = ''.join(
        f'<tr><td>{name(i + 80)}</td><td style="mso-number-format:\'\\@\'">{code}</td><td>{addr}</td></tr>'
        for i, (code, addr, _) in enumerate(OFFICES[:6])
    )
    page = ('<html><head><meta http-equiv="Content-Type" content="text/html; charset=euc-kr"></head><body>'
            f'<table border=1><tr><th>성명</th><th>우편번호</th><th>주소</th></tr>{cells}</table></body></html>')
    with open(path, 'wb') as f:
        f.write(page.encode('euc-kr'))


def write_xml2003(path):
    def row(cells):
        return '<Row>' + ''.join(f'<Cell><Data ss:Type="String">{c}</Data></Cell>' for c in cells) + '</Row>'
    rows = [row(['거래처', '담당자', '직위', '우편번호', '주소'])]
    for i, (code, addr, office) in enumerate(OFFICES[6:12]):
        rows.append(row([office, name(i + 100), '대리', code, addr]))
    xml = ('<?xml version="1.0" encoding="UTF-8"?>\n<?mso-application progid="Excel.Sheet"?>\n'
           '<Workbook xmlns="urn:schemas-microsoft-com:office:spreadsheet" '
           'xmlns:ss="urn:schemas-microsoft-com:office:spreadsheet">'
           '<Worksheet ss:Name="거래처"><Table>' + ''.join(rows) + '</Table></Worksheet></Workbook>\n')
    with open(path, 'w', encoding='utf-8', newline='\n') as f:
        f.write(xml)


def main():
    os.makedirs(OUT, exist_ok=True)
    xlsx = os.path.join(OUT, '주소록.xlsx')
    write_xlsx(xlsx)
    write_xls(xlsx, OUT)
    write_csv(os.path.join(OUT, '학부모-cp949.csv'))
    write_utf16(os.path.join(OUT, '붙여넣기-utf16.txt'))
    write_html(os.path.join(OUT, '은행-html.xls'))
    write_xml2003(os.path.join(OUT, '거래처-2003.xls'))
    print('labelprint fixtures:', ', '.join(sorted(os.listdir(OUT))))


main()
