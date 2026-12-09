#!/usr/bin/env python3
# corpus.tsv의 보도자료 .hwp·.pdf를 korea.kr에서 내려받아 SHA-256을 확인한다(이미 있고 맞으면 건너뜀).
# 사용: fetch_corpus.py 폴더
import sys, os, csv, hashlib, time, urllib.request
here = os.path.dirname(os.path.abspath(__file__))
out = sys.argv[1]
os.makedirs(out, exist_ok=True)
rows = [l.rstrip("\n").split("\t") for l in open(os.path.join(here, "corpus.tsv"), encoding="utf-8") if not l.startswith("#")][1:]
bad = 0
for nid, kogl, hid, pid, hsha, psha, *_ in rows:
    for ext, fid, sha in (("hwp", hid, hsha), ("pdf", pid, psha)):
        path = os.path.join(out, f"{nid}.{ext}")
        if os.path.exists(path) and hashlib.sha256(open(path, "rb").read()).hexdigest() == sha:
            continue
        url = f"https://www.korea.kr/common/download.do?fileId={fid}&tblKey=GMN"
        data = None
        for k in range(4):
            try:
                with urllib.request.urlopen(urllib.request.Request(url, headers={"User-Agent": "Mozilla/5.0"}), timeout=120) as r:
                    data = r.read()
                break
            except Exception as e:
                print(f"  {nid}.{ext}: {e}, 다시 시도", file=sys.stderr)
                time.sleep(3 * (k + 1))
        if data is None or hashlib.sha256(data).hexdigest() != sha:
            print(f"FAIL {nid}.{ext}: 내려받지 못했거나 SHA-256이 다름", file=sys.stderr)
            bad += 1
            continue
        open(path, "wb").write(data)
print(f"corpus: {len(rows)}건 확인" + (f", {bad}개 실패" if bad else ""))
sys.exit(1 if bad else 0)
