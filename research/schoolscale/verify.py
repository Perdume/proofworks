"""Checks of what blockplan and proctor hand out, written apart from them: each reads the
project (or the files a school would open) and works out the rules again. Every function
returns a list of problems in words; empty means nothing was wrong.
"""
import html
import re
from collections import Counter, defaultdict


# ---------------------------------------------------------------- 수강신청 읽기
def registration(project, grade, key=lambda s: s.id):
    """The project holds every student of the made-up grade with the courses they chose."""
    out = []
    got = {s['id']: s for s in project['students']}
    want = {key(s): s for s in grade.students}
    if set(got) != set(want):
        out.append(f'학생이 다름: 더 있음 {sorted(set(got) - set(want))[:3]}, 빠짐 {sorted(set(want) - set(got))[:3]}')
    for i, s in want.items():
        if i in got and set(got[i]['courses']) != set(s.courses()):
            out.append(f'{i} 선택이 다름: {got[i]["courses"]} / {s.courses()}')
        if i in got and got[i].get('name', '') != s.name:
            out.append(f'{i} 이름이 다름: {got[i].get("name")} / {s.name}')
    return out


# ---------------------------------------------------------------- 블록 편성
def course_rules(project):
    """Each course's limits as the engine documents them (crates/blockmodel/README.md)."""
    chosen = Counter(c for s in project['students'] for c in s['courses'])
    blocks = [b if isinstance(b, dict) else {'id': b} for b in project['blocks']]
    out = {}
    for c in project['courses']:
        c = c if isinstance(c, dict) else {'id': c}
        n, top = chosen[c['id']], c.get('max')
        auto = 0 if n == 0 else (-(-n // top) if top else 1)
        s = c.get('sections')
        lo, hi = (0, auto) if s is None else (s, s) if isinstance(s, int) else (s.get('min', 0), s.get('max', auto))
        ok = c.get('blocks') or [b['id'] for b in blocks if b.get('kind', '') == c.get('kind', '')]
        out[c['id']] = {'min': c.get('min', 1), 'max': top or 10**9, 'lo': lo, 'hi': hi, 'blocks': set(ok),
                        'per_block': c.get('per_block', 10**9), 'chosen': n}
    return out, blocks


def plan(project, p):
    """The plan keeps every rule; returns (problems, choices left out)."""
    out = []
    rules, blocks = course_rules(project)
    want = {(s['id'], c) for s in project['students'] for c in s['courses']}
    seat, at = Counter(), Counter()
    in_block, of_course, course_block = Counter(), Counter(), Counter()
    teach, load = Counter(), Counter()
    staff = {t['id']: t for t in project.get('teachers', [])}
    taught = {c for t in staff.values() for c in t['courses']}
    for x in p['sections']:
        c, b, n = x['course'], x['block'], len(x['students'])
        r = rules[c]
        if not r['min'] <= n <= r['max']:
            out.append(f'{c} {b}: {n}명, 정원 {r["min"]}~{r["max"]}')
        if x.get('size', n) != n:
            out.append(f'{c} {b}: size {x["size"]}인데 {n}명')
        if b not in r['blocks']:
            out.append(f'{c}: 둘 수 없는 블록 {b}')
        in_block[b] += 1
        of_course[c] += 1
        course_block[c, b] += 1
        for s in x['students']:
            seat[s, c] += 1
            at[s, b] += 1
        t = x.get('teacher')
        if c in taught:
            if not t:
                out.append(f'{c} {b}: 교사 없음')
            elif c not in staff[t]['courses']:
                out.append(f'{t}: {c}를 가르치지 않음')
            elif staff[t].get('blocks') and b not in staff[t]['blocks']:
                out.append(f'{t}: {b} 블록에 오지 않음')
        if t:
            teach[t, b] += 1
            load[t] += 1
    left = Counter((d['student'], d['course']) for d in p['dropped'])
    for k in want | set(seat) | set(left):
        if seat[k] + left[k] != 1 or k not in want:
            out.append(f'{k}: 배정 {seat[k]}번, 조정 {left[k]}번, 신청 {k in want}')
    out += [f'{s}: {b} 블록에 {n}과목' for (s, b), n in at.items() if n > 1]
    for c, r in rules.items():
        if not r['lo'] <= of_course[c] <= r['hi']:
            out.append(f'{c}: 반 {of_course[c]}개, {r["lo"]}~{r["hi"]}개여야 함')
    out += [f'{c} {b}: 한 블록에 {n}개' for (c, b), n in course_block.items() if n > rules[c]['per_block']]
    for b in blocks:
        if in_block[b['id']] > b.get('rooms', 10**9):
            out.append(f'{b["id"]} 블록: 반 {in_block[b["id"]]}개, 교실 {b["rooms"]}개')
    out += [f'{t}: {b} 블록에 {n}반' for (t, b), n in teach.items() if n > 1]
    out += [f'{t}: {n}반, 최대 {staff[t]["max"]}' for t, n in load.items() if n > staff[t].get('max', 10**9)]
    for r in project.get('rules', []):
        for b in blocks:
            n = {c: course_block[c, b['id']] for c in r['courses']}
            if r['type'] == 'rooms' and sum(n.values()) > r['rooms']:
                out.append(f'{r.get("name")} {b["id"]}: {sum(n.values())}개, {r["rooms"]}개까지')
            if r['type'] == 'apart' and sum(1 for v in n.values() if v) > 1:
                out.append(f'같은 블록에 두지 않을 과목이 {b["id"]}에 함께')
    return out, len(p['dropped'])


def advice(project, p, dropped):
    """The reasons told for each left-out choice are true of the plan, and what they offer
    works: a seat to take, a move that makes room, another course with a seat.
    Returns (problems, choices the plan itself could still seat with one move)."""
    out, easy = [], 0
    rules, blocks = course_rules(project)
    n, k, at = Counter(), Counter(), {}
    for x in p['sections']:
        k[x['course'], x['block']] += 1
        n[x['course'], x['block']] += len(x['students'])
        for s in x['students']:
            at[s, x['block']] = x['course']
    chosen = {s['id']: set(s['courses']) for s in project['students']}
    free_seats = lambda c, b: k[c, b] * rules[c]['max'] - n[c, b]
    told = Counter((d['student'], d['course']) for d in dropped)
    if told != Counter((d['student'], d['course']) for d in p['dropped']):
        out.append('설명한 조정 명단이 편성의 조정과 다름')
    for d in dropped:
        s, c = d['student'], d['course']
        free = [b['id'] for b in blocks if (s, b['id']) not in at]
        if sorted(d['free_blocks']) != sorted(free):
            out.append(f'{s} {c}: 빈 블록 {d["free_blocks"]}, 실제 {free}')
        if d.get('fits') and not (d['fits'] in free and free_seats(c, d['fits']) > 0):
            out.append(f'{s} {c}: {d["fits"]}에 바로 넣을 수 있다는데 아님')
        for m in d['moves']:
            o, a, b = m['course'], m['from'], m['to']
            if not (at.get((s, a)) == o and b in free and free_seats(o, b) > 0 and free_seats(c, a) > 0
                    and n[o, a] - 1 >= k[o, a] * rules[o]['min']):
                out.append(f'{s} {c}: 옮기기 {m}가 되지 않음')
        for m in d['instead']:
            if m['course'] in chosen[s] or m['block'] not in free or free_seats(m['course'], m['block']) != m['seats']:
                out.append(f'{s} {c}: 대신 들을 과목 {m}가 맞지 않음')
        if d.get('fits') or d['moves']:
            easy += 1
        # the blocks named in the reason
        for b in blocks:
            if k[c, b['id']] and f'{b["id"]} 블록' not in d['reason']:
                out.append(f'{s} {c}: 이유에 {b["id"]} 블록이 없음: {d["reason"]}')
    return out, easy


def sheets(path):
    import openpyxl
    wb = openpyxl.load_workbook(path)
    return {ws.title: [[('' if v is None else v) for v in r] for r in ws.iter_rows(values_only=True)] for ws in wb}


def block_book(path, project, p):
    """The workbook says what the plan says: rolls, each student's row, counts."""
    out, wb = [], sheets(path)
    names = {s['id']: s.get('name', '') for s in project['students']}
    rows = wb['반별 명단'][1:]
    want = Counter((x['course'], x['block'], s, names[s], len(x['students']), x.get('teacher') or '') for x in p['sections'] for s in x['students'])
    got = Counter((r[2], r[0], r[5], r[6], r[4], r[3]) for r in rows if r[5])
    if want != got:
        out.append(f'반별 명단이 다름: {list((want - got).items())[:2]} / {list((got - want).items())[:2]}')
    label = defaultdict(set)
    for r in rows:
        label[r[1]].add((r[2], r[0]))
    out += [f'반 이름 {k}이 여러 반' for k, v in label.items() if len(v) > 1]
    head, *body = wb['학생별']
    if len(body) != len(names):
        out.append(f'학생별 시트 {len(body)}명, 학생 {len(names)}명')
    of = {(r[5], r[0]): r[1] for r in rows}
    miss = defaultdict(list)
    for d in p['dropped']:
        miss[d['student']].append(d['course'])
    for r in body:
        for h, v in zip(head[2:-1], r[2:-1]):
            if v != of.get((r[0], h.replace(' 블록', '')), ''):
                out.append(f'학생별 {r[0]} {h}: {v!r}')
        if sorted(x for x in str(r[-1]).split(', ') if x) != sorted(miss[r[0]]):
            out.append(f'학생별 {r[0]} 조정: {r[-1]} / {miss[r[0]]}')
    n = Counter(c for _, c, _ in [(x['course'], x['course'], 0) for x in p['sections'] for _ in x['students']])
    drop = Counter(d['course'] for d in p['dropped'])
    for r in wb['과목별 인원'][1:]:
        if (r[2], r[3]) != (n[r[0]], drop[r[0]]):
            out.append(f'과목별 인원 {r[0]}: {r[2]}, {r[3]} / {n[r[0]]}, {drop[r[0]]}')
    told = [r for r in wb['조정 필요'][1:] if r[2]]
    if Counter((r[0], r[2]) for r in told) != Counter((d['student'], d['course']) for d in p['dropped']):
        out.append('조정 필요 시트가 편성과 다름')
    return out


# ---------------------------------------------------------------- 고사 시간표
def timetable(exam, tt):
    """No student in two exams at once or over the day's limit; returns (problems, cost)."""
    out = []
    at = {x['exam']: (x['day'], x['period']) for x in tt['exams'] if x.get('day')}
    periods = {d['name']: d['periods'] for d in exam['days']}
    for e in exam['exams']:
        if e['id'] not in at:
            out.append(f'{e["id"]}: 시간이 없음')
            continue
        d, k = at[e['id']]
        if not 1 <= k <= periods.get(d, 0):
            out.append(f'{e["id"]}: 없는 시간 {d} {k}교시')
        if e.get('day', d) != d or e.get('period', k) != k:
            out.append(f'{e["id"]}: 고정한 시간이 아님')
    cost = 0
    for s in exam['students']:
        slots = Counter(at[e] for e in s['exams'] if e in at)
        out += [f'{s["id"]}: {d} {k}교시에 시험 {n}개' for (d, k), n in slots.items() if n > 1]
        for d, n in Counter(d for d, _ in slots.elements()).items():
            if n > exam['max_per_day']:
                out.append(f'{s["id"]}: {d}에 {n}과목')
            cost += max(0, n - exam['easy_per_day'])
    return out, cost


def klass(i):
    return f'{i[0]}-{int(i[1:3])}' if re.fullmatch(r'\d{5}', i) else '반 없음'


def exam_book(path, exam, tt, seat=None):
    """The exam workbook against the timetable (and the seating)."""
    out, wb = [], sheets(path)
    at = {x['exam']: (x['day'], x['period']) for x in tt['exams'] if x.get('day')}
    names = {s['id']: s.get('name', '') for s in exam['students']}
    sit = Counter(e for s in exam['students'] for e in s['exams'])
    where = seats_of(exam, seat) if seat else None
    for r in wb['과목별'][1:]:
        if (r[1], r[2], r[3]) != (*at[r[0]], sit[r[0]]):
            out.append(f'과목별 {r[0]}: {r[1:4]} / {at[r[0]]}, {sit[r[0]]}')
        by = Counter(klass(s['id']) for s in exam['students'] if r[0] in s['exams'])
        got = dict(re.match(r'(.+) (\d+)명$', x).groups() for x in str(r[4]).split(', ') if x)
        if {k: int(v) for k, v in got.items()} != dict(by):
            out.append(f'과목별 {r[0]} 반별 인원: {r[4]}')
    if len(wb['과목별']) - 1 != len(sit):
        out.append(f'과목별 시트에 {len(wb["과목별"]) - 1}과목, 시험 {len(sit)}과목')
    head, *body = wb['학생별']
    first = next(i for i, h in enumerate(head) if re.search(r'\d교시$', str(h)))
    of = {s['id']: {at[e]: e for e in s['exams'] if e in at} for s in exam['students']}
    if len(body) != len(names):
        out.append(f'학생별 시트 {len(body)}명, 학생 {len(names)}명')
    for r in body:
        for h, v in zip(head[first:-1], r[first:-1]):
            d, k = h.rsplit(' ', 1)
            want = of[r[0]].get((d, int(k[:-2])), '')
            if seat:  # 자습 is told too, and, moving, the room and seat come after the exam
                if not (str(v) == want or str(v).startswith(want + ' ') if want else str(v)[:2] in ('', '자습')):
                    out.append(f'학생별 {r[0]} {h}: {v!r}, {want!r}')
            elif v != want:
                out.append(f'학생별 {r[0]} {h}: {v!r}, {want!r}')
    head, *body = wb['고사실 명단']
    col = {h: i for i, h in enumerate(head)}
    got = Counter((r[col['날짜']], r[col['교시']], r[col['학번']], r[col['과목']]) for r in body)
    want = Counter((*k, s, e) for s, x in of.items() for k, e in x.items())
    extra = {k: v for k, v in (got - want).items() if k[3] != '자습'}
    if want - got or extra:
        out.append(f'고사실 명단이 다름: 빠짐 {list(want - got)[:2]}, 더 있음 {list(extra)[:2]}')
    if seat:
        for r in body:
            k = (r[col['날짜']], r[col['교시']])
            if where(r[col['학번']], k) != (r[col['고사실']], r[col['좌석']]):
                out.append(f'고사실 명단 {r}: 자리 {where(r[col["학번"]], k)}')
                break
    copies = Counter()
    for r in wb['시험지 봉투'][1:]:
        copies[r[2]] += r[4]
        if seat:
            n = sum(1 for s in of if of[s].get((r[0], r[1])) == r[2] and where(s, (r[0], r[1]))[0] == r[3])
        else:
            n = sum(1 for s in of if of[s].get((r[0], r[1])) == r[2] and klass(s) == r[3])
        if n != r[4]:
            out.append(f'시험지 봉투 {r}: 실제 {n}명')
    if copies != sit:
        out.append(f'시험지 부수 합이 응시 인원과 다름: {list((copies - sit).items())[:3]} {list((sit - copies).items())[:3]}')
    heavy = Counter()
    for s, x in of.items():
        for d, n in Counter(d for d, _ in x).items():
            if n > exam['easy_per_day']:
                heavy[s, d, n] += 1
    got = Counter((r[0], r[2], r[3]) for r in wb['하루 많은 날'][1:] if r[3] != '')
    if got != heavy:
        out.append(f'하루 많은 날: {len(got)}줄, 실제 {len(heavy)}')
    return out


# ---------------------------------------------------------------- 고사실 배정
def seats_of(exam, seat):
    if seat['mode'] == 'fixed':
        fixed = {x['id']: (x['room'], x['seat']) for x in seat['students']}
        return lambda s, slot: fixed.get(s)
    move = {(x['id'], x['day'], x['period']): (x['room'], x['seat']) for x in seat['places']}
    return lambda s, slot: move.get((s, *slot))


def seating(exam, tt, seat):
    """Everyone seated out of their own classroom, one to a seat; returns (problems, 감독
    연인원, least 감독 연인원 any seating needs by counting seats)."""
    out = []
    at = {x['exam']: (x['day'], x['period']) for x in tt['exams'] if x.get('day')}
    rooms = {r['name']: r['seats'] for r in seat['rooms']}
    where = seats_of(exam, seat)
    grade = lambda s: s[0]
    sits = {s['id']: {at[e]: e for e in s['exams'] if e in at} for s in exam['students']}
    on = defaultdict(set)  # periods in which each grade has an exam
    for s, x in sits.items():
        for k in x:
            on[grade(s)].add(k)
    staff = 0
    for k in sorted({k for x in sits.values() for k in x}):
        used, exam_room = Counter(), set()
        for s in sits:
            here = k in sits[s]
            if not here and not (seat['study'] and k in on[grade(s)]):
                continue
            w = where(s, k)
            if not w:
                out.append(f'{s} {k}: 자리 없음')
                continue
            r, n = w
            used[r, n] += 1
            if not 1 <= n <= rooms.get(r, 0):
                out.append(f'{s} {k}: {r} {n}번 자리는 없음')
            if not seat['own_room'] and r == klass(s):
                out.append(f'{s} {k}: 자기 반 교실 {r}')
            if here:
                exam_room.add(r)
        out += [f'{k} {x}: {n}명' for x, n in used.items() if n > 1]
        open_rooms = {r for r, _ in used}
        staff += seat['exam_staff'] * len(exam_room) + seat['study_staff'] * len(open_rooms - exam_room)
    return out, staff


# ---------------------------------------------------------------- 감독 배정
def duties(problem, answer, slots, subjects=lambda t: t['subjects']):
    """Each post filled by a different teacher, every rule kept; `slots` the (day, period)
    of each slot. Returns (problems, duties of each teacher)."""
    out = []
    rooms, halls, staff = problem['rooms'], problem.get('halls', []), problem['teachers']
    rules = problem['rules']
    sat = defaultdict(list)
    for e in problem['exams']:
        sat[e['day'], e['period']].append((e['grade'], e['subject']))
    post, busy, count = Counter(), Counter(), Counter()
    for d in answer:
        s = slots[d['slot']]
        post[d['slot'], d['place'], d['role']] += 1
        busy[d['teacher'], d['slot']] += 1
        count[d['teacher']] += 1
        if d['teacher'] >= len(staff):
            continue
        t = staff[d['teacher']]
        mine = [x for x in subjects(t) if x]
        if rules['own_subject'] == 'slot' and any(own(m, x) for m in mine for _, x in sat[s]):
            out.append(f'{t["name"]} {s}: 자기 과목 시험 시간')
        if d['role'] != 'hall' and rules['homeroom'] and t.get('homeroom'):
            r = rooms[d['place']]
            if 'uses' in r:
                u = next(u for u in r['uses'] if (u['day'], u['period']) == s)
                bad = t['homeroom'] in u['classes'] and u['subjects']
            else:
                bad = r['name'] == t['homeroom']
            if bad:
                out.append(f'{t["name"]} {s}: 담임 반이 보는 고사실 {r["name"]}')
        if str(t.get('reduce', '')) == '100':
            out.append(f'{t["name"]}: 면제인데 감독')
    out += [f'{staff[t]["name"] if t < len(staff) else t} {slots[s]}: 두 자리' for (t, s), n in busy.items() if n > 1]
    for i, s in enumerate(slots):
        for j, r in enumerate(rooms):
            if 'uses' in r:
                u = next((u for u in r['uses'] if (u['day'], u['period']) == s), None)
                want = (u['chief'], u['assistant']) if u else (0, 0)
            else:
                want = (r.get('chief', 1), r.get('assistant', 0)) if any(g == r['grade'] for g, _ in sat[s]) else (0, 0)
            got = (post[i, j, 'chief'], post[i, j, 'assistant'])
            if got != want:
                out.append(f'{s} {r["name"]}: 감독 {got}, 필요 {want}')
    day = Counter()
    for (t, i), _ in busy.items():
        day[t, slots[i][0]] += 1
    out += [f'{t} {d}: 하루 {n}번' for (t, d), n in day.items() if t < len(staff) and n > rules['max_per_day']]
    return out, count


ROMAN = {'Ⅰ': '1', 'Ⅱ': '2', 'Ⅲ': '3'}


def flat(s):
    return ''.join(ROMAN.get(c, c) for c in s if not c.isspace() and c not in '·()').lower()


def own(teaches, exam):
    a, b = flat(teaches), flat(exam)
    return bool(a) and (a == b or b.startswith(a))


# ---------------------------------------------------------------- 인쇄물
def slips(path, exam, tt, seat=None):
    """Every student has one slip with each of their exams on it."""
    out, text = [], open(path, encoding='utf-8').read()
    at = {x['exam']: (x['day'], x['period']) for x in tt['exams'] if x.get('day')}
    parts = text.split('<div class="slip">')[1:]
    if len(parts) != len(exam['students']):
        out.append(f'쪽지 {len(parts)}개, 학생 {len(exam["students"])}명')
    want = {s['id']: s for s in exam['students']}
    for p in parts:
        plain = html.unescape(re.sub(r'<[^>]+>', '\n', p))
        m = re.search(r'\b(\d{4,5})\b', plain)
        s = want.get(m.group(1)) if m else None
        if not s:
            out.append(f'쪽지에서 학번을 찾지 못함: {plain[:60]!r}')
            continue
        exams = [html.unescape(x) for x in re.findall(r'<span class="ex">(.*?)</span>', p)]
        if sorted(exams) != sorted(e for e in s['exams'] if e in at):
            out.append(f'{s["id"]} 쪽지: {exams} / {s["exams"]}')
    return out
