# maskcheck PDF fixtures: paint logs (JSON) of the P33 trap and correct PDFs, two clip pages shaped like
# Hancom's gradient output, and two hand-made PDFs for the revision check.
#
#   python3 -I research/maskcheck/mk_paintlogs.py <outdir>           write the fixtures
#   python3 -I research/maskcheck/mk_paintlogs.py <outdir> --check   rebuild and compare (LibreOffice needed)
#
# The PDFs are made exactly as research/nondev/probes10/p33_pdfcover.py makes them (its builders are loaded
# from that file), then read by record() below: P33's run() with one change, it writes each filled path
# as it is (subpaths in page space, the clip box, whether a glyph clip is on) instead of judging rectangles
# itself, so the engine's own path rules (axis-parallel edges, shoelace >= 98 %, frames, 2 pt) are what
# the gate tests. Glyphs carry only their box and whether they are drawn (Tr 3 = invisible): no text.
# Image pixels go in as tiles around every place the engine will look (covers and invisible glyphs).
# pdflogs.tsv: fixture, then what P33's check() found (kind:tier:glyphs, ';'-separated; '-' = nothing).
import os, sys, io, re, json, base64, tempfile, subprocess
import numpy as np
from reportlab.pdfgen import canvas

HERE = os.path.dirname(os.path.abspath(__file__))
P33 = os.path.join(HERE, "..", "nondev", "probes10", "p33_pdfcover.py")
TMP = tempfile.mkdtemp(prefix="maskcheck-pdf-")


def load_p33():
    src = open(P33, encoding="utf-8").read().rstrip()
    assert src.endswith("main()"), "p33_pdfcover.py no longer ends with main()"
    ns = {"__file__": os.path.abspath(P33), "__name__": "p33"}
    argv = sys.argv
    sys.argv = [P33, TMP]
    try:
        exec(compile(src[: -len("main()")], P33, "exec"), ns)
    finally:
        sys.argv = argv
    ns["OUT"] = TMP
    return ns


Q = load_p33()
P = Q["P"]  # P26: lexer, matrices, fonts
r3 = lambda v: round(float(v), 3)
box4 = lambda b: [r3(b[0]), r3(b[1]), r3(b[2]), r3(b[3])]


def record(data, res, ctm, ops, fonts, imgs, depth=0):
    gs = []; tm = tlm = [1, 0, 0, 1, 0, 0]; font = None; fs = tc = tw = rise = 0; th = 1; tl = 0; path = []; tr = 0; ca = 1.0; bm = "Normal"
    INF = (-1e9, -1e9, 1e9, 1e9); clip = INF; tclip = False; wpend = False; btg = []; fc = (0, 0, 0)
    fd = (res.get("/Font") or {}) if res else {}; xd = (res.get("/XObject") or {}) if res else {}; gd = (res.get("/ExtGState") or {}) if res else {}
    fd = fd.get_object() if fd else {}; xd = xd.get_object() if xd else {}; gd = gd.get_object() if gd else {}
    isect = Q["isect"]

    def pt(x, y): return (x * ctm[0] + y * ctm[2] + ctm[4], x * ctm[1] + y * ctm[3] + ctm[5])

    def show(b):
        nonlocal tm
        for c in font.codes(b):
            ch = font.text(c); w = font.width(c, ch) / 1000; trm = P.mul([fs * th, 0, 0, fs, 0, rise], P.mul(tm, ctm)); adv = (w * fs + tc + (tw if c == b" " else 0)) * th
            if ch.strip():
                cs = [(trm[4] + u * trm[0] + v * trm[2], trm[5] + u * trm[1] + v * trm[3]) for u, v in ((0, -.2), (w, -.2), (0, .8), (w, .8))]
                bb = (min(p[0] for p in cs), min(p[1] for p in cs), max(p[0] for p in cs), max(p[1] for p in cs)); btg.append(bb)
                if tr != 7: ops.append({"op": "glyph", "bbox": box4(bb), "invisible": tr == 3})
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
            elif v in ("g", "rg", "k", "sc", "scn"):
                n = [float(x) for x in a if isinstance(x, float)][-4:] if v in ("sc", "scn") else [float(x) for x in a[-{"g": 1, "rg": 3, "k": 4}[v]:]]
                fc = (n[0],) * 3 if len(n) == 1 else tuple(n[-3:]) if len(n) == 3 else tuple(1 - min(1, c + n[3]) for c in n[:3]) if len(n) == 4 else fc
            elif v in ("W", "W*"): wpend = True
            elif v == "ET" and tr >= 4 and btg:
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
            elif v == "re":
                x, y, w, h = map(float, a[-4:]); path.append([[pt(x, y), pt(x + w, y), pt(x + w, y + h), pt(x, y + h)], False])
            elif v == "m": path.append([[pt(float(a[-2]), float(a[-1]))], False])
            elif v == "l" and path: path[-1][0].append(pt(float(a[-2]), float(a[-1])))
            elif v in ("c", "v", "y") and path: path[-1][0].append(pt(float(a[-2]), float(a[-1]))); path[-1][1] = True
            elif v in ("f", "F", "f*", "B", "B*", "b", "b*", "n", "S", "s"):
                boxes = [Q["bbox"](q) for q, _ in path if q]
                if v not in ("n", "S", "s") and any(q for q, _ in path):
                    ops.append({"op": "path", "subpaths": [{"pts": [[r3(x), r3(y)] for x, y in q], "curved": c} for q, c in path if q],
                                "clip": None if clip == INF else box4(clip), "text_clip": tclip, "alpha": r3(ca),
                                "normal": bm in ("Normal", "Compatible"), "neutral": max(fc) - min(fc) < .08})
                if wpend and boxes: clip = isect(clip, (min(b[0] for b in boxes), min(b[1] for b in boxes), max(b[2] for b in boxes), max(b[3] for b in boxes)))
                path = []; wpend = False
            elif v == "Do" and depth < 8:
                x = xd["/" + a[-1]].get_object()
                if x.get("/Subtype") == "/Form":
                    m = [float(t) for t in x.get("/Matrix", [1, 0, 0, 1, 0, 0])]
                    record(x.get_data(), x.get("/Resources", res).get_object() if x.get("/Resources") else res, P.mul(m, ctm), ops, fonts, imgs, depth + 1)
                elif x.get("/Subtype") == "/Image":
                    key = x.indirect_reference.idnum if x.indirect_reference else id(x)
                    if key not in imgs: imgs[key] = (len(imgs), x)
                    cs = [pt(0, 0), pt(1, 0), pt(0, 1), pt(1, 1)]
                    bb = (min(p[0] for p in cs), min(p[1] for p in cs), max(p[0] for p in cs), max(p[1] for p in cs))
                    ops.append({"op": "image", "bbox": box4(bb), "id": imgs[key][0], "w": int(x["/Width"]), "h": int(x["/Height"])})
        except (IndexError, KeyError, ValueError, TypeError, AttributeError):
            pass


def px_rect(img, r):  # the engine's mapping, widened by 4 px: page box -> pixel box (top-left origin)
    b = img["bbox"]; W, H = img["w"], img["h"]
    if b[2] <= b[0] or b[3] <= b[1]: return None
    sx = W / (b[2] - b[0]); sy = H / (b[3] - b[1])
    x0 = int(np.floor((r[0] - b[0]) * sx)) - 4; x1 = int(np.ceil((r[2] - b[0]) * sx)) + 4
    y0 = int(np.floor((b[3] - r[3]) * sy)) - 4; y1 = int(np.ceil((b[3] - r[1]) * sy)) + 4
    x0, y0, x1, y1 = max(0, x0), max(0, y0), min(W, x1), min(H, y1)
    return (x0, y0, x1, y1) if x1 > x0 and y1 > y0 else None


def page_log(pdf_path):
    from pypdf import PdfReader
    rd = PdfReader(pdf_path); pages = []; imgs = {}; fonts = {}; want = {}
    for pg in rd.pages:
        ops = []; c = pg.get_contents()
        if c is not None:
            record(c.get_data(), pg.get("/Resources", {}).get_object() if pg.get("/Resources") else {}, [1, 0, 0, 1, 0, 0], ops, fonts, imgs)
        annots = []
        for an in (pg.get("/Annots") or []):
            an = an.get_object(); rc = [float(x) for x in an.get("/Rect", [0, 0, 0, 0])]
            ic = an.get("/IC")
            annots.append({"subtype": str(an.get("/Subtype", "/"))[1:], "rect": box4((min(rc[0], rc[2]), min(rc[1], rc[3]), max(rc[0], rc[2]), max(rc[1], rc[3]))),
                           "interior": [r3(x) for x in ic] if ic is not None else None, "ca": r3(an.get("/CA", 1))})
        # every place the engine may ask pixels of: fills (as whole path boxes) and invisible glyphs over images
        for o in ops:
            if o["op"] != "image": continue
            regions = []
            for p in ops:
                if p["op"] == "path":
                    for s in p["subpaths"]:
                        xs = [q[0] for q in s["pts"]]; ys = [q[1] for q in s["pts"]]; regions.append((min(xs), min(ys), max(xs), max(ys)))
                elif p["op"] == "glyph" and p["invisible"]: regions.append(tuple(p["bbox"]))
            regions += [tuple(a["rect"]) for a in annots]
            want.setdefault(o["id"], set()).update(filter(None, (px_rect(o, r) for r in regions)))
        page_area = float(pg.mediabox.width) * float(pg.mediabox.height)
        pages.append({"area": r3(page_area), "ops": ops, "annots": annots})
    images = []
    for key, (n, x) in sorted(imgs.items(), key=lambda kv: kv[1][0]):
        try:
            a = np.asarray(x.decode_as_image().convert("L"), dtype=np.uint8)
        except Exception:
            continue
        tiles = [{"x": x0, "y": y0, "w": x1 - x0, "h": y1 - y0, "px": base64.b64encode(a[y0:y1, x0:x1].tobytes()).decode()}
                 for x0, y0, x1, y1 in sorted(want.get(n, ()))]
        images.append({"id": n, "w": int(a.shape[1]), "h": int(a.shape[0]), "tiles": tiles})
    return {"pages": pages, "images": images}


KIND = [("덮개 밑에 글자가 남음", "covered-text", "sure"), ("반투명 덮개: 비쳐 보임", "semi-cover", "sure"),
        ("가리기 표시만 하고 적용 안 함", "unapplied-redact", "sure"), ("보이지 않는 글자층에 남음", "invisible-text", "sure"),
        ("그림 위 덮개만: 그림 픽셀은 그대로 (확인 필요)", "image-under-cover", "check"), ("그림 위 덮개만: 그림 픽셀은 그대로", "image-under-cover", "sure"),
        ("이전 판에 남음", "old-revision", "sure")]


def p33_verdict(path):
    found, _ = Q["check"](path)
    out = []
    for _, k, v in found:
        kind = next((kk, t) for label, kk, t in KIND if k == label)
        n = len(v) if not kind[0] == "image-under-cover" else 0
        out.append("%s:%s:%d" % (kind[0], kind[1], n))
    return ";".join(sorted(out)) or "-"


def hancom_like(path, kind):
    # What Hancom Office writes for gradient text and gradient bands, the two shapes that gave P33 its
    # false alarms before clips were followed: glyphs drawn with a clip mode (Tr 4-7) and then filled
    # with strips inside the glyph clip; a band clipped by `re W n` and painted with strips that reach
    # past the clip, over text that was drawn before it, outside the clip. Hancom's strips are 1.7 pt,
    # which the 2 pt rule alone already drops; these are 2.5 pt so that only the clip rules keep the
    # page quiet (the gate checks that dropping either clip makes it alarm).
    c = canvas.Canvas(path)
    c.setFont("Helvetica", 12); c.drawString(72, 760, "Body text above the band, drawn first.")
    c.drawString(72, 700, "Body text below the band, drawn first too.")
    if kind == "text":
        for mode in (4, 7):
            y = 600 if mode == 4 else 560
            c.saveState()  # the glyph clip stays until Q; strips fill the whole line box
            t = c.beginText(72, y); t.setTextRenderMode(mode); t.setFont("Helvetica-Bold", 28); t.textOut("Gradient title %d" % mode); c.drawText(t)
            for i in range(100):
                c.setFillColorRGB(.2 + .006 * i, .3, .6); c.rect(72 + 2.5 * i, y - 8, 2.5, 36, stroke=0, fill=1)
            c.restoreState()
    else:
        c.saveState(); p = c.beginPath(); p.rect(60, 720, 200, 30); c.clipPath(p, stroke=0, fill=0)
        for i in range(80):
            c.setFillColorRGB(.1 + .008 * i, .4, .7); c.rect(60 + 2.5 * i, 640, 2.5, 160, stroke=0, fill=1)
        c.restoreState()
    c.showPage(); c.save()


def pdf_obj_file(objs, trailer_extra=b"", prev=None, base=b"", first=1):
    # classic xref writer for hand-made files; objs: list of bytes bodies numbered from `first`
    out = bytearray(base if base else b"%PDF-1.4\n%\xe2\xe3\xcf\xd3\n"); offs = []
    for i, body in enumerate(objs):
        offs.append(len(out)); out += b"%d 0 obj\n" % (first + i) + body + b"\nendobj\n"
    x = len(out)
    if base:
        out += b"xref\n%d %d\n" % (first, len(objs)) + b"".join(b"%010d 00000 n \n" % o for o in offs)
    else:
        out += b"xref\n0 %d\n0000000000 65535 f \n" % (len(objs) + 1) + b"".join(b"%010d 00000 n \n" % o for o in offs)
    out += b"trailer\n<< /Size %d /Root 1 0 R%s%s >>\nstartxref\n%d\n%%%%EOF\n" % (first + len(objs), trailer_extra, b" /Prev %d" % prev if prev is not None else b"", x)
    return bytes(out), x


def stream(data): return b"<< /Length %d >>\nstream\n" % len(data) + data + b"\nendstream"


TEXT1 = b"BT /F1 12 Tf 72 730 Td (Name: HONG GILDONG) Tj 0 -20 Td (RRN: 900101-1234567) Tj 0 -20 Td (Addr: 12 Jongno-gu, Seoul) Tj ET"
TEXT2 = b"BT /F1 12 Tf 72 730 Td (Name: HONG GILDONG) Tj 0 -20 Td (RRN: 900101-) Tj 0 -20 Td (Addr: 12 Jongno-gu, Seoul) Tj ET 0 g 147.7 706 48.7 14 re f"
CAT = b"<< /Type /Catalog /Pages 2 0 R >>"
PAGES = b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>"
PAGE = b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /Font << /F1 5 0 R >> >> /Contents 4 0 R >>"
FONT = b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>"


def incremental():
    # revision 1: the number in full; revision 2 (appended, Acrobat's default save): the digits gone, a box drawn
    first, x1 = pdf_obj_file([CAT, PAGES, PAGE, stream(TEXT1), FONT])
    out, _ = pdf_obj_file([stream(TEXT2)], prev=x1, base=first, first=4)
    return out


def linearized():
    # one revision in two parts, as Acrobat lays it out: the linearization dictionary and the first page's
    # objects (2-6) with their own table at the start, ending in a dummy `startxref 0` and %%EOF; the main
    # table (objects 0-1) at the end, whose startxref points back at the first-page table (/Prev = main)
    first = [(3, b"<< /Type /Catalog /Pages 4 0 R >>"), (4, b"<< /Type /Pages /Kids [5 0 R] /Count 1 >>"),
             (5, b"<< /Type /Page /Parent 4 0 R /MediaBox [0 0 612 792] /Resources << /Font << /F1 1 0 R >> >> /Contents 6 0 R >>"),
             (6, stream(TEXT1))]
    L = T = E = main = 0
    for _ in range(4):  # passes until every number written equals the offset it names
        out = bytearray(b"%PDF-1.4\n%\xe2\xe3\xcf\xd3\n"); off = {2: len(out)}
        out += b"2 0 obj\n<< /Linearized 1 /L %d /H [0 0] /O 5 /E %d /N 1 /T %d >>\nendobj\n" % (L, E, T)
        x1 = len(out)
        tbl1 = lambda: b"xref\n2 5\n" + b"".join(b"%010d 00000 n \n" % off.get(n, 0) for n in range(2, 7))
        out += tbl1() + b"trailer\n<< /Size 7 /Root 3 0 R /Prev %010d >>\nstartxref\n0\n%%%%EOF\n" % main
        for n, body in first:
            off[n] = len(out); out += b"%d 0 obj\n" % n + body + b"\nendobj\n"
        E = len(out)
        off[1] = len(out); out += b"1 0 obj\n" + FONT + b"\nendobj\n"
        main = len(out)
        tbl = b"xref\n0 2\n0000000000 65535 f \n%010d 00000 n \n" % off[1]
        T = main + tbl.index(b"\n0000000000 65535 f")
        out += tbl + b"trailer\n<< /Size 2 >>\nstartxref\n%d\n%%%%EOF\n" % x1
        L = len(out)
        real = tbl1(); out[x1:x1 + len(real)] = real
    return bytes(out)


def build():
    files = {}; rows = []
    fx = {
        "trap-black-box": (Q["cover"]((0, 0, 0)), None), "trap-white-box": (Q["cover"]((1, 1, 1)), None),
        "trap-semi-black": (Q["cover"]((0, 0, 0), .6), None), "trap-square-annot": (Q["base"], Q["add_annot"]("Square")),
        "trap-redact-annot": (Q["base"], Q["add_annot"]("Redact")), "trap-box-over-scan": (Q["img_page"](False, False, True), None),
        "trap-ocr-layer": (Q["img_page"](True, True, False), None),
        "ok-text-removed": (Q["masked_ok"], None), "ok-highlight": (Q["base"], Q["add_annot"]("Highlight")),
        "ok-pixels-masked": (Q["img_page"](True, False, False), None), "ok-pixels-masked-box": (Q["img_page"](True, False, True), None),
    }

    def shade(c):
        c.setFillColorRGB(.85, .85, .85); c.rect(72, 700, 300, 24, stroke=0, fill=1); c.setFillColorRGB(0, 0, 0); c.setFont("Helvetica", 12)
        c.drawString(80, 708, "Header cell 1   Header cell 2"); Q["base"](c)
    fx["ok-shaded-table"] = (shade, None)
    for name, (fn, an) in fx.items():
        p = os.path.join(TMP, name + ".pdf"); Q["mk"](p, fn, an)
        files[name + ".json"] = json.dumps(page_log(p), separators=(",", ":"), ensure_ascii=False).encode() + b"\n"
        rows.append((name, p33_verdict(p)))
    fodt = os.path.join(HERE, "..", "nondev", "probes10", "lo_shape_over_text.fodt")
    subprocess.run(["soffice", "--headless", "--convert-to", "pdf", "--outdir", TMP, fodt], capture_output=True, timeout=180)
    lo = os.path.join(TMP, "lo_shape_over_text.pdf")
    if not os.path.exists(lo): sys.exit("mk_paintlogs: LibreOffice (soffice) did not write the PDF")
    files["trap-libreoffice-shape.json"] = json.dumps(page_log(lo), separators=(",", ":"), ensure_ascii=False).encode() + b"\n"
    rows.append(("trap-libreoffice-shape", p33_verdict(lo)))
    for kind in ("text", "band"):
        p = os.path.join(TMP, "hancom-%s.pdf" % kind); hancom_like(p, kind)
        files["ok-hancom-gradient-%s.json" % kind] = json.dumps(page_log(p), separators=(",", ":"), ensure_ascii=False).encode() + b"\n"
        rows.append(("ok-hancom-gradient-%s" % kind, p33_verdict(p)))
    files["incremental.pdf"] = incremental()
    files["linearized.pdf"] = linearized()
    for n in ("incremental", "linearized"):
        p = os.path.join(TMP, n + ".pdf"); open(p, "wb").write(files[n + ".pdf"]); rows.append((n, p33_verdict(p)))
    files["pdflogs.tsv"] = ("# fixture\tP33 check(): kind:tier:glyphs;...\n" + "".join("%s\t%s\n" % r for r in rows)).encode()
    return files


def main():
    d = sys.argv[1]; check = "--check" in sys.argv; files = build(); bad = 0
    for name, data in sorted(files.items()):
        p = os.path.join(d, name)
        if check:
            if not os.path.exists(p) or open(p, "rb").read() != data: print("differs:", name); bad += 1
        else:
            os.makedirs(d, exist_ok=True); open(p, "wb").write(data)
    print("mk_paintlogs: %d files %s" % (len(files), "checked, %d differ" % bad if check else "written"))
    sys.exit(1 if bad else 0)


main()
