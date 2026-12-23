#!/usr/bin/env python3
"""Fixture scenarios for apidata (crates/apidata/tests/data), written from records this script
defines, so the expected tables come from the records and not from the engine.

Each scenario directory holds
  in/            the API answers, as an API sends them (pages of one request, or a mix)
  opts.json      the options the web page would send (path, arrays, join, target ...)
  expect.tsv     the table the workbook must hold: the header row, then every row; a cell of
                 a number column is the number as Excel stores it (82,500 -> 82500,
                 1.50 -> 1.5), any other cell exactly as the answer wrote it (backslash,
                 tab, CR and LF written as \\\\, \\t, \\r, \\n)
  expect.json    {"ok", "records", "rows", "kinds": {column: "number"|"text"},
                  "findings": [rules that must be reported]}

The shapes follow real answers: 국토교통부 아파트 매매 실거래가 (RTMS, XML, three pages),
기상청 단기예보 (JSON, one page of two), odcloud (JSON, Korean keys, `data` list), 에어코리아
측정소 (XML saved in EUC-KR), a festival list with arrays inside records, one record sent as
an object, a page that failed with code 23 next to a good page, and a UTF-16 file saved by
Windows Notepad.

  make_fixtures.py OUT_DIR
"""
import json
import os
import sys
from decimal import Decimal

OUT = sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.dirname(__file__), '..', '..', 'crates', 'apidata', 'tests', 'data')


class Num:
    """A JSON number written exactly as `raw`."""
    def __init__(self, raw):
        self.raw = raw


def jtext(v, indent=None):
    """JSON text of v; Num keeps its token, keys keep their order."""
    if isinstance(v, Num):
        return v.raw
    if v is None:
        return 'null'
    if v is True:
        return 'true'
    if v is False:
        return 'false'
    if isinstance(v, str):
        return json.dumps(v, ensure_ascii=False)
    if isinstance(v, list):
        return '[' + ','.join(jtext(x) for x in v) + ']'
    if isinstance(v, dict):
        return '{' + ','.join(json.dumps(k, ensure_ascii=False) + ':' + jtext(x) for k, x in v.items()) + '}'
    raise TypeError(v)


def xesc(s):
    return s.replace('&', '&amp;').replace('<', '&lt;').replace('>', '&gt;')


def xml_items(records):
    out = []
    for r in records:
        out.append('<item>' + ''.join(f'<{k}>{xesc(v)}</{k}>' for k, v in r.items()) + '</item>')
    return ''.join(out)


def data_go_kr_xml(records, total, page, rows, code='00', msg='NORMAL SERVICE.', decl='UTF-8'):
    return (f'<?xml version="1.0" encoding="{decl}" standalone="yes"?>'
            f'<response><header><resultCode>{code}</resultCode><resultMsg>{msg}</resultMsg></header>'
            f'<body><items>{xml_items(records)}</items><numOfRows>{rows}</numOfRows>'
            f'<pageNo>{page}</pageNo><totalCount>{total}</totalCount></body></response>')


def data_go_kr_json(records, total, page, rows, code='00', msg='NORMAL_SERVICE'):
    v = {'response': {'header': {'resultCode': code, 'resultMsg': msg},
                      'body': {'dataType': 'JSON', 'items': {'item': records},
                               'pageNo': Num(str(page)), 'numOfRows': Num(str(rows)), 'totalCount': Num(str(total))}}}
    return jtext(v)


# ---- flattening (the scenario's own model of the table)

def leaves(v, path, mode, sep):
    """(column, cell) pairs of one record value, in document order."""
    if isinstance(v, dict):
        out = []
        for k, x in v.items():
            out.extend(leaves(x, f'{path}.{k}' if path else k, mode, sep))
        return out
    if isinstance(v, list):
        if mode == 'index':
            out = []
            for i, x in enumerate(v):
                out.extend(leaves(x, f'{path}[{i}]', mode, sep))
            return out
        if mode == 'join':
            if all(not isinstance(x, (dict, list)) for x in v):
                return [(path, sep.join(cell(x) for x in v))]
            keys = []
            for x in v:
                for k, _ in leaves(x, path, mode, sep):
                    if k not in keys:
                        keys.append(k)
            parts = {k: [] for k in keys}
            for x in v:
                got = dict(leaves(x, path, mode, sep))
                for k in keys:
                    parts[k].append(got.get(k, ''))
            return [(k, sep.join(parts[k])) for k in keys]
        raise ValueError(mode)
    return [(path, cell(v))]


def cell(v):
    if isinstance(v, Num):
        return v.raw
    if v is None:
        return ''
    if v is True:
        return 'true'
    if v is False:
        return 'false'
    return v


def table(records, mode='index', sep=';'):
    cols, rows = [], []
    for r in records:
        got = leaves(r, '', mode, sep)
        for k, _ in got:
            if k not in cols:
                cols.append(k)
        rows.append(dict(got))
    return cols, [[row.get(c) for c in cols] for row in rows]


def canon(s):
    """A number as Excel stores it: no separators, no trailing zeros, no exponent."""
    t = s.strip(' \t\r\n').replace(',', '')
    if t.startswith('+'):
        t = t[1:]
    d = Decimal(t)
    if d == 0:
        return '0'
    return format(d.normalize(), 'f')


def tsv_cell(s):
    """A cell in expect.tsv: backslash, tab, CR and LF escaped (\\\\, \\t, \\r, \\n)."""
    return s.replace('\\', '\\\\').replace('\t', '\\t').replace('\r', '\\r').replace('\n', '\\n')


def expected(cols, rows, kinds):
    out = ['\t'.join(tsv_cell(c) for c in cols)]
    for r in rows:
        cells = []
        for c, v in zip(cols, r):
            if v is None or v == '':
                cells.append('')
            elif kinds[c] == 'number' and v.strip() not in ('-',):
                cells.append(canon(v))
            else:
                cells.append(v)
        out.append('\t'.join(tsv_cell(c) for c in cells))
    return '\n'.join(out) + '\n'


def scenario(name, files, opts, cols, rows, kinds, ok=True, findings=(), records=None):
    d = os.path.join(OUT, name)
    os.makedirs(os.path.join(d, 'in'), exist_ok=True)
    for fname, data in files:
        with open(os.path.join(d, 'in', fname), 'wb') as f:
            f.write(data)
    assert set(kinds) == set(cols), (name, sorted(set(cols) ^ set(kinds)))
    with open(os.path.join(d, 'opts.json'), 'w', encoding='utf-8') as f:
        f.write(json.dumps(opts, ensure_ascii=False, sort_keys=True) + '\n')
    with open(os.path.join(d, 'expect.tsv'), 'w', encoding='utf-8', newline='\n') as f:
        f.write(expected(cols, rows, kinds))
    meta = {'ok': ok, 'records': len(rows) if records is None else records, 'rows': len(rows),
            'kinds': {c: kinds[c] for c in cols}, 'findings': sorted(findings)}
    with open(os.path.join(d, 'expect.json'), 'w', encoding='utf-8') as f:
        f.write(json.dumps(meta, ensure_ascii=False, sort_keys=True, indent=1) + '\n')


# ---- 1. apartment trades: three XML pages of one request (8 records, 3 per page)

APT = [
    ('래미안광화문', '11110-2245', '0123', '0000', '2008', '    82,500', '8', '1', '2025', '84.97', '12', '123', '11110', '10100', '사직동', '25.01.20'),
    ('경희궁자이', '11110-2381', '0045', '0002', '2017', '   185,000', '21', '1', '2025', '59.92', '3', '45-2', '11110', '11500', '홍파동', ''),
    ('광화문스페이스본', '11110-2302', '0009', '0000', '2008', '   130,000', '30', '1', '2025', '101.3', '-1', '9', '11110', '11800', '사직동', ''),
    ('인왕산아이파크', '11110-2410', '0187', '0000', '2008', '    69,800', '3', '2', '2025', '59.86', '7', '187', '11110', '17400', '무악동', '25.02.14'),
    ('경희궁의아침3단지', '11110-1832', '0072', '0003', '2004', '    96,000', '11', '2', '2025', '127.22', '15', '72-3', '11110', '11800', '내수동', ''),
    ('종로센트레빌', '11110-2275', '0044', '0000', '2005', '    74,500', '19', '2', '2025', '84.86', '2', '44', '11110', '13600', '숭인동', ''),
    ('롯데캐슬천지인', '11110-2398', '0300', '0000', '2017', '    51,000', '6', '3', '2025', '37.54', '9', '300', '11110', '17500', '교북동', '25.03.21'),
    ('창신쌍용2', '11110-1401', '0703', '0000', '1993', '    58,000', '27', '3', '2025', '84.79', '11', '703', '11110', '17100', '창신동', ''),
]
APT_KEYS = ['aptNm', 'aptSeq', 'bonbun', 'bubun', 'buildYear', 'dealAmount', 'dealDay', 'dealMonth', 'dealYear',
            'excluUseAr', 'floor', 'jibun', 'sggCd', 'umdCd', 'umdNm', 'rgstDate']
apt = [dict(zip(APT_KEYS, r)) for r in APT]
pages = [apt[0:3], apt[3:6], apt[6:8]]
cols, rows = table(apt)
scenario('apt-pages',
         [(f'아파트매매_p{i + 1}.xml', data_go_kr_xml(p, 8, i + 1, 3, code='000', msg='OK').encode()) for i, p in enumerate(pages)],
         {'target': 'xlsx'}, cols, rows,
         {'aptNm': 'text', 'aptSeq': 'text', 'bonbun': 'text', 'bubun': 'text', 'buildYear': 'number',
          'dealAmount': 'number', 'dealDay': 'number', 'dealMonth': 'number', 'dealYear': 'number',
          'excluUseAr': 'number', 'floor': 'number', 'jibun': 'text', 'sggCd': 'text', 'umdCd': 'text',
          'umdNm': 'text', 'rgstDate': 'text'},
         findings=['apidata/thousands-separators'])

# ---- 2. short-term forecast: JSON, page 1 of 2 (6 of 12 records)

FC = [
    ('TMP', '0600', '-3'), ('UUU', '0600', '-1.2'), ('PCP', '0600', '강수없음'),
    ('SKY', '0600', '1'), ('POP', '0600', '20'), ('REH', '0600', '65'),
]
fc = [{'baseDate': '20261218', 'baseTime': '0500', 'category': c, 'fcstDate': '20261218', 'fcstTime': t,
       'fcstValue': v, 'nx': Num('60'), 'ny': Num('127')} for c, t, v in FC]
cols, rows = table(fc)
scenario('weather',
         [('단기예보.json', data_go_kr_json(fc, 12, 1, 6).encode())],
         {'target': 'xlsx'}, cols, rows,
         {'baseDate': 'text', 'baseTime': 'text', 'category': 'text', 'fcstDate': 'text', 'fcstTime': 'text',
          'fcstValue': 'text', 'nx': 'number', 'ny': 'number'},
         findings=['apidata/partial-page'])

# ---- 3. odcloud: Korean keys, a `data` list, nulls, a long number and a 0-led code

OD = [
    {'사업자등록번호': '1048112345', '상호': '가나다 상사', '대표자': '홍길동', '전화번호': '02-123-4567', '우편번호': '03187',
     '자본금': Num('120000000'), '매출액': '1,234,567', '설립일자': '2019-03-05', '비고': None},
    {'사업자등록번호': '2208154321', '상호': '라마 "바" 상점, 본점', '대표자': '김영희', '전화번호': '031-765-4321', '우편번호': '13529',
     '자본금': Num('50000000.0'), '매출액': '98,000', '설립일자': '2021-11-30', '비고': '휴업 후 재개업'},
    {'사업자등록번호': '6058100077', '상호': '사아자 푸드', '대표자': '이철수', '전화번호': '051-200-0000', '우편번호': '48058',
     '자본금': Num('0'), '매출액': '0', '설립일자': '2024-01-02', '비고': '여러 줄\n메모'},
]
od = {'page': Num('1'), 'perPage': Num('10'), 'totalCount': Num('3'), 'currentCount': Num('3'), 'matchCount': Num('3'), 'data': OD}
cols, rows = table(OD)
scenario('odcloud',
         [('사업자현황.json', jtext(od).encode())],
         {'target': 'xlsx'}, cols, rows,
         {'사업자등록번호': 'text', '상호': 'text', '대표자': 'text', '전화번호': 'text', '우편번호': 'text',
          '자본금': 'number', '매출액': 'number', '설립일자': 'text', '비고': 'text'},
         findings=['apidata/thousands-separators'])

# ---- 4. air quality stations: XML saved in EUC-KR (CP949), as some older APIs still send

AIR = [
    {'stationName': '종로구', 'dataTime': '2026-12-18 09:00', 'pm10Value': '45', 'pm25Value': '21', 'khaiGrade': '2', 'mangName': '도시대기'},
    {'stationName': '중구', 'dataTime': '2026-12-18 09:00', 'pm10Value': '38', 'pm25Value': '-', 'khaiGrade': '1', 'mangName': '도시대기'},
    {'stationName': '똠방각하로', 'dataTime': '2026-12-18 09:00', 'pm10Value': '51', 'pm25Value': '15', 'khaiGrade': '2', 'mangName': '도로변대기'},
]
cols, rows = table(AIR)
scenario('euc-kr',
         [('측정소별_실시간.xml', data_go_kr_xml(AIR, 3, 1, 10, decl='EUC-KR').encode('cp949'))],
         {'target': 'xlsx'}, cols, rows,
         {'stationName': 'text', 'dataTime': 'text', 'pm10Value': 'number', 'pm25Value': 'number',
          'khaiGrade': 'number', 'mangName': 'text'},
         findings=['apidata/decoded-cp949'])

# ---- 5. festivals: arrays inside records, joined into one cell

FEST = [
    {'title': '서울 빛초롱 축제', 'tags': ['축제', '야간'],
     'place': {'name': '청계천', 'addr': {'road': '서울 종로구 청계천로 1', 'zip': '03188'}},
     'times': [{'day': '토', 'open': '18:00'}, {'day': '일', 'open': '17:00'}], 'fee': Num('0')},
    {'title': '한강 불꽃', 'tags': ['불꽃'],
     'place': {'name': '여의도', 'addr': {'road': '서울 영등포구 여의동로 330', 'zip': '07337'}},
     'times': [{'day': '토', 'open': '19:00'}], 'fee': Num('1500.50')},
    {'title': '정동야행', 'tags': [],
     'place': {'name': '정동', 'addr': {'road': '서울 중구 정동길 41', 'zip': '04518'}},
     'times': [{'day': '금'}, {'day': '토', 'open': '18:30'}], 'fee': Num('1e3')},
]
fest = {'response': {'header': {'resultCode': '0000', 'resultMsg': 'OK'},
                     'body': {'totalCount': Num('3'), 'items': {'item': FEST}}}}
cols, rows = table(FEST, 'join', ' | ')
scenario('festivals',
         [('행사목록.json', jtext(fest).encode())],
         {'target': 'xlsx', 'arrays': 'join', 'join': ' | '}, cols, rows,
         {'title': 'text', 'tags': 'text', 'place.name': 'text', 'place.addr.road': 'text', 'place.addr.zip': 'text',
          'times.day': 'text', 'times.open': 'text', 'fee': 'number'})

# ---- 6. one record sent as an object instead of a list (XML), and an attribute-free item

ONE = [{'instNm': '종로구청', 'tel': '02-2148-1114', 'zip': '03153', 'lat': '37.5735', 'lng': '126.9790', 'staff': '1,204'}]
cols, rows = table(ONE)
scenario('one-item',
         [('기관정보.xml', data_go_kr_xml(ONE, 1, 1, 10).encode())],
         {'target': 'xlsx'}, cols, rows,
         {'instNm': 'text', 'tel': 'text', 'zip': 'text', 'lat': 'number', 'lng': 'number', 'staff': 'number'},
         findings=['apidata/single-record-object', 'apidata/thousands-separators'])

# ---- 7. page 1 fine, page 2 refused with code 23 (too many requests in one second)

BUS = [
    {'stationId': '228000704', 'stationName': '수원역', 'routeId': '200000038', 'predictTime1': '3', 'remainSeatCnt1': '12'},
    {'stationId': '228000704', 'stationName': '수원역', 'routeId': '200000040', 'predictTime1': '11', 'remainSeatCnt1': '-1'},
    {'stationId': '228000704', 'stationName': '수원역', 'routeId': '234000016', 'predictTime1': '7', 'remainSeatCnt1': '0'},
]
cols, rows = table(BUS)
err = ('<OpenAPI_ServiceResponse><cmmMsgHeader><errMsg>SERVICE ERROR</errMsg>'
       '<returnAuthMsg>LIMITED_NUMBER_OF_SERVICE_REQUESTS_PER_SECOND_EXCEEDS_ERROR</returnAuthMsg>'
       '<returnReasonCode>23</returnReasonCode></cmmMsgHeader></OpenAPI_ServiceResponse>')
scenario('page-error',
         [('버스도착_1.xml', data_go_kr_xml(BUS, 6, 1, 3).encode()), ('버스도착_2.xml', err.encode())],
         {'target': 'xlsx'}, cols, rows,
         {'stationId': 'text', 'stationName': 'text', 'routeId': 'text', 'predictTime1': 'number', 'remainSeatCnt1': 'number'},
         ok=False, findings=['apidata/api-error', 'apidata/partial-page'])

# ---- 8. UTF-16 LE with a byte order mark (Windows Notepad's "Unicode")

LIB = [
    {'libName': '종로도서관', 'closed': '매주 둘째·넷째 월요일', 'seats': Num('620'), 'books': Num('289104'), 'isbn': '9788937460449'},
    {'libName': '정독도서관', 'closed': '매주 첫째·셋째 수요일', 'seats': Num('1500'), 'books': Num('512338'), 'isbn': '9788954651134'},
]
lib = {'response': {'header': {'resultCode': '00', 'resultMsg': 'NORMAL SERVICE.'},
                    'body': {'items': LIB, 'totalCount': Num('2'), 'pageNo': Num('1'), 'numOfRows': Num('10')}}}
cols, rows = table(LIB)
scenario('utf16',
         [('도서관.json', b'\xff\xfe' + jtext(lib).encode('utf-16-le'))],
         {'target': 'csv'}, cols, rows,
         {'libName': 'text', 'closed': 'text', 'seats': 'number', 'books': 'number', 'isbn': 'number'})

print(f'apidata fixtures: 8 scenarios in {OUT}')
