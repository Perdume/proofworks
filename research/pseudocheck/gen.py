"""P34-shaped synthetic medical records for the pseudocheck gates.

    python3 -I gen.py OUTDIR [N] [--masked]       (default N = 10000)

--masked writes the resident numbers and phone numbers already masked
("900101-1******", "010-****-1234"): the small fixtures committed under
crates/pseudocheck/tests/data carry no number that could be someone's.

Writes into OUTDIR:
  records.xlsx      sheet 진료기록: 이름, 주민등록번호, 휴대전화, 생년월일, 성별, 주소, 진료일, 진단명
                    (birth and visit dates mostly as real Excel dates, some as text)
  records_cp949.csv the same rows, CP949, dates as text in mixed spellings
  truth.json        what each row really is, for the oracle: age at the reference
                    date, sex, 시군구 index (or the raw text of an unreadable address),
                    시도 and 권역 of each 시군구, visit day of 2025, diagnosis

The people follow P34 (research/nondev/probes11/p34_kanon.py): the 시군구 of
the official 법정동코드 list (230 units, 일반구 folded into their 시; read from
crates/kanon/src/region_table.rs, the 시도 of a unit is its code // 1000, not
the engine's reading), weighted by the P34 population of the 시도 they were in
before 2026, age N(45, 20) clipped to 0..99, sex 1:1, a visit day of 2025, 30
diagnoses (Zipf). On top of P34 the address is spelled several ways
("서울특별시 종로구 중앙로 12", "서울 종로구", "종로구(서울)", "서울시 종로구 3번길 4",
"경기도 수원시 장안구", "장안구(경기)", the names before 2026: "광주광역시 북구",
"광주시 북구 3번길 4", "전라남도 순천시", "강원도 춘천시", "전라북도 전주시"), 0.2%
of addresses cannot be read ("해외", "미상", "주소불명"), and the age comes as a
birth date.
"""
import datetime as dt
import json
import os
import re
import sys

import numpy as np

REF = dt.date(2026, 12, 1)
# 시도 code: short name, official name, names before 2026 (P34 population share
# of each, by the units that were in it), 권역
SIDO = {11: ("서울", "서울특별시", [("서울", "서울특별시", 9.4)], "수도권"),
        12: ("전남광주", "전남광주통합특별시", [("광주", "광주광역시", 1.4), ("전남", "전라남도", 1.8)], "호남권"),
        26: ("부산", "부산광역시", [("부산", "부산광역시", 3.3)], "영남권"),
        27: ("대구", "대구광역시", [("대구", "대구광역시", 2.4)], "영남권"),
        28: ("인천", "인천광역시", [("인천", "인천광역시", 3.0)], "수도권"),
        30: ("대전", "대전광역시", [("대전", "대전광역시", 1.4)], "충청권"),
        31: ("울산", "울산광역시", [("울산", "울산광역시", 1.1)], "영남권"),
        36: ("세종", "세종특별자치시", [("세종", "세종특별자치시", .39)], "충청권"),
        41: ("경기", "경기도", [("경기", "경기도", 13.6)], "수도권"),
        43: ("충북", "충청북도", [("충북", "충청북도", 1.6)], "충청권"),
        44: ("충남", "충청남도", [("충남", "충청남도", 2.1)], "충청권"),
        47: ("경북", "경상북도", [("경북", "경상북도", 2.6)], "영남권"),
        48: ("경남", "경상남도", [("경남", "경상남도", 3.3)], "영남권"),
        50: ("제주", "제주특별자치도", [("제주", "제주특별자치도", .67)], "제주권"),
        51: ("강원", "강원특별자치도", [("강원", "강원도", 1.5)], "강원권"),
        52: ("전북", "전북특별자치도", [("전북", "전라북도", 1.75)], "호남권")}
GWANGJU = {12210, 12240, 12270, 12300, 12330}  # the five 구 of 광주광역시 before 2026
METRO = {11, 26, 27, 28, 29, 30, 31}
TABLE = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..", "crates", "kanon", "src", "region_table.rs")


def official():
    """(code, name) of the 시군구 units and (parent code, name) of the 일반구."""
    text = open(TABLE, encoding="utf-8").read()
    part = lambda name: text[text.index(f"const {name}"):].split("];", 1)[0]
    units = [(int(c), n) for c, n in re.findall(r'\((\d{5}), "([^"]+)"\)', part("UNITS"))]
    gu = [(int(p), n) for _, p, n in re.findall(r'\((\d{5}), (\d{5}), "([^"]+)"\)', part("GU"))]
    return units, gu


SURNAMES = "김이박최정강조윤장임한오서신권황안송류전홍고문양손배백허유남심노하곽성차주우구민진나지엄채원천방공현함변염여추도소석선설마길연위표명기반왕금옥육인맹제모탁국어은편용예경봉사부황보"
SYL = "민서준지현우도윤하은수연예진영호성재희경태미정혜동유주아인승원시상채소빈"
DX = [f"K{n:02d}" for n in range(1, 31)]


def build(n, seed=34, masked=False):
    R = np.random.default_rng(seed)
    units, gus = official()
    codes = sorted(SIDO)
    gun = []  # (시도 index, unit code, unit name, weight)
    for c in codes:
        for o, (_, _, pop) in enumerate(SIDO[c][2]):
            mine = [u for u in units if u[0] // 1000 == c and (len(SIDO[c][2]) == 1 or (u[0] in GWANGJU) == (o == 0))]
            w = 1 / np.arange(1, len(mine) + 1) ** .9
            w = w / w.sum() * pop
            gun += [(codes.index(c), u[0], u[1], w[j]) for j, u in enumerate(mine)]
    children, gu_count = {}, {}
    for p, name in gus:
        children.setdefault(p, []).append(name)
        gu_count[(p // 1000, name)] = gu_count.get((p // 1000, name), 0) + 1
    gw = np.array([g[3] for g in gun])
    g = R.choice(len(gun), n, p=gw / gw.sum())
    age = np.clip(np.round(R.normal(45, 20, n)), 0, 99).astype(int)
    sex = R.integers(0, 2, n)
    day = R.integers(0, 365, n)
    zipf = 1 / np.arange(1, 31) ** 1.1
    dx = R.choice(30, n, p=zipf / zipf.sum())
    back = R.integers(0, 365, n)  # birthday this many days before the reference date's day
    style = R.random(n)
    bad = R.random(n) < 0.002
    rows, truth = [], []
    for i in range(n):
        si, code, name, _ = gun[g[i]]
        c = codes[si]
        now_short, now_full, before, _ = SIDO[c]
        short, full, _ = before[0] if c != 12 or code in GWANGJU else before[1]
        if style[i] < .1:
            short, full = now_short, now_full
        metro = c in METRO or code in GWANGJU
        if c == 36:
            addr = ["세종특별자치시 한누리대로 2130", "세종시 도움6로 11", "세종특별자치시"][int(style[i] * 3)]
        elif code in children and style[i] < .25:
            gu = children[code][int(R.integers(0, len(children[code])))]
            # "장안구(경기)": an 일반구 with its 시도 alone, where no other 시 of the 시도 has it
            addr = f"{gu}({short})" if style[i] < .15 and gu_count[(c, gu)] == 1 else f"{full} {name} {gu}"
        elif style[i] < .4:
            addr = f"{full} {name} 중앙로 {int(R.integers(1, 300))}"
        elif style[i] < .7:
            addr = f"{short} {name}"
        elif style[i] < .85:
            addr = f"{name}({short})"
        elif metro:
            # "광주시 북구": 광주광역시, not 경기 광주시 (which has no 구)
            addr = f"{short}시 {name} {int(R.integers(1, 99))}번길 {int(R.integers(1, 40))}"
        else:
            addr = f"{full} {name}"
        raw = None
        if bad[i]:
            raw = ["해외", "미상", "주소불명"][i % 3]
            addr = raw
        birth = dt.date(REF.year - int(age[i]), REF.month, REF.day) - dt.timedelta(days=int(back[i]))
        visit = dt.date(2025, 1, 1) + dt.timedelta(days=int(day[i]))
        s7 = (1 if birth.year < 2000 else 3) + int(sex[i])
        base = f"{birth:%y%m%d}{s7}{int(R.integers(0, 100000)):05d}"
        w = [2, 3, 4, 5, 6, 7, 8, 9, 2, 3, 4, 5]
        chk = (11 - sum(int(a) * b for a, b in zip(base, w)) % 11) % 10
        rrn = f"{base[:6]}-{base[6:]}{chk}"
        nm = SURNAMES[int(R.integers(0, len(SURNAMES)))] + SYL[int(R.integers(0, len(SYL)))] + SYL[int(R.integers(0, len(SYL)))]
        phone = f"010-{int(R.integers(2000, 10000))}-{int(R.integers(0, 10000)):04d}"
        if masked:
            rrn = rrn[:8] + "*" * 6
            phone = "010-****-" + phone[-4:]
        rows.append(dict(name=nm, rrn=rrn, phone=phone, birth=birth, sex="남여"[int(sex[i])], addr=addr, visit=visit, dx=DX[int(dx[i])]))
        truth.append(dict(age=int(age[i]), sex=int(sex[i]), gun=None if raw else int(g[i]), raw=raw, day=int(day[i]), dx=int(dx[i])))
    meta = dict(ref=REF.isoformat(), gun=[[x[0], x[1]] for x in gun], unit=[x[2] for x in gun],
                sido=[SIDO[c][0] for c in codes], kw=[SIDO[c][3] for c in codes])
    return rows, truth, meta


HEADER = ["이름", "주민등록번호", "휴대전화", "생년월일", "성별", "주소", "진료일", "진단명"]


def text_date(d, i):
    return [f"{d:%Y-%m-%d}", f"{d.year}.{d.month}.{d.day}", f"{d.year}. {d.month}. {d.day}.", f"{d:%Y%m%d}"][i % 4]


def write(out, n, masked=False):
    import openpyxl
    rows, truth, meta = build(n, masked=masked)
    from openpyxl.cell import WriteOnlyCell
    wb = openpyxl.Workbook(write_only=True)
    ws = wb.create_sheet("진료기록")
    ws.append(["2025년 진료 기록 (합성 자료)"])
    ws.append(HEADER)

    def date_cell(v):
        if isinstance(v, dt.date):
            c = WriteOnlyCell(ws, value=v)
            c.number_format = "yyyy-mm-dd"
            return c
        return v

    for i, r in enumerate(rows):
        b = r["birth"] if i % 5 else text_date(r["birth"], i // 5)
        v = r["visit"] if i % 7 else text_date(r["visit"], i // 7)
        ws.append([r["name"], r["rrn"], r["phone"], date_cell(b), r["sex"], r["addr"], date_cell(v), r["dx"]])
    wb.save(f"{out}/records.xlsx")
    lines = [",".join(HEADER)]
    for i, r in enumerate(rows):
        lines.append(",".join([r["name"], r["rrn"], r["phone"], text_date(r["birth"], i), r["sex"], r["addr"], text_date(r["visit"], i + 1), r["dx"]]))
    with open(f"{out}/records_cp949.csv", "wb") as f:
        f.write(("\r\n".join(lines) + "\r\n").encode("cp949"))
    with open(f"{out}/truth.json", "w", encoding="utf-8") as f:
        json.dump(dict(meta=meta, rows=truth), f, ensure_ascii=False)


if __name__ == "__main__":
    args = [a for a in sys.argv[1:] if a != "--masked"]
    write(args[0], int(args[1]) if len(args) > 1 else 10000, masked="--masked" in sys.argv)
