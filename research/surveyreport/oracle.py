"""Oracle for surveyreport: pandas and openpyxl against the CLI, from what the
generator wrote (truth.json), never from the engine.

    python3 -I oracle.py SURVEYREPORT GATEDIR

GATEDIR holds survey1..3 (_utf8.csv, _cp949.csv, .xlsx) and truth.json from
gen.py. For each survey and each of the three shapes the CLI runs once with
`--by 학년 --texts all` and writes .xlsx, .docx and .hwpx reports.

Checks:
  1. the three shapes give the same analysis (only the input name, the default
     title and the sample cells differ);
  2. kinds = the generator's kinds; 이름 and 연락처 left out of the report;
     checkbox options = the true options in form order (with their commas),
     single-choice options = the true set, scales in order;
  3. pandas on the UTF-8 CSV: answered and missing, counts and percentages
     (half-up, one decimal, of those who answered) of every counted question,
     checkbox counts from an independent longest-option split, the typed 기타
     answers, mean / sd (n-1) / median / min / max of the scored questions,
     the free-answer count without the '없음' answers, the period, and the
     cross tables by 학년 (counts, bases, percentages, group means);
  4. the .xlsx report read by openpyxl: every question sheet's counts and
     percentages, grid tables, number summaries and the 교차표 counts = pandas;
     no 이름 / 연락처 column in 원자료;
  5. every report (.xlsx, .docx, .hwpx): the question titles are there, none of
     the ten phone numbers is, each is there masked (010-****-1234).
Prints the naive comma split's error count on the checkbox cells for the README.
Exit 0 when all hold.
"""
import json
import os
import re
import subprocess
import sys
import zipfile
from decimal import ROUND_HALF_UP, Decimal

import openpyxl
import pandas as pd

SHAPES = ["_utf8.csv", "_cp949.csv", ".xlsx"]
SCORE = {"매우 그렇다": 5, "그렇다": 4, "보통이다": 3, "그렇지 않다": 2, "전혀 그렇지 않다": 1}
NOTHING = {"없음", "없습니다"}  # the generator's "nothing" answers

problems = []
checked = 0


def check(cond, what):
    global checked
    checked += 1
    if not cond:
        problems.append(what)
        if len(problems) <= 40:
            print("  MISMATCH", what)


def half_up(x, digits):
    q = Decimal(1).scaleb(-digits)
    return str(Decimal(x).quantize(q, rounding=ROUND_HALF_UP))


def pct(n, d):
    return half_up(Decimal(n * 100) / Decimal(d), 1) if d else "0.0"


def split_cell(cell, options):
    """Longest run of ", "-joined pieces that is an option; the rest is 기타."""
    pieces = cell.split(", ")
    got, other, i = [], [], 0
    while i < len(pieces):
        for j in range(len(pieces), i, -1):
            if ", ".join(pieces[i:j]) in options:
                got.append(", ".join(pieces[i:j]))
                i = j
                break
        else:
            other.append(pieces[i])
            i += 1
    return got, other


def run(bin_, path, out):
    args = [bin_, "--json", "--by", "학년", "--texts", "all", "--date", "2026-12-09", "--title", "오라클",
            "-o", out + ".xlsx", "-o", out + ".docx", "-o", out + ".hwpx", path]
    p = subprocess.run(args, capture_output=True)
    if p.returncode not in (0, 1):
        sys.exit(f"surveyreport oracle: {path}: exit {p.returncode}: {p.stderr.decode(errors='replace')}")
    return json.loads(p.stdout)


def comparable(o):
    o = dict(o)
    for k in ("input", "title", "written"):
        o.pop(k, None)
    o["columns"] = [{k: v for k, v in c.items() if k != "sample"} for c in o["columns"]]
    return json.dumps(o, sort_keys=True, ensure_ascii=False)


def scored(df, col, kind):
    v = df[col][df[col] != ""]
    if kind in ("likert", "grid"):
        return v.map(SCORE).astype(float)
    return v.astype(float)


def check_stats(st, s, where):
    check(st is not None and st["n"] == len(s), f"{where}: n {st and st['n']} != {len(s)}")
    if not st:
        return
    for key, val in (("mean", s.mean()), ("sd", s.std(ddof=1)), ("median", s.median())):
        check(abs(st[key + "_raw"] - val) < 5e-6, f"{where}: {key} {st[key + '_raw']} != pandas {val}")
        if key != "median":
            check(st[key] == half_up(repr(float(val)), 2), f"{where}: {key} shown {st[key]} != {half_up(repr(float(val)), 2)}")
    check(float(st["min"]) == s.min() and float(st["max"]) == s.max(), f"{where}: min/max")


def expected_rows(df, col, kind, opts):
    """(answered, [(label, count)], other answers) from pandas."""
    v = df[col][df[col] != ""]
    if kind == "check":
        counts = {o: 0 for o in opts}
        other = []
        for cell in v:
            got, rest = split_cell(cell, opts)
            for g in got:
                counts[g] += 1
            if rest:
                other.append(", ".join(rest))
        return len(v), list(counts.items()), sorted(other)
    vc = v.value_counts()
    return len(v), [(o, int(vc.get(o, 0))) for o in opts], []


def sheet_rows(ws):
    return [tuple("" if c is None else c for c in r) for r in ws.iter_rows(values_only=True)]


def num(x):
    return float(x) if x not in ("", None) else None


def report_text(path):
    z = zipfile.ZipFile(path)
    text = []
    for n in z.namelist():
        if n.endswith(".xml"):
            text.append(re.sub(r"<[^>]+>", "", z.read(n).decode("utf-8")))
    return "".join(text)


def main():
    bin_, gate = sys.argv[1], sys.argv[2]
    truth = json.load(open(os.path.join(gate, "truth.json"), encoding="utf-8"))
    out_dir = os.path.join(gate, "oracle")
    os.makedirs(out_dir, exist_ok=True)
    naive_wrong = naive_cells = 0
    reports = 0
    for name, tr in truth.items():
        print(f"surveyreport oracle: {name} ({tr['title']})")
        outs = []
        for shape in SHAPES:
            out = os.path.join(out_dir, name + shape.replace(".", "_"))
            outs.append((run(bin_, os.path.join(gate, name + shape), out), out))
        # 1. shapes alike
        base = comparable(outs[0][0])
        for (o, _), shape in zip(outs[1:], SHAPES[1:]):
            check(comparable(o) == base, f"{name}{shape}: analysis differs from the UTF-8 CSV")
        a = outs[0][0]
        df = pd.read_csv(os.path.join(gate, name + "_utf8.csv"), encoding="utf-8-sig", dtype=str, keep_default_na=False)
        df2 = pd.read_csv(os.path.join(gate, name + "_cp949.csv"), encoding="cp949", dtype=str, keep_default_na=False)
        check(df.equals(df2), f"{name}: pandas reads the CP949 CSV differently")
        check(a["respondents"] == len(df) == tr["rows"], f"{name}: respondents {a['respondents']}")
        check(a["period"] == " ~ ".join(tr["period"]), f"{name}: period {a['period']} != {tr['period']}")
        # 2. kinds and options
        cols = {c["title"]: c for c in a["columns"]}
        qs = {q["title"]: q for q in a["questions"]}
        for tc in tr["columns"]:
            c = cols[tc["title"]]
            if tc["kind"] == "personal":
                check(c["include"] is False, f"{name}: {tc['title']} not left out")
                continue
            check(c["kind"] == tc["kind"], f"{name}: {tc['title']} kind {c['kind']} != {tc['kind']}")
            if tc["kind"] == "check":
                check(c["choices"] == tc["options"], f"{name}: {tc['title']} options {c['choices']}")
            elif tc["kind"] == "single":
                check(sorted(c["choices"]) == sorted(tc["options"]), f"{name}: {tc['title']} options {c['choices']}")
            elif tc["kind"] in ("likert", "grid", "scale"):
                labels = [r["label"] for r in qs[tc["title"]]["rows"]]
                want = tc["options"] if tc["kind"] != "scale" else sorted(tc["options"], key=int)
                check(labels == want, f"{name}: {tc['title']} scale {labels}")
        # 3. pandas
        group = "1. 학년"
        gq = df[df[group] != ""]
        groups = ["1학년", "2학년", "3학년"]
        check(a["cross"]["groups"] == groups, f"{name}: cross groups {a['cross']['groups']}")
        tables = {t["title"]: t for t in a["cross"]["tables"]}
        for tc in tr["columns"]:
            kind, col = tc["kind"], tc["title"]
            if kind in ("personal", "timestamp"):
                continue
            q = qs[col]
            answered = int((df[col] != "").sum())
            check(q["answered"] == answered and q["missing"] == len(df) - answered, f"{name}: {col} answered {q['answered']} != {answered}")
            if kind == "check":
                for cell in df[col][df[col] != ""]:
                    naive_cells += 1
                    got, rest = split_cell(cell, tc["options"])
                    naive_wrong += sorted(cell.split(", ")) != sorted(got + rest)
            if kind in ("single", "check", "likert", "grid", "scale"):
                opts = tc["options"] if kind != "scale" else sorted(tc["options"], key=int)
                n, rows, other = expected_rows(df, col, kind, opts)
                got = {r["label"]: r for r in q["rows"]}
                for label, cnt in rows:
                    r = got.get(label)
                    check(r is not None and r["count"] == cnt and r["pct"] == pct(cnt, n), f"{name}: {col} {label}: {r} != {cnt} {pct(cnt, n)}")
                if kind == "check":
                    engine_other = sorted(o["label"] for o in q["other"] for _ in range(o["count"]))
                    check(engine_other == other, f"{name}: {col} 기타 {engine_other} != {other}")
                    if col.startswith("3."):
                        check(other == sorted(tr["other"]), f"{name}: typed 기타 {other}")
            if kind in ("likert", "grid", "scale", "number"):
                check_stats(q["stats"], scored(df, col, kind), f"{name}: {col}")
            if kind == "text":
                filled = df[col][df[col].str.strip() != ""]
                check(q["texts_total"] == int((~filled.isin(NOTHING)).sum()), f"{name}: {col} texts {q['texts_total']}")
            # cross by 학년 (every counted or scored question but 학년 itself)
            if col == group or kind == "text":
                continue
            t = tables.get(col)
            check(t is not None, f"{name}: no cross table for {col}")
            if t is None:
                continue
            for r in t["rows"]:
                sub = gq[gq[group] == r["group"]]
                ans = sub[sub[col] != ""]
                check(r["base"] == len(ans), f"{name}: {col} × {r['group']} base {r['base']} != {len(ans)}")
                check(r["small"] == (len(ans) < 5), f"{name}: {col} × {r['group']} small flag")
                if kind in ("single", "check", "likert", "grid", "scale"):
                    opts = t["labels"]
                    _, rows, _ = expected_rows(sub, col, kind, opts)
                    check(r["counts"] == [c for _, c in rows], f"{name}: {col} × {r['group']} counts {r['counts']} != {rows}")
                    check(r["pcts"] == [pct(c, len(ans)) for _, c in rows], f"{name}: {col} × {r['group']} pcts")
                if kind in ("likert", "grid", "scale", "number"):
                    check_stats(r["stats"], scored(sub, col, kind), f"{name}: {col} × {r['group']}")
            if kind == "single" and col.startswith("2."):
                ct = pd.crosstab(gq[group], gq[col]).reindex(index=groups, columns=t["labels"], fill_value=0)
                ct = ct.drop(columns=[c for c in ct.columns if c == ""], errors="ignore")
                check([r["counts"] for r in t["rows"]] == ct.values.tolist(), f"{name}: pd.crosstab {col}")
        # 4. the .xlsx report
        for o, out in outs:
            wb = openpyxl.load_workbook(out + ".xlsx", read_only=True)
            sheets = {s: sheet_rows(wb[s]) for s in wb.sheetnames}
            check(sheets["요약"][3][1] == f"{len(df)}명", f"{name}: 요약 응답자 수 {sheets['요약'][3]}")
            raw = sheets["원자료"]
            check("이름" not in raw[0] and "연락처" not in raw[0] and len(raw) == len(df) + 1, f"{name}: 원자료 columns")
            for q in o["questions"]:
                kind = q["kind"]
                stem = q["grid"]["stem"] if q.get("grid") else q["title"]
                sheet = next((s for s in sheets if s.endswith(stem[-20:]) or s == stem[:31]), None)
                check(sheet is not None, f"{name}: no sheet for {stem}")
                if sheet is None:
                    continue
                rows = sheets[sheet]
                if kind == "grid":
                    row = next(r for r in rows if r and r[0] == q["grid"]["row"])
                    check([int(x) for x in row[1:6]] == [r["count"] for r in q["rows"]], f"{name}: xlsx grid {row}")
                    check(abs(num(row[7]) - float(q["stats"]["mean"])) < 1e-9 and int(row[6]) == q["answered"], f"{name}: xlsx grid mean {row}")
                elif q["rows"]:
                    by = {r[0]: r for r in rows if r and r[0] != ""}
                    for r in q["rows"]:
                        x = by.get(r["label"])
                        check(x is not None and int(x[1]) == r["count"] and abs(num(x[2]) - float(r["pct"])) < 1e-9, f"{name}: xlsx {q['title']} {r['label']} {x}")
                    if q["stats"]:
                        mean = next(r for r in rows if r and r[0] == "평균")
                        check(abs(num(mean[1]) - float(q["stats"]["mean"])) < 1e-9, f"{name}: xlsx mean {mean}")
                elif kind == "number":
                    by = {r[0]: r[1] for r in rows if r and r[0] != ""}
                    st = q["stats"]
                    check(int(by["응답 수"]) == st["n"] and abs(num(by["평균"]) - float(st["mean"])) < 1e-9
                          and abs(num(by["표준편차"]) - float(st["sd"])) < 1e-9, f"{name}: xlsx number {by}")
            cross = sheets["교차표"]
            for t in o["cross"]["tables"]:
                if not t["labels"]:
                    continue
                at = next(i for i, r in enumerate(cross) if r[:2] == (t["title"], "응답 수"))
                for k, r in enumerate(t["rows"]):
                    x = cross[at + 2 + k]
                    check(x[0] == r["group"] and [int(v) for v in x[1:1 + len(t["labels"])]] == r["counts"], f"{name}: xlsx 교차표 {t['title']} {x}")
            # 5. every report
            for ext in (".xlsx", ".docx", ".hwpx"):
                text = report_text(out + ext)
                reports += 1
                for p in tr["phones"]:
                    check(p not in text and p.replace("-", "") not in text, f"{name}{ext}: phone {p} not masked")
                    check(f"010-****-{p[-4:]}" in text, f"{name}{ext}: masked {p[-4:]} missing")
                for q in o["questions"]:
                    t = q["grid"]["row"] if q.get("grid") else re.sub(r"^\d+\.\s*", "", q["title"])
                    check(t in text, f"{name}{ext}: title {t} missing")
                check("오라클" in text, f"{name}{ext}: report title missing")
    print(f"surveyreport oracle: a plain comma split gets {naive_wrong} of {naive_cells} checkbox answers wrong "
          f"({100 * naive_wrong / max(naive_cells, 1):.1f}%); the CLI's counts = the true options' split")
    print(f"surveyreport oracle: {checked} checks, {len(problems)} mismatches; 3 surveys × 3 shapes, {reports} reports read back")
    sys.exit(1 if problems else 0)


if __name__ == "__main__":
    main()
