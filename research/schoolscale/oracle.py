#!/usr/bin/env python3
"""A second opinion on how good the answers are: the same problems for OR-tools CP-SAT
(pip install ortools), a solver blockplan shares nothing with.

    python3 oracle.py plan PROJECT.json [PLAN.json] [--seconds 60] [--workers 4] [--out PLAN]
    python3 oracle.py exam EXAM.json [TT.json] [--seconds 60] [--out TT]

Prints the fewest choices left out (or exams over the easy number a day) it finds and its
proven bound; PLAN.json or TT.json only starts it off. --out writes the answer in the
program's own format, so that `blockplan check` (or exam-check) can judge it.
"""
import argparse
import json
import sys
from collections import Counter, defaultdict

from ortools.sat.python import cp_model

import verify


def run(m, o, hint_cost):
    s = cp_model.CpSolver()
    s.parameters.max_time_in_seconds = o.seconds
    s.parameters.num_workers = o.workers
    st = s.solve(m)
    ok = st in (cp_model.OPTIMAL, cp_model.FEASIBLE)
    print(json.dumps({'status': s.status_name(st), 'cost': round(s.objective_value) if ok else None,
                      'bound': round(s.best_objective_bound), 'given': hint_cost, 'seconds': round(s.wall_time, 1)}))
    return s if ok else None


def plan(o):
    p = json.load(open(o.files[0], encoding='utf-8'))
    old = json.load(open(o.files[1], encoding='utf-8')) if len(o.files) > 1 else None
    rules, blocks = verify.course_rules(p)
    bs = [b['id'] for b in blocks]
    m = cp_model.CpModel()
    y = {(c, b): m.new_int_var(0, r['hi'], '') for c, r in rules.items() for b in bs if b in r['blocks']}
    for c, r in rules.items():
        m.add_linear_constraint(sum(y[c, b] for b in bs if (c, b) in y), r['lo'], r['hi'])
    for b in blocks:
        if 'rooms' in b:
            m.add(sum(v for (c, x), v in y.items() if x == b['id']) <= b['rooms'])
    for r in p['rules']:
        for b in bs:
            if r['type'] == 'rooms':
                m.add(sum(y[c, b] for c in r['courses'] if (c, b) in y) <= r['rooms'])
    # teachers
    taught, load, who = defaultdict(list), defaultdict(list), {}
    for t in p['teachers']:
        for b in t.get('blocks') or bs:
            here = []
            for c in t['courses']:
                if (c, b) in y:
                    x = m.new_bool_var('')
                    taught[c, b].append(x)
                    who[t['id'], c, b] = x
                    here.append(x)
                    load[t['id']].append(x)
            m.add_at_most_one(here)
        if 'max' in t:
            m.add(sum(load[t['id']]) <= t['max'])
    have = {c for t in p['teachers'] for c in t['courses']}
    for (c, b), v in y.items():
        if c in have:
            m.add(sum(taught[c, b]) == v)
    # students
    size, drop, at = defaultdict(list), [], {}
    for s in p['students']:
        here = defaultdict(list)
        for c in s['courses']:
            xs = []
            for b in bs:
                if (c, b) in y:
                    x = m.new_bool_var('')
                    at[s['id'], c, b] = x
                    xs.append(x)
                    here[b].append(x)
                    size[c, b].append(x)
            d = m.new_bool_var('')
            drop.append(d)
            m.add_exactly_one([*xs, d])
        for xs in here.values():
            m.add_at_most_one(xs)
    for k, v in y.items():
        n = sum(size[k])
        m.add(n >= rules[k[0]]['min'] * v)
        m.add(n <= rules[k[0]]['max'] * v)
    m.minimize(sum(drop))
    if old:
        n = Counter((x['course'], x['block']) for x in old['sections'])
        for k, v in y.items():
            m.add_hint(v, n[k])
        was = {(s, x['course'], x['block']) for x in old['sections'] for s in x['students']}
        for k, v in at.items():
            m.add_hint(v, k in was)
    s = run(m, o, len(old['dropped']) if old else None)
    if not s or not o.out:
        return
    seated = defaultdict(list)
    for (sid, c, b), v in at.items():
        if s.value(v):
            seated[c, b].append(sid)
    sections = []
    for (c, b), v in y.items():
        n = s.value(v)
        teachers = [t for (t, *k), x in who.items() if k == [c, b] and s.value(x)] + [None] * n
        for i in range(n):  # as even as they come, so each size stays between min and max
            ids = sorted(seated[c, b])[i::n]
            sections.append({'course': c, 'block': b, **({'teacher': teachers[i]} if teachers[i] else {}), 'size': len(ids), 'students': ids})
    placed = {(sid, x['course']) for x in sections for sid in x['students']}
    left = [{'student': q['id'], 'course': c} for q in p['students'] for c in q['courses'] if (q['id'], c) not in placed]
    json.dump({'sections': sections, 'dropped': left}, open(o.out, 'w', encoding='utf-8'), ensure_ascii=False)


def exam(o):
    e = json.load(open(o.files[0], encoding='utf-8'))
    old = json.load(open(o.files[1], encoding='utf-8')) if len(o.files) > 1 else None
    slots = [(d['name'], k) for d in e['days'] for k in range(1, d['periods'] + 1)]
    m = cp_model.CpModel()
    x = {}
    for q in e['exams']:
        for d, k in slots:
            if q.get('day', d) == d and q.get('period', k) == k:
                x[q['id'], d, k] = m.new_bool_var('')
        m.add_exactly_one([x[q['id'], *t] for t in slots if (q['id'], *t) in x])
    groups = Counter(tuple(sorted(s['exams'])) for s in e['students'])
    pairs = {(a, b) for g in groups for i, a in enumerate(g) for b in g[i + 1:]}
    # cliques instead of pairs: each group's exams, at most one a slot
    for g in groups:
        for t in slots:
            m.add_at_most_one([x[a, *t] for a in g if (a, *t) in x])
    cost = []
    for g, n in groups.items():
        for d in e['days']:
            on = sum(x[a, d['name'], k] for a in g for k in range(1, d['periods'] + 1) if (a, d['name'], k) in x)
            if len(g) > e['max_per_day']:
                m.add(on <= e['max_per_day'])
            if min(len(g), d['periods']) > e['easy_per_day']:
                v = m.new_int_var(0, d['periods'], '')
                m.add(v >= on - e['easy_per_day'])
                cost.append(n * v)
    m.minimize(sum(cost))
    given = None
    if old:
        at = {q['exam']: (q['day'], q['period']) for q in old['exams']}
        for (a, *t), v in x.items():
            m.add_hint(v, at.get(a) == tuple(t))
        given = verify.timetable(e, old)[1]
    print(f'과목 {len(e["exams"])}, 서로 다른 묶음 {len(groups)}, 겹치는 쌍 {len(pairs)}', file=sys.stderr)
    s = run(m, o, given)
    if s and o.out:
        out = [{'exam': a, 'day': d, 'period': k} for (a, d, k), v in x.items() if s.value(v)]
        json.dump({'exams': out}, open(o.out, 'w', encoding='utf-8'), ensure_ascii=False)


if __name__ == '__main__':
    a = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    a.add_argument('kind', choices=['plan', 'exam'])
    a.add_argument('files', nargs='+')
    a.add_argument('--seconds', type=float, default=60)
    a.add_argument('--workers', type=int, default=4)
    a.add_argument('--out')
    o = a.parse_args()
    {'plan': plan, 'exam': exam}[o.kind](o)
