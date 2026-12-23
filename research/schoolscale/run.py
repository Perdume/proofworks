#!/usr/bin/env python3
"""One made-up school from the registration to the proctors' rota, every step timed, every
file it hands out checked by verify.py.

    cargo build --release -p blockplan -p proctor
    python3 run.py M --seed 1 [--planted] [--arts] [--tight] [--narrow] [--solve 30] [--dir DIR] [--json LOG]

The steps are the command line's (the same engine as the pages): import, bound, solve,
check, xlsx, whatif, solve --keep after a 수강 정정, exam-draft and exam-roster, exam-merge,
exam-solve, exam-xlsx, exam-rooms in both modes, exam-seatmap, exam-slips, exam-proctor,
then proctor read, solve, check and its workbook. A step is a problem when verify.py finds
one, when it runs past its time limit by a fifth and two seconds, or when it ends in an
error where the school is a plain one.
"""
import argparse
import json
import os
import random
import re
import signal
import subprocess
import sys
import tempfile
import threading
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import schools  # noqa: E402
import verify  # noqa: E402

BIN = os.path.join(os.path.dirname(os.path.abspath(__file__)), '..', '..', 'target', 'release')


class Run:
    def __init__(self, folder, label):
        self.dir, self.label, self.log = folder, label, []
        os.makedirs(folder, exist_ok=True)

    def path(self, name):
        return os.path.join(self.dir, name)

    def call(self, step, argv, seconds=None, ok=(0, 1), limit=600):
        """Run a command; its wall time, peak memory and exit code go in the log."""
        with tempfile.TemporaryFile() as o, tempfile.TemporaryFile() as e:
            t0 = time.monotonic()
            p = subprocess.Popen([os.path.join(BIN, argv[0]), *map(str, argv[1:])], stdout=o, stderr=e)
            timer = threading.Timer(limit, lambda: os.kill(p.pid, signal.SIGKILL))
            timer.start()
            _, st, use = os.wait4(p.pid, 0)
            timer.cancel()
            took = time.monotonic() - t0
            p.returncode = os.waitstatus_to_exitcode(st)
            o.seek(0), e.seek(0)
            out, err = o.read().decode(), e.read().decode()
        rec = {'step': step, 'seconds': round(took, 2), 'mb': use.ru_maxrss // 1024, 'exit': p.returncode, 'problems': []}
        if seconds is not None:
            rec['budget'] = seconds
            if took > seconds * 1.2 + 2:
                rec['problems'].append(f'시간 {took:.1f}초 (정한 시간 {seconds}초)')
        elif took > 5:
            rec['problems'].append(f'느림: {took:.1f}초')
        if p.returncode == -9:
            rec['problems'].append(f'{limit}초 안에 끝나지 않아 멈춤')
        elif p.returncode not in ok:
            rec['problems'].append(f'종료 코드 {p.returncode}: {(err or out).strip()[-300:]}')
        self.log.append(rec)
        self.show(rec)
        return p.returncode, out, err, rec

    def show(self, rec):
        print(f'{self.label} {rec["step"]:<22} {rec["seconds"]:7.2f}s {rec["mb"]:5d}MB {rec["exit"]:3d} {rec.get("note", "")}', flush=True)

    def note(self, rec, note, problems=()):
        rec['note'] = note
        rec['problems'] += list(problems)[:8]
        print(f'{self.label}   {rec["step"]}: {note}', flush=True)
        for x in rec['problems']:
            print(f'{self.label}   ✗ {rec["step"]}: {x}', flush=True)

    def write(self, name, value):
        with open(self.path(name), 'w', encoding='utf-8') as f:
            json.dump(value, f, ensure_ascii=False)
        return self.path(name)

    def read(self, name):
        with open(self.path(name), encoding='utf-8') as f:
            return json.load(f)


def set_up(project, g):
    """What a school types in after the import: special rooms, teachers, sections."""
    have = {c['id'] for c in project['courses']}
    project['rules'] = [{'type': 'rooms', 'name': n, 'rooms': k, 'courses': [c for c in cs if c in have]} for n, k, cs in g.labs]
    project['teachers'] = []
    for n, cs, top, blocks in g.teachers:
        t = {'id': n, 'courses': [c for c in cs if c in have], 'max': top}
        if blocks:
            t['blocks'] = blocks
        if t['courses']:
            project['teachers'].append(t)
    if g.planted:
        for c in project['courses']:
            n = sum(1 for x, _ in g.planted if x == c['id'])
            if n:
                c['sections'] = {'min': 0, 'max': n}
    return project


def amend(project, r):
    """수강 정정: one student in twenty leaves, comes or changes a choice."""
    q = json.loads(json.dumps(project))
    n = max(1, len(q['students']) // 20)
    names = [c['id'] for c in q['courses']]
    gone = set(r.sample(range(len(q['students'])), n))
    q['students'] = [s for i, s in enumerate(q['students']) if i not in gone]
    for i in range(n):
        s = r.choice(q['students'])
        out = r.choice(s['courses'])
        s['courses'][s['courses'].index(out)] = r.choice([c for c in names if c not in s['courses']])
    top = {}
    for s in q['students']:
        top[s['id'][:3]] = max(top.get(s['id'][:3], 0), int(s['id'][3:]))
    for i in range(n):
        k = r.choice(sorted(top))
        top[k] += 1
        q['students'].append({'id': f'{k}{top[k]:02d}', 'name': schools.name_of(r), 'courses': r.sample(names, len(q['students'][0]['courses']))})
    return q


def moved(old, new, students):
    """Choices of `students` in another block than before (or no longer placed)."""
    was = {(s, x['course']): x['block'] for x in old['sections'] for s in x['students']}
    now = {(s, x['course']): x['block'] for x in new['sections'] for s in x['students']}
    want = {(s['id'], c) for s in students for c in s['courses']}
    return sum(1 for k, b in was.items() if k in want and now.get(k) != b)


def blocks(run, sc, k, seconds, extra=True):
    """A grade's block plan: import, set up, solve, the checks, the workbook."""
    g = sc.grades[k]
    reg = run.path(f'{k}학년 수강신청.xlsx')
    schools.write_xlsx(reg, [('수강신청', schools.marks_rows(g))])
    n = sum(x.pick for x in g.groups)
    *_, rec = run.call(f'{k} import', ['blockplan', 'import', reg, '--rooms', g.rooms, '--min', g.min, '--max', g.max, '-o', run.path(f'{k}.json')])
    project = run.read(f'{k}.json')
    run.note(rec, f'학생 {len(project["students"])}명, 과목 {len(project["courses"])}개, 블록 {len(project["blocks"])}개',
             verify.registration(project, g) + ([] if len(project['blocks']) == n else [f'블록 {len(project["blocks"])}개, 고르는 수 {n}']))
    pj = run.write(f'{k}.json', set_up(project, g))
    _, out, _, rec = run.call(f'{k} bound', ['blockplan', 'bound', pj, '--json'])
    low = json.loads(out)['bound']['drops']
    run.note(rec, f'하한 {low}')
    pl = run.path(f'{k}.plan')
    _, out, _, rec = run.call(f'{k} solve', ['blockplan', 'solve', pj, '--seconds', seconds, '-o', pl, '--json'], seconds)
    j = json.loads(out)
    p = run.read(f'{k}.plan')
    bad, left = verify.plan(project, p)
    wrong, easy = verify.advice(project, p, j['result']['dropped'])
    if left != j['cost']:
        bad.append(f'조정 {j["cost"]}개라는데 {left}개')
    if g.planted and j['lower_bound'] > 0:
        bad.append(f'하한 {j["lower_bound"]}인데 모두 넣는 편성이 있음')
    if j['lower_bound'] > left or low > left:
        bad.append(f'하한 {j["lower_bound"]}/{low}이 조정 {left}보다 큼')
    rec.update(cost=left, lower=j['lower_bound'], status=j['status'], easy=easy, choices=sum(len(s['courses']) for s in project['students']))
    run.note(rec, f'조정 {left} (하한 {j["lower_bound"]}, {j["status"]}){" [숨은 답 0]" if g.planted else ""}, 한 번 옮기면 넣을 수 있는 조정 {easy}개', bad + wrong)
    rc, _, _, rec = run.call(f'{k} check', ['blockplan', 'check', pj, pl])
    run.note(rec, '', [] if (rc == 0) == (left == 0) else [f'조정 {left}개인데 종료 코드 {rc}'])
    *_, rec = run.call(f'{k} xlsx', ['blockplan', 'xlsx', pj, pl, '-o', run.path(f'{k} 편성.xlsx')])
    run.note(rec, f'{os.path.getsize(run.path(f"{k} 편성.xlsx")) // 1024}KB', verify.block_book(run.path(f'{k} 편성.xlsx'), project, p))
    if extra and left:
        _, out, _, rec = run.call(f'{k} whatif', ['blockplan', 'whatif', pj, pl, '--seconds', seconds, '--json'], seconds)
        whatif(run, rec, json.loads(out), project, left)
    if extra:
        q = amend(project, random.Random(sc.seed))
        qj = run.write(f'{k} 정정.json', q)
        _, out, _, rec = run.call(f'{k} keep', ['blockplan', 'solve', qj, '--keep', pl, '--seconds', seconds, '-o', run.path(f'{k} 정정.plan'), '--json'], seconds)
        j = json.loads(out)
        p2 = run.read(f'{k} 정정.plan')
        raised = json.loads(json.dumps(q))
        for x in j.get('raised', []):
            next(c for c in raised['courses'] if c['id'] == x['course'])['sections'] = {'min': 0, 'max': x['sections']}
        bad, left2 = verify.plan(raised, p2)
        rec.update(cost=left2, moved=moved(p, p2, q['students']))
        run.note(rec, f'조정 {left2}, 옮긴 선택 {rec["moved"]}개 / {sum(len(s["courses"]) for s in q["students"])}', bad)
    return project, p


def whatif(run, rec, j, project, left):
    """Each change's plan keeps the rules of the changed project and leaves out what it says."""
    bad, best = [], left
    for x in j.get('trials', []):
        if x.get('cost') is None:
            bad.append(f'{x["words"]}: 결과 없음')
            continue
        if x['plan']:
            q = json.loads(json.dumps(project))
            for e in x['edit']:
                kind, key = next((k, k2) for k, k2 in (('courses', 'course'), ('blocks', 'block'), ('teachers', 'teacher'), ('rules', 'rule')) if k2 in e)
                name = 'name' if kind == 'rules' else 'id'
                it = next((y for y in q[kind] if (y if isinstance(y, str) else y.get(name)) == e[key]), None)
                if it is None:
                    it = {name: e[key]}
                    q[kind].append(it)
                it.update(e['set'])
            wrong, n = verify.plan(q, x['plan'])
            bad += [f'{x["words"]}: {w}' for w in wrong[:2]]
            if n != x['cost']:
                bad.append(f'{x["words"]}: 조정 {x["cost"]}개라는데 {n}개')
        best = min(best, x['cost'])
    rec['trials'] = len(j.get('trials', []))
    run.note(rec, f'바꿔 본 것 {rec["trials"]}가지, 같은 시간 더 찾기 {j["same"]["cost"]}, 가장 좋은 것 조정 {best} (지금 {left})', bad)


def exams(run, sc, plans, seconds, periods):
    """The school's exam week: each grade's, merged, solved, its workbook. The days are the
    most any grade needs by the tool's own count."""
    def draft(k, days):
        pj, pl = plans[k]
        have = {c['id'] for c in run.read(os.path.basename(pj))['courses']}
        skip = [c for c in sc.grades[k].area if c in schools.NO_PAPER and c in have]
        a = ['blockplan', 'exam-draft', pj, pl, '--periods', periods, '--common', ','.join(schools.COMMON[k]), '-o', run.path(f'{k}.exam')]
        run.call(f'{k} exam-draft', a + (['--skip', ','.join(skip)] if skip else []) + (['--days', days] if days else []))
        return len(run.read(f'{k}.exam')['days'])
    days = max(draft(k, None) for k in plans)
    for k in plans:
        draft(k, days)
    weeks = [run.path(f'{k}.exam') for k in plans]
    schools.write_xlsx(run.path('1학년 명단.xlsx'), [('명단', schools.roster_rows(sc.grades[1]))])
    run.call('1 exam-roster', ['blockplan', 'exam-roster', run.path('1학년 명단.xlsx'), '--common', ','.join(schools.COMMON[1]), '--days', days, '--periods', periods, '-o', run.path('1.exam')])
    ex = run.path('exam.json')
    *_, rec = run.call('exam-merge', ['blockplan', 'exam-merge', run.path('1.exam'), *weeks, '-o', ex])
    exam = run.read('exam.json')
    bad = []
    if len(exam['students']) != sum(len(g.students) for g in sc.grades.values()):
        bad.append(f'학생 {len(exam["students"])}명')
    run.note(rec, f'학생 {len(exam["students"])}명, 시험 {len(exam["exams"])}과목, {days}일 × {periods}교시', bad)
    tt = run.path('tt.json')
    rc, out, _, rec = run.call('exam-solve', ['blockplan', 'exam-solve', ex, '--seconds', seconds, '-o', tt, '--json'], seconds)
    j = json.loads(out)
    t = run.read('tt.json')
    bad, cost = verify.timetable(exam, t)
    if cost != j['cost']:
        bad.append(f'넘는 시험 {j["cost"]}개라는데 {cost}개')
    if j['lower_bound'] > cost:
        bad.append('하한이 더 큼')
    rec.update(cost=cost, lower=j['lower_bound'], status=j['status'])
    run.note(rec, f'하루 {exam["easy_per_day"]}과목을 넘는 시험 {cost} (하한 {j["lower_bound"]}, {j["status"]})', bad)
    *_, rec = run.call('exam-xlsx', ['blockplan', 'exam-xlsx', ex, tt, '-o', run.path('고사.xlsx')])
    run.note(rec, f'{os.path.getsize(run.path("고사.xlsx")) // 1024}KB', verify.exam_book(run.path('고사.xlsx'), exam, t))
    *_, rec = run.call('exam-slips', ['blockplan', 'exam-slips', ex, tt, '-o', run.path('안내.html')])
    run.note(rec, f'{os.path.getsize(run.path("안내.html")) // 1024}KB', verify.slips(run.path('안내.html'), exam, t))
    return exam, t


def rooms(run, exam, t, seconds, mode):
    ex, tt, st = run.path('exam.json'), run.path('tt.json'), run.path(f'seat-{mode}.json')
    _, out, _, rec = run.call(f'rooms {mode}', ['blockplan', 'exam-rooms', ex, tt, '--mode', mode, '--seconds', seconds, '-o', st, '--json'], seconds)
    j = json.loads(out)
    s = run.read(f'seat-{mode}.json')
    bad, staff = verify.seating(exam, t, s)
    if staff != j['cost']:
        bad.append(f'감독 {j["cost"]}회라는데 {staff}회')
    rec.update(cost=staff, lower=j['lower_bound'], status=j['status'])
    run.note(rec, f'고사실 {len(s["rooms"])}곳, 감독 연인원 {staff} (하한 {j["lower_bound"]}, {j["status"]})', bad)
    *_, rec = run.call(f'xlsx {mode}', ['blockplan', 'exam-xlsx', ex, tt, '--seating', st, '-o', run.path(f'고사실-{mode}.xlsx')])
    run.note(rec, f'{os.path.getsize(run.path(f"고사실-{mode}.xlsx")) // 1024}KB', verify.exam_book(run.path(f'고사실-{mode}.xlsx'), exam, t, s))
    run.call(f'seatmap {mode}', ['blockplan', 'exam-seatmap', ex, tt, '--seating', st, '-o', run.path(f'배치도-{mode}.html')])
    *_, rec = run.call(f'slips {mode}', ['blockplan', 'exam-slips', ex, tt, '--seating', st, '-o', run.path(f'안내-{mode}.html')])
    run.note(rec, f'{os.path.getsize(run.path(f"안내-{mode}.html")) // 1024}KB', verify.slips(run.path(f'안내-{mode}.html'), exam, t, s))
    return s


def form(run, sc, name, by, seat=None):
    """The proctor app's problem: the form blockplan writes and the school's staff list, put
    together as the page does (apps/proctor/src/app.js, takeFiles and problem)."""
    f = run.path(f'감독 양식-{name}.xlsx')
    a = ['blockplan', 'exam-proctor', run.path('exam.json'), run.path('tt.json'), '--first-day', '2027-04-26', '-o', f]
    run.call(f'form {name}', a + (['--seating', seat] if seat else []))
    schools.write_xlsx(run.path(f'교사 명단-{by}.xlsx'), [('교사 명단', schools.staff_rows(sc, by))])
    got = {'exams': [], 'rooms': [], 'halls': [], 'teachers': [], 'parents': []}
    warn = []
    for i, x in enumerate((f, run.path(f'교사 명단-{by}.xlsx'))):
        _, out, _, rec = run.call(f'read {name} {i + 1}', ['proctor', 'read', x])
        j = json.loads(out)
        for k in got:
            got[k] += j.get(k, [])
        warn += j['warnings']
        run.note(rec, ' · '.join(f'{y["kind"]} {y["rows"]}' for y in j['found']), [f'읽기 경고: {w}' for w in j['warnings']])
    weights = {'edge': 20, 'hall': 10, 'role': 3, 'repeat': 5}
    return {'title': '1학기 중간고사', 'year': 2027, **got, 'weights': weights, 'locks': [], 'seed': sc.seed,
            'rules': {'own_subject': 'slot', 'homeroom': True, 'max_per_day': 2, 'max_consecutive': 2}}


LOOSEN = [('하루 3번·연속 3교시', {'max_per_day': 3, 'max_consecutive': 3}), ('자기 과목은 학년만', {'own_subject': 'grade'}), ('자기 과목 규칙 끔', {'own_subject': 'off'})]


def rota(run, sc, name, problem, seconds):
    """The rota as the page finds it: rounds of growing budget until the time is up. When the
    rules clash, they are loosened one after another as a school would."""
    for word, change in [('기본 규칙', {})] + LOOSEN:
        problem['rules'].update(change)
        pj = run.write(f'감독-{name}.json', problem)
        t0, best = time.monotonic(), None
        for polls in (200, 1500, 8000, 40000, 200000, 1000000):
            left = seconds - (time.monotonic() - t0)
            if left <= 0 or (best and rec['seconds'] * 5 > left):
                break
            rc, out, err, rec = run.call(f'proctor {name}', ['proctor', 'solve', pj, '--json', '--polls', polls], ok=(0, 1, 3), limit=max(left * 4, 60))
            rec['problems'] = [p for p in rec['problems'] if not p.startswith('느림')]
            if rc in (2, -9):
                run.note(rec, '', [f'종료 코드 {rc}: {err.strip()[-300:]}'])
                return None
            j = json.loads(out)
            if j['status'] != 'assigned':
                c = j.get('conflict') or {}
                run.note(rec, f'{word}, polls {polls}: {j["status"]} {c.get("reason") or ""} {[x["label"] for x in c.get("rules", [])][:6]}')
                break
            dates = sorted({(e['day'], e['period']) for e in problem['exams']})
            bad, count = verify.duties(problem, j['duties'], dates)
            run.note(rec, f'{word}, polls {polls}: 감독 {len(j["duties"])}자리, 교사 {len(problem["teachers"])}명, 한 사람 {min(count.values())}~{max(count.values())}번, '
                     f'cost {j["cost"]} (하한 {j["lower_bound"]}{", 최적" if j.get("optimal") else ""})', bad)
            if not best or j['cost'] < best['cost']:
                best = j
            if j.get('optimal') is not False:
                break
        if best:
            dj = run.write(f'감독-{name}.duties', best)
            rc, out, _, rec = run.call(f'proctor {name} 확인', ['proctor', 'check', pj, dj, '--xlsx', run.path(f'감독표-{name}.xlsx'), '--ics', run.path(f'일정-{name}.zip')])
            run.note(rec, word, [] if rc == 0 else [out[-200:]])
            return best
    return None


def main():
    a = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    a.add_argument('size', choices=schools.SIZES)
    a.add_argument('--seed', type=int, default=1)
    a.add_argument('--planted', action='store_true', help='a school with a plan that leaves nothing out')
    a.add_argument('--arts', action='store_true', help='택1 of 예술·교양 beside the 택N')
    a.add_argument('--tight', action='store_true', help='no room, lab or teacher to spare')
    a.add_argument('--narrow', action='store_true', help='tight, and only as many rooms a block as the grade has classes, 28 a section')
    a.add_argument('--solve', type=float, default=30, help='seconds for each block plan')
    a.add_argument('--exam', type=float, default=15)
    a.add_argument('--rooms', type=float, default=10)
    a.add_argument('--rota', type=float, default=30)
    a.add_argument('--periods', type=int, default=3)
    a.add_argument('--only', default='blocks,exams,rooms,rota')
    a.add_argument('--dir')
    a.add_argument('--json')
    o = a.parse_args()
    sc = schools.school(o.size, o.seed, o.planted, o.arts, o.tight or o.narrow)
    if o.narrow:
        for k in (2, 3):
            sc.grades[k].rooms, sc.grades[k].max = schools.SIZES[o.size][0], 28
    label = f'{o.size}{o.seed}{"p" if o.planted else ""}{"a" if o.arts else ""}{"n" if o.narrow else "t" if o.tight else ""}'
    run = Run(o.dir or os.path.join(tempfile.gettempdir(), 'schoolscale', label), label)
    sec = lambda x: int(x) if x == int(x) else x
    t0 = time.monotonic()
    plans = {}
    for k in (2, 3):
        if 'blocks' in o.only:
            blocks(run, sc, k, sec(o.solve))
        plans[k] = (run.path(f'{k}.json'), run.path(f'{k}.plan'))
    if 'exams' in o.only:
        exam, t = exams(run, sc, plans, sec(o.exam), o.periods)
    if 'rooms' in o.only:
        exam, t = run.read('exam.json'), run.read('tt.json')
        for mode in ('fixed', 'move'):
            rooms(run, exam, t, sec(o.rooms), mode)
    if 'rota' in o.only:
        rota(run, sc, '반', form(run, sc, '반', 'teaches'), o.rota)
        for mode in ('fixed', 'move'):
            rota(run, sc, mode, form(run, sc, mode, 'teaches', run.path(f'seat-{mode}.json')), o.rota)
    bad = [(r['step'], x) for r in run.log for x in r['problems']]
    print(f'{label} 끝: {time.monotonic() - t0:.0f}초, 문제 {len(bad)}개')
    for s, x in bad:
        print(f'{label} ✗ {s}: {x}')
    if o.json:
        with open(o.json, 'w', encoding='utf-8') as f:
            json.dump({'school': label, 'log': run.log}, f, ensure_ascii=False, indent=1)


if __name__ == '__main__':
    main()
