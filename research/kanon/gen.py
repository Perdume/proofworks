"""P34-shaped synthetic records for the kanon oracle, written as kanon reads them.

    python3 -I gen.py OUTDIR [N] [--extra] [--seed S]

Writes OUTDIR/records.csv (UTF-8) and OUTDIR/truth.json. The people follow
research/nondev/probes11/p34_kanon.py: ages ~ N(45, 20) clipped to 0..99, sex,
a 시군구 drawn by population (17 old 시도 weights, Zipf inside each), a day of
2025, a diagnosis out of 30 (Zipf). --extra adds P34's four more columns
(직업 code, 학력, 혼인, 우편번호) for the 8 quasi-identifier lattice.

The CSV spells values the many ways real files do (34 / 34세 / 만 34세;
2025-03-05 / 2025.3.5 / 20250305 / Excel serial; 서울특별시 종로구 / 서울 종로구
/ 종로구(서울) / 11110 / old 시도 names 강원도, 전라북도, 광주광역시, 전라남도;
광주시 북구 for 광주광역시;
a road address after the 시군구) and leaves 0.4% of regions unreadable at the
시군구 level ("서울", a bare "중구", "미상"). truth.json holds what each person
really is, so the oracle never parses the CSV's spellings: a match also checks
that kanon read every spelling.
"""
import json
import os
import re
import sys

import numpy as np

HERE = os.path.dirname(os.path.abspath(__file__))
TABLE = os.path.join(HERE, "..", "..", "crates", "kanon", "src", "region_table.rs")

# P34's 시도: (name, population share, 권역)
SIDO = [("서울", 9.4), ("부산", 3.3), ("대구", 2.4), ("인천", 3.0), ("광주", 1.4), ("대전", 1.4), ("울산", 1.1), ("세종", .39),
        ("경기", 13.6), ("강원", 1.5), ("충북", 1.6), ("충남", 2.1), ("전북", 1.75), ("전남", 1.8), ("경북", 2.6), ("경남", 3.3), ("제주", .67)]
# old 시도 → current code; 광주 and 전남 share 12 since 2026-07-01
CODE = {"서울": 11, "부산": 26, "대구": 27, "인천": 28, "광주": 12, "대전": 30, "울산": 31, "세종": 36, "경기": 41, "강원": 51,
        "충북": 43, "충남": 44, "전북": 52, "전남": 12, "경북": 47, "경남": 48, "제주": 50}
FULL = {11: "서울특별시", 26: "부산광역시", 27: "대구광역시", 28: "인천광역시", 30: "대전광역시", 31: "울산광역시", 36: "세종특별자치시",
        41: "경기도", 43: "충청북도", 44: "충청남도", 47: "경상북도", 48: "경상남도", 50: "제주특별자치도", 51: "강원특별자치도",
        52: "전북특별자치도", 12: "전남광주통합특별시"}
OLD_FULL = {"광주": "광주광역시", "전남": "전라남도", "강원": "강원도", "전북": "전라북도"}
SHORT = {11: "서울", 26: "부산", 27: "대구", 28: "인천", 30: "대전", 31: "울산", 36: "세종", 41: "경기", 43: "충북", 44: "충남",
         47: "경북", 48: "경남", 50: "제주", 51: "강원", 52: "전북", 12: "전남광주"}
ROADS = ["중앙로 12", "세종대로 209", "번영로 3-1", "시청길 45 (상가동)", "산업로 101, 2층"]
EDU = ["무학", "초졸", "중졸", "고졸", "대졸", "대학원"]
MAR = ["미혼", "기혼", "이혼", "사별"]


def units():
    text = open(TABLE, encoding="utf-8").read()
    block = text[text.index("UNITS:"):text.index("];", text.index("UNITS:"))]
    return [(int(c), n) for c, n in re.findall(r'\((\d+), "([^"]+)"\)', block)]


def main():
    argv = sys.argv[1:]
    seed = 34
    if "--seed" in argv:
        i = argv.index("--seed")
        seed = int(argv[i + 1])
        del argv[i:i + 2]
    args = [a for a in argv if not a.startswith("--")]
    out = args[0]
    n = int(args[1]) if len(args) > 1 else 10000
    extra = "--extra" in argv
    R = np.random.default_rng(seed)
    os.makedirs(out, exist_ok=True)
    us = units()
    gun = []  # (unit code, unit name, old 시도 name, weight)
    for name, pop in SIDO:
        code = CODE[name]
        mine = [(c, u) for c, u in us if c // 1000 == code]
        if code == 12:  # the old 광주 had the 구, the old 전남 the 시 and 군
            mine = [(c, u) for c, u in mine if u.endswith("구") == (name == "광주")]
        w = 1 / np.arange(1, len(mine) + 1) ** .9
        w = w / w.sum() * pop
        for (c, u), x in zip(mine, w):
            gun.append((c, u, name, x))
    gw = np.array([g[3] for g in gun])
    g = R.choice(len(gun), n, p=gw / gw.sum())
    age = np.clip(np.round(R.normal(45, 20, n)), 0, 99).astype(int)
    sex = R.integers(0, 2, n)
    day = R.integers(0, 365, n)
    zipf = lambda m, s: (1 / np.arange(1, m + 1) ** s) / (1 / np.arange(1, m + 1) ** s).sum()
    dx = R.choice(30, n, p=zipf(30, 1.1))
    job = R.choice(40, n, p=zipf(40, .8))
    edu = R.choice(6, n, p=[.05, .1, .35, .1, .3, .1])
    mar = R.choice(4, n, p=[.35, .5, .08, .07])
    post = 1000 + (g * 211 + R.integers(0, 200, n)) % 62000  # 01000..62999: real postcodes start at 01000
    style = R.random(n)
    spell = R.integers(0, 1 << 30, n)
    base = np.datetime64("2025-01-01")

    def region(i):
        """(text, truth) where truth is [unit code] or [-1, sido code or 0]."""
        c, u, old, _ = gun[g[i]]
        s, v = style[i], spell[i]
        if s < .004:  # unreadable at the 시군구 level
            kind = v % 3
            if kind == 0:  # the 시도 alone (세종 is one unit: that names it)
                return SHORT[c // 1000], [c] if c == 36110 else [-1, c // 1000]
            if kind == 1:
                return "중구", [-1, 0]
            return "미상", [-1, 0]
        sido_full = OLD_FULL[old] if old in OLD_FULL and v % 2 == 0 else FULL[c // 1000]
        if c == 36110:
            text = ["세종특별자치시", "세종시 " + ROADS[v % 5], "36110"][v % 3]
            return text, [c]
        k = v % 6
        if k == 0:
            text = f"{sido_full} {u}"
        elif k == 1:
            # 광주광역시 is written "광주시" as well (경기 광주시 has no 구)
            text = f"광주시 {u}" if old == "광주" and (v >> 9) % 2 else f"{old} {u}"
        elif k == 2:
            text = f"{u}({old})"
        elif k == 3:
            text = str(c)
        elif k == 4:
            text = f"{sido_full} {u} {ROADS[(v >> 3) % 5]}"
        else:
            text = f"{sido_full}{u}"
        return text, [c]

    rows, truth = [], []
    head = ["번호", "나이", "성별", "주소", "진료일"]
    if extra:
        head += ["직업", "학력", "혼인", "우편번호"]
    head += ["진단"]
    for i in range(n):
        v = int(spell[i])
        a = int(age[i])
        a_txt = [str(a), f"{a}세", f"만 {a}세", str(a)][v % 4]
        d = base + np.timedelta64(int(day[i]), "D")
        y, m, dd = str(d).split("-")
        serial = (d - np.datetime64("1899-12-30")).astype(int)
        d_txt = [f"{y}-{m}-{dd}", f"{y}.{int(m)}.{int(dd)}", f"{y}{m}{dd}", str(serial), f"{y}-{m}-{dd} 09:30"][(v >> 5) % 5]
        r_txt, r_truth = region(i)
        row = [f"P{i + 1:06d}", a_txt, ["남", "여"][sex[i]], r_txt, d_txt]
        t = {"age": a, "sex": int(sex[i]), "region": r_truth, "day": int(day[i]), "dx": int(dx[i])}
        if extra:
            j = int(job[i])
            code = f"{j // 5 + 1}{j % 5 + 1:02d}{(j * 7) % 9 + 1}"
            p = int(post[i])
            row += [code, EDU[edu[i]], MAR[mar[i]], f"{p:05d}" if v % 3 else str(p)]
            t.update(job=j, edu=int(edu[i]), mar=int(mar[i]), post=p)
        row.append(f"D{dx[i] + 1:02d}")
        rows.append(row)
        truth.append(t)

    def cell(x):
        return f'"{x}"' if "," in x or '"' in x else x

    with open(os.path.join(out, "records.csv"), "w", encoding="utf-8", newline="") as f:
        for r in [head] + rows:
            f.write(",".join(cell(x) for x in r) + "\r\n")
    with open(os.path.join(out, "edu_map.csv"), "w", encoding="utf-8") as f:
        for e in EDU:
            f.write(f"{e},{'중졸 미만' if EDU.index(e) < 2 else '중졸 이상'}\n")
    meta = {"n": n, "extra": extra, "seed": seed, "units": {str(c): [u, c // 1000] for c, u in us}}
    with open(os.path.join(out, "truth.json"), "w", encoding="utf-8") as f:
        json.dump({"meta": meta, "rows": truth}, f, ensure_ascii=False)
    print(f"gen: {n:,} people{' with 8 quasi-identifiers' if extra else ''} → {out}/records.csv, truth.json")


if __name__ == "__main__":
    main()
