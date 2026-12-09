# surveystat 오라클: gen.py가 만든 설문을 surveystat CLI(--json)로 정리하고 pandas로 따로 계산한 값과 모두 맞춰 본다.
#
#   python3 -I oracle.py BIN DIR [--record FILE.json FORM...]
#
# 맞춰 보는 것(설문마다 두 번: 보기를 배워서, 체크박스 보기 목록을 --options로 줘서):
#   - 문항 유형 = 정답
#   - 응답·무응답 수, 보기별 수(pandas value_counts; 체크박스는 정답 보기로 나눈 행마다), 기타 직접 입력 수와 글
#   - 비율 글자(소수 한 자리, 0.5 위로)는 정확한 분수(fractions)에서 반올림한 것과 같다
#   - 평균은 정확한 평균에 가장 가까운 f64와 같고 pandas mean과 1e-12 안, 표준편차(n-1)·중앙값·최소·최대는 pandas와 같다
#   - 교차표: pd.crosstab 수, 행 비율, 그룹별 평균(groupby mean)
#   - 그리드 표: 행마다 value_counts
#   - 자유 응답: 빈 값과 '없음'을 뺀 원래 순서
#   - 체크박스를 쉼표로만 자르면 몇 %가 틀리는지(P30 비교)
# --record: 고른 설문들의 pandas 값을 JSON으로 적는다(cargo test가 파이썬 없이 쓰는 고정 기댓값).
import sys, os, json, re, subprocess, math
from collections import Counter
from fractions import Fraction
from decimal import Decimal, ROUND_HALF_UP, getcontext
import pandas as pd

getcontext().prec = 60
LIK = {l: 5 - k for k, l in enumerate(["매우 그렇다", "그렇다", "보통이다", "그렇지 않다", "전혀 그렇지 않다"])}
LIK.update({l: 5 - k for k, l in enumerate(["매우 만족", "만족", "보통", "불만족", "매우 불만족"])})
NOTHING = {"없음"}


def half_up(fr, digits):
    """Fraction -> text with `digits` decimals, 0.5 away from zero."""
    d = Decimal(fr.numerator) / Decimal(fr.denominator)
    q = Decimal(1).scaleb(-digits)
    return str(d.quantize(q, rounding=ROUND_HALF_UP)) if fr >= 0 else "-" + str((-d).quantize(q, rounding=ROUND_HALF_UP))


def pct(n, d):
    return "0.0" if d == 0 else half_up(Fraction(n * 100, d), 1)


class Tally:
    def __init__(self):
        self.n = 0
        self.bad = 0
        self.fails = []

    def eq(self, what, ours, want):
        self.n += 1
        self.bad += ours != want
        if ours != want and len(self.fails) < 40:
            self.fails.append(f"{what}: ours {ours!r} != {want!r}")

    def close(self, what, ours, want, rel=1e-12):
        self.n += 1
        if ours is None or want is None or not (abs(ours - want) <= rel * max(1.0, abs(want))):
            self.bad += 1
            if len(self.fails) < 40:
                self.fails.append(f"{what}: ours {ours!r} vs pandas {want!r}")


def score_of(q, v):
    if q["kind"] in ("likert",) or (q["kind"] == "grid" and v in LIK):
        return LIK[v]
    return float(v)


def stats_want(vals):
    """pandas figures and the exact mean of numeric answers given as text."""
    s = pd.Series([float(v) for v in vals], dtype="float64")
    ex = sum(Fraction(Decimal(v)) for v in vals) / len(vals)
    n = len(vals)
    var = None
    if n >= 2:
        var = sum((Fraction(Decimal(v)) - ex) ** 2 for v in vals) / (n - 1)
    return dict(n=n, mean=float(s.mean()), exact=ex, sd=None if n < 2 else float(s.std()), var=var,
                median=float(s.median()), min=float(s.min()), max=float(s.max()))


def check_stats(t, what, ours, want):
    if want is None:
        t.eq(what + " stats", ours, None)
        return
    if ours is None:
        t.eq(what + " stats", None, "present")
        return
    t.eq(what + " n", ours["n"], want["n"])
    t.eq(what + " mean = nearest f64 to the exact mean", ours["mean"], float(want["exact"]))
    t.close(what + " mean vs pandas", ours["mean"], want["mean"])
    t.eq(what + " mean_text", ours["mean_text"], half_up(want["exact"], 2))
    if want["sd"] is None:
        t.eq(what + " sd", ours["sd"], None)
    else:
        t.close(what + " sd vs pandas", ours["sd"], want["sd"])
        sd_exact = Decimal(want["var"].numerator) / Decimal(want["var"].denominator)
        t.eq(what + " sd_text", ours["sd_text"], str(sd_exact.sqrt().quantize(Decimal("0.01"), rounding=ROUND_HALF_UP)))
    for k in ("median", "min", "max"):
        t.eq(f"{what} {k}", ours[k], want[k])


def score_text_vals(q, vals):
    """Answers as score texts (for exact sums)."""
    if q["kind"] == "likert" or (q["kind"] == "grid" and q["options"][0] in LIK):
        return [str(LIK[v]) for v in vals]
    return list(vals)


def truth_check(tr):
    """(chosen options, typed text or None) of a truth checkbox cell."""
    return (tr["chosen"], tr["typed"]) if tr else None


def run(bin_, path, args):
    p = subprocess.run([bin_, "--json", *args, path], capture_output=True, text=True)
    if p.returncode != 0:
        sys.exit(f"surveystat oracle: {path}: exit {p.returncode}: {p.stderr.strip()[:300]}")
    lines = [l for l in p.stdout.split("\n") if l]
    assert len(lines) == 1, lines
    return json.loads(lines[0])


def compare(t, form, obj, df, given, rec=None):
    cols = form["columns"]
    qs = obj["questions"]
    name = form["file"]
    t.eq(f"{name} columns", len(qs), len(cols))
    t.eq(f"{name} respondents", obj["respondents"], len(df))
    kinds_ok = 0
    for c, q in enumerate(cols):
        oq = qs[c]
        what = f"{name} col {c + 1} ({q['kind']})"
        t.eq(what + " kind", oq["kind"], q["kind"])
        kinds_ok += oq["kind"] == q["kind"]
        col = df.iloc[:, c]
        filled = col[col.str.strip() != ""]
        t.eq(what + " answered", oq["answered"], len(filled))
        t.eq(what + " missing", oq["missing"], len(col) - len(filled))
        k = q["kind"]
        r = dict(kind=k, answered=len(filled), missing=len(col) - len(filled))
        if k in ("single", "likert", "grid", "scale"):
            want = filled.value_counts().to_dict()
            ours = {ch["label"]: ch["count"] for ch in oq["choices"] if ch["count"]}
            ours.update({o["text"]: o["count"] for o in oq["other"]})
            t.eq(what + " counts", ours, want)
            for ch in oq["choices"]:
                t.eq(f"{what} pct {ch['label']}", ch["pct"], pct(ch["count"], len(filled)))
            r["counts"] = want
            if k != "single":
                vals = score_text_vals(q, list(filled))
                sw = stats_want(vals)
                check_stats(t, what, oq["stats"], sw)
                r["mean"], r["sd"], r["median"] = sw["mean"], sw["sd"], sw["median"]
                r["mean_text"] = half_up(sw["exact"], 2)
        elif k == "check":
            truth = [truth_check(x[c]) for x in form["rows"]]
            opts = q["options"]
            chosen_n = Counter(o for x in truth if x for o in x[0])
            typed = [x[1] for x in truth if x and x[1]]
            mentions = sum(len(x[0]) + (1 if x[1] else 0) for x in truth if x)
            if given:
                t.eq(what + " given", oq["given"], True)
                t.eq(what + " choices", [ch["label"] for ch in oq["choices"]], opts)
            else:
                t.eq(what + " learned choices", sorted(ch["label"] for ch in oq["choices"]), sorted(o for o in opts if chosen_n[o] >= 2))
            for ch in oq["choices"]:
                t.eq(f"{what} chose {ch['label']}", ch["count"], chosen_n[ch["label"]])
                t.eq(f"{what} pct {ch['label']}", ch["pct"], pct(chosen_n[ch["label"]], len(filled)))
                t.eq(f"{what} pct_mentions {ch['label']}", ch["pct_mentions"], pct(chosen_n[ch["label"]], mentions))
            t.eq(what + " mentions", oq["mentions"], mentions)
            t.eq(what + " typed", sorted((o["text"], o["count"]) for o in oq["other"]), sorted(Counter(typed).items()))
            t.eq(what + " typed respondents", oq["other_respondents"], len(typed))
            r.update(chosen={o: chosen_n[o] for o in opts}, typed=sorted(typed), mentions=mentions)
        elif k in ("date", "timestamp"):
            if k == "date":
                d = pd.to_datetime(filled.str.replace(". ", "-", regex=False), format="%Y-%m-%d")
            else:
                d = pd.to_datetime(filled.str.extract(r"^(\d{4})\. (\d{1,2})\. (\d{1,2})").astype(int).rename(columns={0: "year", 1: "month", 2: "day"}))
            want = d.dt.to_period("M").astype(str).value_counts().to_dict()
            ours = {ch["label"]: ch["count"] for ch in oq["choices"] if ch["count"]}
            t.eq(what + " months", ours, want)
            r["months"] = want
        elif k == "number":
            sw = stats_want(list(filled))
            check_stats(t, what, oq["stats"], sw)
            r["mean"], r["sd"], r["median"] = sw["mean"], sw["sd"], sw["median"]
            r["mean_text"] = half_up(sw["exact"], 2)
        elif k == "text":
            want = [(i, v.strip()) for i, v in col.items() if v.strip() and v.strip() not in NOTHING]
            t.eq(what + " texts", [(x["row"], x["text"]) for x in oq["texts"]], want)
            r["texts"] = len(want)
        if rec is not None:
            rec.append(r)
    # grid tables: one per stem, each row = its question's counts
    stems = {}
    for c, q in enumerate(cols):
        if q["kind"] == "grid":
            stem = q["title"].rsplit(" [", 1)[0]
            stems.setdefault(stem, []).append(c)
    t.eq(f"{name} grid stems", [g["stem"] for g in obj["grids"]], list(stems))
    for g in obj["grids"]:
        t.eq(f"{name} grid {g['stem']} columns", g["columns"], stems.get(g["stem"]))
        for i, c in enumerate(g["columns"]):
            col = df.iloc[:, c]
            vc = col[col != ""].value_counts().to_dict()
            t.eq(f"{name} grid {g['stem']} row {i}", {ch: n for ch, n in zip(g["choices"], g["counts"][i]) if n}, vc)
    # cross tables by the group question
    cr = obj["cross"]
    gcol = form["group"]
    t.eq(f"{name} cross group", cr["group"], gcol)
    gs = df.iloc[:, gcol]
    for tg in cr["targets"]:
        c = tg["column"]
        q = cols[c]
        what = f"{name} cross {gcol + 1}x{c + 1} ({q['kind']})"
        col = df.iloc[:, c]
        both = (gs != "") & (col.str.strip() != "")
        ct = pd.crosstab(gs[both], col[both]) if q["kind"] not in ("check", "number") else None
        for gi, gname in enumerate(cr["groups"]):
            inside = both & (gs == gname)
            t.eq(f"{what} base {gname}", tg["base"][gi], int(inside.sum()))
            if q["kind"] == "check":
                truth = [truth_check(x[c]) for x in form["rows"]]
                cnt = Counter(o for x, m in zip(truth, inside) if m and x for o in x[0])
                want = [cnt[ch] for ch in tg["choices"]]
            elif q["kind"] == "number":
                want = []
            else:
                want = [int(ct.loc[gname, ch]) if gname in ct.index and ch in ct.columns else 0 for ch in tg["choices"]]
            t.eq(f"{what} counts {gname}", tg["counts"][gi], want)
            t.eq(f"{what} row pct {gname}", tg["row_pct"][gi], [pct(n, tg["base"][gi]) for n in want])
            if q["kind"] in ("likert", "grid", "scale", "number"):
                vals = score_text_vals(q, list(col[inside]))
                check_stats(t, f"{what} mean {gname}", tg["means"][gi], stats_want(vals) if vals else None)
    return kinds_ok


def main():
    bin_, d = sys.argv[1], sys.argv[2]
    record = None
    if "--record" in sys.argv:
        i = sys.argv.index("--record")
        record = (sys.argv[i + 1], set(sys.argv[i + 2:]))
    truth = json.load(open(os.path.join(d, "truth.json"), encoding="utf-8"))
    t = Tally()
    kinds = cols = chk = naive_bad = 0
    recs = {}
    for form in truth["forms"]:
        path = os.path.join(d, form["file"])
        df = pd.read_csv(path, dtype=str, keep_default_na=False, encoding="utf-8-sig")
        g = ["--by", str(form["group"] + 1)]
        rec = [] if record and form["file"] in record[1] else None
        kinds += compare(t, form, run(bin_, path, g), df, False, rec)
        cols += len(form["columns"])
        given = []
        for c, q in enumerate(form["columns"]):
            if q["kind"] == "check":
                given += ["--options", f"{c + 1}=" + "|".join(q["options"])]
                for x in form["rows"]:
                    if x[c]:
                        chk += 1
                        want = x[c]["chosen"] + ([x[c]["typed"]] if x[c]["typed"] else [])
                        naive_bad += ", ".join(want).split(", ") != want
        compare(t, form, run(bin_, path, g + given), df, True)
        if rec is not None:
            recs[form["file"]] = rec
    if record:
        with open(record[0], "w", encoding="utf-8") as f:
            json.dump(recs, f, ensure_ascii=False, indent=0, sort_keys=True)
    for f in t.fails:
        print("  FAIL", f)
    print(f"surveystat oracle: {len(truth['forms'])} surveys, {cols} columns: kinds {kinds}/{cols}; "
          f"{t.n - t.bad}/{t.n} figures equal pandas and the exact fractions "
          f"(learned and given options, cross tables by group, grids); checkbox answers {chk}: split at every comma "
          f"{naive_bad} wrong ({naive_bad / max(chk, 1) * 100:.1f}%), surveystat 0 wrong")
    sys.exit(1 if t.bad or kinds != cols else 0)


if __name__ == "__main__":
    main()
