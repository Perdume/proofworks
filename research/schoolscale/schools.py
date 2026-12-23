#!/usr/bin/env python3
"""Made-up high schools under 고교학점제, in the files a school keeps them in.

    python3 schools.py                      # the sizes, one line each
    python3 schools.py M --seed 3 --out DIR # one school's files

A school is three grades of classes with their course lists (2022 개정 교육과정 names, the
선택군 and 택N of real 2025/2026 school curriculum tables, see README.md), registrations
drawn student by student from what science, humanities and arts students tend to choose,
classrooms, special rooms and a staff list. The same seed gives the same school.

`planted=True` draws the registration from a hidden block plan instead, so a plan that
leaves no choice out is known to exist. `tight=True` has no classroom, lab or teacher to
spare: as many as the sections need when they spread evenly.
"""
import argparse
import csv
import io
import os
import random
from dataclasses import dataclass, field

# ---------------------------------------------------------------- what schools offer
# name: (교과, weight for 자연, 인문, 예체능·기타 students)
G2 = {
    '물리학': ('물리', 6.0, 0.5, 0.8),
    '화학': ('화학', 7.0, 0.8, 1.0),
    '생명과학': ('생물', 7.5, 2.5, 3.0),
    '지구과학': ('지구과학', 5.0, 2.8, 3.0),
    '사회와 문화': ('일반사회', 1.8, 7.0, 6.0),
    '현대사회와 윤리': ('윤리', 1.2, 5.5, 5.0),
    '세계시민과 지리': ('지리', 1.0, 4.5, 3.5),
    '일본어': ('일본어', 1.0, 3.5, 5.0),
    '정보': ('정보', 3.0, 1.0, 1.5),
    '세계사': ('역사', 0.5, 3.5, 2.0),
    '경제': ('일반사회', 0.8, 2.4, 1.2),
    '중국어': ('중국어', 0.6, 2.2, 2.4),
    '기술·가정': ('기술·가정', 1.0, 2.0, 4.0),
    '한문': ('한문', 0.6, 1.4, 1.8),
    '법과 사회': ('일반사회', 0.5, 3.0, 1.5),
    '윤리와 사상': ('윤리', 0.5, 2.6, 1.6),
    '역사로 탐구하는 현대 세계': ('역사', 0.4, 1.8, 1.4),
    '생활과학 탐구': ('기술·가정', 0.6, 1.2, 2.6),
}
G3 = {
    '역학과 에너지': ('물리', 5.0, 0.3, 0.5),
    '물질과 에너지': ('화학', 6.0, 0.5, 0.6),
    '세포와 물질대사': ('생물', 6.5, 1.5, 1.6),
    '지구시스템과학': ('지구과학', 4.5, 2.4, 2.4),
    '미적분Ⅱ': ('수학', 6.5, 0.8, 0.6),
    '기하': ('수학', 5.0, 0.5, 0.4),
    '사회문제 탐구': ('일반사회', 1.2, 6.0, 5.5),
    '윤리문제 탐구': ('윤리', 0.9, 5.0, 4.5),
    '한국지리 탐구': ('지리', 0.8, 4.6, 3.6),
    '동아시아 역사 기행': ('역사', 0.5, 3.4, 2.2),
    '정치': ('일반사회', 0.4, 3.0, 1.4),
    '인공지능 기초': ('정보', 3.4, 1.0, 1.6),
    '주제 탐구 독서': ('국어', 1.6, 4.0, 2.6),
    '영미 문학 읽기': ('영어', 1.6, 3.6, 2.2),
    '일본 문화': ('일본어', 0.8, 2.8, 4.2),
    '중국 문화': ('중국어', 0.4, 1.8, 2.0),
    '한문 고전 읽기': ('한문', 0.5, 1.2, 1.6),
    '도시의 미래 탐구': ('지리', 0.5, 1.8, 1.6),
    '지식 재산 일반': ('기술·가정', 0.7, 1.0, 2.4),
}
ARTS = {'음악 감상과 비평': '음악', '미술 창작': '미술'}
LIFE = {'인간과 심리': '진로', '교육의 이해': '진로', '운동과 건강': '체육', '음악과 미디어': '음악', '미술과 매체': '미술'}
COMMON = {
    1: {'공통국어1': '국어', '공통수학1': '수학', '공통영어1': '영어', '한국사1': '역사', '통합사회1': '일반사회', '통합과학1': '물리'},
    2: {'문학': '국어', '대수': '수학', '영어Ⅰ': '영어'},
    3: {'화법과 언어': '국어', '확률과 통계': '수학', '영어 독해와 작문': '영어'},
}
SCIENCE_LAB = {'물리', '화학', '생물', '지구과학'}
# no written exam: 예체능·교양, and the 융합선택 courses schools grade by 수행평가 alone
NO_PAPER = set(ARTS) | set(LIFE) | {'지식 재산 일반', '생활과학 탐구', '역사로 탐구하는 현대 세계', '사회문제 탐구',
                                     '윤리문제 탐구', '일본 문화', '중국 문화', '한문 고전 읽기'}

SURNAMES = list(zip(
    '김이박최정강조윤장임한오서신권황안송전홍유고문양손배백허남심노하곽성차주우구민',
    [215, 147, 84, 47, 43, 24, 21, 21, 20, 17, 16, 15, 15, 14, 14, 14, 14, 14, 11, 11, 10, 9, 9, 9, 9, 8, 7, 6, 5, 5, 5, 4, 4, 4, 4, 4, 4, 4, 3]))
GIVEN = ('민준 서준 도윤 예준 시우 하준 지호 주원 지후 준우 도현 준서 건우 우진 선우 서진 연우 유준 정우 승우 '
         '서연 서윤 지우 서현 하은 하윤 민서 지유 윤서 채원 수아 지민 지아 지윤 은서 다은 예은 수빈 소율 예린 '
         '현우 지훈 승현 민재 동현 시윤 은우 재윤 유진 수현 가은 나은 예원 시은 유나 하린 채은 윤아 소윤 현서').split()

SIZES = {  # classes a grade, students a class, electives offered in 2학년 / 3학년
    'XS': (2, 15, 6, 7),     # a rural school of ninety
    'S': (4, 20, 9, 10),
    'M': (7, 24, 12, 14),    # near the 2026 average class (23.1)
    'L': (10, 26, 14, 16),
    'XL': (12, 30, 16, 18),
    'XXL': (15, 33, 18, 19),  # an overcrowded new town
    'MAX': (18, 34, 18, 19),
}


# ---------------------------------------------------------------- the school
@dataclass
class Student:
    id: str
    name: str
    klass: int
    no: int
    track: int
    picks: dict = field(default_factory=dict)  # group name -> courses

    def courses(self):
        return [c for g in self.picks.values() for c in g]


@dataclass
class Group:
    name: str
    pick: int
    courses: list


@dataclass
class Grade:
    grade: int
    groups: list
    students: list
    max: int
    min: int
    rooms: int          # classrooms a block
    labs: list          # (name, rooms, courses)
    teachers: list      # (name, courses, max sections, blocks or None)
    area: dict          # course -> 교과
    planted: list = None  # hidden sections (course, block) when planted

    def counts(self):
        n = {}
        for s in self.students:
            for c in s.courses():
                n[c] = n.get(c, 0) + 1
        return n


@dataclass
class School:
    size: str
    seed: int
    title: str
    grades: dict
    staff: list         # dicts of the 교사 명단 columns
    parents: list


def name_of(r):
    s = r.choices([x[0] for x in SURNAMES], [x[1] for x in SURNAMES])[0]
    return s + r.choice(GIVEN)


def take(r, items, weights, k):
    """k different items, drawn by weight."""
    got, items, weights = [], list(items), list(weights)
    for _ in range(k):
        x = r.random() * sum(weights)
        for i, w in enumerate(weights):
            x -= w
            if x < 0:
                break
        got.append(items.pop(i))
        weights.pop(i)
    return got


def roll(r, grade, classes, per):
    out = []
    for c in range(1, classes + 1):
        n = max(5, per + r.choice([-2, -1, -1, 0, 0, 0, 1, 1]))
        for i in range(1, n + 1):
            track = r.choices([0, 1, 2], [0.45, 0.40, 0.15])[0]
            out.append(Student(f'{grade}{c:02d}{i:02d}', name_of(r), c, i, track))
    return out


def sections(n, top):
    return -(-n // top) if n else 0


def make_grade(r, grade, classes, per, offered, table, pick, arts, planted, tight):
    names = list(table)[:offered]
    area = {c: table[c][0] for c in names}
    students = roll(r, grade, classes, per)
    small = per <= 16
    top = 20 if small else min(35, max(28, per + 3))
    low = 5 if small else 12
    main = Group(f'탐구·교양 (택{pick})', pick, names)
    hidden = None
    if planted:
        hidden = plant(r, students, main, table, top, low, pick)
    else:
        choose(r, students, main, table, low)
    groups = [main]
    if arts:
        g = Group('예술 (택1)' if arts is ARTS else '교양 (택1)', 1, list(arts))
        area.update(arts)
        for s in students:
            s.picks[g.name] = [r.choice(g.courses)]
        groups.append(g)
    n = {}
    for s in students:
        for c in s.picks[main.name]:
            n[c] = n.get(c, 0) + 1
    need = sum(sections(v, top) for v in n.values())
    lab = [c for c in names if area[c] in SCIENCE_LAB]
    nl = sum(sections(n.get(c, 0), top) for c in lab)
    spare = 0 if tight else 1
    if hidden:  # what the hidden plan uses, and no more
        rooms = max(sum(1 for _, b in hidden if b == x) for x in range(pick))
        labs = max(sum(1 for c, b in hidden if b == x and c in lab) for x in range(pick))
    else:
        rooms = max(-(-need // pick) + (spare if classes > 4 else 0), 2)
        labs = max(-(-nl // pick) + spare, 2 - (tight and classes < 5))
    labs = [('과학실', labs, lab)] if classes > 2 and len(lab) > 1 else []
    teachers = elective_teachers(r, n, area, names, top, pick, hidden, tight)
    return Grade(grade, groups, students, top, low, rooms, labs, teachers, area, hidden)


def choose(r, students, main, table, low):
    """Each student's picks by weight; a course with too few takers is closed and they pick
    again (the second registration a school runs)."""
    names = list(main.courses)
    for s in students:
        s.picks[main.name] = take(r, names, [table[c][1 + s.track] for c in names], main.pick)
    while True:
        n = {c: 0 for c in names}
        for s in students:
            for c in s.picks[main.name]:
                n[c] += 1
        shut = [c for c in names if n[c] < low]
        if not shut or len(names) - 1 < main.pick + 1:
            break
        gone = min(shut, key=lambda c: n[c])
        names.remove(gone)
        for s in students:
            p = s.picks[main.name]
            if gone in p:
                left = [c for c in names if c not in p]
                p[p.index(gone)] = take(r, left, [table[c][1 + s.track] for c in left], 1)[0]
    main.courses = names
    order = {c: i for i, c in enumerate(names)}
    for s in students:
        s.picks[main.name].sort(key=order.get)


def plant(r, students, main, table, top, low, pick):
    """A hidden plan first: sections in blocks by popularity, then each student one section a
    block with a seat left. A plan leaving nothing out exists: this one."""
    names = list(main.courses)
    per_block = -(-len(students) // int(top * 0.85)) + 1
    weight = {c: sum(table[c][1:]) for c in names}
    want = {c: max(1, round(per_block * pick * weight[c] / sum(weight.values()))) for c in names}
    slots = [[] for _ in range(pick)]
    for c in sorted(names, key=lambda c: -want[c]):
        for _ in range(want[c]):
            b = min(range(pick), key=lambda b: (len(slots[b]) >= per_block, slots[b].count(c), len(slots[b]), r.random()))
            slots[b].append(c)
    for _ in range(100):
        took = seat_students(r, students, main, table, top, pick, slots)
        thin = [(c, b) for (c, b), n in (took or {}).items() if n < low * sections(n, top)]
        if took and not thin:
            break
        if not took:  # seats too tight: one more section of the course asked for most
            b = min(range(pick), key=lambda b: len(slots[b]))
            slots[b].append(max(names, key=lambda c: weight[c] / (1 + slots[b].count(c))))
        for c, b in thin:  # a section that would stay under the smallest size is not opened
            slots[b].remove(c)
    else:
        raise SystemExit('no hidden plan found')
    main.courses = [c for c in names if any(x == c for x, _ in took)]
    return [(c, b) for (c, b), n in sorted(took.items(), key=lambda x: (x[0][1], names.index(x[0][0]))) for _ in range(sections(n, top))]


def seat_students(r, students, main, table, top, pick, slots):
    """Each student a course in every block, all different, while seats last: the takers of
    each (course, block), or None when someone finds no seat."""
    seats = [{c: slots[b].count(c) * top for c in slots[b]} for b in range(pick)]
    took = {}
    order = list(students)
    r.shuffle(order)
    for s in order:
        for _ in range(200):
            got = {}
            for b in r.sample(range(pick), pick):
                free = [c for c, k in seats[b].items() if k > 0 and c not in got.values()]
                if not free:
                    break
                got[b] = r.choices(free, [table[c][1 + s.track] for c in free])[0]
            if len(got) == pick:
                break
        else:
            return None
        for b, c in got.items():
            seats[b][c] -= 1
            took[c, b] = took.get((c, b), 0) + 1
        s.picks[main.name] = sorted(got.values(), key=main.courses.index)
    return took


def elective_teachers(r, n, area, names, top, pick, hidden, tight):
    """Teachers enough for every section, about three sections each (four when tight), all of
    a 교과 taking any of its courses; when tight, one in eight comes to all blocks but one."""
    out, used = [], set()

    def fresh():
        while True:
            x = name_of(r)
            if x not in used:
                used.add(x)
                return x
    by = {}
    for c in names:
        by.setdefault(area[c], []).append(c)
    for a, cs in by.items():
        need = {c: sections(n.get(c, 0), top) for c in cs}
        if hidden:
            need = {c: max(need[c], sum(1 for x, _ in hidden if x == c)) for c in cs}
        total = sum(need.values())
        if not total:
            continue
        cap = min(pick, 4)
        k = max(-(-total // (cap if tight else 3)), 1)
        if hidden:  # enough for the hidden plan's busiest block
            k = max(k, max(sum(1 for c, b in hidden if b == x and c in cs) for x in range(pick)))
        for i in range(k):
            away = tight and not hidden and k > 1 and r.random() < 0.125
            miss = r.choice('ABCDEFGH'[:pick])
            come = [b for b in 'ABCDEFGH'[:pick] if b != miss] if away else None
            out.append((fresh(), [c for c in cs if need[c]], cap, come))
    return out


def school(size, seed=1, planted=False, arts=False, tight=False):
    classes, per, o2, o3 = SIZES[size]
    r = random.Random(f'{size}/{seed}/{planted}/{arts}/{tight}')
    g1 = Grade(1, [], roll(r, 1, classes, per), 0, 0, classes, [], [], dict(COMMON[1]))
    g2 = make_grade(r, 2, classes, per, o2, G2, 4, ARTS if arts else None, planted, tight)
    g3 = make_grade(r, 3, classes, per, o3, G3, 5 if o3 >= 10 else 4, LIFE if arts else None, planted, tight)
    grades = {1: g1, 2: g2, 3: g3}
    staff = make_staff(r, classes, grades)
    parents = make_parents(r, classes, grades)
    return School(size, seed, '2027학년도 1학기', grades, staff, parents)


# ---------------------------------------------------------------- the staff list
def make_staff(r, classes, grades):
    """교사 명단: a teacher for every eleven to thirteen students, as many of each 교과 as its
    hours ask, a homeroom teacher for every class, some excused or away. `area` is
    the 교과, `teaches` the courses they set papers for this semester."""
    hours = {}
    for g in grades.values():
        for c, a in COMMON[g.grade].items():
            hours[a] = hours.get(a, 0) + 4 * classes
        n = g.counts()
        for c, k in n.items():
            hours[g.area[c]] = hours.get(g.area[c], 0) + 3 * sections(k, g.max or 30)
    for a, h in (('체육', 2 * classes * 3), ('음악', classes), ('미술', classes), ('진로', classes), ('정보', 2)):
        hours[a] = hours.get(a, 0) + h
    out, names = [], {}
    for a, h in hours.items():
        for _ in range(max(1, round(h / 12))):
            x = name_of(r)
            names[x] = names.get(x, 0) + 1
            out.append({'name': x, 'area': a, 'homeroom': '', 'reduce': '', 'off': '', 'note': ''})
    # every course gets the teachers of its 교과 in turn
    for t in out:
        t['teaches'] = []
    for g in grades.values():
        n = g.counts()
        for c, a in list(COMMON[g.grade].items()) + [(c, g.area[c]) for c in n]:
            mine = [t for t in out if t['area'] == a]
            k = max(1, round((4 * classes if c in COMMON[g.grade] else 3 * sections(n[c], g.max)) / 12))
            mine.sort(key=lambda t: (len(t['teaches']), r.random()))
            for t in mine[:k]:
                t['teaches'].append(c)
    rooms = [f'{g}-{c}' for g in (1, 2, 3) for c in range(1, classes + 1)]
    can = [t for t in out if t['area'] not in ('진로',)]
    r.shuffle(can)
    for t, room in zip(can, rooms):
        t['homeroom'] = room
    rest = [t for t in out if not t['homeroom']]
    r.shuffle(rest)
    for t, (cut, why) in zip(rest, [('100', '고사 담당'), ('50', '교무부장'), ('50', '교육과정부장'), ('50', '연구부장')]):
        t['reduce'], t['note'] = cut, why
    r.shuffle(out)
    return out


def make_parents(r, classes, grades):
    out, seen = [], set()
    for g in (1, 2, 3):
        for c in range(1, classes + 1):
            x = name_of(r)
            if x in seen:
                continue
            seen.add(x)
            out.append({'name': x, 'child': f'{g}-{c}', 'when': '', 'count': r.choice(['1', '2', '2'])})
    return out


# ---------------------------------------------------------------- the files
def marks_rows(g, group_row=False, total=False, id_style='five'):
    cols = [c for x in g.groups for c in x.courses]
    who = {'five': ['학번', '이름'], 'four': ['학번', '이름'], 'split': ['학년', '반', '번호', '성명']}[id_style]
    rows = []
    if group_row:
        top = [''] * len(who)
        for x in g.groups:
            top += [x.name] + [''] * (len(x.courses) - 1)
        rows.append(top)
    rows.append(who + cols)
    for s in g.students:
        mine = set(s.courses())
        i = {'five': [s.id, s.name], 'four': [f'{g.grade}{s.klass}{s.no:02d}', s.name],
             'split': [g.grade, s.klass, s.no, s.name]}[id_style]
        rows.append(i + ['O' if c in mine else '' for c in cols])
    if total:
        n = g.counts()
        rows.append(['합계'] + [''] * (len(who) - 1) + [n.get(c, 0) for c in cols])
    return rows


def names_rows(g):
    """선택1, 선택2, ... in the cells."""
    most = max(len(s.courses()) for s in g.students)
    rows = [['학번', '이름'] + [f'선택{i + 1}' for i in range(most)]]
    return rows + [[s.id, s.name] + s.courses() for s in g.students]


def choice_rows(g):
    """One row a choice, as a registration system hands them out."""
    rows = [['순번', '학년', '반', '번호', '성명', '과목명', '학점']]
    for s in g.students:
        for c in s.courses():
            rows.append([len(rows), g.grade, s.klass, s.no, s.name, c, 3])
    return rows


def form_rows(g):
    """A Google Forms answer sheet: a checkbox question for each 선택군."""
    rows = [['타임스탬프', '학번(5자리)', '이름'] + [f'[{x.name}] 이수할 과목을 고르세요' for x in g.groups]]
    for i, s in enumerate(g.students):
        t = f'2026. 11. {9 + i * 5 // max(1, len(g.students))} 오후 {1 + i % 9}:{i % 60:02d}:{i * 7 % 60:02d}'
        rows.append([t, s.id, s.name] + [', '.join(s.picks[x.name]) for x in g.groups])
    return rows


def roster_rows(g):
    return [['학번', '이름']] + [[s.id, s.name] for s in g.students]


def staff_rows(sc, by='area'):
    """교사 명단 with 과목 as the 교과 (`area`, how a staff list has it) or as the courses
    they set papers for (`teaches`)."""
    rows = [['이름', '과목', '담임', '감면(%)', '제외', '비고']]
    for t in sc.staff:
        what = AREA_WORD.get(t['area'], t['area']) if by == 'area' else ', '.join(t['teaches']) or t['area']
        rows.append([t['name'], what, t['homeroom'], t['reduce'], t['off'], t['note']])
    return rows


# how a staff list names each 교과
AREA_WORD = {'물리': '물리', '생물': '생물', '일반사회': '일반사회', '역사': '역사'}


def parent_rows(sc):
    return [['이름', '자녀 반', '올 수 있는 날짜·교시', '횟수', '비고']] + [[p['name'], p['child'], p['when'], p['count'], ''] for p in sc.parents]


def write_csv(path, rows, encoding='utf-8-sig'):
    b = io.StringIO()
    csv.writer(b, lineterminator='\r\n').writerows(rows)
    with open(path, 'wb') as f:
        f.write(b.getvalue().encode(encoding))


def write_xlsx(path, sheets):
    """sheets: [(name, rows)]; the text cells as text, the numbers as numbers."""
    import openpyxl
    wb = openpyxl.Workbook()
    wb.remove(wb.active)
    for name, rows in sheets:
        ws = wb.create_sheet(name)
        for row in rows:
            ws.append([None if v == '' else v for v in row])
    wb.save(path)


def main():
    a = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    a.add_argument('size', nargs='?', choices=SIZES)
    a.add_argument('--seed', type=int, default=1)
    a.add_argument('--planted', action='store_true')
    a.add_argument('--arts', action='store_true')
    a.add_argument('--tight', action='store_true')
    a.add_argument('--out')
    o = a.parse_args()
    for size in [o.size] if o.size else SIZES:
        sc = school(size, o.seed, o.planted, o.arts, o.tight)
        n = sum(len(g.students) for g in sc.grades.values())
        print(f'{size}: 학급 {3 * SIZES[size][0]}, 학생 {n}, 교사 {len(sc.staff)}')
        for k in (2, 3):
            g = sc.grades[k]
            cs = g.counts()
            need = sum(sections(v, g.max) for v in cs.values())
            print(f'  {k}학년 {len(g.students)}명, 과목 {len(cs)}개, 고르는 수 {sum(x.pick for x in g.groups)}, '
                  f'반 {need}개(정원 {g.min}~{g.max}), 블록마다 교실 {g.rooms}, '
                  f'{", ".join(f"{a} {b}개" for a, b, _ in g.labs) or "특별실 없음"}, 선택과목 교사 {len(g.teachers)}명')
        if o.out:
            os.makedirs(o.out, exist_ok=True)
            for k in (2, 3):
                write_xlsx(f'{o.out}/{k}학년 수강신청.xlsx', [('수강신청', marks_rows(sc.grades[k]))])
            write_xlsx(f'{o.out}/1학년 명단.xlsx', [('명단', roster_rows(sc.grades[1]))])
            write_xlsx(f'{o.out}/교사 명단.xlsx', [('교사 명단', staff_rows(sc))])


if __name__ == '__main__':
    main()
