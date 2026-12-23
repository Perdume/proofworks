#!/usr/bin/env python3
"""Files as schools keep them, one oddity each, and what blockplan and proctor make of them.

    python3 oddfiles.py [registration] [headings] [form] [roster] [staff] [rules] [cli]

Every case is the same small made-up school (schools.py S, seed 1) written another way, so
what should come out is known. A line starts with
    ✓  read as a person would read it
    △  not read so, and the program says something about it
    ✗  not read so, and nothing is said: the case a school would not notice
The numbers in brackets are the findings of README.md.
"""
import collections
import datetime
import json
import os
import subprocess
import sys
import tempfile

import schools as S

ROOT = os.path.join(os.path.dirname(os.path.abspath(__file__)), '../..')
BLOCKPLAN = os.path.join(ROOT, 'target/release/blockplan')
PROCTOR = os.path.join(ROOT, 'target/release/proctor')
TMP = tempfile.TemporaryDirectory()
TALLY = collections.Counter()


def tmp(name):
    return os.path.join(TMP.name, name)


def run(*args):
    p = subprocess.run(args, capture_output=True, text=True)
    return p.returncode, p.stdout, (p.stderr or '').strip()


def line(ok, said, no, name, got):
    mark = '✓' if ok else '△' if said else '✗'
    TALLY[mark] += 1
    note = f' | {said[:150]}' if said and not ok else ''
    print(f'{mark} {f"({no}) " if no else ""}{name}: {got}{note}', flush=True)


school = S.school('S', 1)
g2, g1 = school.grades[2], school.grades[1]
MARKS = S.marks_rows(g2)
HEAD, BODY = MARKS[0], MARKS[1:]
COUNTS = g2.counts()
WANT = (len(g2.students), sum(COUNTS.values()), len(COUNTS))


def importing(no, name, sheets):
    """A registration workbook: students, choices and courses against the real ones."""
    S.write_xlsx(tmp('r.xlsx'), sheets if isinstance(sheets[0], tuple) else [('수강신청', sheets)])
    rc, out, err = run(BLOCKPLAN, 'import', tmp('r.xlsx'), '--json')
    j = json.loads(out)
    if rc:
        return line(False, j.get('error', err), no, name, f'읽지 못함(exit {rc})')
    q = j['registration']
    got = (q['students'], q['choices'], len(q['courses']))
    said = ' / '.join([*j['table']['warnings'], *q['warnings']])
    odd = [c['name'] for c in q['courses'] if c['name'] not in COUNTS][:3]
    line(got == WANT, said, no, name, f'학생 {got[0]}/{WANT[0]}, 선택 {got[1]}/{WANT[1]}, 과목 {got[2]}/{WANT[2]}'
         + (f' (없는 과목 {", ".join(odd)} …)' if odd else ''))


def column(heading, cell):
    """The marks table with one more column after the name."""
    return [HEAD[:2] + [heading] + HEAD[2:]] + [r[:2] + [cell(i)] + r[2:] for i, r in enumerate(BODY)]


def registration():
    classes = range(1, S.SIZES['S'][0] + 1)
    of = {c: [r for r in BODY if r[0][1:3] == f'{c:02d}'] for c in classes}
    count = lambda rows: [sum(1 for r in rows if r[i]) for i in range(2, len(HEAD))]
    importing(0, '그대로', MARKS)
    importing(2, '맨 아래 합계 줄, 말이 학번 칸에', MARKS + [['합계', ''] + count(BODY)])
    importing(0, '맨 아래 합계 줄, 말이 이름 칸에', MARKS + [['', '합계'] + count(BODY)])
    importing(2, '반마다 소계 줄', [HEAD] + [r for c in classes for r in of[c] + [[f'{c}반 소계', ''] + count(of[c])]])
    importing(2, '머리글 아래 신청 인원 줄', [HEAD, ['신청 인원', ''] + count(BODY)] + BODY)
    importing(4, '진로희망 열', column('진로희망', lambda i: ('의사', '교사', '공무원', '미정')[i % 4]))
    importing(4, '계열 열', column('계열', lambda i: ('자연', '인문')[i % 2]))
    importing(4, '담임 열', column('담임', lambda i: '김하늘'))
    importing(5, '이수학점 열(12)', [HEAD + ['이수학점']] + [r + [12] for r in BODY])
    importing(0, '신청과목수 열', [HEAD + ['신청과목수']] + [r + [r[2:].count('O')] for r in BODY])
    importing(6, '선택 하나에 한 줄, 과목명 앞에 교과군 열',
              [['학년', '반', '번호', '성명', '교과군', '과목명', '학점']]
              + [[2, s.klass, s.no, s.name, '탐구', c, 3] for s in g2.students for c in s.courses()])
    importing(8, '반마다 시트 하나', [(f'2-{c}', [HEAD] + of[c]) for c in classes])
    importing(8, '표지 시트가 먼저', [('안내', [['2학년 수강신청 결과입니다'], ['문의: 교육과정부']]), ('수강신청', MARKS)])
    importing(13, '아무것도 고르지 않은 학생 두 명', [HEAD] + [r[:2] + [''] * (len(r) - 2) if i in (5, 50) else r for i, r in enumerate(BODY)])


def headings():
    form = S.form_rows(g2)
    for h in ('학번', '학 번', '학번(5자리)', '학번 (예: 20101)', '학번\n(5자리)', '학년/반/번호', '학년반번호'):
        importing(7 if len(h) > 3 else 0, f'표의 학번 칸이 {h!r}', [[h, '이름'] + HEAD[2:]] + BODY)
    for a, b in (('1. 학번', '2. 이름'), ('학번을 입력하세요', '이름을 입력하세요'), ('학번(필수)', '성명(필수)'),
                 ('본인의 학번을 쓰세요. (예: 20315)', '본인의 이름을 쓰세요.')):
        importing(0 if a[0] == '1' else 7, f'설문의 학번 질문이 {a!r}', [[form[0][0], a, b] + form[0][3:]] + form[1:])


def form():
    rows = S.form_rows(g2)
    head = [rows[0][0], '학번', '이름'] + rows[0][3:]

    def said(f):
        return [head] + [r[:3] + [', '.join(f(i, c) for c in r[3].split(', '))] for i, r in enumerate(rows[1:])]
    importing(0, '구글 설문, 질문이 학번과 이름', [head] + rows[1:])
    importing(9, '개인정보 동의 질문', [head[:3] + ['개인정보 수집에 동의하십니까?'] + head[3:]] + [r[:3] + ['예, 동의합니다'] + r[3:] for r in rows[1:]])
    importing(9, '건의 사항 질문', [head + ['건의 사항']] + [r + ['과목을 늘려 주세요' if i % 9 == 0 else ''] for i, r in enumerate(rows[1:])])
    spare = g2.groups[0].courses
    importing(9, '예비 1, 예비 2 열', [['학번', '이름', *[f'{i}지망' for i in range(1, 5)], '예비 1', '예비 2']]
              + [[s.id, s.name, *s.courses(), *[c for c in spare if c not in s.courses()][:2]] for s in g2.students])
    importing(9, '답 일부에만 (3학점)', said(lambda i, c: c + '(3학점)' if i % 7 == 0 else c))
    importing(9, '보기 안에 쉼표', said(lambda i, c: c + '(실험, 실습 포함)' if c == '화학' else c))


def roster():
    st = g1.students
    of = collections.defaultdict(list)
    for s in st:
        of[s.klass].append(s)

    def reading(no, name, sheets):
        S.write_xlsx(tmp('m.xlsx'), sheets if isinstance(sheets[0], tuple) else [('명단', sheets)])
        rc, out, err = run(BLOCKPLAN, 'exam-roster', tmp('m.xlsx'), '--common', '공통국어1,공통수학1', '-o', tmp('m.exam'))
        if rc:
            return line(False, err, no, name, f'읽지 못함(exit {rc})')
        got = [s['id'] for s in json.load(open(tmp('m.exam')))['students']]
        said = ' / '.join(x for x in out.splitlines() if x.startswith('참고'))
        line(sorted(got) == sorted(s.id for s in st), said, no, name, f'학생 {len(got)}/{len(st)}, 학번 {", ".join(got[:2])} …')
    most = max(map(len, of.values()))
    reading(0, '학번·성명', S.roster_rows(g1))
    reading(2, '맨 아래 계 줄', S.roster_rows(g1) + [['계', len(st)]])
    reading(8, '반마다 시트 하나', [(f'1-{c}', [['학번', '성명']] + [[s.id, s.name] for s in of[c]]) for c in of])
    reading(10, '명렬표(반을 옆으로)', [[x for c in of for x in (f'1학년 {c}반', '')], ['번호', '성명'] * len(of)]
            + [[x for c in of for x in ((of[c][i].no, of[c][i].name) if i < len(of[c]) else ('', ''))] for i in range(most)])
    reading(10, '학년반 한 칸(1-3)과 번호', [['학년반', '번호', '성명']] + [[f'1-{s.klass}', s.no, s.name] for s in st])
    reading(10, '학년 없이 반·번호·성명', [['반', '번호', '성명']] + [[s.klass, s.no, s.name] for s in st])


def staff():
    def reading(no, name, rows, want):
        S.write_xlsx(tmp('t.xlsx'), [('교사', rows)])
        rc, out, err = run(PROCTOR, 'read', tmp('t.xlsx'))
        if rc:
            return line(False, err, no, name, f'읽지 못함(exit {rc})')
        j = json.loads(out)
        got = [(t['name'], ','.join(t['subjects']), t['homeroom']) for t in j['teachers']]
        line(got == want, ' / '.join(j['warnings']), no, name, ' '.join(map(str, got[:2])))
    day = datetime.date
    want = [('김하늘', '국어', '2-3'), ('이바다', '수학', '1-10')]
    head = ['성명', '교과', '담임']
    reading(0, '성명·교과·담임', [head, ['김하늘', '국어', '2-3'], ['이바다', '수학', '1-10']], want)
    reading(12, '담임 칸을 엑셀이 날짜로 바꿈', [head, ['김하늘', '국어', day(2026, 2, 3)], ['이바다', '수학', day(2026, 1, 10)]], want)
    reading(12, '담임학년과 담임반 두 열', [['성명', '교과', '담임학년', '담임반'], ['김하늘', '국어', 2, 3], ['이바다', '수학', 1, 10]], want)
    reading(12, '교과가 묶음의 첫 줄에만', [['교과', '성명', '담임'], ['국어', '김하늘', '2-3'], ['', '이바다', '1-10']],
            [('김하늘', '국어', '2-3'), ('이바다', '국어', '1-10')])
    reading(12, '머리글이 9번째 줄', [[f'안내 {i}'] for i in range(8)] + [head, ['김하늘', '국어', '2-3'], ['이바다', '수학', '1-10']], want)


def rules():
    """Rules that ask for a match between a teacher's cell and an exam or a room."""
    def solved(p):
        json.dump(p, open(tmp('p.json'), 'w'), ensure_ascii=False)
        for seed in range(20):
            yield json.loads(run(PROCTOR, 'solve', tmp('p.json'), '--json', '--seed', str(seed))[1])
    base = {'homeroom': True, 'own_subject': 'slot', 'max_per_day': 2, 'max_consecutive': 2}
    dep = {'공통국어1': '국어', '공통수학1': '수학', '공통영어1': '영어', '통합사회1': '사회', '통합과학1': '과학', '한국사1': '역사'}
    exams = [{'day': f'2026-12-{15 + i // 2}', 'period': 1 + i % 2, 'grade': 1, 'subject': s} for i, s in enumerate(dep)]
    for no, name, call in ((3, '교사 과목이 교과 이름(국어, 수학 …), 시험은 공통국어1, 통합사회1 …', lambda s: dep[s]),
                           (0, '교사 과목이 시험 이름과 같음', lambda s: s)):
        teachers = [{'name': f'{d} 교사', 'subjects': [call(s)]} for s, d in dep.items()]
        own, said = 0, ''
        for j in solved({'exams': exams, 'rooms': [{'name': '1-1', 'grade': 1, 'chief': 1, 'assistant': 1}], 'teachers': teachers, 'rules': base}):
            own += sum(1 for d in j['duties'] if d['slot'] == d['teacher'])
            said = ' / '.join(j['warnings'])
        line(own == 0, said, no, name, f'자기 과목 시간에 감독 {own}번 / 20판')
    exams = [{'day': '2026-12-15', 'period': k, 'grade': g, 'subject': s} for k, s in ((1, '국어'), (2, '수학'), (3, '영어')) for g in (1, 2, 3)]
    rooms = ['2-3', '1-10', '3-1']
    for no, cell in ((0, '2-3'), (0, '2학년 3반'), (12, '2026-02-03'), (12, '2')):
        teachers = [{'name': '담임', 'subjects': ['미술'], 'homeroom': cell}] + [{'name': f'교사 {i}', 'subjects': ['음악']} for i in range(3)]
        own, said = 0, ''
        for j in solved({'exams': exams, 'rooms': [{'name': r, 'grade': int(r[0]), 'chief': 1, 'assistant': 0} for r in rooms], 'teachers': teachers,
                         'rules': {**base, 'max_per_day': 3, 'max_consecutive': 3}}):
            own += sum(1 for d in j['duties'] if d['teacher'] == 0 and rooms[d['place']] == '2-3')
            said = ' / '.join(j['warnings'])
        line(own == 0, said, no, f'2-3 담임의 담임 칸이 {cell!r}', f'자기 반 고사실 감독 {own}번 / 20판')


def cli():
    """Options with a time limit that is not a whole number, and four-digit student ids."""
    S.write_xlsx(tmp('r.xlsx'), [('수강신청', MARKS)])
    run(BLOCKPLAN, 'import', tmp('r.xlsx'), '--rooms', '4', '-o', tmp('2.json'))
    run(BLOCKPLAN, 'solve', tmp('2.json'), '--seconds', '3', '-o', tmp('2.plan'))
    run(BLOCKPLAN, 'exam-draft', tmp('2.json'), '--days', '4', '-o', tmp('2.exam'))
    run(BLOCKPLAN, 'exam-solve', tmp('2.exam'), '--seconds', '2', '-o', tmp('2.tt'))
    for sec in ('2', '1.5'):
        no = 1 if '.' in sec else 0
        rc, out, err = run(BLOCKPLAN, 'solve', tmp('2.json'), '--keep', tmp('2.plan'), '--seconds', sec, '--json')
        line('keep' in json.loads(out), err, no, f'solve --keep --seconds {sec}', f'앞 편성을 {"지킴" if "keep" in json.loads(out) else "지키지 않음"}')
        rc, out, err = run(BLOCKPLAN, 'exam-solve', tmp('2.exam'), '--start', tmp('2.tt'), '--seconds', sec, '--json')
        begun = json.loads(out)['started'] is not None
        line(begun, err, no, f'exam-solve --start --seconds {sec}', f'앞 시간표에서 출발{"함" if begun else "하지 않음"}')
        rc, out, err = run(BLOCKPLAN, 'whatif', tmp('2.json'), tmp('2.plan'), '--seconds', sec, '--json')
        j = json.loads(out)  # exit 1 is also "choices are left out", so look for the error itself
        line('trials' in j, j.get('error', err), no, f'whatif --seconds {sec}', f'바꿔 본 것 {len(j.get("trials", []))}가지')
        rc, out, err = run(BLOCKPLAN, 'exam-rooms', tmp('2.exam'), tmp('2.tt'), '--seconds', sec)
        line(rc == 0, err or out.strip(), no, f'exam-rooms --seconds {sec}', '배정함' if rc == 0 else '배정하지 못함')
    S.write_xlsx(tmp('r4.xlsx'), [('수강신청', S.marks_rows(g2, id_style='four'))])
    run(BLOCKPLAN, 'import', tmp('r4.xlsx'), '--rooms', '4', '-o', tmp('4.json'))
    run(BLOCKPLAN, 'exam-draft', tmp('4.json'), '--days', '4', '-o', tmp('4.exam'))
    run(BLOCKPLAN, 'exam-solve', tmp('4.exam'), '--seconds', '2', '-o', tmp('4.tt'))
    rc, out, err = run(BLOCKPLAN, 'exam-rooms', tmp('4.exam'), tmp('4.tt'), '--seconds', '2')
    line(rc == 0, ' '.join(out.split()) or err, 11, '네 자리 학번(2315)으로 고사실 배정', '배정함' if rc == 0 else '배정하지 못함')


PARTS = {f.__name__: f for f in (registration, headings, form, roster, staff, rules, cli)}
if __name__ == '__main__':
    for part in sys.argv[1:] or PARTS:
        print(f'--- {part}', flush=True)
        PARTS[part]()
    print(f'읽은 대로 {TALLY["✓"]}, 말해 주고 다르게 {TALLY["△"]}, 말없이 다르게 {TALLY["✗"]}')
