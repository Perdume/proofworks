# P14: 사진 → PDF 재인코딩 없는 패스스루가 표준 판독기에서 원본 바이트 그대로 나오는지, LibreOffice PDF의 xref 형식
import io, struct, zlib, subprocess, sys, os, time
from PIL import Image
from pypdf import PdfReader
def jpeg(mode, size=(640, 480)):
    b = io.BytesIO(); Image.new(mode, size, (30, 120, 200) if mode == "RGB" else 100 if mode == "L" else (10, 20, 30, 40)).save(b, "JPEG", quality=85); return b.getvalue()
def png_idat(w, h):
    raw = b"".join(b"\x01" + bytes((x * 7 + y) & 255 for x in range(w * 3)) for y in range(h))  # 줄마다 Sub 필터(=predictor 15가 허용)
    return zlib.compress(raw, 9)
def build(imgs):
    objs = []; kids = []
    def add(b): objs.append(b); return len(objs)
    pages_no = 2; add(b"<< /Type /Catalog /Pages 2 0 R >>"); add(None)
    for kind, data, w, h, cs in imgs:
        filt = b"/Filter /DCTDecode" if kind == "jpg" else b"/Filter /FlateDecode /DecodeParms << /Predictor 15 /Colors 3 /BitsPerComponent 8 /Columns %d >>" % w
        dec = b" /Decode [1 0 1 0 1 0 1 0]" if cs == b"/DeviceCMYK" else b""
        im = add(b"<< /Type /XObject /Subtype /Image /Width %d /Height %d /ColorSpace %s /BitsPerComponent 8 %s%s /Length %d >>\nstream\n" % (w, h, cs, filt, dec, len(data)) + data + b"\nendstream")
        c = b"q %d 0 0 %d 0 0 cm /Im0 Do Q" % (w, h)
        co = add(b"<< /Length %d >>\nstream\n" % len(c) + c + b"\nendstream")
        kids.append(add(b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 %d %d] /Resources << /XObject << /Im0 %d 0 R >> >> /Contents %d 0 R >>" % (w, h, im, co)))
    objs[1] = b"<< /Type /Pages /Kids [%s] /Count %d >>" % (b" ".join(b"%d 0 R" % k for k in kids), len(kids))
    out = bytearray(b"%PDF-1.7\n%\xe2\xe3\xcf\xd3\n"); offs = []
    for i, o in enumerate(objs, 1): offs.append(len(out)); out += b"%d 0 obj\n" % i + o + b"\nendobj\n"
    x = len(out); out += b"xref\n0 %d\n0000000000 65535 f \n" % (len(objs) + 1) + b"".join(b"%010d 00000 n \n" % o for o in offs)
    out += b"trailer\n<< /Size %d /Root 1 0 R >>\nstartxref\n%d\n%%%%EOF\n" % (len(objs) + 1, x); return bytes(out)
t0 = time.perf_counter()
J = {m: jpeg(m) for m in ("RGB", "L", "CMYK")}; P = png_idat(320, 200)
cs = {"RGB": b"/DeviceRGB", "L": b"/DeviceGray", "CMYK": b"/DeviceCMYK"}
pdf = build([("jpg", J[m], 640, 480, cs[m]) for m in J] + [("png", P, 320, 200, b"/DeviceRGB")])
open("p14.pdf", "wb").write(pdf); print(f"built {len(pdf)} bytes in {(time.perf_counter()-t0)*1e3:.1f} ms")
r = PdfReader("p14.pdf"); ok = 0
for i, (p, m) in enumerate(zip(r.pages, list(J) + ["PNG"])):
    x = p["/Resources"]["/XObject"]["/Im0"].get_object(); raw = x._data
    same = raw == (J[m] if m != "PNG" else P); ok += same
    print(f"page {i+1} {m}: stream bytes identical to source = {same}")
print("pdfinfo:", subprocess.run(["pdfinfo", "p14.pdf"], capture_output=True, text=True).stdout.split("Pages:")[1].split("\n")[0].strip(), "pages")
r2 = subprocess.run(["pdftoppm", "-r", "10", "-png", "p14.pdf", "pp"], capture_output=True, text=True); print("pdftoppm rc", r2.returncode, r2.stderr.strip()[:200])
print(f"passthrough identical: {ok}/4")
