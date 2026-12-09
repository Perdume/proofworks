# P33: PDF를 "가렸는데 정말 가려졌나". 흔한 잘못된 가리기 아홉 가지와 바르게 가린 PDF를 만들고, 검사기가
# (1) 덮개 밑에 남은 글자 (2) 반투명 덮개 (3) 그림 위 덮개(그림 픽셀은 그대로) (4) 보이지 않는 글자층(OCR) (5) 적용 안 한 가리기 표시
# (6) 이전 판(증분 저장)에 남은 글자를 찾는지, 실제 공문서·사무 PDF에서 헛경보가 없는지 잰다. 각 함정은 pypdf로 실제로 꺼내 보아 "샌다"를 확인한다
import sys, os, io, re, json, time, glob, difflib, subprocess
import numpy as np
from PIL import Image
from pypdf import PdfReader, PdfWriter
from pypdf.annotations import Rectangle, Highlight
from pypdf.generic import NameObject, ArrayObject, FloatObject, DictionaryObject, RectangleObject
from reportlab.pdfgen import canvas
from reportlab.pdfbase import pdfmetrics
from reportlab.pdfbase.cidfonts import UnicodeCIDFont
sys.path.insert(0, sys.argv[3] if len(sys.argv) > 3 else os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "probes9"))
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import p26_pdftext as P  # 글꼴·어휘 분석·행렬은 9회차 P26을 그대로 쓴다
pdfmetrics.registerFont(UnicodeCIDFont("HYSMyeongJo-Medium"))
RRN, BACK = "900101-1234567", "1234567"
def base(c, rrn=RRN):
    c.setFont("HYSMyeongJo-Medium", 14); c.drawString(72, 760, "주민등록증 사본 (제출용)")
    c.setFont("Helvetica", 12); c.drawString(72, 730, "Name: HONG GILDONG"); c.drawString(72, 710, "RRN: " + rrn); c.drawString(72, 690, "Addr: 12 Jongno-gu, Seoul")
X0 = 72 + pdfmetrics.stringWidth("RRN: 900101-", "Helvetica", 12); X1 = 72 + pdfmetrics.stringWidth("RRN: " + RRN, "Helvetica", 12)
def mk(path, fn, annot=None):
    b = io.BytesIO(); c = canvas.Canvas(b); fn(c); c.showPage(); c.save()
    if annot is None: open(path, "wb").write(b.getvalue()); return
    w = PdfWriter(clone_from=PdfReader(io.BytesIO(b.getvalue()))); annot(w); w.write(path)
def cover(color, alpha=1.0):
    def f(c):
        base(c); c.setFillColorRGB(*color); c.setFillAlpha(alpha); c.rect(X0 - 1, 706, X1 - X0 + 2, 14, stroke=0, fill=1)
    return f
def card_png(masked):
    import p32_imgmask as I
    im = I.card("900101", BACK, 3); bx = I.box("900101")
    if masked: im = I.apply(im, bx, "opaque", 0)
    p = os.path.join(OUT, "card_%d.png" % masked); im.save(p); return p, bx
def img_page(masked, ocr, rect):
    def f(c):
        p, bx = card_png(masked); c.drawImage(p, 72, 400, 428, 270)  # 856×540 px를 428×270 pt로(0.5배)
        x0, y0, x1, y1 = bx; px = lambda x: 72 + x * .5; py = lambda y: 400 + (540 - y) * .5
        if ocr:  # 스캔 OCR이 깐 보이지 않는 글자층(Tr 3)
            t = c.beginText(px(300), py(230 + 37)); t.setTextRenderMode(3); t.setFont("Helvetica", 20); t.textOut("900101-" + BACK); c.drawText(t)
        if rect: c.setFillColorRGB(0, 0, 0); c.rect(px(x0), py(y1), (x1 - x0) * .5, (y1 - y0) * .5, stroke=0, fill=1)
    return f
def add_annot(sub, **kw):
    def f(w):
        if sub == "Square": a = Rectangle(rect=(X0 - 1, 706, X1 + 1, 720), interior_color="000000")
        elif sub == "Highlight":
            a = Highlight(rect=(72, 706, X1, 720), quad_points=ArrayObject([FloatObject(v) for v in (72, 720, X1, 720, 72, 706, X1, 706)]), highlight_color="ffff00")
        else: a = DictionaryObject({NameObject("/Type"): NameObject("/Annot"), NameObject("/Subtype"): NameObject("/Redact"), NameObject("/Rect"): RectangleObject((X0 - 1, 706, X1 + 1, 720)), NameObject("/IC"): ArrayObject([FloatObject(0)] * 3)})
        w.add_annotation(0, a)
    return f
def masked_ok(c): base(c, "900101-"); c.setFillColorRGB(0, 0, 0); c.rect(X0 - 1, 706, X1 - X0 + 2, 14, stroke=0, fill=1)
def incremental(src, dst):  # 처음 판을 저장한 뒤, 같은 파일에 "가린 판"을 덧붙여 저장(Acrobat 기본 '저장'과 같은 증분 저장)
    w = PdfWriter(src, incremental=True); b = io.BytesIO(); c = canvas.Canvas(b); masked_ok(c); c.showPage(); c.save()
    newp = PdfReader(io.BytesIO(b.getvalue())).pages[0]; w.pages[0].replace_contents(newp.get_contents()); w.pages[0][NameObject("/Resources")] = newp["/Resources"]; w.write(dst)
# ---------- 검사기 ----------
def run(data, res, ctm, ev, fonts, depth=0):  # P26 run을 덮개 판정용으로 넓힘: 칠하기 순서, 채움 불투명도, 글자 그리기 방식, 그림 자리
    gs = []; tm = tlm = [1, 0, 0, 1, 0, 0]; font = None; fs = tc = tw = rise = 0; th = 1; tl = 0; path = []; tr = 0; ca = 1.0; bm = "Normal"; INF = (-1e9, -1e9, 1e9, 1e9); clip = INF; tclip = False; wpend = False; btg = []; fc = (0, 0, 0)
    fd = (res.get("/Font") or {}) if res else {}; xd = (res.get("/XObject") or {}) if res else {}; gd = (res.get("/ExtGState") or {}) if res else {}
    fd = fd.get_object() if fd else {}; xd = xd.get_object() if xd else {}; gd = gd.get_object() if gd else {}
    def pt(x, y): return (x * ctm[0] + y * ctm[2] + ctm[4], x * ctm[1] + y * ctm[3] + ctm[5])
    def show(b):
        nonlocal tm
        for c in font.codes(b):
            ch = font.text(c); w = font.width(c, ch) / 1000; trm = P.mul([fs * th, 0, 0, fs, 0, rise], P.mul(tm, ctm)); adv = (w * fs + tc + (tw if c == b" " else 0)) * th
            if ch.strip():
                cs = [(trm[4] + u * trm[0] + v * trm[2], trm[5] + u * trm[1] + v * trm[3]) for u, v in ((0, -.2), (w, -.2), (0, .8), (w, .8))]
                bb = (min(p[0] for p in cs), min(p[1] for p in cs), max(p[0] for p in cs), max(p[1] for p in cs)); btg.append(bb)
                if tr != 7: ev.append(("g", bb, ch, tr == 3))
            tm = P.mul([1, 0, 0, 1, adv, 0], tm)
    stack = []; arr = []
    for k, v in P.lex(data):
        if k == "[": arr.append(len(stack)); continue
        if k == "]": p = arr.pop(); stack[p:] = [stack[p:]]; continue
        if k in ("<<", ">>", "{", "}"): continue
        if k != "o": stack.append(v); continue
        a = stack; stack = []
        try:
            if v == "q": gs.append((ctm, ca, bm, clip, tclip, fc))
            elif v == "Q": ctm, ca, bm, clip, tclip, fc = gs.pop() if gs else (ctm, ca, bm, clip, tclip, fc)
            elif v in ("g", "rg", "k", "sc", "scn"):  # 채움 색(검정·흰색 같은 무채색 덮개인지 보려고)
                n = [float(x) for x in a if isinstance(x, float)][-4:] if v in ("sc", "scn") else [float(x) for x in a[-{"g": 1, "rg": 3, "k": 4}[v]:]]
                fc = (n[0],) * 3 if len(n) == 1 else tuple(n[-3:]) if len(n) == 3 else tuple(1 - min(1, c + n[3]) for c in n[:3]) if len(n) == 4 else fc
            elif v in ("W", "W*"): wpend = True
            elif v == "ET" and tr >= 4 and btg:  # 글자 모양 오려내기: 뒤의 칠하기는 글자 안만 칠한다(한컴 그라데이션 글자 등)
                clip = isect(clip, (min(b[0] for b in btg), min(b[1] for b in btg), max(b[2] for b in btg), max(b[3] for b in btg))); tclip = True
            elif v == "cm": ctm = P.mul([float(x) for x in a[-6:]], ctm)
            elif v == "gs":
                g = gd["/" + a[-1]].get_object(); ca = float(g.get("/ca", ca)); bm = str(g.get("/BM", "/" + bm))[1:]
                if g.get("/SMask") not in (None, "/None"): ca = min(ca, .5)
            elif v == "BT": tm = tlm = [1, 0, 0, 1, 0, 0]; btg = []
            elif v == "Tr": tr = int(a[-1])
            elif v == "Tf":
                fs = float(a[-1]); n = "/" + a[-2]
                if n not in fonts.setdefault(id(fd), {}): fonts[id(fd)][n] = P.Font(fd[n])
                font = fonts[id(fd)][n]
            elif v == "Tc": tc = float(a[-1])
            elif v == "Tw": tw = float(a[-1])
            elif v == "Tz": th = float(a[-1]) / 100
            elif v == "TL": tl = float(a[-1])
            elif v == "Ts": rise = float(a[-1])
            elif v in ("Td", "TD"):
                if v == "TD": tl = -float(a[-1])
                tlm = P.mul([1, 0, 0, 1, float(a[-2]), float(a[-1])], tlm); tm = tlm
            elif v == "Tm": tlm = tm = [float(x) for x in a[-6:]]
            elif v in ("T*", "'", '"'):
                if v == '"': tw, tc = float(a[-3]), float(a[-2])
                tlm = P.mul([1, 0, 0, 1, 0, -tl], tlm); tm = tlm
                if v != "T*" and font: show(a[-1])
            elif v == "Tj" and font: show(a[-1])
            elif v == "TJ" and font:
                for x in a[-1]:
                    if isinstance(x, bytes): show(x)
                    else: tm = P.mul([1, 0, 0, 1, -float(x) / 1000 * fs * th, 0], tm)
            elif v == "re":  # 경로 = 하위 경로 목록, 하위 경로 = [점들, 곡선 있음]
                x, y, w, h = map(float, a[-4:]); path.append([[pt(x, y), pt(x + w, y), pt(x + w, y + h), pt(x, y + h)], False])
            elif v == "m": path.append([[pt(float(a[-2]), float(a[-1]))], False])
            elif v == "l" and path: path[-1][0].append(pt(float(a[-2]), float(a[-1])))
            elif v in ("c", "v", "y") and path: path[-1][0].append(pt(float(a[-2]), float(a[-1]))); path[-1][1] = True
            elif v in ("f", "F", "f*", "B", "B*", "b", "b*", "n", "S", "s"):
                boxes = [bbox(q) for q, _ in path if q]
                if v not in ("n", "S", "s") and not tclip:
                    for k, (q, curved) in enumerate(path):  # 축에 나란한 직사각형만 덮개로 본다. 다른 하위 경로를 품은 것(테두리 틀)은 뺀다
                        if not q or curved or not rect(q) or any(k2 != k and contains(boxes[k], b2) for k2, b2 in enumerate(boxes)): continue
                        bb = isect(clip, boxes[k])
                        if bb[2] - bb[0] >= 2 and bb[3] - bb[1] >= 2: ev.append(("f", bb, ca if bm in ("Normal", "Compatible") else 0.0, max(fc) - min(fc) < .08))
                if wpend and boxes: clip = isect(clip, (min(b[0] for b in boxes), min(b[1] for b in boxes), max(b[2] for b in boxes), max(b[3] for b in boxes)))
                path = []; wpend = False
            elif v == "Do" and depth < 8:
                x = xd["/" + a[-1]].get_object()
                if x.get("/Subtype") == "/Form":
                    m = [float(t) for t in x.get("/Matrix", [1, 0, 0, 1, 0, 0])]
                    run(x.get_data(), x.get("/Resources", res).get_object() if x.get("/Resources") else res, P.mul(m, ctm), ev, fonts, depth + 1)
                elif x.get("/Subtype") == "/Image":
                    cs = [pt(0, 0), pt(1, 0), pt(0, 1), pt(1, 1)]; ev.append(("i", (min(p[0] for p in cs), min(p[1] for p in cs), max(p[0] for p in cs), max(p[1] for p in cs)), x, a[-1]))
        except (IndexError, KeyError, ValueError, TypeError, AttributeError): pass
def bbox(q): return (min(p[0] for p in q), min(p[1] for p in q), max(p[0] for p in q), max(p[1] for p in q))
def rect(q):  # 변이 모두 가로·세로이고 넓이가 상자 넓이와 같으면 직사각형(LibreOffice는 아랫변 가운데서 시작하는 6점 경로로 그린다)
    b = bbox(q); n = len(q); ar = abs(sum(q[i][0] * q[(i + 1) % n][1] - q[(i + 1) % n][0] * q[i][1] for i in range(n))) / 2
    return all(abs(q[i][0] - q[(i + 1) % n][0]) < .5 or abs(q[i][1] - q[(i + 1) % n][1]) < .5 for i in range(n)) and ar >= .98 * area(b)
def contains(a, b): return a != b and a[0] <= b[0] + .1 and a[1] <= b[1] + .1 and a[2] >= b[2] - .1 and a[3] >= b[3] - .1
def isect(a, b): return (max(a[0], b[0]), max(a[1], b[1]), min(a[2], b[2]), min(a[3], b[3]))
def inter(a, b): return max(0, min(a[2], b[2]) - max(a[0], b[0])) * max(0, min(a[3], b[3]) - max(a[1], b[1]))
def shrink(b, f): dx = (b[2] - b[0]) * f; dy = (b[3] - b[1]) * f; return (b[0] + dx, b[1] + dy, b[2] - dx, b[3] - dy)
def area(a): return max(0, a[2] - a[0]) * max(0, a[3] - a[1])
def image_flat(x, bb, region):  # 그림 픽셀 중 region 자리가 이미 한 가지 색인지(가린 픽셀) 본다. 엔진에서는 묶음(브라우저 디코딩)이 픽셀을 넘긴다
    try:
        im = x.decode_as_image().convert("L")
    except Exception: return None
    W, H = im.size; sx = W / (bb[2] - bb[0]); sy = H / (bb[3] - bb[1])
    x0, x1 = int((region[0] - bb[0]) * sx), int((region[2] - bb[0]) * sx); y0, y1 = int((bb[3] - region[3]) * sy), int((bb[3] - region[1]) * sy)
    a = np.asarray(im, dtype=float)[max(0, y0):max(0, y1), max(0, x0):max(0, x1)]
    return a.size and float(a[1:-1, 1:-1].std() if a.shape[0] > 2 and a.shape[1] > 2 else a.std()) < 2.0
def check(path):
    r = PdfReader(path); found = []; fonts = {}; nglyph = 0
    for pi, pg in enumerate(r.pages):
        ev = []; c = pg.get_contents()
        if c is not None: run(c.get_data(), pg.get("/Resources", {}).get_object() if pg.get("/Resources") else {}, [1, 0, 0, 1, 0, 0], ev, fonts)
        for an in (pg.get("/Annots") or []):
            an = an.get_object(); st = an.get("/Subtype"); rc = [float(x) for x in an.get("/Rect", [0, 0, 0, 0])]; rc = (min(rc[0], rc[2]), min(rc[1], rc[3]), max(rc[0], rc[2]), max(rc[1], rc[3]))
            if st == "/Redact": ev.append(("redact", rc))
            elif st in ("/Square", "/Polygon") and an.get("/IC"): ic = [float(x) for x in an["/IC"]]; ev.append(("f", rc, float(an.get("/CA", 1)), len(ic) != 3 or max(ic) - min(ic) < .08))
        glyphs = [(i, e) for i, e in enumerate(ev) if e[0] == "g"]; nglyph += len(glyphs)
        fills = [(i, e) for i, e in enumerate(ev) if e[0] == "f"]; imgs = [(i, e) for i, e in enumerate(ev) if e[0] == "i"]
        hit = {}
        for i, g in glyphs:
            ga = area(g[1]) or 1
            if g[3]:  # 보이지 않는 글자: 밑의 그림 자리가 이미 한 가지 색(가린 픽셀)이면 "그림은 가렸지만 글자층은 남음"
                for j, im in imgs:
                    if inter(g[1], im[1]) > .6 * ga and image_flat(im[2], im[1], shrink(g[1], .25)): hit.setdefault("보이지 않는 글자층에 남음", []).append(g[2]); break
                continue
            cov = sum(inter(g[1], f[1]) for j, f in fills if j > i and f[2] >= .99); semi = sum(inter(g[1], f[1]) for j, f in fills if j > i and f[2] < .99)
            if cov > .6 * ga: hit.setdefault("덮개 밑에 글자가 남음", []).append(g[2])
            elif semi > .6 * ga: hit.setdefault("반투명 덮개: 비쳐 보임", []).append(g[2])
            elif any(inter(g[1], e[1]) > .6 * ga for e in ev if e[0] == "redact"): hit.setdefault("가리기 표시만 하고 적용 안 함", []).append(g[2])
        pa = float(pg.mediabox.width) * float(pg.mediabox.height)
        for i, im in imgs:  # 그림 위 덮개: 덮개 밑 그림 픽셀이 한 가지 색이 아니면(아직 그림이 남아 있으면) 경보.
            for j, f in fills:  # 확실 = 무채색이고, 위에 글자가 없고(이름표·말풍선이 아님), 쪽 전체 배경 그림이 아님. 나머지는 확인 필요
                if not (j > i and f[2] >= .99 and inter(im[1], f[1]) > .9 * area(f[1]) and area(f[1]) < .9 * area(im[1])) or image_flat(im[2], im[1], f[1]) is not False: continue
                label = any(k > j and e[0] == "g" and inter(e[1], f[1]) > .5 * area(e[1]) for k, e in enumerate(ev))
                sure = f[3] and not label and area(im[1]) < .8 * pa
                hit.setdefault("그림 위 덮개만: 그림 픽셀은 그대로" + ("" if sure else " (확인 필요)"), []).append("%s %.0fx%.0fpt " % (im[3], f[1][2] - f[1][0], f[1][3] - f[1][1]))
        for k, v in hit.items(): found.append((pi + 1, k, "".join(v)[:40]))
    raw = open(path, "rb").read(); eofs = [m.end() for m in re.finditer(rb"%%EOF", raw)]
    if len(eofs) > 1:  # 증분 저장: 앞 판마다 글자를 꺼내 마지막 판에 없는 조각을 찾는다
        last = text_of(raw)
        for e in eofs[:-1]:
            old = text_of(raw[:e]); sm = difflib.SequenceMatcher(None, old, last, autojunk=False)
            gone = [old[a1:a2] for op, a1, a2, b1, b2 in sm.get_opcodes() if op in ("delete", "replace") and old[a1:a2].strip()]
            if gone: found.append((0, "이전 판에 남음", " / ".join(gone)[:40]))
    return found, nglyph
def text_of(b):
    try:
        out = []; fonts = {}
        for pg in PdfReader(io.BytesIO(b)).pages:
            ev = []; c = pg.get_contents()
            if c is not None: run(c.get_data(), pg.get("/Resources", {}).get_object() if pg.get("/Resources") else {}, [1, 0, 0, 1, 0, 0], ev, fonts)
            out.append("".join(e[2] if e[0] == "g" else " " for e in ev))
        return " ".join(out)
    except Exception: return ""
def leak(path):  # 공격자 쪽 확인: pypdf 글자 꺼내기와 그림 꺼내기로 뒷자리가 실제로 나오나
    r = PdfReader(path); t = "".join(p.extract_text() or "" for p in r.pages)
    raw = open(path, "rb").read(); eofs = [m.end() for m in re.finditer(rb"%%EOF", raw)]
    old = "".join("".join(p.extract_text() or "" for p in PdfReader(io.BytesIO(raw[:e])).pages) for e in eofs[:-1])
    import p32_imgmask as I; x0, y0, x1, y1 = I.box("900101"); img = False
    for pg in r.pages:
        for im in pg.images:
            a = np.asarray(im.image.convert("L"), dtype=float)
            if a.shape == (540, 856): img |= a[y0 + 2:y1 - 2, x0 + 2:x1 - 2].std() > 2
    return BACK in t.replace(" ", ""), BACK in old.replace(" ", ""), img
OUT = sys.argv[1] if len(sys.argv) > 1 else "/tmp/p33"
def main():
    os.makedirs(OUT, exist_ok=True); fx = {}
    fx["검정 사각형으로 덮음"] = (cover((0, 0, 0)), None, True); fx["흰 사각형으로 덮음"] = (cover((1, 1, 1)), None, True); fx["반투명 검정(60%)"] = (cover((0, 0, 0), .6), None, True)
    fx["사각형 주석(채움)"] = (base, add_annot("Square"), True); fx["가리기 표시(Redact 주석) 적용 안 함"] = (base, add_annot("Redact"), True)
    fx["스캔 그림 위에 사각형"] = (img_page(False, False, True), None, True); fx["그림은 가렸고 OCR 글자층 남음"] = (img_page(True, True, False), None, True)
    fx["(정상) 글자 지우고 검정 사각형"] = (masked_ok, None, False)
    fx["(정상) 형광펜 주석"] = (base, add_annot("Highlight"), False); fx["(정상) 그림 픽셀을 가림"] = (img_page(True, False, False), None, False)
    fx["(정상) 그림 픽셀 가림 + 그 위 사각형"] = (img_page(True, False, True), None, False)
    def shade(c):  # 표 머리 칸을 먼저 칠하고 글자를 그 위에(정상)
        c.setFillColorRGB(.85, .85, .85); c.rect(72, 700, 300, 24, stroke=0, fill=1); c.setFillColorRGB(0, 0, 0); c.setFont("Helvetica", 12); c.drawString(80, 708, "Header cell 1   Header cell 2"); base(c)
    fx["(정상) 칸 배경을 먼저 칠한 표"] = (shade, None, False)
    print("함정 PDF와 정상 PDF:"); ok = 0; t0 = time.time()
    for name, (fn, an, bad) in fx.items():
        hides = bad or "가림" in name or "지우고" in name
        p = os.path.join(OUT, re.sub(r"\W+", "_", name).strip("_") + ".pdf"); mk(p, fn, an); f, n = check(p); lk = leak(p)
        ok += bool(f) == bad; print(f"  {'함정' if bad else '정상'} {name:28s} 검사 {'⚠ ' + '; '.join(k + ' [' + v + ']' for _, k, v in f) if f else '문제 없음'}   {('(꺼내 보기: 글자 ' + ('샘' if lk[0] else '-') + ', 그림 픽셀 ' + ('샘' if lk[2] else '-') + ')') if hides else '(가리려던 것 없음)'}")
    src = os.path.join(OUT, "orig.pdf"); mk(src, base); dst = os.path.join(OUT, "incremental.pdf"); incremental(src, dst); f, n = check(dst); lk = leak(dst); ok += bool(f)
    print(f"  함정 증분 저장으로 가린 판 덧붙임           검사 {'⚠ ' + '; '.join(k + ' [' + v + ']' for _, k, v in f) if f else '문제 없음'}   (마지막 판 글자에 뒷자리 {'있음' if lk[0] else '없음'}, 앞 판 글자에 {'있음' if lk[1] else '없음'})")
    fodt = os.path.join(os.path.dirname(os.path.abspath(__file__)), "lo_shape_over_text.fodt")  # LibreOffice: 글 위에 검은 도형을 얹고 PDF로 내보내기
    subprocess.run(["soffice", "--headless", "--convert-to", "pdf", "--outdir", OUT, fodt], capture_output=True, timeout=180); lo = os.path.join(OUT, "lo_shape_over_text.pdf")
    if os.path.exists(lo):
        f, n = check(lo); t = "".join(p.extract_text() for p in PdfReader(lo).pages); ok += bool(f)
        print(f"  함정 LibreOffice 글 위 검은 도형 → PDF    검사 {'⚠ ' + '; '.join(k + ' [' + v + ']' for _, k, v in f) if f else '문제 없음'}   (꺼내 보기: 글자 {'샘' if BACK in t else '-'})")
    print(f"판정 맞음 {ok}/{len(fx) + 1 + os.path.exists(lo)}, {time.time() - t0:.2f}s")
    neg = sorted(sum((glob.glob(os.path.join(d, "*.pdf")) for d in sys.argv[2].split(",")), [])) if len(sys.argv) > 2 else []
    tot_g = tot_p = 0; t0 = time.time(); fp = []
    for p in neg:
        f, n = check(p); tot_g += n; tot_p += len(PdfReader(p).pages); fp += [(os.path.basename(p),) + x for x in f]
    if neg:
        from collections import Counter  # 실제 문서의 경보는 종류별 건수만 찍는다(어느 파일 몇 쪽인지는 내지 않음)
        print(f"실제 PDF {len(neg)}개 {tot_p}쪽, 글자 {tot_g:,}개, {time.time() - t0:.1f}s: 경보 {len(fp)}건 {dict(Counter(x[2] for x in fp))}")
main()
