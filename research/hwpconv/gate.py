#!/usr/bin/env python3
# hwpconv 게이트(브리프 R7-05): hwp5read 게이트 문서(research/hwp5read/corpus.tsv, 정책브리핑 보도자료 24건,
# SHA-256 고정, 저장소 밖)를 앱 경로(dist/hwpconv.html 속 WASM을 Node로)로 바꾼 뒤 독립된 읽기 도구로 확인한다.
#   DOCX  LibreOffice(soffice --convert-to txt)로 글자를 뽑아
#         원문(hwp5read 글자)과 '순서' 비율 >= 0.98, 발행 PDF(pdftotext -layout)와 '근처' 비율 >= corpus.tsv 최소값
#         표: python-docx가 읽은 본문 표의 행·열 수 = hwp5read가 읽은 표(본문, 머리말·꼬리말, 캡션 속 표; 칸이 격자에 맞는 표), 차례까지
#   HWPX  doctext(R3-02)로 다시 읽어 같은 두 비율, 표의 행·열 수도 같게
#   거절  배포용 문서는 잠긴 문서(locked, distribution)로 멈춤
#   WASM = CLI  apps/hwpconv/tests/node_wasm.mjs를 이 문서들에 돌려 다섯 형식과 zip이 CLI와 바이트까지 같음
# 비율은 research/hwp5read/compare_pdf.py의 정의(NFKC, 공백 제거, 2*M/(a+b)).
# pyhwp 공개 견본(sample-5017.hwp, fetch_sample.sh가 SHA-256 확인)을 주면 같은 원문 비율과 표 검사를 한다(PDF 없음).
# 사용: gate.py <dist 폴더> <release 폴더(hwpconv, hwp5read, doctext)> <corpus 폴더> <작업 폴더> [sample-5017.hwp]
import sys, os, json, shutil, subprocess, zipfile, importlib.util, time

here = os.path.dirname(os.path.abspath(__file__))
root = os.path.normpath(os.path.join(here, "..", ".."))
spec = importlib.util.spec_from_file_location("compare_pdf", os.path.join(root, "research", "hwp5read", "compare_pdf.py"))
cp = importlib.util.module_from_spec(spec); spec.loader.exec_module(cp)
dist, rel, corpus, work = (os.path.abspath(a) for a in sys.argv[1:5])
sample = os.path.abspath(sys.argv[5]) if len(sys.argv) > 5 else None
NEED = 0.98

def run(args, **kw):
    return subprocess.run(args, capture_output=True, **kw)

try:
    import docx  # python-docx, an independent .docx reader
except ImportError:
    docx = None
for tool in ("soffice", "pdftotext", "node"):
    if not shutil.which(tool):
        sys.exit(f"hwpconv gate: {tool} missing")
if docx is None:
    sys.exit("hwpconv gate: python-docx missing")

rows = [l.rstrip("\n").split("\t") for l in open(os.path.join(root, "research", "hwp5read", "corpus.tsv"), encoding="utf-8") if not l.startswith("#")][1:]
shutil.rmtree(work, ignore_errors=True)
wasm_out, lo_out = os.path.join(work, "wasm"), os.path.join(work, "lo")
os.makedirs(lo_out)
files = [os.path.join(corpus, f"{r[0]}.hwp") for r in rows]
if sample:
    # the sample goes through the same path under its own name, without a PDF
    rows.append([os.path.basename(sample)[:-4], "-", "-", "-", "-", "-", "read", "-", "pyhwp 견본, PDF 없음", "-"])
    files.append(sample)
t0 = time.time()

# 1. the app path: every document through the page's WASM in Node
r = run(["node", os.path.join(here, "wasm_convert.mjs"), dist, wasm_out, *files], text=True)
if r.returncode != 0:
    sys.exit("hwpconv gate: wasm_convert failed\n" + r.stderr)
print(r.stdout.strip())

# 2. LibreOffice reads every .docx once (one soffice run for all)
docxs = sorted(os.path.join(wasm_out, f) for f in os.listdir(wasm_out) if f.endswith(".docx"))
prof = "file://" + os.path.join(work, "lo-profile")  # its own profile: no clash with a running LibreOffice
r = run(["soffice", f"-env:UserInstallation={prof}", "--headless", "--convert-to", "txt:Text (encoded):UTF8", "--outdir", lo_out, *docxs], timeout=600)
if r.returncode != 0:
    sys.exit("hwpconv gate: LibreOffice failed\n" + r.stderr.decode("utf-8", "replace"))

def hwp_tables(blocks):
    """(rows, columns) of the tables a converted file holds as tables, in order."""
    out = []
    for b in blocks:
        t = b.get("type")
        if t == "table":
            # a caption (which may hold a table of its own) sits before or after its table
            before = b.get("caption_side") in ("top", "left")
            cap = hwp_tables(b.get("caption", []))
            nr = len(b["rows"]); nc = max((len(x) for x in b["rows"]), default=0)
            fits = all(c["row"] < nr and c["col"] < nc for c in b["cells"])
            out += cap if before else []
            if nr and nc and fits:
                out.append((nr, nc))
            out += [] if before else cap
        elif t in ("header", "footer"):
            out += hwp_tables(b["blocks"])
    return out

def docx_tables(path):
    return [(len(t.rows), len(t.columns)) for t in docx.Document(path).tables]

def doctext_read(path):
    d = os.path.join(work, "unz")
    shutil.rmtree(d, ignore_errors=True)
    zipfile.ZipFile(path).extractall(d)
    text = run([os.path.join(rel, "doctext"), d]).stdout.decode("utf-8")
    j = json.loads(run([os.path.join(rel, "doctext"), "--json", d]).stdout.decode("utf-8").splitlines()[0])
    tabs = [(len(b["rows"]), max((len(x) for x in b["rows"]), default=0)) for b in j["blocks"] if b.get("type") == "table"]
    return text, tabs

fails, done, refused = [], 0, 0
tot = {"docx": [0, 0, 0], "hwpx": [0, 0, 0]}
ntab = 0
tot_sample = {}
print("문서\tDOCX 원문/PDF\tHWPX 원문/PDF\t표(행×열) 수\t기준(PDF)")
for nid, kogl, hid, pid, hsha, psha, expect, mn, note, title in rows:
    name = f"{nid}.hwp"
    hwp = files[[os.path.basename(f) for f in files].index(name)]
    show = json.load(open(os.path.join(wasm_out, name + ".show.json"), encoding="utf-8"))
    if expect == "refused":
        ok = show["ok"] is False and show.get("locked") is True and show.get("error_kind") == "distribution"
        print(f"{nid}\t거절: {show.get('error_kind')} (잠김 {show.get('locked')})\t\t\t{'통과' if ok else '실패'}")
        refused += ok
        if not ok:
            fails.append(nid)
        continue
    if not show["ok"]:
        print(f"{nid}\t읽기 실패: {show.get('error')}"); fails.append(nid); continue
    orig = run([os.path.join(rel, "hwp5read"), hwp]).stdout.decode("utf-8")
    hjson = json.loads(run([os.path.join(rel, "hwp5read"), "--json", hwp]).stdout.decode("utf-8"))
    want_tabs = hwp_tables(hjson["blocks"])
    pdf_path = os.path.join(corpus, f"{nid}.pdf")
    pdf = run(["pdftotext", "-q", "-enc", "UTF-8", "-layout", pdf_path, "-"]).stdout.decode("utf-8", "replace") if mn != "-" else None
    lo = open(os.path.join(lo_out, f"{nid}.txt"), encoding="utf-8-sig").read()
    hx_text, hx_tabs = doctext_read(os.path.join(wasm_out, f"{nid}.hwpx"))
    dx_tabs = docx_tables(os.path.join(wasm_out, f"{nid}.docx"))
    cells = []
    ok = True
    for kind, text in (("docx", lo), ("hwpx", hx_text)):
        r_orig = cp.compare(text, orig)[0]          # 순서 비율: 원문 글자와 차례까지 같게
        n = len(cp.norm(text)) + len(cp.norm(orig))
        if pdf is None:
            good = r_orig >= NEED
            tot_sample[kind] = r_orig
            cells.append(f"{r_orig:.4f}/-{'' if good else ' ✗'}")
        else:
            r_pdf = cp.compare(text, pdf)[2]        # 근처 비율: 발행 PDF와 (hwp5read 게이트와 같은 정의)
            tot[kind][0] += r_orig * n; tot[kind][1] += r_pdf * n; tot[kind][2] += n
            good = r_orig >= NEED and r_pdf >= float(mn)
            cells.append(f"{r_orig:.4f}/{r_pdf:.4f}{'' if good else ' ✗'}")
        ok &= good
    tabs_ok = dx_tabs == want_tabs and hx_tabs == want_tabs
    ok &= tabs_ok
    ntab += len(want_tabs)
    tab_cell = f"{len(want_tabs)} 같음" if tabs_ok else f"✗ hwp {want_tabs} docx {dx_tabs} hwpx {hx_tabs}"
    print(f"{nid}\t{cells[0]}\t{cells[1]}\t{tab_cell}\t{mn}" + (f"  ({note})" if note != "-" else ""))
    done += ok
    if not ok:
        fails.append(nid)

avg = lambda k, i: tot[k][i] / tot[k][2] if tot[k][2] else 0
print(f"gate: {done} documents through the page's WASM: DOCX (LibreOffice) = 원문 {avg('docx', 0):.4f}, PDF {avg('docx', 1):.4f}; "
      f"HWPX (doctext) = 원문 {avg('hwpx', 0):.4f}, PDF {avg('hwpx', 1):.4f} (글자 수 가중); {ntab} tables with equal rows and columns; "
      f"{refused} distribution document refused as locked ({time.time() - t0:.0f} s)"
      + (f"; pyhwp sample: DOCX {tot_sample['docx']:.4f}, HWPX {tot_sample['hwpx']:.4f} of 원문" if tot_sample else ""))

# 3. WASM = CLI on the same documents, every format and the zip of many
r = run(["node", os.path.join(root, "apps", "hwpconv", "tests", "node_wasm.mjs"), dist, os.path.join(rel, "hwpconv"), os.path.join(work, "node"), corpus], text=True)
print(r.stdout.strip() or r.stderr.strip())
if r.returncode != 0:
    fails.append("node_wasm")
if fails:
    print("FAIL:", " ".join(fails)); sys.exit(1)
