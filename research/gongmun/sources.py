#!/usr/bin/env python3
"""Oracle for gongmun's rule sources (verify-full).

Downloads the two source documents, checks they are the pinned editions
(SHA-256), extracts the text of each cited page and checks that every quote in
quotes.tsv is on that page (white space ignored). Needs network access and
`pdftotext` (poppler) or the `pypdf` module.

    python3 -I research/gongmun/sources.py [--cache DIR]
"""
import hashlib
import os
import re
import shutil
import subprocess
import sys
import urllib.request

HERE = os.path.dirname(os.path.abspath(__file__))
SOURCES = {
    # 행정안전부 「2025 행정업무운영 편람」(2025. 12. 17. 최종), mois.go.kr 게시 2026. 1. 2.
    "mois2025": (
        "https://www.mois.go.kr/cmm/fms/FileDown.do?atchFileId=FILE_00141723RKL5RWf&fileSn=0",
        "7cfb1d6db7097062d2469564618c56f7a75a7f3bb3a79dd15876f100ccc76f5f",
    ),
    # 경기도교육청 「공문서로 소통하기」(2024. 10., 2020 편람 기준)
    "goe": (
        "https://www.goe.go.kr/resource/old/BBSMSTR_000000000028/BBS_202412020400149880.pdf",
        "d19f4740b465153fd03c2d8943831652c2efbdbe00389d6a03a4953b8cb5c621",
    ),
}


def fetch(name, cache):
    url, sha = SOURCES[name]
    path = os.path.join(cache, name + ".pdf")
    if not os.path.exists(path):
        req = urllib.request.Request(url, headers={"User-Agent": "proofworks-gongmun-oracle"})
        with urllib.request.urlopen(req, timeout=120) as r, open(path + ".part", "wb") as f:
            shutil.copyfileobj(r, f)
        os.replace(path + ".part", path)
    got = hashlib.sha256(open(path, "rb").read()).hexdigest()
    if got != sha:
        sys.exit(f"sources: {name} changed: sha256 {got}, pinned {sha} (a new edition? update quotes.tsv and the rules)")
    return path


def page_text(path, page):
    if shutil.which("pdftotext"):
        out = subprocess.run(["pdftotext", "-f", str(page), "-l", str(page), "-layout", path, "-"],
                             capture_output=True, check=True)
        return out.stdout.decode("utf-8", "replace")
    import pypdf  # noqa: PLC0415
    return pypdf.PdfReader(path).pages[page - 1].extract_text() or ""


def squash(s):
    return re.sub(r"\s+", "", s)


def main():
    cache = os.path.join(HERE, "..", "..", "target", "gongmun-sources")
    if "--cache" in sys.argv:
        cache = sys.argv[sys.argv.index("--cache") + 1]
    os.makedirs(cache, exist_ok=True)
    paths = {name: fetch(name, cache) for name in SOURCES}
    pages = {}
    n = 0
    bad = []
    for line in open(os.path.join(HERE, "quotes.tsv"), encoding="utf-8"):
        if line.startswith("#") or not line.strip():
            continue
        doc, printed, pdf_page, quote = line.rstrip("\n").split("\t")
        key = (doc, int(pdf_page))
        if key not in pages:
            pages[key] = squash(page_text(paths[doc], int(pdf_page)))
        if squash(quote) not in pages[key]:
            bad.append(f"{doc} p.{printed} (pdf {pdf_page}): {quote}")
        n += 1
    if bad:
        print("sources: quotes not found on their page:\n  " + "\n  ".join(bad))
        sys.exit(1)
    print(f"sources: both editions match their pinned SHA-256; {n} quoted rules and examples found on their cited pages")


if __name__ == "__main__":
    main()
