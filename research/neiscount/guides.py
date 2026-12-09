#!/usr/bin/env python3
"""Checks neiscount's rules files against the official writing guides (기재요령 PDFs).

    python3 -I research/neiscount/guides.py check [--cache DIR]

Downloads the seven guides (2024 high school; 2025 and 2026 elementary, middle and high
school) into DIR (default /tmp/neiscount-guides; files already there are reused), checks
their SHA-256, extracts the pages the rules files cite with `pdftotext -layout`, and
confirms that

  - the limits page of each edition carries the byte footnote ("한글 1자는 3Byte,
    영문·숫자 1자는 1Byte, 엔터(Enter)는 1Byte") with the file's [bytes] values,
  - every limit of that edition (area name and character count) is printed on that page,
  - every rule's page carries its item marker (가., 나., …, 4.) and the guide's own word for
    the rule's category.

Printed page N is PDF page N + 6 in every edition (cover and contents pages).
Needs network and poppler's pdftotext; part of `make verify-full`.
"""
import hashlib
import os
import re
import subprocess
import sys
import tomllib
import urllib.request

HERE = os.path.dirname(os.path.abspath(__file__))
RULES = os.path.join(HERE, "..", "..", "crates", "neiscount", "rules")
STAR = "https://star.moe.go.kr/afile/fileDownload/{}?menuName=m21100&bdId={}"

# (year, level, url, sha256)
GUIDES = [
    (2024, "high", "https://files-scs.pstatic.net/2025/02/18/au6W6sDXxm/2024%ED%95%99%EB%85%84%EB%8F%84+%ED%95%99%EA%B5%90%EC%83%9D%ED%99%9C%EA%B8%B0%EB%A1%9D%EB%B6%80+%EA%B8%B0%EC%9E%AC%EC%9A%94%EB%A0%B9(%EA%B3%A0%EB%93%B1%ED%95%99%EA%B5%90).pdf",
     "7e9e3be4426f8be934b26b8d8037f15005b251510b3188e3b9f475eaaa5a2778"),
    (2025, "high", STAR.format("Zenmn", 70413), "8e667f1540c92ba78166e2ce194d4f82bf39782d3c4c11172bef64d3886b04f4"),
    (2025, "middle", STAR.format("Henmn", 70412), "96575ee2ae57df4a24ffa1e76f11e64b2d3506533289aadfed2187594334d45a"),
    (2025, "elementary", STAR.format("Genmn", 70411), "b9856e5358f8071353f111c2c53a4d94d0d93ee85afda213a91ae6932665ce97"),
    (2026, "high", STAR.format("HtLmn", 107752), "c122b02eb6d230976c42474cc5dd96937c084dffd2ea29ce597bbb71d5a974cd"),
    (2026, "middle", STAR.format("vMLmn", 107749), "5343731dec637349597eaeff280765a1c223d23859c253cafc33becc358eead6"),
    (2026, "elementary", STAR.format("FtLmn", 107748), "72dd61629c0f841bbc75adbf9250130a71d44cf2fff2a8568bd6eb905ff2b496"),
]
OFFSET = 6

# The guide's own word for each category, which must be on the cited page.
WORDS = {
    "lang-test": "공인어학시험", "contest-outside": "대회", "outside-award": "교외상", "cert-test": "인증시험",
    "mock-exam": "모의고사", "paper": "논문", "book": "도서출간", "ip": "지식재산권", "overseas": "해외",
    "parent": "사회", "scholarship": "장학", "university": "대학명", "org": "기관명", "school-name": "학교명",
    "contest-school": "교내", "license": "자격증",
}


def fetch(cache, year, level, url, digest):
    path = os.path.join(cache, f"{year}-{level}.pdf")
    if not os.path.exists(path):
        req = urllib.request.Request(url, headers={"User-Agent": "neiscount-research/0.1"})
        data = urllib.request.urlopen(req, timeout=180).read()
        with open(path, "wb") as f:
            f.write(data)
    with open(path, "rb") as f:
        got = hashlib.sha256(f.read()).hexdigest()
    if got != digest:
        sys.exit(f"{year} {level}: {path} has SHA-256 {got}, expected {digest} (a new edition? update guides.py)")
    return path


def page_text(pdf, printed):
    n = printed + OFFSET
    out = subprocess.run(["pdftotext", "-layout", "-f", str(n), "-l", str(n), pdf, "-"],
                         capture_output=True, check=True).stdout.decode("utf-8", "replace")
    return re.sub(r"\s+", "", out).replace("･", "·").replace("ㆍ", "·").replace("․", "·")


def num(p):
    return int(p.removeprefix("p."))


def main():
    if len(sys.argv) < 2 or sys.argv[1] != "check":
        sys.exit(__doc__)
    cache = sys.argv[sys.argv.index("--cache") + 1] if "--cache" in sys.argv else "/tmp/neiscount-guides"
    os.makedirs(cache, exist_ok=True)
    try:
        subprocess.run(["pdftotext", "-v"], capture_output=True, check=False)
    except FileNotFoundError:
        sys.exit("guides.py: pdftotext (poppler-utils) is needed")
    checked_limits = checked_rules = 0
    for year, level, url, digest in GUIDES:
        pdf = fetch(cache, year, level, url, digest)
        with open(os.path.join(RULES, f"{year}.toml"), "rb") as f:
            doc = tomllib.load(f)
        limits = [l for l in doc.get("limit", []) if level in l.get("levels", doc["levels"])]
        pages = {l["page"] for l in limits}
        if len(pages) != 1:
            sys.exit(f"{year} {level}: limits cite {pages}, expected one page")
        text = page_text(pdf, num(pages.pop()))
        b = doc["bytes"]
        foot = f"한글1자는{b['hangul']}Byte,영문·숫자1자는{b['ascii']}Byte,엔터(Enter)는{b['enter']}Byte"
        if foot not in text:
            sys.exit(f"{year} {level}: byte footnote {foot!r} not on the limits page")
        for l in limits:
            # Table cells wrap ("1~4학년" can land between the words of a name), so each
            # whitespace-separated word of the name is looked up on its own.
            words = [w for w in l["name"].split("(")[0].split() if w]
            missing = [w for w in words if w not in text]
            if not words or missing:
                sys.exit(f"{year} {level}: {l['area']}: {missing or l['name']!r} not on {l['page']}")
            if "chars" in l:
                c = l["chars"]
                forms = {f"{c}자", f"{c:,}자"}
                if not any(fm in text for fm in forms):
                    sys.exit(f"{year} {level}: {l['area']}: {c}자 not on {l['page']}")
            checked_limits += 1
        for r in doc.get("rule", []):
            if level not in r.get("levels", doc["levels"]):
                continue
            t = page_text(pdf, num(r["page"]))
            item = r["item"]
            marker = (item.split(".")[1] + ".") if "." in item else (item + ".")
            if marker not in t:
                sys.exit(f"{year} {level}: rule {r['id']}: item {item} ({marker}) not on {r['page']}")
            word = WORDS[r["category"]]
            if word not in t:
                sys.exit(f"{year} {level}: rule {r['id']}: {word!r} not on {r['page']}")
            checked_rules += 1
    print(f"neiscount: {len(GUIDES)} guides (SHA-256 pinned): {checked_limits} limits and "
          f"{checked_rules} rule citations found on the cited pages")


if __name__ == "__main__":
    main()
