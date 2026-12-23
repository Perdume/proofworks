#!/usr/bin/env python3
"""Fixture bundle for mailmerge, and the expected messages of each scenario.

Each scenario is a folder under crates/mailmerge/tests/data/<scenario>/:

  in/<list file>  the list a person would drop (xlsx, CSV, TSV, an HTML table saved as .xls)
  opts.json       the options the page would send (template, subject, channel, ...)
  expect.tsv      one line per message: line, to, kind, bytes, rules, text
                  (text with \\ \\t \\n escaped; rules = sorted rule ids, comma-separated)
  expect.json     the general rule ids, the counts, the recipient column, the header row

The expected messages are computed here, by a separate implementation of the rules, not by
running mailmerge:

  particles  the last sound of the value: a Hangul syllable's final consonant; a number
             read in Sino-Korean words (groups of four digits: 만 억 조 경; decimals and
             numbers after "digit-" or with a leading zero read digit by digit); a date by
             일, a time by 분, 시 or 초; upper-case Latin letters by the last one's name;
             the word before a remark in brackets, or the word brackets hold when none
             stands before them or a space sets [ ] off. Anything else (a year and month,
             eight digits that make a date, a unit after a number, capitals that can be
             spoken as words) is unknown and gets both forms, 이(가), with a josa-guess note
  bytes      Python's cp949 codec (each non-ASCII character 2 bytes), checked against the
             plain rule "ASCII 1, anything else 2" that is used for characters CP949 lacks
  KS X 1001  a syllable the cp949 codec holds in 2 bytes but the euc_kr codec only as an
             8-byte jamo sequence (똠) is flagged; a character neither holds is an emoji
             (pictographic ranges) or "unencodable"
  numbers    mobile 010 (11 digits) and 011/016-019 (10-11), +82 rewritten, ten digits
             starting 10 = a lost leading zero, area/internet/company numbers = not mobile
  e-mail     the WHATWG valid-e-mail-address pattern with a dot in the domain; known
             domain slips (gmail.con) are typos

Workbooks are written with openpyxl (3.1.5 here) with fixed times; text files in UTF-8 (with
and without BOM), CP949 and UTF-16LE; the .xls is an HTML table in CP949, as Korean web
services export it.

  make_fixtures.py [OUT]     (default: crates/mailmerge/tests/data)
"""
import datetime as dt
import json
import os
import re
import shutil
import sys
import zipfile

import openpyxl

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.normpath(os.path.join(HERE, '..', '..'))
OUT = sys.argv[1] if len(sys.argv) > 1 else os.path.join(ROOT, 'crates', 'mailmerge', 'tests', 'data')
FIXED = dt.datetime(2024, 1, 1, 0, 0, 0)

# ------------------------------------------------------------------ particles
QUOTES = '"\'”’」』》〉`'
CLOSE = {')': '(', ']': '[', '）': '（', '】': '【', '〕': '〔'}
DIGIT_TAIL = {'0': 'C', '1': 'R', '2': 'V', '3': 'C', '4': 'V', '5': 'V', '6': 'C', '7': 'R', '8': 'R', '9': 'V'}
# 십 백 천 end in a consonant; 만 억 경 too; 조 in a vowel
PLACE_TAIL = {1: 'C', 2: 'C', 3: 'C'}
GROUP_TAIL = {1: 'C', 2: 'C', 3: 'V', 4: 'C'}


def syllable_tail(c):
    if '가' <= c <= '힣':
        j = (ord(c) - 0xAC00) % 28
        return 'V' if j == 0 else 'R' if j == 8 else 'C'
    return None


def integer_tail(digits):
    """The last sound of an integer read in Sino-Korean words."""
    digits = digits.lstrip('0')
    if not digits:
        return 'C'  # 영
    if len(digits) > 20:
        return None
    groups = []
    while digits:
        groups.append(digits[-4:])
        digits = digits[:-4]
    for g, grp in enumerate(groups):
        if int(grp):
            if g:
                return GROUP_TAIL[g]
            grp = grp.rjust(4, '0')
            if grp[3] != '0':
                return DIGIT_TAIL[grp[3]]
            place = 1 if grp[2] != '0' else 2 if grp[1] != '0' else 3
            return PLACE_TAIL[place]
    return 'C'


BRACKETED = re.compile(r'(?P<word>[^\n]*?)(?P<gap>\s*)(?:[(（](?P<round>[^()（）]*)[)）]|[\[【〔](?P<other>[^\[\]【】〔〕]*)[\]】〕])')
MONTH, DAY = r'(?:0?[1-9]|1[0-2])', r'(?:0?[1-9]|[12][0-9]|3[01])'
DATE = re.compile(rf'(?<![0-9])(?:(?:19|20)[0-9][0-9]([-/]){MONTH}\1{DAY}|(?:19|20)[0-9][0-9]\. ?{MONTH}\. ?{DAY}\.?'
                  rf'|[0-9][0-9]([-/.])(?:0[1-9]|1[0-2])\2(?:0[1-9]|[12][0-9]|3[01])|{MONTH}\. ?{DAY}\.)$'
                  rf'|(?<![0-9/]){MONTH}/{DAY}$')
MAYBE_DATE = re.compile(rf'(?<![0-9])(?:19|20)[0-9][0-9](?:[-/.]{MONTH}|(?:0[1-9]|1[0-2])(?:0[1-9]|[12][0-9]|3[01]))$')
TIME = re.compile(r'(?<![0-9:])(?:[01]?[0-9]|2[0-4]):([0-5][0-9])(?::([0-5][0-9]))?$')


def tail(text):
    s = text.rstrip()
    while s and s[-1] in QUOTES:
        s = s[:-1].rstrip()
    m = BRACKETED.fullmatch(s.rsplit('\n', 1)[-1])
    if m:
        named = m['word'] and m['word'][-1] not in ':,-–—·'
        remark = m['round'] is not None or not m['gap']
        s = m['word'] if named and remark else (m['round'] or m['other'] or '').rstrip()
    if not s:
        return None
    t = syllable_tail(s[-1])
    if t:
        return t
    if DATE.search(s):
        return 'R'  # 일
    m = TIME.search(s)
    if m:
        return 'V' if (m[2] or '00') != '00' or m[1] == '00' else 'C'  # 초, 시, 분
    if MAYBE_DATE.search(s):
        return None
    m = re.search(r'[0-9][0-9,.]*$', s)
    if m and s[-1].isdigit():
        run, before = m.group(0), s[:m.start()]
        if '.' in run:
            return DIGIT_TAIL[run[-1]]
        plain = run.replace(',', '')
        if (before.endswith('-') and before[:-1][-1:].isdigit()) or (len(plain) > 1 and plain[0] == '0'):
            return DIGIT_TAIL[run[-1]]
        return integer_tail(plain)
    m = re.search(r'(?<![A-Za-z0-9])[A-Z]+$', s)
    if m:
        words = re.search(r'(?:(?<![A-Za-z0-9])[A-Z]+ )*[A-Z]+$', s).group(0).split()
        spoken = [bool(re.search('[AEIOUY]', w)) for w in words]
        if any(v and len(w) > 3 for v, w in zip(spoken, words)) or len(words) > 1 and all(spoken):
            return None
        return 'R' if s[-1] in 'LR' else 'C' if s[-1] in 'MN' else 'V'
    return None


# written notation -> (after a consonant, after a vowel, both)
NOTATIONS = {
    '이/가': ('이', '가', '이(가)'), '가/이': ('이', '가', '이(가)'), '(이)가': ('이', '가', '이(가)'),
    '을/를': ('을', '를', '을(를)'), '를/을': ('을', '를', '을(를)'), '(을)를': ('을', '를', '을(를)'),
    '은/는': ('은', '는', '은(는)'), '는/은': ('은', '는', '은(는)'), '(은)는': ('은', '는', '은(는)'),
    '과/와': ('과', '와', '과(와)'), '와/과': ('과', '와', '과(와)'), '(와)과': ('과', '와', '과(와)'),
    '(으)로': ('으로', '로', '(으)로'), '으로/로': ('으로', '로', '(으)로'),
    '(이)나': ('이나', '나', '(이)나'), '아/야': ('아', '야', '아(야)'),
}
BARE = {'은': '은/는', '는': '은/는', '이': '이/가', '가': '이/가', '을': '을/를', '를': '을/를',
        '과': '과/와', '와': '과/와', '으로': '(으)로', '로': '(으)로'}
FIELD = re.compile(r'\{([^{}\n|]+)(?:\|([^{}\n]*))?\}')


def pick(before, notation):
    c, v, both = NOTATIONS[notation]
    t = tail(before)
    if t is None:
        return both, False
    if t == 'R' and notation in ('(으)로', '으로/로'):
        return v, True
    return (v if t == 'V' else c), True


def render(tpl, columns, row, fix_josa, rules):
    out, pos = '', 0
    for m in FIELD.finditer(tpl):
        out += tpl[pos:m.start()]
        name, default = m.group(1).strip(), m.group(2)
        if name in columns:
            v = row[columns.index(name)]
            if not v.strip():
                if default is None:
                    rules.add('empty-value')
                else:
                    v = default
            out += v
        else:
            out += '{' + name + '}'
        pos = m.end()
        rest = tpl[pos:]
        for w in sorted(NOTATIONS, key=len, reverse=True):
            if rest.startswith(w):
                form, sure = pick(out, w)
                break
        else:
            w = next((b for b in sorted(BARE, key=len, reverse=True)
                      if rest.startswith(b) and (len(rest) == len(b) or rest[len(b)] in ' \n.,!?')), None)
            if w is None or not fix_josa:
                continue
            form, sure = pick(out, BARE[w])
        if not sure:
            rules.add('josa-guess')
        out += form
        pos += len(w)
    return (out + tpl[pos:]).replace('\r\n', '\n').replace('\r', '\n')


def bare_particles(tpl):
    n = 0
    for m in FIELD.finditer(tpl):
        rest = tpl[m.end():]
        if any(rest.startswith(w) for w in NOTATIONS):
            continue
        n += any(rest.startswith(b) and (len(rest) == len(b) or rest[len(b)] in ' \n.,!?') for b in BARE)
    return n


# ------------------------------------------------------------------ bytes and characters
def nbytes(text):
    return sum(1 if ord(c) < 0x80 else 2 for c in text)


def holds(c, codec):
    try:
        return len(c.encode(codec))
    except UnicodeEncodeError:
        return 0


def pictographic(c):
    o = ord(c)
    return (0x1F000 <= o <= 0x1FAFF or 0x2600 <= o <= 0x27BF or 0x2B00 <= o <= 0x2BFF
            or o in (0xFE0F, 0x200D, 0x20E3) or 0xE0020 <= o <= 0xE007F)


def char_rules(text, rules):
    for c in text:
        if holds(c, 'cp949'):
            if holds(c, 'euc_kr') != len(c.encode('cp949')):
                rules.add('non-ksx')
        elif pictographic(c):
            rules.add('emoji')
        else:
            rules.add('unencodable')


# ------------------------------------------------------------------ recipients
def phone(cell):
    s = cell.strip()
    if not s:
        return 'empty', ''
    if re.search(r'[^0-9 \-.()+\u2010-\u2013\u2212]', s):
        return 'bad', s
    d = re.sub(r'[^0-9]', '', s)
    if s.startswith('+') or (d.startswith('82') and len(d) >= 11 and not d.startswith('820')):
        if not d.startswith('82'):
            return 'bad', s
        d = '0' + d[2:].lstrip('0')
    if re.fullmatch(r'010[0-9]{8}', d):
        return 'mobile', f'{d[:3]}-{d[3:7]}-{d[7:]}'
    if re.fullmatch(r'01[16789][0-9]{7,8}', d):
        return 'mobile', f'{d[:3]}-{d[3:-4]}-{d[-4:]}'
    if re.fullmatch(r'10[0-9]{8}', d):
        d = '0' + d
        return 'lost-zero', f'{d[:3]}-{d[3:7]}-{d[7:]}'
    if (re.fullmatch(r'02[0-9]{7,8}', d) or re.fullmatch(r'0[3-7][0-9]{8,9}', d)
            or re.fullmatch(r'050[0-9]{9}', d) or re.fullmatch(r'1[568][0-9]{6}', d)):
        return 'not-mobile', s
    return 'bad', s


LABEL = r'[A-Za-z0-9](?:[A-Za-z0-9-]{0,61}[A-Za-z0-9])?'
EMAIL = re.compile(r"[A-Za-z0-9.!#$%&'*+/=?^_`{|}~-]+@" + LABEL + r'(?:\.' + LABEL + r')*')
SLIPS = {'gmail.con': 'gmail.com', 'naver.con': 'naver.com', 'hanmail.ner': 'hanmail.net'}


def email(cell):
    s = cell.strip()
    if not s:
        return 'empty', ''
    if s.startswith('mailto:'):
        s = s[7:]
    if not EMAIL.fullmatch(s) or '.' not in s.rsplit('@', 1)[1]:
        return 'bad', cell.strip()
    if s.rsplit('@', 1)[1].lower() in SLIPS:
        return 'typo', s
    return 'ok', s


# ------------------------------------------------------------------ expected messages
def expect(columns, rows, opts):
    """rows: (sheet line, cells). Returns (messages, general rule ids)."""
    tpl, subj = opts['template'], opts.get('subject', '')
    fix, mail = opts.get('fix_josa', False), opts.get('channel', 'sms') == 'email'
    to_col = columns.index(opts['_to'])
    general = set()
    for t in (tpl, subj):
        for m in FIELD.finditer(t):
            if m.group(1).strip() not in columns:
                general.add('missing-column')
        if not fix and bare_particles(t):
            general.add('bare-josa')
    seen, out = set(), []
    for line, cells in rows:
        rules = set()
        text = render(tpl, columns, cells, fix, rules)
        subject = render(subj, columns, cells, fix, rules)
        kind_to, to = (email if mail else phone)(cells[to_col])
        if kind_to == 'empty':
            rules.add('no-recipient')
        elif kind_to == 'bad':
            rules.add('bad-email' if mail else 'bad-phone')
        elif kind_to in ('not-mobile', 'lost-zero'):
            rules.add(kind_to)
        elif kind_to == 'typo':
            rules.add('email-typo')
        if kind_to in ('mobile', 'lost-zero', 'ok', 'typo'):
            key = to.lower() if mail else to.replace('-', '')
            if key in seen:
                rules.add('duplicate-recipient')
            seen.add(key)
        b = nbytes(text)
        kind = ''
        if not mail:
            kind = 'sms' if b <= 90 else 'lms' if b <= 2000 else 'too-long'
            if kind != 'sms':
                rules.add(kind)
            char_rules(text + subject, rules)
            if nbytes(subject) > 40:
                rules.add('subject-too-long')
            if all(holds(c, 'cp949') for c in text):
                assert b == len(text.encode('cp949')), text
        out.append((line, to, kind, b, ','.join(sorted(rules)), text))
    return out, sorted(general)


def esc(s):
    return s.replace('\\', '\\\\').replace('\t', '\\t').replace('\n', '\\n')


def write_scenario(name, filename, data, columns, header_row, rows, opts, sheet=None):
    d = os.path.join(OUT, name)
    os.makedirs(os.path.join(d, 'in'))
    path = os.path.join(d, 'in', filename)
    if callable(data):
        data(path)
    else:
        open(path, 'wb').write(data)
    msgs, general = expect(columns, rows, opts)
    public = {k: v for k, v in opts.items() if not k.startswith('_')}
    with open(os.path.join(d, 'opts.json'), 'w', encoding='utf-8', newline='\n') as f:
        json.dump(public, f, ensure_ascii=False, indent=1, sort_keys=True)
        f.write('\n')
    with open(os.path.join(d, 'expect.tsv'), 'w', encoding='utf-8', newline='\n') as f:
        f.write('line\tto\tkind\tbytes\trules\ttext\n')
        for line, to, kind, b, rules, text in msgs:
            f.write(f'{line}\t{esc(to)}\t{kind}\t{b}\t{rules}\t{esc(text)}\n')
    counts = {k: sum(1 for m in msgs if m[2] == k) for k in ('sms', 'lms', 'too-long')}
    meta = {'general': general, 'messages': len(msgs), 'counts': counts, 'to_column': opts['_to'],
            'header_row': header_row, 'columns': columns}
    if sheet is not None:
        meta['sheet'] = sheet
    with open(os.path.join(d, 'expect.json'), 'w', encoding='utf-8', newline='\n') as f:
        json.dump(meta, f, ensure_ascii=False, indent=1, sort_keys=True)
        f.write('\n')


def csv_bytes(rows, encoding, delim=',', bom=b'', eol='\r\n'):
    def q(v):
        return '"' + v.replace('"', '""') + '"' if any(ch in v for ch in (delim, '"', '\r', '\n')) else v
    return bom + (eol.join(delim.join(q(v) for v in r) for r in rows) + eol).encode(encoding)


def fix_xlsx(path):
    """openpyxl stamps the current time into docProps/core.xml and the ZIP entries."""
    with zipfile.ZipFile(path) as z:
        items = [(i.filename, z.read(i.filename)) for i in z.infolist()]
    with zipfile.ZipFile(path, 'w', zipfile.ZIP_DEFLATED) as z:
        for name, data in items:
            if name == 'docProps/core.xml':
                data = re.sub(rb'<dcterms:(created|modified)([^>]*)>[^<]*<', rb'<dcterms:\1\2>2024-01-01T00:00:00Z<', data)
            zi = zipfile.ZipInfo(name, date_time=(2024, 1, 1, 0, 0, 0))
            zi.compress_type = zipfile.ZIP_DEFLATED
            z.writestr(zi, data)


# ------------------------------------------------------------------ scenarios
def school():
    """A class list in .xlsx: a hidden sheet first, a title and a blank row above the
    header, amounts and dates formatted, a number that lost its 0, a landline, a repeat."""
    head = ['번호', '학생', '보호자', '휴대폰', '금액', '마감일']
    recs = [
        [1, '김민수', '김영희', '010-1234-5678', 50000, dt.date(2026, 3, 5)],
        [2, '이서연', '박정우', '010 2345 6789', 50000, dt.date(2026, 3, 5)],
        [3, '박하늘', '이수진', 1034567890, 35000, dt.date(2026, 3, 6)],
        [4, '최지우', '최민', '02-123-4567', 50000, dt.date(2026, 3, 5)],
        [5, 'Smith', '정다솔', '010-1234-5678', 50000, dt.date(2026, 3, 5)],
        [6, '한별', '한가람', None, 50000, dt.date(2026, 3, 9)],
        [7, '오은', '김하나', '010-9876-543', 40000, dt.date(2026, 3, 5)],
        [8, '류리', None, '+82 10-5555-6666', None, dt.date(2026, 3, 5)],
        [9, '김민수(3반)', '김영수', '011-234-5678', 50000, dt.date(2026, 3, 5)],
    ]

    def build(path):
        wb = openpyxl.Workbook()
        hidden = wb.active
        hidden.title = '원본'
        hidden.append(['지난 학기 자료'])
        hidden.sheet_state = 'hidden'
        ws = wb.create_sheet('3반')
        ws.append(['2026학년도 3반 현장학습 안내 명단'])
        ws.append([])
        ws.append(head)
        for r in recs:
            ws.append(r)
        for row in ws.iter_rows(min_row=4):
            row[4].number_format = '#,##0'
            row[5].number_format = 'yyyy-mm-dd'
        wb.properties.created = FIXED
        wb.properties.modified = FIXED
        wb.save(path)
        fix_xlsx(path)

    def shown(v, col):
        if v is None:
            return ''
        if col == 4:
            return f'{v:,}'
        if col == 5:
            return v.isoformat()
        return str(v)
    rows = [(4 + i, [shown(v, c) for c, v in enumerate(r)]) for i, r in enumerate(recs)]
    opts = {'template': '{보호자}님, {학생}이/가 3월 현장학습에 가요. 참가비 {금액}원을 {마감일}까지 '
                        '보내 주세요. {학생}은/는 {학생}(이)나 친구와 함께 버스를 타요.',
            'channel': 'sms', '_to': '휴대폰'}
    write_scenario('school', '3반 명단.xlsx', build, head, 3, rows, opts, sheet='3반')


def points():
    """CP949 CSV (Excel's Korean default); particles after numbers; a bare 은 left as written
    (bare-josa); a syllable outside KS X 1001 (똠); a repeat written another way."""
    recs = [['이름', '연락처', '포인트', '등급'],
            ['홍길동', '010-1111-2222', '1,500', '골드'],
            ['김철수', '01022223333', '300', '실버'],
            ['이영희', '010.3333.4444', '10', '브론즈'],
            ['박지성', '1044445555', '7', '골드'],
            ['똠양', '010-5555-6666', '100000000', 'VIP'],
            ['김철수', '010-2222-3333', '1,000,000,000,000', '실버']]
    rows = [(i + 2, r) for i, r in enumerate(recs[1:])]
    opts = {'template': '{이름}님, 남은 포인트 {포인트}(으)로 결제할 수 있어요. {등급}은 다음 달에도 그대로예요.',
            'channel': 'sms', 'to': '연락처', '_to': '연락처'}
    write_scenario('points', '포인트.csv', csv_bytes(recs, 'cp949'), recs[0], 1, rows, opts)


def grades():
    """UTF-16LE tab-separated text with BOM (Excel's "Unicode text"); bare particles fixed
    on request; a Latin name gets both forms."""
    recs = [['성명', '휴대전화', '과목', '점수'],
            ['김하늘', '010-1212-3434', '수학', '95'],
            ['이준', '010-2323-4545', '영어', '88'],
            ['박서준', '010-3434-5656', '국어', '100'],
            ['Kim', '010-4545-6767', '과학', '77']]
    rows = [(i + 2, r) for i, r in enumerate(recs[1:])]
    opts = {'template': '{성명} 학생은 {과목}에서 {점수}점을 받았어요. {성명}과 함께 {과목}을 복습해요.',
            'channel': 'sms', 'fix_josa': True, '_to': '휴대전화'}
    write_scenario('grades', '성적.txt', csv_bytes(recs, 'utf-16-le', '\t', b'\xff\xfe'), recs[0], 1, rows, opts)


def course():
    """UTF-8 CSV with BOM for e-mail: a subject, an emoji (fine in e-mail), a domain slip,
    mailto:, a missing @, an empty cell, the same address in capitals, a quoted comma."""
    recs = [['이름', '이메일', '과정', '수료일'],
            ['김민지', 'minji@naver.com', '엑셀 기초', '2026-03-02'],
            ['이도윤', 'doyun@gmail.con', '파이썬 입문', '2026-03-03'],
            ['박서아', 'mailto:seoa@daum.net', '엑셀 기초', '2026-03-02'],
            ['최하준', 'hajun.naver.com', '데이터 분석', '2026-03-04'],
            ['정유나', '', '엑셀 기초', '2026-03-02'],
            ['김민지', 'MINJI@NAVER.COM', '엑셀 기초', '2026-03-02'],
            ['윤서', 'yunseo@hanmail.net', '데이터 분석, 심화', '2026-03-05']]
    rows = [(i + 2, r) for i, r in enumerate(recs[1:])]
    opts = {'template': '{이름}님, {과정} 과정을 {수료일}에 마쳤어요 🎉\n수료증은 {과정}과/와 함께 첨부 파일로 보내 드려요.',
            'subject': '[수료 안내] {이름}님 {과정} 과정을 마쳤어요', 'channel': 'email', '_to': '이메일'}
    write_scenario('course', '수료.csv', csv_bytes(recs, 'utf-8', bom=b'\xef\xbb\xbf'), recs[0], 1, rows, opts)


def booking():
    """An HTML table saved as .xls in CP949 (how many Korean web services export); an emoji
    in the template; a column the list lacks; (으)로 after ㄹ, a vowel and other consonants."""
    recs = [['고객명', '핸드폰', '예약일', '지점'],
            ['똠이', '010-7777-8888', '3월 7일', '강남'],
            ['김수', '010-8888-9999', '3월 8일', '홍대'],
            ['이별', '010-9999-0000', '3월 9일', '서울'],
            ['박은', '016-123-4567', '3월 9일', '을지로']]
    cells = lambda r, tag: ''.join(f'<{tag}>{v}</{tag}>' for v in r)
    html = ('<html><head><meta http-equiv="Content-Type" content="text/html; charset=euc-kr"></head>'
            '<body><table border="1">\r\n<tr>' + cells(recs[0], 'th') + '</tr>\r\n'
            + ''.join('<tr>' + cells(r, 'td') + '</tr>\r\n' for r in recs[1:]) + '</table></body></html>\r\n')
    rows = [(i + 2, r) for i, r in enumerate(recs[1:])]
    opts = {'template': '{고객명}님, {예약일} 예약을 확인했어요❤️ 담당 {담당자}. {지점}(으)로 오세요.',
            'channel': 'sms', '_to': '핸드폰'}
    write_scenario('booking', '예약.xls', html.encode('cp949'), recs[0], 1, rows, opts)


def notice():
    """UTF-8 CSV without BOM: a long notice (LMS), one over 2,000 bytes, a subject over 40
    bytes, a cell with a line break, a no-break space and an en dash (not in CP949), an
    empty cell, a default value."""
    filler = ('이번 달 안내 사항을 정리해 보내 드려요. 일정은 바뀔 수 있으니 변경 사항이 있으면 다시 알려 드릴게요. '
              '궁금한 점은 사무실로 전화 주세요.')
    recs = [['이름', '번호', '메모', '반'],
            ['가나', '010-1000-2000', '짧은 메모', '1반'],
            ['다라', '010-1000-2001', '줄 바꿈이\n있는 메모', ''],
            ['마바', '010-1000-2002', '공백\u00a0문자와 9–10시', '2반'],
            ['사아', '010-1000-2003', '가' * 1000, '3반'],
            ['자차', '010-1000-2004', '', '1반']]
    rows = [(i + 2, r) for i, r in enumerate(recs[1:])]
    opts = {'template': '안녕하세요 {이름}님({반|미정}).\n{메모}\n\n' + filler,
            'subject': '{이름}님께 드리는 이번 달 안내 사항 정리본입니다', 'channel': 'sms', '_to': '번호'}
    write_scenario('notice', '안내.csv', csv_bytes(recs, 'utf-8', eol='\n'), recs[0], 1, rows, opts)


def numbers():
    """Particles after numbers, dates, times, Latin letters, Hanja, brackets and quotes; the
    four commonest pairs in the bracket notation too."""
    vals = ['3', '2', '10', '1', '3.5', '100000000', '1000000000000', '50,000', '1,234', '0',
            '010-1234-5670', 'Smith', 'KT', 'URL', 'iPhone', '金', '김민수(3반)', '(주)한빛',
            '‘사과’', '한별', '한솔', '민수',
            '2026-03-05', '2026. 3. 5.(목)', '26-12-20', '3/5', '15/20', '2026-13-05', '2026-12', '20260305',
            '14:05', '14:00', '14:05:30', '3/5 14:30', 'NAVER', 'SAMSUNG', 'KIM MIN SUK', 'LG CNS', 'HTML', '10KG',
            '[요가]', '김민수[3반]', '김민수 (3반)', '1기: (수영)']
    recs = [['값', '번호']] + [[v, f'010-2000-{1000 + i}'] for i, v in enumerate(vals)]
    rows = [(i + 2, r) for i, r in enumerate(recs[1:])]
    opts = {'template': '{값}이/가 {값}을/를 {값}은/는 {값}과/와 {값}(으)로 {값}(이)나 {값}아/야\n'
                        '{값}(이)가 {값}(을)를 {값}(은)는 {값}(와)과',
            'channel': 'sms', '_to': '번호'}
    write_scenario('numbers', '숫자.csv', csv_bytes(recs, 'utf-8'), recs[0], 1, rows, opts)


def main():
    if os.path.isdir(OUT):
        shutil.rmtree(OUT)
    os.makedirs(OUT)
    for scenario in (school, points, grades, course, booking, notice, numbers):
        scenario()
    print(f'mailmerge fixtures: 7 scenarios in {OUT}')


if __name__ == '__main__':
    main()
