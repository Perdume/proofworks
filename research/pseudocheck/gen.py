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

The people follow P34 (research/nondev/probes11/p34_kanon.py): 17 시도, 229
시군구 weighted by population, age N(45, 20) clipped to 0..99, sex 1:1, a visit
day of 2025, 30 diagnoses (Zipf). On top of P34 the address is spelled several
ways ("서울특별시 제3구 중앙로 12", "서울 제3구", "제3구(서울)", "서울시 제3구"),
0.2% of addresses cannot be read ("해외", "미상"), and the age comes as a birth
date. 시군구 names are made up ("제3구", "제5군"): the stand-in engine reads 시군구
from the text after the 시도 name.
"""
import datetime as dt
import json
import sys

import numpy as np

REF = dt.date(2026, 12, 1)
SIDO = [("서울", "서울특별시", 9.4, 25, "수도권"), ("부산", "부산광역시", 3.3, 16, "영남권"), ("대구", "대구광역시", 2.4, 9, "영남권"),
        ("인천", "인천광역시", 3.0, 10, "수도권"), ("광주", "광주광역시", 1.4, 5, "호남권"), ("대전", "대전광역시", 1.4, 5, "충청권"),
        ("울산", "울산광역시", 1.1, 5, "영남권"), ("세종", "세종특별자치시", .39, 1, "충청권"), ("경기", "경기도", 13.6, 31, "수도권"),
        ("강원", "강원특별자치도", 1.5, 18, "강원권"), ("충북", "충청북도", 1.6, 11, "충청권"), ("충남", "충청남도", 2.1, 15, "충청권"),
        ("전북", "전북특별자치도", 1.75, 14, "호남권"), ("전남", "전라남도", 1.8, 22, "호남권"), ("경북", "경상북도", 2.6, 22, "영남권"),
        ("경남", "경상남도", 3.3, 18, "영남권"), ("제주", "제주특별자치도", .67, 2, "제주권")]
SURNAMES = "김이박최정강조윤장임한오서신권황안송류전홍고문양손배백허유남심노하곽성차주우구민진나지엄채원천방공현함변염여추도소석선설마길연위표명기반왕금옥육인맹제모탁국어은편용예경봉사부황보"
SYL = "민서준지현우도윤하은수연예진영호성재희경태미정혜동유주아인승원시상채소빈"
DX = [f"K{n:02d}" for n in range(1, 31)]


def build(n, seed=34, masked=False):
    R = np.random.default_rng(seed)
    gun = []  # (시도 index, number within the 시도, weight)
    for si, (_, _, pop, cnt, _) in enumerate(SIDO):
        w = 1 / np.arange(1, cnt + 1) ** .9
        w = w / w.sum() * pop
        for j in range(cnt):
            gun.append((si, j, w[j]))
    gw = np.array([g[2] for g in gun])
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
        si, j, _ = gun[g[i]]
        short, full, _, _, kw = SIDO[si]
        unit = "구" if si < 8 else ("시" if j % 2 == 0 else "군")
        name = f"제{j + 1}{unit}"
        if short == "세종":
            addr = ["세종특별자치시 한누리대로 2130", "세종시 도움6로 11", "세종특별자치시"][int(style[i] * 3)]
        elif style[i] < .4:
            addr = f"{full} {name} 중앙로 {int(R.integers(1, 300))}"
        elif style[i] < .7:
            addr = f"{short} {name}"
        elif style[i] < .85:
            addr = f"{name}({short})"
        else:
            addr = f"{short}{'시' if si < 8 else '도'} {name} {int(R.integers(1, 99))}번길 {int(R.integers(1, 40))}"
            if si >= 8:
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
    meta = dict(ref=REF.isoformat(), gun=[[gun[x][0], gun[x][1]] for x in range(len(gun))],
                sido=[s[0] for s in SIDO], kw=[s[4] for s in SIDO])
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
