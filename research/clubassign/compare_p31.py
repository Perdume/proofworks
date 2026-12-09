#!/usr/bin/env python3
"""The README table: P31's three large cases (300, 600 and 1,200 students) through the
clubassign CLI, both policies, and the two school methods over 20 public seeds.

  cargo build --release -p clubassign
  python3 -I research/clubassign/compare_p31.py [target/release/clubassign]

The instances come from P31's own generator (research/nondev/probes10/p31_alloc.py,
`inst(n, m, 99, tight)`), written as plain 학번/이름/1~3지망 CSV files; the optimal
policies must equal P31's flow (asserted), Boston and random serial dictatorship are
averaged over seeds "P31 비교 0" .. "P31 비교 19" (P31 averages its own 20 draws, so
those two columns are close to the probe's, not equal).
"""
import csv, json, pathlib, subprocess, sys, tempfile, time

ROOT = pathlib.Path(__file__).resolve().parents[2]
CLI = sys.argv[1] if len(sys.argv) > 1 else str(ROOT / "target" / "release" / "clubassign")
sys.path.insert(0, str(ROOT / "research" / "clubassign"))
from make_fixtures import load  # noqa: E402  (loads p31_alloc.py without running it)

p31 = load(ROOT / "research" / "nondev" / "probes10" / "p31_alloc.py", "p31")
SEEDS = 20


def run(survey, caps, policy, seed):
    out = subprocess.run([CLI, "solve", str(survey), "--cap", str(caps), "--policy", policy, "--seed", seed, "--json"],
                         capture_output=True, text=True)
    assert out.returncode in (0, 1), out.stderr
    return json.loads(out.stdout.splitlines()[-1])


def row(m):
    return m["by_rank"] + [m["unassigned"]]


def main():
    tmp = pathlib.Path(tempfile.mkdtemp(prefix="clubassign-p31-"))
    print("| 학생·동아리·정원 | 미배정 최소 | 1지망 최대 | 1지망 추첨 후 남은 자리 (보스턴) | 추첨 순서대로 고르기 | CLI 한 번 (네 방식 + 증명서) |")
    print("|---|---|---|---|---|---|")
    for n, m, tight in ((300, 15, 1.0), (600, 25, 1.0), (1200, 40, 1.1)):
        prefs, cap = p31.inst(n, m, 99, tight)
        clubs = [f"동아리{j + 1:02d}" for j in range(m)]
        s, c = tmp / f"s{n}.csv", tmp / f"c{n}.csv"
        with open(s, "w", newline="", encoding="utf-8") as f:
            w = csv.writer(f)
            w.writerow(["학번", "이름", "1지망", "2지망", "3지망"])
            for i, p in enumerate(prefs):
                w.writerow([f"{10000 + i}", f"학생{i}"] + [clubs[j] for j in p])
        with open(c, "w", newline="", encoding="utf-8") as f:
            csv.writer(f).writerows([["동아리", "정원"]] + [[clubs[j], cap[j]] for j in range(m)])
        got, ms = {}, 0.0
        for policy in ("min-unassigned", "rank-maximal"):
            t0 = time.perf_counter()
            a = run(s, c, policy, "P31 비교 0")
            ms += (time.perf_counter() - t0) * 1000 / 2
            assert a["verified"]
            got[policy] = row(next(x for x in a["methods"] if x["id"] == policy))
            p31.POLICY = {"min-unassigned": "미배정 최소", "rank-maximal": "1지망 최대"}[policy]
            asg, _ = p31.mcf(prefs, cap)
            assert got[policy] == list(p31.score(prefs, asg)), (n, policy, got[policy], p31.score(prefs, asg))
        school = {"boston": [], "rsd": []}
        for k in range(SEEDS):
            a = run(s, c, "min-unassigned", f"P31 비교 {k}")
            for x in a["methods"]:
                if x["id"] in school:
                    school[x["id"]].append(row(x))
        avg = {key: [round(sum(r[i] for r in v) / len(v)) for i in range(4)] for key, v in school.items()}
        fmt = lambda r: "1·2·3지망 " + "·".join(f"{x:,}" for x in r[:3]) + f", 미배정 **{r[3]:,}**"
        print(f"| {n:,}·{m}·{tight * 100:.0f}% | {fmt(got['min-unassigned'])} | {fmt(got['rank-maximal'])} | {fmt(avg['boston'])} | {fmt(avg['rsd'])} | {ms:.0f} ms |")
    print(f"\n(두 최적 정책 = P31 흐름; 보스턴·추첨 순서는 공개 시드 {SEEDS}개 평균)")


if __name__ == "__main__":
    main()
