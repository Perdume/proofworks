# P28: 폴더 속 개인정보 파일 찾기. 합성 파일 600개(xlsx·docx·hwpx·csv(cp949)·txt·pdf, 20%에 주민번호)를 형식별로 글자만 꺼내
# 저장소의 kpii 판별기(CLI)에 넣어 파일 단위 재현율·오탐과 속도를 잰다. 음성 파일에는 880 바코드·주문번호·사업자번호를 심는다
import sys, os, io, re, csv, json, time, random, zipfile, subprocess, shutil
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from openpyxl import Workbook, load_workbook
from reportlab.pdfgen import canvas
from reportlab.pdfbase import pdfmetrics
from reportlab.pdfbase.cidfonts import UnicodeCIDFont
from p26_pdftext import extract, lines
from docxmini import docx
KPII, OUT, HWPX = sys.argv[1], sys.argv[2], sys.argv[3]
R = random.Random(28); pdfmetrics.registerFont(UnicodeCIDFont("HYSMyeongJo-Medium"))
def rrn(new):
    y = R.randint(1950, 2015); m, d = R.randint(1, 12), R.randint(1, 28); s = (1 if R.random() < .5 else 2) + (2 if y >= 2000 else 0)
    head = f"{y % 100:02d}{m:02d}{d:02d}{s}"
    if new: return head[:6] + "-" + head[6] + "".join(str(R.randint(0, 9)) for _ in range(6))  # 2020-10 이후 발급: 검증숫자 없음
    body = head + "".join(str(R.randint(0, 9)) for _ in range(5)); w = [2, 3, 4, 5, 6, 7, 8, 9, 2, 3, 4, 5]
    return body[:6] + "-" + body[6:] + str((11 - sum(int(a) * b for a, b in zip(body, w)) % 11) % 10)
def ean():
    b = "880" + "".join(str(R.randint(0, 9)) for _ in range(9)); return b + str((10 - sum(int(c) * (3 if i % 2 else 1) for i, c in enumerate(b)) % 10) % 10)
NAMES = ["김민준", "이서연", "박도윤", "최하은", "정지호", "강서준"]
def rows(pos):
    out = [["이름", "주민등록번호" if pos else "상품바코드", "연락처", "주문번호", "비고"]]
    for _ in range(R.randint(5, 30)):
        out.append([R.choice(NAMES), rrn(R.random() < .5) if pos else ean(), f"010-{R.randint(1000,9999)}-{R.randint(1000,9999)}" if pos else f"{R.randint(100,999)}-{R.randint(10,99)}-{R.randint(10000,99999)}",
                    str(R.randint(10**12, 10**13 - 1)), f"2026-{R.randint(1,12):02d}-{R.randint(1,28):02d} 접수"])
    return out
def make(path, kind, pos):
    t = rows(pos)
    if kind == "xlsx":
        wb = Workbook(); ws = wb.active; [ws.append(r) for r in t]; wb.save(path)
    elif kind == "csv": open(path, "wb").write("\n".join(",".join(r) for r in t).encode("cp949"))
    elif kind == "txt": open(path, "w").write("\n".join(f"{r[0]} 님 {r[1]} 연락 {r[2]} 주문 {r[3]}" for r in t))
    elif kind == "docx": docx(path, "".join(f'<w:p><w:r><w:t>{r[0]} </w:t></w:r><w:r><w:rPr><w:b/></w:rPr><w:t>{r[1]}</w:t></w:r><w:r><w:t> {r[2]} {r[3]}</w:t></w:r></w:p>' for r in t))
    elif kind == "hwpx":
        zi = zipfile.ZipFile(HWPX); body = "".join(f"<hp:p><hp:run><hp:t>{r[0]} {r[1]} {r[2]}</hp:t></hp:run></hp:p>" for r in t)
        with zipfile.ZipFile(path, "w") as zo:
            for it in zi.infolist():
                d = zi.read(it.filename)
                if it.filename == "Contents/section0.xml": d = d.replace(b"</hs:sec>", body.encode() + b"</hs:sec>")
                if it.filename == "Preview/PrvText.txt": d = (" ".join(t[1]) + "\r\n").encode("utf-8")
                zo.writestr(it, d)
    elif kind == "pdf":
        c = canvas.Canvas(path); y = 800
        for r in t: c.setFont("HYSMyeongJo-Medium", 9); c.drawString(40, y, "  ".join(r)); y -= 12
        c.save()
def text(path):  # 형식별 글자 꺼내기(엔진 대역): 엑셀은 CSV로, zip 문서는 XML 글자, PDF는 P26
    k = path.rsplit(".", 1)[1]; csvmode = k in ("xlsx", "csv")
    if k == "xlsx": t = "\n".join(",".join("" if v is None else str(v) for v in r) for r in load_workbook(path, read_only=True).active.iter_rows(values_only=True))
    elif k == "csv":
        b = open(path, "rb").read()
        try: t = b.decode("utf-8")
        except UnicodeDecodeError: t = b.decode("cp949")
    elif k == "txt": t = open(path, encoding="utf-8").read()
    elif k in ("docx", "hwpx"):
        z = zipfile.ZipFile(path); parts = [n for n in z.namelist() if n.endswith(".xml") and ("word/" in n or "Contents/section" in n)]
        t = "\n".join(re.sub(r"<[^>]+>", " ", z.read(n).decode()) for n in parts)
        if "Preview/PrvText.txt" in z.namelist(): t += "\n" + z.read("Preview/PrvText.txt").decode("utf-8", "replace")
    elif k == "pdf": t = "\n".join(l for g, _, _ in extract(path) for l in lines(g))
    return t, csvmode
if __name__ == "__main__":
    shutil.rmtree(OUT, ignore_errors=True); os.makedirs(OUT); kinds = ["xlsx", "docx", "hwpx", "csv", "txt", "pdf"]; truth = {}
    for i in range(600):
        k = kinds[i % 6]; pos = R.random() < .2; p = f"{OUT}/f{i:03d}.{k}"; make(p, k, pos); truth[p] = pos
    size = sum(os.path.getsize(p) for p in truth); te = tk = 0; res = {}
    for p in truth:
        t0 = time.perf_counter(); t, cm = text(p); t1 = time.perf_counter()
        r = subprocess.run([KPII, "scan", "--kinds", "rrn,frn"] + (["--csv"] if cm else []), input=t.encode(), capture_output=True); t2 = time.perf_counter()
        te += t1 - t0; tk += t2 - t1; res[p] = [l.split("\t") for l in r.stdout.decode().splitlines()]
    by = {}
    for p, pos in truth.items():
        k = p.rsplit(".", 1)[1]; F = [f for f in res[p] if f[2] in ("rrn", "frn") and f[3] in ("high", "medium")]; b = by.setdefault(k, [0, 0, 0, 0, 0, 0])
        hit = bool(F); sure = any(not f[5].isdigit() or k in ("xlsx", "csv") for f in F)  # 구분자 있음 또는 머리글 문맥(표)
        b[0] += pos; b[1] += pos and hit; b[2] += (not pos); b[3] += (not pos) and hit; b[4] += pos and sure; b[5] += (not pos) and sure
    print(f"files 600 ({size/1e6:.1f} MB): positives {sum(truth.values())}")
    for k, (P, TP, N, FP, TS, FS) in by.items(): print(f"  {k:5} found {TP}/{P} files with 주민번호, false alarm {FP}/{N} | '확실'만(구분자·머리글): found {TS}/{P}, false {FS}/{N}")
    print(f"extract {te:.2f}s ({600/te:.0f} files/s, Python stand-ins), kpii {tk:.2f}s incl. process start per file")
    big = "\n".join(text(p)[0] for p in list(truth)[:60]) * 20; t0 = time.perf_counter(); subprocess.run([KPII, "scan", "--kinds", "rrn,frn,phone"], input=big.encode(), capture_output=True); dt = time.perf_counter() - t0
    print(f"kpii native on one {len(big.encode())/1e6:.1f} MB text: {dt*1e3:.0f} ms = {len(big.encode())/1e6/dt:.0f} MB/s")
