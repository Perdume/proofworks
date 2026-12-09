# P21: 스캔 PDF 용량 줄이기 효과와 빈 쪽 판별 — A4 300dpi 컬러 JPEG(q95) 스캔 모양 6쪽(1쪽은 빈 쪽 + 스캐너 잡티)을 PDF로,
# 쪽 그림만 150dpi·흑백·q70으로 다시 부호화해 같은 구조로 다시 짠다(브라우저 캔버스가 할 일을 Pillow로 흉내). poppler로 열림·렌더 확인.
import io, random, subprocess, sys, time, statistics
from PIL import Image, ImageDraw, ImageFilter
# 사용: p21_pdfshrink.py research/nondev/probes5  (5회차 p14_pdfpass.py의 build 함수를 그대로 쓴다)
src = open(sys.argv[1] + "/p14_pdfpass.py").read(); ns = {}; exec(src[:src.index("t0 = time.perf_counter()")], ns); build = ns["build"]
W, H = 2480, 3508; r = random.Random(5)
def page(blank):
    im = Image.new("RGB", (W, H), (246, 244, 238)); d = ImageDraw.Draw(im)
    if not blank:
        for y in range(300, H - 300, 70):
            x = 250
            while x < W - 300: w = r.randint(20, 120); d.rectangle([x, y, x + w, y + 34], fill=(30, 30, 35)); x += w + r.randint(15, 30)
    for _ in range(400): x, y = r.randrange(W), r.randrange(H); d.point((x, y), fill=(200, 198, 190))  # 잡티
    return im.filter(ImageFilter.GaussianBlur(0.6))
pages = [page(i == 3) for i in range(6)]
def jpg(im, q): b = io.BytesIO(); im.save(b, "JPEG", quality=q); return b.getvalue()
t0 = time.perf_counter(); big = [jpg(p, 95) for p in pages]
orig = build([("jpg", j, W, H, b"/DeviceRGB") for j in big]); open("scan_orig.pdf", "wb").write(orig)
small = [jpg(p.convert("L").resize((W // 2, H // 2), Image.LANCZOS), 70) for p in pages]
shr = build([("jpg", j, W // 2, H // 2, b"/DeviceGray") for j in small]); open("scan_small.pdf", "wb").write(shr)
print(f"원본 {len(orig)/1e6:.2f} MB → 150dpi 흑백 q70 {len(shr)/1e6:.2f} MB ({len(shr)/len(orig)*100:.1f}%), 만드는 데 {time.perf_counter()-t0:.1f} s")
for f in ["scan_orig.pdf", "scan_small.pdf"]:
    info = subprocess.run(["pdfinfo", f], capture_output=True, text=True).stdout; pg = [l for l in info.splitlines() if l.startswith("Pages")][0]
    rr = subprocess.run(["pdftoppm", "-r", "20", "-gray", "-f", "1", "-l", "1", f, f[:-4]], capture_output=True); print(f, pg.split()[-1], "쪽, 렌더", "ok" if rr.returncode == 0 else rr.stderr[:100])
# 빈 쪽 판별: 작게 줄인 흑백의 어두운 화소 비율(문턱 128)과 표준편차
for i, p in enumerate(pages):
    g = p.convert("L").resize((W // 16, H // 16)); px = list(g.tobytes()); dark = sum(v < 128 for v in px) / len(px)
    print(f"  {i+1}쪽: 어두운 화소 {dark*100:.2f}%, 표준편차 {statistics.pstdev(px):.1f}", "← 빈 쪽" if dark < 0.005 else "")
