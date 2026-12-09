# pdftext fixtures: PDFs, their dumps, what pdftotext reads, and what each must give.
#
#   python3 -I research/pdftext/mk_fixtures.py <out dir>            write crates/pdftext/tests/data-shaped output
#   python3 -I research/pdftext/mk_fixtures.py <out dir> --check    rebuild in a temporary folder, compare with <out dir>
#
# 1. The P26 set (research/nondev/probes9/mk9.py, unchanged): LibreOffice Writer and Calc, reportlab CID
#    (UniKS-UCS2-H, not embedded), TrueType subset, standard 14, and a hand-made page (TJ kerning, T*, ', ",
#    Tz, form XObject, Differences, rotated text). 1,441 sentences and cells.
# 2. More, for this engine's own gates:
#    - overprint.pdf: one heading printed 11 times within 0.5 pt (Hancom's bold) -> once; table-of-contents
#      dot leaders 2.88 pt apart at 11.5 pt -> every dot kept
#    - lo_merged.pdf (Calc): headers merged down and across -> row and column spans; lo_two.pdf: two bordered
#      tables on one page -> two tables
#    - rl_bank.pdf: a statement with right-aligned amounts, 10-digit balances and long descriptions, no lines
#    - cmaps.pdf: KSCms-UHC-H (CP949, UHC hangul), UniKS-UTF16-H (a surrogate pair), an embedded CMap with
#      1- and 2-byte codes, Identity-H without ToUnicode (unmapped, nothing made up), a Type3 font, vertical
#      UniKS-UCS2-V, Times-Bold with no /Encoding (StandardEncoding quotes)
#    - rotated.pdf (/Rotate 90, text upright as shown), scanned.pdf (an image XObject page, an inline image page)
# 3. The P33 paint fixtures (research/maskcheck/mk_paintlogs.py builders): 12 trap and correct PDFs, the
#    LibreOffice shape over text, two Hancom-shaped gradient pages. paint/<name>.log.json is the reference
#    recorder's paint log (maskcheck's JSON, with annotations and image tiles); pdflogs.tsv (copied from
#    maskcheck) is the verdict maskcheck gives on each. pdftext's own log must get the same verdicts.
#
# Output: <name>.dump, <name>.pt.txt (pdftotext; empty when it reads nothing), truth.tsv, paint/*.log.json,
# paint/pdflogs.tsv. PDFs are not kept (dumps are what the engine reads).
import os, sys, io, json, shutil, subprocess, tempfile, random

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.abspath(os.path.join(HERE, "..", ".."))
P9 = os.path.join(ROOT, "research", "nondev", "probes9")
sys.path.insert(0, HERE)


def pdf(pages, extra=()):
    """Hand-made PDF. pages: list of (content bytes, resources bytes, page extra). extra: more objects
    (bytes bodies) numbered from 3 + 2*len(pages); resources refer to them by number."""
    n = len(pages); objs = [b"<< /Type /Catalog /Pages 2 0 R >>",
                            b"<< /Type /Pages /Kids [" + b" ".join(b"%d 0 R" % (3 + 2 * i) for i in range(n)) + b"] /Count %d >>" % n]
    for i, (content, res, pextra) in enumerate(pages):
        objs.append(b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Resources " + res + b" /Contents %d 0 R " % (4 + 2 * i) + pextra + b">>")
        objs.append(b"<< /Length %d >>\nstream\n" % len(content) + content + b"\nendstream")
    objs += list(extra)
    out = bytearray(b"%PDF-1.7\n%\xe2\xe3\xcf\xd3\n"); offs = []
    for i, o in enumerate(objs, 1):
        offs.append(len(out)); out += b"%d 0 obj\n" % i + o + b"\nendobj\n"
    x = len(out)
    out += b"xref\n0 %d\n0000000000 65535 f \n" % (len(objs) + 1) + b"".join(b"%010d 00000 n \n" % o for o in offs)
    return bytes(out + b"trailer\n<< /Size %d /Root 1 0 R >>\nstartxref\n%d\n%%%%EOF\n" % (len(objs) + 1, x))


def stream(d, dic=b""):
    return b"<< /Length %d " % len(d) + dic + b">>\nstream\n" + d + b"\nendstream"


def hexs(b): return b"<" + b.hex().upper().encode() + b">"


def extra_fixtures(fx, truth):
    from reportlab.pdfgen import canvas
    from reportlab.pdfbase import pdfmetrics
    from reportlab.pdfbase.ttfonts import TTFont
    from openpyxl import Workbook
    from openpyxl.styles import Border, Side
    pdfmetrics.registerFont(TTFont("Zen", "/usr/share/fonts/truetype/wqy/wqy-zenhei.ttc", subfontIndex=0))
    # overprint and dot leaders
    c = canvas.Canvas(f"{fx}/overprint.pdf")
    for i in range(11):
        c.setFont("Zen", 16); c.drawString(72 + i * 0.05, 760 - i * 0.03, "Overprinted heading 굵은 제목")
    toc = [("1. 개요", "3"), ("2. 개인정보 처리 절차", "7"), ("3. 위탁 현황과 점검", "12")]
    y = 700; dots = 0
    for t, pg in toc:
        c.setFont("Zen", 11.5); c.drawString(72, y, t)
        x = 72 + pdfmetrics.stringWidth(t, "Zen", 11.5) + 6
        while x < 480:
            c.drawString(x, y, "."); x += 2.88; dots += 1
        c.drawString(490, y, pg); y -= 20
    c.save()
    truth["overprint.pdf"] = {"text": ["Overprinted heading 굵은 제목"] + [t for t, _ in toc], "once": ["Overprinted heading 굵은 제목"], "dots": dots}
    # merged headers and two tables (Calc)
    thin = Side(style="thin"); box = Border(left=thin, right=thin, top=thin, bottom=thin)
    wb = Workbook(); ws = wb.active
    ws.append(["구분", "2026년 상반기", None, None, "비고"]); ws.append([None, "1분기", "2분기", "합계", None])
    R = random.Random(11); data = []
    for i in range(6):
        a, b = R.randint(10, 999) * 10, R.randint(10, 999) * 10
        data.append([f"항목 {i + 1}", f"{a:,}", f"{b:,}", f"{a + b:,}", R.choice(["", "확인", "재검토"])])
        ws.append(data[-1])
    ws.merge_cells("A1:A2"); ws.merge_cells("B1:D1"); ws.merge_cells("E1:E2")
    for row in ws.iter_rows(min_row=1, max_row=8, max_col=5):
        for cc in row: cc.border = box
    for col, w in zip("ABCDE", (12, 12, 12, 12, 10)): ws.column_dimensions[col].width = w
    wb.save(f"{fx}/lo_merged.xlsx")
    merged = [[["구분", 2, 1], ["2026년 상반기", 1, 3], None, None, ["비고", 2, 1]],
              [None, ["1분기", 1, 1], ["2분기", 1, 1], ["합계", 1, 1], None]] + [[[v, 1, 1] for v in r] for r in data]
    truth["lo_merged.pdf"] = {"merged": merged, "text": [v for r in data for v in r if v]}
    wb = Workbook(); ws = wb.active
    t1 = [["이름", "부서", "내선"], ["김민준", "총무과", "1203"], ["이서연", "교무과", "1301"], ["박도윤", "행정실", "1402"]]
    t2 = [["날짜", "품목", "수량", "금액"], ["12-01", "복사지", "20", "96,000"], ["12-03", "토너", "2", "184,000"], ["12-09", "파일철", "50", "45,000"], ["12-11", "견출지", "10", "8,500"]]
    for r in t1: ws.append(r)
    ws.append([]); ws.append([]); ws.append([])
    for r in t2: ws.append(r)
    for row in list(ws.iter_rows(min_row=1, max_row=4, max_col=3)) + list(ws.iter_rows(min_row=8, max_row=12, max_col=4)):
        for cc in row: cc.border = box
    wb.save(f"{fx}/lo_two.xlsx")
    truth["lo_two.pdf"] = {"tables": 2, "text": [v for r in t1 + t2 for v in r]}
    # bank statement: right-aligned amounts, 10-digit balances, long descriptions, no lines
    c = canvas.Canvas(f"{fx}/rl_bank.pdf"); bal = 1_234_000_000; rows = [["거래일시", "적요", "출금액", "입금액", "잔액", "메모"]]
    memo = ["인터넷", "모바일", "강남지점", "ATM", ""]
    desc = ["통신요금 자동이체 (주)케이티 12월분", "급여", "카드대금 결제 우리카드", "이자", "관리비 자동납부 래미안아파트 관리사무소", "이체 홍길동"]
    for i in range(36):
        o, d = (R.randint(1, 9000) * 1000, 0) if R.random() < .6 else (0, R.randint(1, 90000) * 1000); bal += d - o
        rows.append([f"2026.{R.randint(1, 12):02d}.{R.randint(1, 28):02d} {R.randint(0, 23):02d}:{R.randint(0, 59):02d}", R.choice(desc),
                     f"{o:,}" if o else "", f"{d:,}" if d else "", f"{bal:,}", R.choice(memo)])
    y = 800; xs = (30, 120, 270, 340, 410, 500)
    for r in rows:
        c.setFont("Zen", 8.5)
        for j, (x, v) in enumerate(zip(xs, r)):
            if not v: continue
            (c.drawRightString(x + 62, y, v) if j in (2, 3, 4) else c.drawString(x, y, v))
        y -= 13
    c.save()
    truth["rl_bank.pdf"] = {"table": rows, "text": [v for r in rows for v in r if v]}
    # CMap variants and fonts (hand-made)
    korea = b"/CIDSystemInfo << /Registry (Adobe) /Ordering (Korea1) /Supplement 1 >>"
    def type0(enc, desc_extra=b"", tounicode=None):
        return (b"<< /Type /Font /Subtype /Type0 /BaseFont /HYSMyeongJo-Medium /Encoding " + enc +
                b" /DescendantFonts [<< /Type /Font /Subtype /CIDFontType0 /BaseFont /HYSMyeongJo-Medium " + korea +
                b" /FontDescriptor << /Type /FontDescriptor /FontName /HYSMyeongJo-Medium /Flags 6 /FontBBox [0 -148 1001 880] /ItalicAngle 0 /Ascent 880 /Descent -120 /CapHeight 880 /StemV 70 >> /DW 1000 " +
                desc_extra + b">>]" + (b" /ToUnicode " + tounicode if tounicode else b"") + b" >>")
    uhc_text = "한글 똠방각하 UHC 확장 똠똠"
    utf16_text = "가나다 \U0001D400 UTF16"
    embedded_text_ascii = "Embedded CMap "
    emb_codes = [0x8001, 0x8002, 0x8003, 0x8004]
    emb_text = embedded_text_ascii + "임베디드"
    embcmap = (b"/CIDInit /ProcSet findresource begin 12 dict begin begincmap /CMapName /Custom-H def /CMapType 1 def\n"
               b"2 begincodespacerange <00> <7F> <8000> <FFFF> endcodespacerange\n"
               b"2 begincidrange <20> <7E> 1 <8000> <80FF> 200 endcidrange\nendcmap CMapName currentdict /CMap defineresource pop end end")
    embtu = (b"/CIDInit /ProcSet findresource begin 12 dict begin begincmap /CMapName /Custom-UCS def /CMapType 2 def\n"
             b"2 begincodespacerange <00> <7F> <8000> <FFFF> endcodespacerange\n"
             b"1 beginbfrange <20> <7E> <0020> endbfrange\n"
             b"1 beginbfrange <8001> <8004> [<C784> <BCA0> <B514> <B4DC>] endbfrange\nendcmap CMapName currentdict /CMap defineresource pop end end")
    t3procs = b"60 0 0 0 50 70 d1 5 0 50 70 re f"
    t3letters = "TYPEHRABC"
    std_text = "It's `quoted' Times"
    content = (b"BT /U 12 Tf 72 780 Td " + hexs(uhc_text.encode("cp949")) + b" Tj ET\n"
               b"BT /V 12 Tf 72 750 Td " + hexs(utf16_text.encode("utf-16-be")) + b" Tj ET\n"
               b"BT /E 12 Tf 72 720 Td " + hexs(embedded_text_ascii.encode() + b"".join(x.to_bytes(2, "big") for x in emb_codes)) + b" Tj ET\n"
               b"BT /I 12 Tf 72 690 Td <0024002500260027> Tj /H 12 Tf ( Mapped text here) Tj ET\n"
               b"BT /T 20 Tf 72 650 Td (TYPE THREE ABC) Tj ET\n"
               b"BT /S 12 Tf 72 620 Td (" + std_text.encode() + b") Tj ET\n"
               b"BT /W 14 Tf 400 600 Td " + hexs("세로쓰기 칸".encode("utf-16-be")) + b" Tj ET\n")
    nfont = 3 + 2 * 1
    res = (b"<< /Font << /U %d 0 R /V %d 0 R /E %d 0 R /I %d 0 R /H %d 0 R /T %d 0 R /S %d 0 R /W %d 0 R >> >>" % tuple(range(nfont, nfont + 8)))
    widths = b" /W [1 95 500 200 [1000 1000 1000 1000 1000]]"
    extra = [type0(b"/KSCms-UHC-H"), type0(b"/UniKS-UTF16-H"),
             type0(b"%d 0 R" % (nfont + 8), widths, b"%d 0 R" % (nfont + 9)),
             (b"<< /Type /Font /Subtype /Type0 /BaseFont /NoUnicode /Encoding /Identity-H /DescendantFonts [<< /Type /Font /Subtype /CIDFontType2 /BaseFont /NoUnicode"
              b" /CIDSystemInfo << /Registry (Adobe) /Ordering (Identity) /Supplement 0 >> /FontDescriptor << /Type /FontDescriptor /FontName /NoUnicode /Flags 4"
              b" /FontBBox [0 0 1000 1000] /ItalicAngle 0 /Ascent 800 /Descent -200 /CapHeight 700 /StemV 80 >> /DW 600 >>] >>"),
             b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>",
             (b"<< /Type /Font /Subtype /Type3 /FontBBox [0 0 60 70] /FontMatrix [0.01 0 0 0.01 0 0] /CharProcs << " +
              b" ".join(b"/%s %d 0 R" % (ch.encode(), nfont + 10) for ch in t3letters) + b" /space %d 0 R >>" % (nfont + 11) +
              b" /Encoding << /Type /Encoding /Differences [32 /space 65 /A /B /C 69 /E 72 /H 80 /P 82 /R 84 /T 89 /Y] >> /FirstChar 32 /LastChar 89 /Widths [40 " +
              b" ".join(b"60" for _ in range(33, 90)) + b"] /Resources << >> >>"),
             b"<< /Type /Font /Subtype /Type1 /BaseFont /Times-Bold >>",
             type0(b"/UniKS-UCS2-V"),
             stream(embcmap, b"/Type /CMap /CMapName /Custom-H /CIDSystemInfo << /Registry (Adobe) /Ordering (Korea1) /Supplement 1 >> "),
             stream(embtu), stream(t3procs), stream(b"40 0 d0")]
    open(f"{fx}/cmaps.pdf", "wb").write(pdf([(content, res, b"")], extra))
    truth["cmaps.pdf"] = {"text": [uhc_text, utf16_text, emb_text, "Mapped text here", "TYPE THREE ABC", "It’s ‘quoted’ Times", "세로쓰기 칸"], "unmapped": 4,
                          "exact_line": ["Mapped text here"]}
    # rotated page: /Rotate 90, text upright as shown (runs up the page in user space)
    rot = (b"BT /F1 12 Tf 0 1 -1 0 100 100 Tm (First line as shown) Tj ET BT /F1 12 Tf 0 1 -1 0 120 100 Tm (Second line as shown) Tj ET "
           b"BT /F1 12 Tf 0 1 -1 0 140 100 Tm (Third line as shown) Tj ET")
    open(f"{fx}/rotated.pdf", "wb").write(pdf([(rot, b"<< /Font << /F1 5 0 R >> >>", b"/Rotate 90 ")], [b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>"]))
    truth["rotated.pdf"] = {"text": ["First line as shown", "Second line as shown", "Third line as shown"], "order": ["First line as shown", "Second line as shown", "Third line as shown"]}
    # scans: an image XObject page and an inline image page
    img = stream(b"\x00\xff\xff\x00\x80\x40", b"/Type /XObject /Subtype /Image /Width 3 /Height 2 /ColorSpace /DeviceGray /BitsPerComponent 8 ")
    open(f"{fx}/scanned.pdf", "wb").write(pdf([(b"q 595 0 0 842 0 0 cm /Im0 Do Q", b"<< /XObject << /Im0 7 0 R >> >>", b""),
                                               (b"q 595 0 0 842 0 0 cm BI /W 2 /H 2 /BPC 8 /CS /G ID \x00 EI\nEI Q", b"<< >>", b"")], [img]))
    truth["scanned.pdf"] = {"scanned": [1, 2]}


def lo_convert(fx, names):
    args = []
    for n in names:
        args += [f"{fx}/{n}.xlsx", f"{fx}/{n}.pdf", "calc_pdf_Export"]
    subprocess.run([sys.executable, "-I", os.path.join(P9, "lo_multi.py")] + args, check=True, capture_output=True)


# ---------------- P33 paint fixtures ----------------
def load_paintlogs():
    src_path = os.path.join(ROOT, "research", "maskcheck", "mk_paintlogs.py")
    src = open(src_path, encoding="utf-8").read().rstrip()
    assert src.endswith("main()")
    ns = {"__file__": src_path, "__name__": "mk_paintlogs"}
    exec(compile(src[: -len("main()")], src_path, "exec"), ns)
    # reportlab names an image XObject after the MD5 of its file path: a fixed folder keeps the dumps
    # byte-for-byte reproducible (the P33 builders write their test cards there).
    ns["Q"]["OUT"] = os.path.join(tempfile.gettempdir(), "pdftext-p33-cards")
    os.makedirs(ns["Q"]["OUT"], exist_ok=True)
    return ns


def paint_fixtures(fx, paint_dir):
    ns = load_paintlogs(); Q = ns["Q"]; made = {}
    fxs = {"trap-black-box": (Q["cover"]((0, 0, 0)), None), "trap-white-box": (Q["cover"]((1, 1, 1)), None),
           "trap-semi-black": (Q["cover"]((0, 0, 0), .6), None), "trap-square-annot": (Q["base"], Q["add_annot"]("Square")),
           "trap-redact-annot": (Q["base"], Q["add_annot"]("Redact")), "trap-box-over-scan": (Q["img_page"](False, False, True), None),
           "trap-ocr-layer": (Q["img_page"](True, True, False), None), "ok-text-removed": (Q["masked_ok"], None),
           "ok-highlight": (Q["base"], Q["add_annot"]("Highlight")), "ok-pixels-masked": (Q["img_page"](True, False, False), None),
           "ok-pixels-masked-box": (Q["img_page"](True, False, True), None)}
    def shade(c):
        c.setFillColorRGB(.85, .85, .85); c.rect(72, 700, 300, 24, stroke=0, fill=1); c.setFillColorRGB(0, 0, 0); c.setFont("Helvetica", 12)
        c.drawString(80, 708, "Header cell 1   Header cell 2"); Q["base"](c)
    fxs["ok-shaded-table"] = (shade, None)
    for name, (fn, an) in fxs.items():
        p = os.path.join(fx, name + ".pdf"); Q["mk"](p, fn, an); made[name] = p
    fodt = os.path.join(ROOT, "research", "nondev", "probes10", "lo_shape_over_text.fodt")
    subprocess.run(["soffice", "--headless", "--convert-to", "pdf", "--outdir", fx, fodt], capture_output=True, timeout=180)
    lo = os.path.join(fx, "trap-libreoffice-shape.pdf"); os.replace(os.path.join(fx, "lo_shape_over_text.pdf"), lo); made["trap-libreoffice-shape"] = lo
    for kind in ("text", "band"):
        p = os.path.join(fx, "ok-hancom-gradient-%s.pdf" % kind); ns["hancom_like"](p, kind); made["ok-hancom-gradient-" + kind] = p
    os.makedirs(paint_dir, exist_ok=True)
    for name, p in made.items():
        log = ns["page_log"](p)
        open(os.path.join(paint_dir, name + ".log.json"), "w").write(json.dumps(log, separators=(",", ":"), ensure_ascii=False) + "\n")
    shutil.copy(os.path.join(ROOT, "crates", "maskcheck", "tests", "data", "pdflogs.tsv"), os.path.join(paint_dir, "pdflogs.tsv"))
    return made


def esc(s): return s.replace("\\", "\\\\").replace("\t", "\\t").replace("\n", "\\n")


def truth_tsv(truth):
    out = ["# kind\tfile\tvalues... (\\t \\n \\\\ escaped). text: sentence in the text; table: one row (cells in order);",
           "# merged: one row, cells text|rows|cols or - for covered; once: occurs exactly once; dots: number of '.';",
           "# tables: lattice tables on page 1; unmapped: codes without Unicode; scanned: page numbers; order: lines in this order;",
           "# exact_line: the only text on its line"]
    for f in sorted(truth):
        t = truth[f]; name = f[:-4]
        for s in t.get("text") or [v for r in t.get("table", []) for v in r if v]: out.append("text\t%s\t%s" % (name, esc(s)))
        for r in t.get("table", []): out.append("table\t%s\t%s" % (name, "\t".join(esc(c) for c in r)))
        for r in t.get("merged", []): out.append("merged\t%s\t%s" % (name, "\t".join("-" if c is None else "%s|%d|%d" % (esc(c[0]), c[1], c[2]) for c in r)))
        for s in t.get("once", []): out.append("once\t%s\t%s" % (name, esc(s)))
        if "dots" in t: out.append("dots\t%s\t%d" % (name, t["dots"]))
        if "tables" in t: out.append("tables\t%s\t%d" % (name, t["tables"]))
        if "unmapped" in t: out.append("unmapped\t%s\t%d" % (name, t["unmapped"]))
        if "scanned" in t: out.append("scanned\t%s\t%s" % (name, "\t".join(str(p) for p in t["scanned"])))
        if "order" in t: out.append("order\t%s\t%s" % (name, "\t".join(esc(s) for s in t["order"])))
        for s in t.get("exact_line", []): out.append("exact_line\t%s\t%s" % (name, esc(s)))
    return "\n".join(out) + "\n"


def build(out):
    fx = tempfile.mkdtemp(prefix="pdftext-fx-")
    subprocess.run([sys.executable, "-I", os.path.join(P9, "mk9.py"), fx], check=True, capture_output=True)
    truth = json.load(open(f"{fx}/truth.json", encoding="utf-8"))
    extra_fixtures(fx, truth)
    lo_convert(fx, ["lo_merged", "lo_two"])
    paint_fixtures(fx, os.path.join(out, "paint"))
    subprocess.run([sys.executable, "-I", os.path.join(HERE, "dump.py"), "--dir", fx, out], check=True)
    json.dump(truth, open(os.path.join(out, "truth.json"), "w", encoding="utf-8"), ensure_ascii=False, indent=0)
    open(os.path.join(out, "truth.tsv"), "w", encoding="utf-8").write(truth_tsv(truth))
    shutil.rmtree(fx)


def main():
    out = sys.argv[1]
    if "--check" in sys.argv:
        tmp = tempfile.mkdtemp(prefix="pdftext-check-"); build(tmp); bad = 0
        for dp, _, fs in os.walk(tmp):
            for f in fs:
                a = os.path.join(dp, f); b = os.path.join(out, os.path.relpath(a, tmp))
                if not os.path.exists(b) or open(a, "rb").read() != open(b, "rb").read(): print("differs:", os.path.relpath(a, tmp)); bad += 1
        print("mk_fixtures: %s" % ("same" if not bad else "%d files differ" % bad)); shutil.rmtree(tmp); sys.exit(1 if bad else 0)
    os.makedirs(out, exist_ok=True); build(out); print("mk_fixtures: wrote", out)


main()
