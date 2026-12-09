"""Build kanon's 시군구 table (crates/kanon/src/region_table.rs) from the official
법정동코드 list.

    python3 -I mk_regions.py BJD.csv [OUT.rs]       write the table (default: print)
    python3 -I mk_regions.py BJD.csv --check RS     exit 1 when RS differs

BJD.csv is 국토교통부_법정동코드 from data.go.kr (dataset 15123287, CP949,
columns 법정동코드, 법정동명, 폐지여부); fetch_bjd.py downloads it. The file is
data only and is not committed: SPEC.md records the version and its SHA-256.

What the table holds:
  SIDO   the current 시도 codes (2 digits) and official names;
  UNITS  every current 시군구 unit at the level of a 시, 군 or 자치구 (the
         일반구 of a 시 is folded into the 시), with its name;
  GU     the current 일반구: code, parent 시 code, 구 name;
  OLD    abolished units still found in recent data, mapped to the current
         unit that took them over whole (code 0 when the unit was split):
           - every unit of the renamed or merged 시도 (강원도 42 → 51,
             전라북도 45 → 52, 광주광역시 29 and 전라남도 46 → 12) whose
             시군구 name lives on under the successor 시도;
           - abolished 일반구 of a 시 that still exists (folded into the 시);
           - a short list of renames and mergers, each checked below against
             the 동 names the old and the new unit share;
  SPLIT  the 동 of a split unit (인천 중구 → 제물포구 / 영종구, 인천 서구 →
         서해구 / 검단구, 2026-07-01): old 동 code (8 digits), 동 name, new unit.
"""
import csv
import hashlib
import sys

# renamed or merged 시도: old code → current code
SIDO_SUCCESSOR = {"42": "51", "45": "52", "29": "12", "46": "12"}
# whole-unit renames and mergers inside the current 시도: old → (new, why)
EXPLICIT = {
    "28140": ("28125", "인천 동구 → 제물포구 (2026-07-01)"),
    "28170": ("28177", "인천 남구 → 미추홀구 (2018-07-01)"),
    "47720": ("27720", "경북 군위군 → 대구 군위군 (2023-07-01)"),
    "41730": ("41670", "여주군 → 여주시 (2013-09-23)"),
    "44830": ("44270", "당진군 → 당진시 (2012-01-01)"),
    "43710": ("43110", "청원군 → 청주시 (2014-07-01)"),
    "44730": ("36110", "연기군 → 세종 (2012-07-01)"),
}
# split units: old → the current units that share its 동
SPLITS = {"28110": ("28125", "28155"), "28260": ("28275", "28290")}


def read(path):
    raw = open(path, "rb").read()
    rows = list(csv.reader(raw.decode("cp949").splitlines()))
    if rows[0][:3] != ["법정동코드", "법정동명", "폐지여부"]:
        sys.exit(f"mk_regions: unexpected header {rows[0]}")
    return hashlib.sha256(raw).hexdigest(), rows[1:]


def build(path):
    digest, rows = read(path)
    live = {c: n for c, n, s in rows if s == "존재"}
    dead = {c: n for c, n, s in rows if s != "존재"}
    sido = {c[:2]: n for c, n in live.items() if c[2:] == "00000000"}
    units, gu = {}, {}
    for c, n in sorted(live.items()):
        if c[2:5] == "000" or c[5:] != "00000":
            continue
        words = n.split()
        if c[:2] not in sido and len(words) == 1:  # 세종특별자치시: a 시도 that is its own unit
            sido[c[:2]] = words[0]
            units[c[:5]] = words[0]
            continue
        assert words[0] == sido[c[:2]], (c, n)
        rest = words[1:]
        if len(rest) == 2:  # 일반구 of a 시
            parent = [u for u, v in units.items() if u[:2] == c[:2] and v == rest[0]]
            assert len(parent) == 1 and parent[0][:3] == c[:3], (c, n)
            gu[c[:5]] = (parent[0], rest[1])
        else:
            assert len(rest) == 1, (c, n)
            units[c[:5]] = rest[0]

    def kids(table, code):
        """동 (읍면동 level) names under a 5-digit unit: name → 8-digit code."""
        out = {}
        for c, n in table.items():
            if c[:5] == code and c[5:8] != "000" and c[8:] == "00":
                out[n.split()[-1]] = c[:8]
        return out

    def live_kids(code):
        """동 of a current unit, its 일반구 included."""
        out = {}
        for c in [code] + [g for g, (p, _) in gu.items() if p == code]:
            out.update(kids(live, c))
        return out

    old = {}
    for c, n in sorted(dead.items()):
        if c[2:5] == "000" or c[5:] != "00000":
            continue
        u = c[:5]
        words = n.split()
        if u[:2] in SIDO_SUCCESSOR:
            succ = SIDO_SUCCESSOR[u[:2]]
            name = words[1]
            hit = [k for k, v in units.items() if k[:2] == succ and v == name]
            if len(hit) == 1:
                old[u] = (n, hit[0])
            elif len(words) == 3:  # an 일반구 of a renamed 시도 (전라북도 전주시 완산구)
                hit = [k for k, (p, g) in gu.items() if k[:2] == succ and units[p] == words[1] and g == words[2]]
                if len(hit) == 1:
                    old[u] = (n, gu[hit[0]][0])
        elif len(words) == 3 and u[:4] + "0" in units and words[1] == units[u[:4] + "0"]:
            old[u] = (n, u[:4] + "0")  # abolished 일반구 of a 시 that still exists
    for u, (new, why) in EXPLICIT.items():
        n = dead[u + "00000"]
        # the new unit holds most of the old unit's 동 (a rename) or its 읍면 by name
        a, b = set(kids(dead, u)), set(live_kids(new))
        share = len(a & b) / max(1, len(a))
        assert new in units and (share >= 0.5 or u in ("44730",)), (u, new, share, why)
        old[u] = (n, new)
    split = []
    for u, news in SPLITS.items():
        n = dead[u + "00000"]
        old[u] = (n, "00000")
        for dong, code8 in sorted(kids(dead, u).items(), key=lambda x: x[1]):
            hits = [x for x in news if dong in live_kids(x)]
            if len(hits) == 1:
                split.append((code8, dong, hits[0]))
            # 동 abolished long before the split (불노동 → 불로동) stay unknown
    return digest, sido, units, gu, old, split


def rust(digest, sido, units, gu, old, split, version):
    L = []
    w = L.append
    w("// Generated by research/kanon/mk_regions.py from 국토교통부 법정동코드")
    w(f"// ({version}, SHA-256 {digest}). Do not edit by hand.")
    w("")
    w(f"/// Source of the table (SPEC.md).")
    w(f'pub const SOURCE: &str = "국토교통부 법정동코드 {version}";')
    w("")
    w("/// Current 시도: (code, official name).")
    w("pub(crate) const SIDO: &[(u8, &str)] = &[")
    for c, n in sorted(sido.items()):
        w(f'    ({int(c)}, "{n}"),')
    w("];")
    w("")
    w("/// Current 시군구 units (시, 군, 자치구; 일반구 folded into the 시): (code, name).")
    w("pub(crate) const UNITS: &[(u32, &str)] = &[")
    for c, n in sorted(units.items()):
        w(f'    ({int(c)}, "{n}"),')
    w("];")
    w("")
    w("/// Current 일반구: (code, parent 시 code, 구 name).")
    w("pub(crate) const GU: &[(u32, u32, &str)] = &[")
    for c, (p, n) in sorted(gu.items()):
        w(f'    ({int(c)}, {int(p)}, "{n}"),')
    w("];")
    w("")
    w("/// Abolished units: (old code, old 시도 and 시군구 words, current unit; 0 = split by 동).")
    w("pub(crate) const OLD: &[(u32, &str, u32)] = &[")
    for c, (n, new) in sorted(old.items()):
        w(f'    ({int(c)}, "{n}", {int(new)}),')
    w("];")
    w("")
    w("/// 동 of the split units: (old 동 code, first 8 digits; 동 name; current unit).")
    w("pub(crate) const SPLIT: &[(u32, &str, u32)] = &[")
    for c8, d, new in split:
        w(f'    ({int(c8)}, "{d}", {int(new)}),')
    w("];")
    return "\n".join(L) + "\n"


def main():
    args = sys.argv[1:]
    if not args:
        sys.exit(__doc__)
    path = args[0]
    version = "2026-09-29 (data.go.kr 15123287)"
    out = rust(*build(path), version)
    if len(args) >= 3 and args[1] == "--check":
        have = open(args[2], encoding="utf-8").read()
        if have != out:
            sys.exit(f"mk_regions: {args[2]} differs from what {path} gives")
        print(f"mk_regions: {args[2]} = the table from {path}")
    elif len(args) >= 2:
        open(args[1], "w", encoding="utf-8").write(out)
        print(f"mk_regions: wrote {args[1]}")
    else:
        sys.stdout.write(out)


if __name__ == "__main__":
    main()
