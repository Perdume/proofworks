#!/usr/bin/env python3
# corpus.tsv의 문서마다 hwp5read 글자 출력과 PDF(pdftotext -layout)를 비교한다(compare_pdf.py 방식).
# 읽어야 할 문서는 '근처' 비율이 min 이상, 거절해야 할 문서(배포용)는 종료 코드 3이어야 통과.
# 사용: run_corpus.py hwp5read실행파일 폴더
import sys, os, subprocess, importlib.util
here = os.path.dirname(os.path.abspath(__file__))
spec = importlib.util.spec_from_file_location("compare_pdf", os.path.join(here, "compare_pdf.py"))
cp = importlib.util.module_from_spec(spec); spec.loader.exec_module(cp)
binary, folder = sys.argv[1], sys.argv[2]
rows = [l.rstrip("\n").split("\t") for l in open(os.path.join(here, "corpus.tsv"), encoding="utf-8") if not l.startswith("#")][1:]
fails, read, refused, tot = [], 0, 0, [0, 0, 0, 0]
print("문서\t순서\t이동\t근처\t글자(내 쪽/PDF)\t기준")
for nid, kogl, hid, pid, hsha, psha, expect, mn, note, title in rows:
    hwp, pdf = os.path.join(folder, f"{nid}.hwp"), os.path.join(folder, f"{nid}.pdf")
    r = subprocess.run([binary, hwp], capture_output=True)
    if expect == "refused":
        ok = r.returncode == 3
        print(f"{nid}\t거절(종료 코드 {r.returncode})\t\t\t\t{'통과' if ok else '실패'}")
        refused += ok
        if not ok:
            fails.append(nid)
        continue
    if r.returncode != 0:
        print(f"{nid}\t읽기 실패: {r.stderr.decode('utf-8', 'replace').strip()}")
        fails.append(nid)
        continue
    text = r.stdout.decode("utf-8")
    pdft = subprocess.run(["pdftotext", "-q", "-enc", "UTF-8", "-layout", pdf, "-"], capture_output=True, check=True).stdout.decode("utf-8", "replace")
    r1, r2, r3, a, b, _, _ = cp.compare(text, pdft)
    need = float(mn)
    ok = r3 >= need
    read += 1
    tot[0] += r1 * (len(a) + len(b)); tot[1] += r2 * (len(a) + len(b)); tot[2] += r3 * (len(a) + len(b)); tot[3] += len(a) + len(b)
    print(f"{nid}\t{r1:.4f}\t{r2:.4f}\t{r3:.4f}\t{len(a)}/{len(b)}\t{'≥' if ok else '<'} {need}" + (f"  ({note})" if note != "-" else ""))
    if not ok:
        fails.append(nid)
print(f"corpus: {read}건 읽음, 글자 수 가중 평균 순서 {tot[0]/tot[3]:.4f} 이동 {tot[1]/tot[3]:.4f} 근처 {tot[2]/tot[3]:.4f}; 배포용 {refused}건 거절")
if fails:
    print("FAIL:", " ".join(fails)); sys.exit(1)
