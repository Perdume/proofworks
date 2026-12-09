#!/usr/bin/env python3
"""Three fixture schools for proctor (R5-01): 여유 (easy), 빠듯 (tight), 불가능 (impossible).

Writes crates/proctor/tests/fixtures/<name>.json (the problem JSON) and, with openpyxl,
<name>.xlsx (the same school in the template's three sheets, written by an independent
writer so the import path is tested against it). Deterministic: same output every run.

    python3 research/proctor/fixtures.py            # write
    python3 research/proctor/fixtures.py --check    # fail if the committed files differ
"""
import io, json, os, random, sys, zipfile

ROOT = os.path.normpath(os.path.join(os.path.dirname(os.path.abspath(__file__)), '..', '..'))
OUT = os.path.join(ROOT, 'crates', 'proctor', 'tests', 'fixtures')
SURNAMES = '김이박최정강조윤장임한오서신권황안송류전홍고문양손배백허유남심노하곽성차주우구민진나지엄채원천방공현함변염여추도석선설마길연위표명기반왕금옥육인맹제모탁국어은편용'
GIVEN = ['민준', '서연', '지호', '유나', '도윤', '하은', '시우', '지아', '예준', '수아', '주원', '채원', '건우', '다은', '현우', '서윤',
         '우진', '지유', '준서', '하린', '민재', '은서', '태윤', '소율', '승현', '예린', '정우', '수빈', '동현', '가은', '재윤', '나연',
         '성민', '혜진', '영호', '미경', '상훈', '은정', '진우', '선영', '형준', '보람', '태희', '정민', '승우', '다인', '경수', '윤희']
TIMES = {'1': ['09:00', '09:50'], '2': ['10:10', '11:00'], '3': ['11:20', '12:10'], '4': ['13:00', '13:50']}


def names(n, rng):
    seen, out = set(), []
    while len(out) < n:
        nm = rng.choice(SURNAMES) + rng.choice(GIVEN)
        if nm not in seen:
            seen.add(nm)
            out.append(nm)
    return out


def school(name, seed, grades, classes, assistant_grades, staff, days, periods, plan, halls, rules, offs, reduce):
    rng = random.Random(seed)
    # teachers: subject departments
    subjects = []
    for subj, n in staff:
        subjects += [subj] * n
    people = names(len(subjects), rng)
    rooms = [{'name': f'{g}-{c}', 'grade': g, 'chief': 1, 'assistant': 1 if g in assistant_grades else 0}
             for g in range(1, grades + 1) for c in range(1, classes + 1)]
    # homerooms: one teacher per class, not from the small departments
    order = list(range(len(people)))
    rng.shuffle(order)
    homeroom = {}
    for room, t in zip([r['name'] for r in rooms], order):
        homeroom[t] = room
    teachers = []
    for i, (nm, subj) in enumerate(zip(people, subjects)):
        t = {'name': nm, 'subjects': [subj]}
        if i in homeroom:
            t['homeroom'] = homeroom[i]
        teachers.append(t)
    for i, r in reduce:
        teachers[i]['reduce'] = r
    for i, o in offs:
        teachers[i]['off'] = o
    exams = []
    for d, date in enumerate(days):
        for p in range(1, periods + 1):
            for g in range(1, grades + 1):
                s = plan(d, p, g)
                if s:
                    exams.append({'day': date, 'period': p, 'grade': g, 'subject': s})
    return {'title': f'{name} 2학기 기말고사', 'year': int(days[0][:4]), 'exams': exams, 'times': TIMES, 'rooms': rooms, 'halls': halls,
            'teachers': teachers, 'rules': rules}


def easy():
    # middle school: 3 grades x 6 classes, one proctor a room, two corridors; 4 days x 3 periods
    staff = [('국어', 5), ('수학', 5), ('영어', 5), ('사회', 4), ('과학', 5), ('도덕', 2), ('역사', 2), ('기술가정', 3), ('체육', 4),
             ('음악', 2), ('미술', 2), ('정보', 1), ('한문', 1), ('진로', 1)]
    table = [
        [['국어', '수학', '영어'], ['과학', '국어', '수학'], ['도덕', '사회', '과학']],
        [['수학', '영어', '국어'], ['영어', '과학', '사회'], ['사회', '역사', '']],
        [['과학', '국어', '수학'], ['역사', '도덕', '영어'], ['기술가정', '기술가정', '역사']],
        [['정보', '한문', '기술가정'], ['한문', '수학', '도덕'], ['', '', '']],
    ]
    plan = lambda d, p, g: table[d][p - 1][g - 1]
    days = ['2026-12-14', '2026-12-15', '2026-12-16', '2026-12-17']
    halls = [{'name': '1층 복도', 'grades': [1], 'count': 1}, {'name': '2층 복도', 'grades': [2, 3], 'count': 1}]
    rules = {'own_subject': 'slot', 'homeroom': True, 'max_per_day': 2, 'max_consecutive': 2}
    offs = [(3, ['12/15']), (10, ['12/16 1교시', '12/17']), (20, ['1교시'])]
    reduce = [(0, 50), (7, 50), (15, 100)]
    return school('여유중학교', 11, 3, 6, [], staff, days, 3, plan, halls, rules, offs, reduce)


def tight():
    # high school: 3 grades x 10 classes, grade 1 with a second proctor, three corridors;
    # 5 days x 3 periods, at most 2 a day and 2 in a row; a subject's teachers stay away
    # from the grade sitting it (rule 'grade'): 68 teachers for 43 posts a period
    staff = [('국어', 10), ('수학', 11), ('영어', 10), ('사회', 8), ('과학', 10), ('한국사', 2), ('체육', 6), ('음악', 1), ('미술', 2),
             ('기술가정', 2), ('정보', 2), ('제2외국어', 2), ('한문', 1), ('진로', 1)]
    g1 = ['국어', '수학', '영어', '사회', '과학', '한국사', '정보', '기술가정', '국어', '수학', '영어', '과학', '사회', '', '']
    g2 = ['영어', '국어', '수학', '과학', '사회', '제2외국어', '국어', '수학', '영어', '한문', '과학', '', '사회', '', '']
    g3 = ['수학', '영어', '국어', '', '과학', '사회', '수학', '', '영어', '국어', '', '과학', '', '', '']
    plan = lambda d, p, g: [g1, g2, g3][g - 1][d * 3 + p - 1]
    days = ['2026-12-14', '2026-12-15', '2026-12-16', '2026-12-17', '2026-12-18']
    halls = [{'name': '1층 복도', 'grades': [1], 'count': 1}, {'name': '2층 복도', 'grades': [2], 'count': 1}, {'name': '3층 복도', 'grades': [3], 'count': 1}]
    rules = {'own_subject': 'grade', 'homeroom': True, 'max_per_day': 2, 'max_consecutive': 2}
    offs = [(2, ['12/15']), (9, ['12/16 1,2교시']), (16, ['12/14']), (23, ['12/17 3교시']), (30, ['12/18'])]
    reduce = [(0, 50), (12, 30), (25, 100)]
    return school('빠듯고등학교', 22, 3, 10, [1], staff, days, 3, plan, halls, rules, offs, reduce)


def impossible():
    # the tight school in a week of training: ten more teachers away on 12/16
    p = tight()
    p['title'] = '빠듯고등학교 2학기 기말고사(연수 주간)'
    for i in [3, 5, 8, 11, 14, 19, 27, 33, 38, 41]:
        p['teachers'][i]['off'] = ['12/16']
    return p


def to_xlsx(p):
    import openpyxl
    wb = openpyxl.Workbook()
    ws = wb.active
    ws.title = '시험 시간표'
    grades = sorted({e['grade'] for e in p['exams']})
    ws.append(['날짜', '교시', '시작', '끝'] + [f'{g}학년' for g in grades])
    slots = sorted({(e['day'], e['period']) for e in p['exams']})
    import datetime
    last = None
    for day, period in slots:
        row = [datetime.date.fromisoformat(day) if day != last else None, f'{period}교시'] + TIMES[str(period)]
        last = day
        for g in grades:
            row.append(next((e['subject'] for e in p['exams'] if (e['day'], e['period'], e['grade']) == (day, period, g)), None))
        ws.append(row)
    for c in ws['A']:
        c.number_format = 'm"월" d"일"(aaa)'
    ws2 = wb.create_sheet('교사 명단')
    ws2.append(['이름', '과목', '담임', '감면(%)', '제외'])
    for t in p['teachers']:
        ws2.append([t['name'], ', '.join(t['subjects']), t.get('homeroom'), t.get('reduce'), ', '.join(t.get('off', [])) or None])
    ws3 = wb.create_sheet('고사실')
    ws3.append(['고사실', '학년', '정감독', '부감독'])
    for r in p['rooms']:
        ws3.append([r['name'], r['grade'], r['chief'], r['assistant']])
    for h in p['halls']:
        ws3.append([h['name'], ', '.join(str(g) for g in h['grades']), h['count'], None])
    buf = io.BytesIO()
    wb.save(buf)
    # openpyxl stamps the current time into docProps/core.xml: rewrite it fixed so the
    # committed file is reproducible
    src = zipfile.ZipFile(io.BytesIO(buf.getvalue()))
    out = io.BytesIO()
    with zipfile.ZipFile(out, 'w', zipfile.ZIP_DEFLATED) as z:
        for info in src.infolist():
            data = src.read(info.filename)
            if info.filename == 'docProps/core.xml':
                import re
                data = re.sub(rb'<dcterms:(created|modified)([^>]*)>[^<]*<', rb'<dcterms:\1\2>2026-12-01T00:00:00Z<', data)
            zi = zipfile.ZipInfo(info.filename, date_time=(2026, 12, 1, 0, 0, 0))
            zi.compress_type = zipfile.ZIP_DEFLATED
            z.writestr(zi, data)
    return out.getvalue()


def main():
    check = '--check' in sys.argv
    bad = []
    for name, f in [('easy', easy), ('tight', tight), ('impossible', impossible)]:
        p = f()
        files = {f'{name}.json': (json.dumps(p, ensure_ascii=False, indent=1) + '\n').encode()}
        if name != 'impossible':
            files[f'{name}.xlsx'] = to_xlsx(p)
        for fn, data in files.items():
            path = os.path.join(OUT, fn)
            if check:
                if not os.path.exists(path) or open(path, 'rb').read() != data:
                    bad.append(fn)
            else:
                os.makedirs(OUT, exist_ok=True)
                open(path, 'wb').write(data)
        posts = None
    if bad:
        sys.exit('proctor fixtures differ from research/proctor/fixtures.py: ' + ', '.join(bad))
    print('proctor fixtures: ' + ('match' if check else 'written'))


main()
