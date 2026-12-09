"""Region spellings for kanon's gate: crates/kanon/tests/data/regions.tsv.

    python3 -I mk_spellings.py BJD.csv [OUT.tsv]       write (default: print)
    python3 -I mk_spellings.py BJD.csv --check TSV     exit 1 when TSV differs

BJD.csv is the official 법정동코드 list (mk_regions.py). Each line is
`text<TAB>시군구 label<TAB>시도`: how one region is written in a real file,
and what kanon must read from it ("-" where it must not guess). The answers
come from the official list here, not from kanon's tables: the current unit
of a code, the 시 that an 일반구 belongs to, the unit that took over an
abolished one (by its 동 names for the 인천 split of 2026-07-01).

Spellings (a fixed seed picks units across every 시도):
  official 시도 name + 시군구, short 시도 name + 시군구, 시군구(시도),
  시군구 (시도 full), the 5-digit code, a 10-digit 법정동 code, + a 동 name,
  + a road address, 시도 glued to 시군구, 시 + 일반구 (spaced, glued, the
  일반구 alone when unique), a bare unique 시군구, a postcode in front, the
  abolished 시도 names and codes (강원도 42, 전라북도 45, 광주광역시 29,
  전라남도 46), 인천 남구, 경북 군위군, 인천 동구, 인천 중구/서구 with and
  without a 동, an 일반구 with its 시도 in brackets, "광주시" + a 자치구 of
  광주 or a 읍·면 of 경기 광주시; and values that must stay unread (a bare
  ambiguous name such as 중구, 고성군 or 광주시, a 시도 alone, words that
  are no place).
"""
import csv
import random
import sys

SHORT = {"11": "서울", "12": "전남광주", "26": "부산", "27": "대구", "28": "인천", "30": "대전", "31": "울산", "36": "세종", "41": "경기",
         "43": "충북", "44": "충남", "47": "경북", "48": "경남", "50": "제주", "51": "강원", "52": "전북"}
OLD_SIDO = {"42": ("51", "강원도"), "45": ("52", "전라북도"), "29": ("12", "광주광역시"), "46": ("12", "전라남도")}
ROADS = ["중앙로 12", "시청로 1", "번영로 3-1, 101동 1203호", "충장로 45 (금남동)", "대학로 7"]


def main():
    args = sys.argv[1:]
    rows = list(csv.reader(open(args[0], "rb").read().decode("cp949").splitlines()))[1:]
    live = {c: n for c, n, s in rows if s == "존재"}
    dead = {c: n for c, n, s in rows if s != "존재"}
    sido_full = {c[:2]: n for c, n in live.items() if c[2:] == "00000000"}
    sido_full["36"] = "세종특별자치시"
    units, gu = {}, {}
    for c, n in sorted(live.items()):
        if c[2:5] == "000" or c[5:] != "00000":
            continue
        w = n.split()
        if c[:2] == "36":
            units[c[:5]] = "세종"
        elif len(w) == 3:
            gu[c[:5]] = (w[1], w[2])
        else:
            units[c[:5]] = w[1]
    city_code = {(c[:2], n): c for c, n in units.items()}
    for c, (city, g) in gu.items():
        gu[c] = (city_code[(c[:2], city)], city, g)

    def label(code):
        return "세종" if code == "36110" else f"{SHORT[code[:2]]} {units[code]}"

    dongs = {}
    for c, n in live.items():
        if c[5:8] != "000" and c[8:] == "00":
            dongs.setdefault(c[:5], []).append((c, n.split()[-1]))
    # bare names: unique across units, 일반구 and the old units kept
    names = {}
    for c, n in units.items():
        names.setdefault(n, set()).add(c)
    for c, (p, city, g) in gu.items():
        names.setdefault(g, set()).add(p)
        names.setdefault(city + g, set()).add(p)
    # 광주광역시 is written "광주시" too: the bare name is not 경기 광주시's alone
    names.setdefault("광주시", set()).add("광주광역시")

    R = random.Random(20261209)
    out = []

    def add(text, lab, sido):
        out.append((text, lab, sido))

    codes = sorted(units)
    for i, code in enumerate(R.sample(codes, 120)):
        s2 = code[:2]
        name, full, short = units[code], sido_full[s2], SHORT[s2]
        lab = label(code)
        if code == "36110":
            add("세종특별자치시 " + ROADS[i % 5], lab, short)
            add("36110", lab, short)
            continue
        kind = i % 8
        if kind == 0:
            add(f"{full} {name}", lab, short)
        elif kind == 1:
            add(f"{short} {name} {ROADS[i % 5]}", lab, short)
        elif kind == 2:
            add(f"{name}({short})", lab, short)
        elif kind == 3:
            add(f"{name} ({full})", lab, short)
        elif kind == 4:
            add(code, lab, short)
        elif kind == 5:
            mine = dongs.get(code, []) + [x for g, (p, _, _) in gu.items() if p == code for x in dongs.get(g, [])]
            c10, d = R.choice(sorted(mine))
            add(c10, lab, short)
            add(f"{full} {name} {d}", lab, short)
        elif kind == 6:
            add(f"{full}{name}", lab, short)
        else:
            add(f"({R.randint(1000, 63999):05d}) {full} {name} {ROADS[i % 5]}", lab, short)
        if len(names.get(name, ())) == 1 and i % 3 == 0:
            add(name, lab, short)
    for i, (c, (p, city, g)) in enumerate(sorted(gu.items())):
        full, short, lab = sido_full[c[:2]], SHORT[c[:2]], label(p)
        add([f"{full} {city} {g} {ROADS[i % 5]}", f"{short} {city}{g}", f"{city} {g}"][i % 3], lab, short)
        add(c, lab, short)
        add(f"{g}({short})", lab, short)
        if len(names.get(g, ())) == 1:
            add(g, lab, short)
    # abolished 시도 names and codes
    olds = sorted(c for c in dead if c[:2] in OLD_SIDO and c[2:5] != "000" and c[5:] == "00000")
    for i, c in enumerate(olds):
        new_s2, old_full = OLD_SIDO[c[:2]]
        w = dead[c].split()
        hit = [u for u in units if u[:2] == new_s2 and units[u] == w[1]]
        if len(hit) != 1:
            continue  # merged into another unit long before (춘성군 ...)
        lab, short = label(hit[0]), SHORT[new_s2]
        if i % 3 == 0:
            add(f"{old_full} {w[1]}", lab, short)
        elif i % 3 == 1:
            add(c[:5], lab, short)
        else:
            d10 = sorted(x for x in dead if x[:5] == c[:5] and x[5:8] != "000" and x[8:] == "00")
            if d10:
                add(d10[len(d10) // 2], lab, short)
            add(f"{old_full}{w[1]}", lab, short)
    add("인천광역시 남구 주안동", "인천 미추홀구", "인천")
    add("28170", "인천 미추홀구", "인천")
    add("경상북도 군위군 군위읍", "대구 군위군", "대구")
    add("47720", "대구 군위군", "대구")
    add("인천 동구 송림동", "인천 제물포구", "인천")
    add("경기도 여주군", "경기 여주시", "경기")
    add("충청남도 연기군 조치원읍", "세종", "세종")
    # the 인천 split, by 동
    for old, news in (("28110", ("28125", "28155")), ("28260", ("28275", "28290"))):
        od = sorted({n.split()[-1] for c, n in dead.items() if c[:5] == old and c[5:8] != "000" and c[8:] == "00"})
        oname = dead[old + "00000"].split()[1]
        for d in R.sample(od, 8):
            hits = [x for x in news if any(n == d for _, n in dongs.get(x, []))]
            if len(hits) == 1:
                add(f"인천광역시 {oname} {d}", label(hits[0]), "인천")
        add(f"인천광역시 {oname} {ROADS[0]}", f"인천 {oname}(옛)", "인천")
        add(old, f"인천 {oname}(옛)", "인천")
    # "광주시" + a 자치구 of 광주 is 광주광역시 (now 전남광주); + a 읍·면 is 경기 광주시
    gj = sorted(c for c, n in units.items() if c[:2] == "12" and n.endswith("구"))
    for i, c in enumerate(gj):
        add(f"광주시 {units[c]} {ROADS[i % 5]}", label(c), SHORT["12"])
    gg = [c for c, n in units.items() if c[:2] == "41" and n == "광주시"][0]
    for c10, d in sorted(dongs[gg]):
        if d.endswith("읍") or d.endswith("면"):
            add(f"광주시 {d}", label(gg), SHORT["41"])
    add("광주시 경안로 1", "-", "-")
    # must stay unread at the 시군구 level
    for name, ns in sorted(names.items()):
        if len(ns) > 1:
            add(name, "-", "-")
    for s2, short in sorted(SHORT.items()):
        if s2 != "36":
            add(short, "-", short)
            add(sido_full[s2], "-", short)
    for t in ("미상", "해외", "서울시청 앞", "123", "부산 어딘가구"):
        add(t, "-", "부산" if t.startswith("부산") else "-")

    text = "".join(f"{a}\t{b}\t{c}\n" for a, b, c in out)
    if len(args) >= 3 and args[1] == "--check":
        if open(args[2], encoding="utf-8").read() != text:
            sys.exit(f"mk_spellings: {args[2]} differs from what {args[0]} gives")
        print(f"mk_spellings: {args[2]} = the {len(out)} spellings from {args[0]}")
    elif len(args) >= 2:
        open(args[1], "w", encoding="utf-8").write(text)
        known = sum(1 for _, b, _ in out if b != "-")
        print(f"mk_spellings: wrote {args[1]}: {len(out)} spellings, {known} with a 시군구")
    else:
        sys.stdout.write(text)


if __name__ == "__main__":
    main()
