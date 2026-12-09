#!/usr/bin/env python3
# korea.kr 보도자료 목록을 훑어 같은 보도자료에 .hwp와 .pdf 첨부가 함께 있는 것을 찾는다.
# 사용: find_pairs.py 끝쪽 [시작쪽] > pairs.tsv   (newsId, 공공누리 표시, hwp fileId, pdf fileId, 제목)
import re, sys, html, urllib.request, time
UA = {"User-Agent": "Mozilla/5.0 (research; hwp5read corpus finder)"}
def get(url):
    for i in range(3):
        try:
            with urllib.request.urlopen(urllib.request.Request(url, headers=UA), timeout=30) as r:
                return r.read().decode("utf-8", "replace")
        except Exception as e:
            err = e; time.sleep(2 * (i + 1))
    print("fail", url, err, file=sys.stderr); return ""
pages = int(sys.argv[1]) if len(sys.argv) > 1 else 5
first = int(sys.argv[2]) if len(sys.argv) > 2 else 1
seen = set()
for p in range(first, pages + 1):
    lst = get(f"https://www.korea.kr/briefing/pressReleaseList.do?pageIndex={p}")
    for nid in re.findall(r"pressReleaseView\.do\?newsId=(\d+)", lst):
        if nid in seen: continue
        seen.add(nid)
        page = get(f"https://www.korea.kr/briefing/pressReleaseView.do?newsId={nid}")
        files = re.findall(r'download\.do\?fileId=(\d+)&amp;tblKey=GMN">\s*<img[^>]*>([^<]*)</a>', page)
        hwp = [(f, n.strip()) for f, n in files if n.strip().lower().endswith(".hwp")]
        pdf = [(f, n.strip()) for f, n in files if n.strip().lower().endswith(".pdf")]
        if not hwp or not pdf: continue
        kogl = re.search(r"<!-- 유형(\d) -->", page)
        print(nid, kogl.group(1) if kogl else "-", hwp[0][0], pdf[0][0], html.unescape(hwp[0][1]), sep="\t", flush=True)
