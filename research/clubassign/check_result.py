#!/usr/bin/env python3
"""Check a downloaded result workbook with openpyxl, from the case files alone; or edit one
the way a person would.

  python3 -I research/clubassign/check_result.py check RESULT.xlsx CASE_DIR EXPECTED.json POLICY
  python3 -I research/clubassign/check_result.py edit RESULT.xlsx MOVED.xlsx SORTED.xlsx

check: every student of the case appears once in '학생별 결과'; every place is one of the
student's choices (choices.json, written by make_fixtures.py) unless it is a fixed place
(고정.csv); nobody is in last year's club (작년.xlsx); no club over its 정원 (정원.csv or
정원.xlsx); the counts recomputed here (1st, 2nd, 3rd choice, fixed, unassigned) equal the
oracle's in expected.json for POLICY (min-unassigned or rank-maximal), and so do the '요약'
row marked (이 결과) and every club sheet's roster.

edit: MOVED moves one student into another club that has a free seat (a student who listed
that club, if any), keeping the club sheets in step, as someone tidying the file by hand
would; SORTED sorts the student sheet by name, which must still check as the best.
"""
import csv, json, pathlib, sys

import openpyxl


def fail(msg):
    print("check_result: FAIL", msg)
    sys.exit(1)


def rows_of(path, sheet=None):
    path = pathlib.Path(path)
    if path.suffix == ".xlsx":
        wb = openpyxl.load_workbook(path, read_only=True, data_only=True)
        ws = wb[sheet] if sheet else wb.worksheets[0]
        return [["" if c is None else str(c) for c in r] for r in ws.iter_rows(values_only=True)]
    data = path.read_bytes()
    text = data.decode("utf-8-sig") if data[:3] == b"\xef\xbb\xbf" or path.name != "희망-cp949.csv" else data.decode("cp949")
    return list(csv.reader(text.splitlines()))


def find(case, stem):
    for ext in (".csv", ".xlsx"):
        p = case / (stem + ext)
        if p.exists():
            return p
    return None


def check(result, case, expected, policy):
    case = pathlib.Path(case)
    exp = json.loads(pathlib.Path(expected).read_text(encoding="utf-8"))[case.name]
    want = exp[policy]
    choices = json.loads((case / "choices.json").read_text(encoding="utf-8"))
    caps = {r[0]: int(r[1]) for r in rows_of(find(case, "정원"))[1:]}
    fixed = {}
    if find(case, "고정"):
        fixed = {r[0]: r[2] for r in rows_of(find(case, "고정"))[1:]}
    last = {}
    if find(case, "작년"):
        last = {r[0]: r[2] for r in rows_of(find(case, "작년"))[1:]}
    wb = openpyxl.load_workbook(result, read_only=True, data_only=True)
    st = [["" if c is None else str(c) for c in r] for r in wb["학생별 결과"].iter_rows(values_only=True)]
    head = st[0]
    sid, sc, sq = head.index("학번"), head.index("배정"), head.index("순번")
    seen, load = set(), {}
    by, un, fx = [0, 0, 0], 0, 0
    members = {}
    for r in st[1:]:
        s, club = r[sid], r[sc]
        if s not in choices:
            fail(f"unknown student {s}")
        if s in seen:
            fail(f"{s} twice")
        seen.add(s)
        if not club:
            un += 1
            continue
        load[club] = load.get(club, 0) + 1
        members.setdefault(club, set()).add(r[sq])
        if s in fixed:
            if club != fixed[s]:
                fail(f"{s}: fixed in {fixed[s]}, placed in {club}")
            fx += 1
            continue
        if club not in choices[s]:
            fail(f"{s}: {club} is not among {choices[s]}")
        if last.get(s) == club:
            fail(f"{s}: {club} was last year's club")
        by[choices[s].index(club)] += 1
    if seen != set(choices):
        fail(f"{len(set(choices) - seen)} students missing")
    for club, n in load.items():
        if n > caps[club]:
            fail(f"{club}: {n} over {caps[club]}")
    got = {"by_rank": by, "unassigned": un}
    if got["by_rank"] != want["by_rank"] or got["unassigned"] != want["unassigned"] or fx != want.get("fixed", 0):
        fail(f"{policy}: counts {got} fixed {fx}, the oracle says {want}")
    summary = [["" if c is None else str(c) for c in r] for r in wb["요약"].iter_rows(values_only=True)]
    mine = [r for r in summary if r[0].endswith("(이 결과)")]
    if len(mine) != 1 or [int(x) for x in mine[0][1:4]] != by or int(mine[0][5]) != un:
        fail(f"summary row {mine}")
    clubs = [["" if c is None else str(c) for c in r] for r in wb["동아리별 인원"].iter_rows(values_only=True)]
    ch = clubs[0]
    for r in clubs[1:]:
        name, sheet = r[ch.index("동아리")], r[ch.index("시트")]
        roster = {row[0] for row in [["" if c is None else str(c) for c in x] for x in wb[sheet].iter_rows(values_only=True)][1:]}
        if roster != members.get(name, set()):
            fail(f"club sheet {sheet} differs from the student sheet")
        if int(r[ch.index("정원")]) != caps[name]:
            fail(f"{name}: 정원 {r[ch.index('정원')]} != {caps[name]}")
    print(f"check_result: {case.name} {policy}: {len(seen)} students, caps kept, choices kept, "
          f"{len(fixed)} fixed, {len(last)} last-year clubs avoided, counts {by} + {un} unassigned = oracle; summary and {len(clubs) - 1} club sheets agree")


def edit(result, moved, sorted_out):
    wb = openpyxl.load_workbook(result)
    ws = wb["학생별 결과"]
    head = [c.value for c in ws[1]]
    sq, sc = head.index("순번"), head.index("배정")
    choice_cols = [k for k, h in enumerate(head) if h and h.endswith("지망") and h != "지망"]
    clubs = [[c.value for c in r] for r in wb["동아리별 인원"].iter_rows(min_row=2)]
    ch = [c.value for c in wb["동아리별 인원"][1]]
    free = {r[ch.index("동아리")]: r[ch.index("시트")] for r in clubs if r[ch.index("남은 자리")]}
    sheet_of = {r[ch.index("동아리")]: r[ch.index("시트")] for r in clubs}
    target = None
    for row in ws.iter_rows(min_row=2):
        cur = row[sc].value
        wants = [row[k].value for k in choice_cols]
        for club in free:
            if cur and club != cur and club in wants:
                target = (row, cur, club)
                break
        if target:
            break
    if target is None:
        row = next(ws.iter_rows(min_row=2))
        target = (row, row[sc].value, next(iter(free)))
    row, old, new = target
    seq = row[sq].value
    row[sc].value = new
    if old:
        src = wb[sheet_of[old]]
        for r in src.iter_rows(min_row=2):
            if r[0].value == seq:
                src.delete_rows(r[0].row)
                break
    wb[sheet_of[new]].append([c.value for c in row[: len(list(wb[sheet_of[new]].iter_cols(max_row=1)))]])
    wb.save(moved)
    print(f"check_result: moved 순번 {seq} from {old} to {new} -> {moved}")
    wb = openpyxl.load_workbook(result)
    ws = wb["학생별 결과"]
    rows = [[c.value for c in r] for r in ws.iter_rows(min_row=2)]
    rows.sort(key=lambda r: (str(r[head.index("이름")]), str(r[sq])), reverse=True)
    for i, r in enumerate(rows):
        for j, v in enumerate(r):
            ws.cell(row=i + 2, column=j + 1).value = v
    wb.save(sorted_out)
    print(f"check_result: sorted the student sheet by name -> {sorted_out}")


if __name__ == "__main__":
    if len(sys.argv) == 6 and sys.argv[1] == "check":
        check(*sys.argv[2:])
    elif len(sys.argv) == 5 and sys.argv[1] == "edit":
        edit(*sys.argv[2:])
    else:
        sys.exit(__doc__)
