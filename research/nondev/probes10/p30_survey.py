# P30: 설문 결과 정리. 구글 설문지 CSV 내보내기 모양의 합성 설문 30개(문항 유형 8가지, 쉼표가 든 체크박스 보기 포함)에서
# 문항 유형을 추정하고 빈도·평균을 계산해 pandas(독립 오라클)와 맞춰 본다. 체크박스 응답 나누기: 쉼표로 자르기 vs 보기 목록 배우기
import sys, os, csv, re, random, time
from collections import Counter
import pandas as pd
R = random.Random(30); OUT = sys.argv[1]; os.makedirs(OUT, exist_ok=True)
LIK = ["매우 그렇다", "그렇다", "보통이다", "그렇지 않다", "전혀 그렇지 않다"]; LIK_SET = set(LIK) | {"매우 만족", "만족", "보통", "불만족", "매우 불만족"}
OPT = [["1학년", "2학년", "3학년"], ["남", "여"], ["교사", "학부모", "학생", "지역 주민"], ["예", "아니오"]]
CHK = [["독서", "운동", "코딩", "음악", "기타(학원, 과외 등)"], ["급식", "방과후", "상담, 진로 지도", "동아리"], ["알림장", "문자", "앱(하이클래스, 클래스팅)", "가정통신문"]]
TXT = "급식이 맛있어요 시설이 낡았어요 선생님 친절 상담 시간이 부족 방과후 수업 다양 했으면 좋겠습니다 운동장 도서관 개방 연장 주차 불편 안내 문자 늦게 와요 아이가 즐거워 해요 숙제 많아요 2학기 에도 계속".split()
def form(i):
    qs = [("타임스탬프", "ts", None)]
    for k in range(R.randint(6, 12)):
        t = R.choice(["single", "single", "check", "likert", "scale", "grid", "number", "text"])
        if t == "single": o = R.choice(OPT); qs.append((f"{k+1}. 해당하는 것을 고르세요({o[0]} 등)", t, o))
        elif t == "check": qs.append((f"{k+1}. 관심 있는 것을 모두 고르세요", t, R.choice(CHK)))
        elif t == "likert": qs.append((f"{k+1}. 프로그램에 만족한다", t, LIK))
        elif t == "scale": qs.append((f"{k+1}. 추천 의향(1~5)", t, ["1", "2", "3", "4", "5"]))
        elif t == "grid": qs += [(f"{k+1}. 영역별 만족도 [{row}]", "grid", LIK) for row in ("수업", "급식", "시설")]
        elif t == "number": qs.append((f"{k+1}. 주당 독서 시간(시간)", t, None))
        else: qs.append((f"{k+1}. 하고 싶은 말", t, None))
    rows = []
    for _ in range(R.randint(40, 300)):
        row = [f"2026. {R.randint(3,11)}. {R.randint(1,28)} 오후 {R.randint(1,11)}:{R.randint(0,59):02d}:{R.randint(0,59):02d}"]
        for title, t, o in qs[1:]:
            if R.random() < .05: row.append("")
            elif t in ("single", "likert", "grid", "scale"): row.append(R.choices(o, weights=range(len(o), 0, -1))[0])
            elif t == "check": row.append(", ".join(sorted(R.sample(o, R.randint(1, 3)), key=o.index)))  # 구글은 보기 순서대로 ", "로 잇는다
            elif t == "number": row.append(str(R.randint(0, 20)))
            else: row.append(R.choice(["없음", "좋아요"]) if R.random() < .2 else " ".join(R.sample(TXT, R.randint(2, 6))) + R.choice([".", ", 감사합니다.", "!", ""]))
        rows.append(row)
    p = f"{OUT}/form{i:02d}.csv"
    with open(p, "w", encoding="utf-8-sig", newline="") as f: w = csv.writer(f); w.writerow([q[0] for q in qs]); w.writerows(rows)
    return p, qs
def infer(name, vals):  # 문항 유형 추정: 제목 모양 → 값 모양
    v = [x for x in vals if x != ""]; d = Counter(v)
    if name == "타임스탬프" or (v and all(re.fullmatch(r"\d{4}\. \d{1,2}\. \d{1,2} (오전|오후) \d{1,2}:\d{2}:\d{2}", x) for x in v)): return "ts"
    if re.search(r"\[[^\]]+\]\s*$", name) and set(v) <= LIK_SET | set("12345"): return "grid"
    if v and set(v) <= LIK_SET: return "likert"
    if v and all(x.isdigit() for x in v): return "scale" if set(v) <= set("12345") and re.search(r"1\s*~\s*5|척도|점수", name) else "number"
    if any(", " in x for x in v):  # 자른 조각이 20개 이하이고 거의 다 3번 넘게 되풀이되며, 여러 개 고른 줄이 20% 이상
        toks = Counter(t for x in v for t in x.split(", ")); multi = sum(", " in x for x in v) / len(v)
        if len(toks) <= 20 and sum(c for c in toks.values() if c >= 3) / sum(toks.values()) > .95 and multi > .2: return "check"
    if len(d) <= 12 and len(v) >= 3 * len(d): return "single"
    return "text"
def split_naive(x): return x.split(", ")
def learn_opts(vals):  # 정답 보기를 보지 않고 배운다: 괄호가 안 닫힌 조각, 또는 끝에 오지 않고 늘 같은 조각이 뒤따르는 조각은 뒤와 붙인다
    follow, last = {}, Counter()
    for x in vals:
        if x:
            ts = x.split(", "); last[ts[-1]] += 1
            for a, b in zip(ts, ts[1:]): follow.setdefault(a, Counter())[b] += 1
    frag = lambda t: t.count("(") > t.count(")") or (last[t] == 0 and t in follow and len(follow[t]) == 1)
    opts = set()
    for x in vals:
        if x:
            ts = x.split(", "); i = 0
            while i < len(ts):
                o = ts[i]
                while frag(o.split(", ")[-1]) and i + 1 < len(ts): i += 1; o += ", " + ts[i]
                opts.add(o); i += 1
    return opts
def split_opts(x, opts):  # 배운 보기 목록으로 최장 일치
    out, i = [], 0
    while i < len(x):
        best = max((o for o in opts if x.startswith(o, i) and (i + len(o) == len(x) or x.startswith(", ", i + len(o)))), key=len, default=None)
        if best is None: j = x.find(", ", i); best = x[i:] if j < 0 else x[i:j]
        out.append(best); i += len(best) + 2
    return out
if __name__ == "__main__":
    ok = total = chk = naive_bad = smart_bad = stat_ok = stat_n = 0; conf = Counter(); t0 = time.perf_counter()
    for i in range(30):
        p, qs = form(i); df = pd.read_csv(p, dtype=str, keep_default_na=False, encoding="utf-8-sig"); rows = list(csv.reader(open(p, encoding="utf-8-sig")))[1:]
        for j, (title, t, o) in enumerate(qs):
            vals = [r[j] for r in rows]; g = infer(title, vals); total += 1; ok += g == t; conf[(t, g)] += 1
            if t == "check":
                learned = learn_opts(vals)
                for x in vals:
                    if x:
                        want = [s_ for s_ in o if re.search(r"(^|, )" + re.escape(s_) + r"(, |$)", x)]
                        chk += 1; naive_bad += split_naive(x) != want; smart_bad += split_opts(x, learned) != want
            if t in ("single", "likert", "grid", "scale"):  # 빈도: 우리 Counter vs pandas value_counts
                ours = Counter(v for v in vals if v); col = df.iloc[:, j]; stat_n += 1; stat_ok += dict(ours) == col[col != ""].value_counts().to_dict()
            if t in ("likert", "grid"):  # 5점 환산 평균
                sc = {l: 5 - k for k, l in enumerate(LIK)}; xs = [sc[v] for v in vals if v]; col = df.iloc[:, j]
                stat_n += 1; stat_ok += abs(sum(xs) / len(xs) - col[col != ""].map(sc).mean()) < 1e-12
    print(f"설문 30개, 문항 {total}개: 유형 추정 {ok}/{total} ({ok/total*100:.1f}%), 생성+분석 {time.perf_counter()-t0:.2f}s")
    for (t, g), c in sorted(conf.items()):
        if t != g: print(f"  틀림: 실제 {t} → 추정 {g} {c}개")
    print(f"체크박스 응답 {chk}칸: 쉼표로 자르기 틀림 {naive_bad} ({naive_bad/chk*100:.1f}%), 보기 목록 배워서 자르기 틀림 {smart_bad} ({smart_bad/chk*100:.1f}%)")
    print(f"빈도·5점 평균이 pandas와 일치 {stat_ok}/{stat_n}")
