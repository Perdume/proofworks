# safecopy PDF fixtures: the P33 trap and correct PDFs themselves (maskcheck keeps their paint logs; the
# safecopy bundle reads the PDF files), and what P33's check() says about each.
#
#   python3 -I research/safecopy/mk_pdfs.py <outdir>           write <outdir>/*.pdf and <outdir>/verdicts.tsv
#   python3 -I research/safecopy/mk_pdfs.py <outdir> --check   rebuild in a temporary folder and compare the verdicts
#
# The builders are P33's (research/nondev/probes10/p33_pdfcover.py, loaded as research/maskcheck/mk_paintlogs.py
# loads them). reportlab is run with invariant=1 so the files do not carry today's date. The LibreOffice trap needs
# soffice. verdicts.tsv: file, trap or ok, P33 check() kinds (';'-separated, '-' = nothing).
import os, sys, io, re, shutil, subprocess, tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
P33 = os.path.join(HERE, "..", "nondev", "probes10", "p33_pdfcover.py")
TMP = tempfile.mkdtemp(prefix="safecopy-pdf-")

import reportlab.rl_config
reportlab.rl_config.invariant = 1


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
KIND = {"덮개 밑에 글자가 남음": "covered-text", "반투명 덮개: 비쳐 보임": "semi-cover", "가리기 표시만 하고 적용 안 함": "unapplied-redact",
        "보이지 않는 글자층에 남음": "invisible-text", "그림 위 덮개만: 그림 픽셀은 그대로": "image-under-cover",
        "그림 위 덮개만: 그림 픽셀은 그대로 (확인 필요)": "image-under-cover", "이전 판에 남음": "old-revision"}


def build(out):
    os.makedirs(out, exist_ok=True)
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
    names = []
    for name, (fn, an) in fx.items():
        p = os.path.join(out, name + ".pdf"); Q["mk"](p, fn, an); names.append(name)
    src = os.path.join(TMP, "orig.pdf"); Q["mk"](src, Q["base"]); Q["incremental"](src, os.path.join(out, "trap-incremental.pdf")); names.append("trap-incremental")
    fodt = os.path.join(HERE, "..", "nondev", "probes10", "lo_shape_over_text.fodt")
    subprocess.run(["soffice", "--headless", "--convert-to", "pdf", "--outdir", TMP, fodt], capture_output=True, timeout=180)
    lo = os.path.join(TMP, "lo_shape_over_text.pdf")
    if not os.path.exists(lo):
        sys.exit("mk_pdfs: LibreOffice (soffice) did not write the PDF")
    shutil.copy(lo, os.path.join(out, "trap-libreoffice-shape.pdf")); names.append("trap-libreoffice-shape")
    rows = []
    for n in sorted(names):
        found, _ = Q["check"](os.path.join(out, n + ".pdf"))
        kinds = sorted({KIND[k] for _, k, _ in found})
        rows.append("%s\t%s\t%s" % (n, "trap" if n.startswith("trap") else "ok", ";".join(kinds) or "-"))
    with open(os.path.join(out, "verdicts.tsv"), "w") as f:
        f.write("# file\ttrap|ok\tP33 check() kinds\n" + "\n".join(rows) + "\n")
    return rows


def main():
    out = sys.argv[1]
    if sys.argv[2:] == ["--check"]:
        fresh = build(os.path.join(TMP, "fresh"))
        have = [l for l in open(os.path.join(out, "verdicts.tsv")).read().splitlines() if not l.startswith("#")]
        if have != fresh:
            sys.exit("mk_pdfs: P33 judges today's rebuilt PDFs differently:\n" + "\n".join(fresh))
        print("mk_pdfs: %d PDFs rebuilt by today's reportlab, pypdf and LibreOffice, P33 verdicts as recorded" % len(fresh))
        return
    for r in build(out):
        print(r)


main()
