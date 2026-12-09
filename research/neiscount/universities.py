#!/usr/bin/env python3
"""Builds the university dictionary of neiscount (crates/neiscount/rules/universities.toml).

    python3 research/neiscount/universities.py build    # names -> universities.toml
    python3 research/neiscount/universities.py check    # the committed toml is what build makes
    python3 research/neiscount/universities.py fetch    # refresh universities-names.txt from Wikipedia

The names come from universities-names.txt (sources in its header). From each official name
the script derives the short forms people write in school records: 한양대학교 -> 한양대,
덕성여자대학교 -> 덕성여대, 한국외국어대학교 -> 한국외대, 서울교육대학교 -> 서울교대,
서울과학기술대학교 -> 서울과기대, 금오공과대학교 -> 금오공대, 국립부경대학교 -> 부경대학교, 부경대.
Short forms of two characters (연대, 고대, 성대, 이대) are left out: they are ordinary words.
Foreign universities and well-known aliases are listed below by hand.
"""
import os
import re
import sys
import urllib.parse
import urllib.request

HERE = os.path.dirname(os.path.abspath(__file__))
NAMES = os.path.join(HERE, "universities-names.txt")
OUT = os.path.join(HERE, "..", "..", "crates", "neiscount", "rules", "universities.toml")

# Aliases that are not derived mechanically.
ALIASES = [
    "카이스트", "KAIST", "포스텍", "POSTECH", "포항공대", "유니스트", "UNIST", "디지스트", "DGIST", "지스트",
    "GIST", "켄텍", "KENTECH", "한국에너지공과대학교", "한국에너지공대", "한예종", "한국외대", "서울과기대",
    "한체대", "한국체대", "방통대", "교원대", "한국교원대", "서울시립대", "시립대", "육군사관학교", "해군사관학교",
    "공군사관학교", "국군간호사관학교", "경찰대", "안동대학교", "안동대", "경상대학교", "한국해양대", "목포해양대",
    "한국교통대", "한국기술교육대", "코리아텍", "KOREATECH", "한국항공대", "항공대", "한국공대", "인하공전", "명지전문대",
]

# Foreign universities people name in records (all forbidden as specific university names).
FOREIGN = [
    "하버드", "Harvard", "스탠퍼드", "스탠포드", "Stanford", "예일대", "예일 대학", "Yale", "프린스턴", "Princeton",
    "MIT", "매사추세츠 공과", "칼텍", "캘텍", "Caltech", "옥스퍼드", "옥스포드", "Oxford", "케임브리지",
    "캠브리지", "Cambridge", "컬럼비아대", "컬럼비아 대학", "UC 버클리", "Berkeley", "UCLA", "코넬대", "Cornell",
    "존스 홉킨스", "Johns Hopkins", "펜실베이니아대", "유펜", "시카고대", "듀크대", "노스웨스턴대", "카네기 멜런",
    "카네기 멜론", "조지아 공대", "뉴욕대", "NYU", "도쿄대", "동경대", "교토대", "와세다", "게이오", "칭화대",
    "베이징대", "북경대", "푸단대", "싱가포르 국립대", "NUS", "난양 공대", "토론토대", "맥길대", "취리히 연방 공대",
    "소르본",
]


def read_names():
    out = []
    with open(NAMES, encoding="utf-8") as f:
        for line in f:
            line = line.strip()
            if line and not line.startswith("#"):
                out.append(line)
    return out


def short_forms(name):
    """Short forms of an official name (3+ characters)."""
    base = name
    if " " in base:  # campus names: the main name covers them
        return [], []
    full = [base]
    if base.startswith("국립") and len(base) > 6:
        full.append(base[2:])
        base = base[2:]
    shorts = []
    if base.endswith("대학교"):
        stem = base[:-3]
    elif base.endswith("대학"):
        stem = base[:-2]
    else:
        return full, []
    shorts.append(stem + "대")
    for long, short in [("여자", "여대"), ("외국어", "외대"), ("교육", "교대"), ("과학기술", "과기대"),
                        ("공과", "공대"), ("예술", "예대"), ("신학", "신대")]:
        if stem.endswith(long) and len(stem) > len(long):
            shorts.append(stem[: -len(long)] + short)
    return full, [s for s in shorts if len(s) >= 3]


def build_text():
    names = read_names()
    full, short = set(), set()
    for n in names:
        f, s = short_forms(n)
        full.update(f)
        short.update(s)
    short -= full
    alias = [a for a in ALIASES if a not in full and a not in short]

    def arr(key, items, comment):
        lines = [f"# {comment}", f"{key} = ["]
        row = []
        for it in items:
            row.append('"' + it.replace("\\", "\\\\").replace('"', '\\"') + '"')
            if len(row) == 6:
                lines.append("  " + ", ".join(row) + ",")
                row = []
        if row:
            lines.append("  " + ", ".join(row) + ",")
        lines.append("]")
        return "\n".join(lines)

    head = (
        "# neiscount 대학명 사전. research/neiscount/universities.py build 가 만든 파일이니 고치지 말고,\n"
        "# research/neiscount/universities-names.txt(출처는 그 파일 머리말)나 스크립트의 목록을 고친 뒤 다시 만든다.\n"
        f"# 공식 이름 {len(full)}개, 줄임말 {len(short)}개, 별칭 {len(alias)}개, 외국 대학 {len(FOREIGN)}개.\n"
    )
    body = "\n\n".join([
        arr("full", sorted(full), "공식 이름 (국립 접두어를 뺀 이름 포함)"),
        arr("short", sorted(short), "줄임말: 이름대, 여대, 외대, 교대, 과기대, 공대, 예대, 신대"),
        arr("alias", alias, "별칭과 줄임말 (손으로 고름)"),
        arr("foreign", FOREIGN, "외국 대학"),
    ])
    return head + "\n" + body + "\n"


def fetch():
    pages = ["대한민국의_대학_목록", "대한민국의_전문대학_목록"]
    names = set()
    for p in pages:
        url = "https://ko.wikipedia.org/wiki/" + urllib.parse.quote(p) + "?action=raw"
        req = urllib.request.Request(url, headers={"User-Agent": "neiscount-research/0.1 (offline data build)"})
        w = urllib.request.urlopen(req, timeout=60).read().decode("utf-8")
        for m in re.finditer(r"\[\[([^\]|#]+)(?:\|([^\]]*))?\]\]", w):
            n = (m.group(2) or m.group(1)).strip()
            n = re.sub(r"\s*\(.*?\)\s*", "", n)
            n = re.sub(r"^[^0-9A-Za-z가-힣]+", "", n)  # list bullets inside link text ("· 서울과학기술대학교")
            if re.search(r"(대학교|대학|학교|과학기술원)$", n) and n not in ("대학", "사이버대학", "전문대학"):
                names.add(n)
    with open(NAMES, encoding="utf-8") as f:
        header = "".join(line for line in f if line.startswith("#"))
    with open(NAMES, "w", encoding="utf-8") as f:
        f.write(header + "\n".join(sorted(names)) + "\n")
    print(f"{len(names)} names written to {NAMES}")


def main():
    cmd = sys.argv[1] if len(sys.argv) > 1 else "build"
    if cmd == "fetch":
        fetch()
    elif cmd == "build":
        with open(OUT, "w", encoding="utf-8") as f:
            f.write(build_text())
        print(f"wrote {os.path.normpath(OUT)}")
    elif cmd == "check":
        with open(OUT, encoding="utf-8") as f:
            if f.read() != build_text():
                sys.exit("universities.toml differs from what universities.py builds; run: python3 research/neiscount/universities.py build")
        print("neiscount: universities.toml is what universities.py builds from universities-names.txt")
    else:
        sys.exit(__doc__)


if __name__ == "__main__":
    main()
