# pdftext dump writer (oracle side): PDF -> the page input the engine reads, one file per PDF.
#
#   python3 -I research/pdftext/dump.py <in.pdf> <out.dump>      one file
#   python3 -I research/pdftext/dump.py --dir <pdf dir> <out dir> every *.pdf, also <name>.pt.txt (`pdftotext -q`, plain mode)
#
# pypdf does the object plumbing only (cross-reference, object streams, filters, inherited page
# entries). Everything the engine interprets (content streams, CMaps, encodings, widths) is passed
# through as it is. In the engine this place is filled by a bundle that reads the PDF with pdfpages.
#
# Format (crates/pdftext/README.md, "Dump format"): PDF object syntax. The file starts with
# "%pdftext-dump 1", then one dictionary per page:
#   << /MediaBox [..] /Rotate n /Contents (bytes) /Resources << /Font << /F1 <font> >>
#      /XObject << /X1 << /Subtype /Form /Matrix [..] /BBox [..] /Contents (..) /Resources <<..>> >>
#                  /Im1 << /Subtype /Image /Width w /Height h >> >>
#      /ExtGState << /G1 << /ca 0.6 /BM /Multiply /SMask true >> >> >> >>
# A font is flattened: << /Subtype /Type0 /BaseFont /X /Encoding /Identity-H or (embedded CMap)
#   /ToUnicode (cmap) /W [..] /DW 1000 /CIDSystemInfo << /Registry (Adobe) /Ordering (Korea1) /Supplement 1 >> >>
#   or << /Subtype /TrueType /BaseFont /X /Encoding /WinAnsiEncoding or << /BaseEncoding /X /Differences [..] >>
#   /FirstChar 32 /Widths [..] /MissingWidth 0 /Symbolic true /FontMatrix [..] /ToUnicode (..) >>
# Streams become literal strings with only \ ( ) and CR escaped.
import os, sys, subprocess
from pypdf import PdfReader
from pypdf.generic import ArrayObject, DictionaryObject, NameObject, IndirectObject, StreamObject, NumberObject, FloatObject, BooleanObject, TextStringObject, ByteStringObject

DEPTH = 8


def lit(b):
    return b"(" + b.replace(b"\\", b"\\\\").replace(b"(", b"\\(").replace(b")", b"\\)").replace(b"\r", b"\\r") + b")"


def num(v):
    v = float(v)
    if v == int(v) and abs(v) < 1e15:
        return b"%d" % int(v)
    return repr(v).encode()


def name(n):
    s = str(n)
    s = s[1:] if s.startswith("/") else s
    out = bytearray(b"/")
    for c in s.encode("utf-8", "surrogateescape") if isinstance(s, str) else s:
        if c <= 0x20 or c >= 0x7f or c in b"()<>[]{}/%#":
            out += b"#%02X" % c
        else:
            out.append(c)
    return bytes(out)


def obj(o, depth=0):  # plain values (arrays of numbers/names/strings, small dictionaries)
    o = o.get_object() if isinstance(o, IndirectObject) else o
    if depth > 16:
        return b"null"
    if isinstance(o, BooleanObject) or isinstance(o, bool):
        return b"true" if o else b"false"
    if isinstance(o, NameObject):
        return name(o)
    if isinstance(o, (NumberObject, FloatObject, int, float)):
        return num(o)
    if isinstance(o, (TextStringObject, ByteStringObject, str, bytes)):
        b = o.original_bytes if hasattr(o, "original_bytes") else (o if isinstance(o, bytes) else str(o).encode("latin1", "replace"))
        return lit(bytes(b))
    if isinstance(o, ArrayObject) or isinstance(o, list):
        return b"[" + b" ".join(obj(x, depth + 1) for x in o) + b"]"
    if isinstance(o, StreamObject):
        return lit(o.get_data())
    if isinstance(o, DictionaryObject):
        return b"<<" + b"".join(name(k) + b" " + obj(v, depth + 1) + b" " for k, v in o.items()) + b">>"
    return b"null"


def data(s):
    s = s.get_object() if isinstance(s, IndirectObject) else s
    try:
        return s.get_data()
    except Exception:
        return b""


def font(d):
    d = d.get_object(); out = [b"<<"]
    sub = d.get("/Subtype")
    out.append(b"/Subtype " + (name(sub) if sub is not None else b"/Unknown"))
    if "/BaseFont" in d: out.append(b"/BaseFont " + name(d["/BaseFont"]))
    tu = d.get("/ToUnicode")
    if tu is not None and isinstance(tu.get_object(), StreamObject):
        out.append(b"/ToUnicode " + lit(data(tu)))
    enc = d.get("/Encoding")
    enc = enc.get_object() if enc is not None else None
    if sub == "/Type0":
        if isinstance(enc, StreamObject):
            out.append(b"/Encoding " + lit(data(enc)))
        elif enc is not None:
            out.append(b"/Encoding " + name(enc))
        dfs = d.get("/DescendantFonts")
        df = dfs.get_object()[0].get_object() if dfs is not None and len(dfs.get_object()) else None
        if df is not None:
            if "/W" in df: out.append(b"/W " + obj(df["/W"]))
            if "/DW" in df: out.append(b"/DW " + num(df["/DW"].get_object()))
            if "/CIDSystemInfo" in df:
                c = df["/CIDSystemInfo"].get_object()
                out.append(b"/CIDSystemInfo << /Registry " + obj(c.get("/Registry", "")) + b" /Ordering " + obj(c.get("/Ordering", "")) + b" /Supplement " + num(c.get("/Supplement", 0)) + b" >>")
    else:
        if isinstance(enc, DictionaryObject):
            e = [b"<<"]
            if "/BaseEncoding" in enc: e.append(b"/BaseEncoding " + name(enc["/BaseEncoding"]))
            if "/Differences" in enc: e.append(b"/Differences " + obj(enc["/Differences"]))
            out.append(b"/Encoding " + b" ".join(e) + b" >>")
        elif enc is not None and isinstance(enc, NameObject):
            out.append(b"/Encoding " + name(enc))
        if "/FirstChar" in d: out.append(b"/FirstChar " + num(d["/FirstChar"].get_object()))
        if "/Widths" in d: out.append(b"/Widths " + obj(d["/Widths"]))
        if "/FontMatrix" in d: out.append(b"/FontMatrix " + obj(d["/FontMatrix"]))
        fd = d.get("/FontDescriptor")
        if fd is not None:
            fd = fd.get_object()
            if "/MissingWidth" in fd: out.append(b"/MissingWidth " + num(fd["/MissingWidth"].get_object()))
            if int(fd.get("/Flags", 0)) & 4: out.append(b"/Symbolic true")
    return b" ".join(out) + b" >>"


def resources(r, depth, seen):
    r = r.get_object() if r is not None else None
    if not isinstance(r, DictionaryObject):
        return b"<< >>"
    out = [b"<<"]
    fd = r.get("/Font")
    if fd is not None:
        fd = fd.get_object()
        out.append(b"/Font <<" + b"".join(name(k) + b" " + font(v) + b"\n" for k, v in fd.items() if isinstance(v.get_object(), DictionaryObject)) + b">>")
    xd = r.get("/XObject")
    if xd is not None:
        xs = []
        for k, v in xd.get_object().items():
            ref = v.idnum if isinstance(v, IndirectObject) else None
            x = v.get_object()
            if not isinstance(x, StreamObject): continue
            st = x.get("/Subtype")
            if st == "/Image":
                xs.append(name(k) + b" << /Subtype /Image /Width " + num(x.get("/Width", 0)) + b" /Height " + num(x.get("/Height", 0)) + b" >>")
            elif st == "/Form" and depth < DEPTH and (ref is None or ref not in seen):
                f = [b"<< /Subtype /Form"]
                if "/Matrix" in x: f.append(b"/Matrix " + obj(x["/Matrix"]))
                if "/BBox" in x: f.append(b"/BBox " + obj(x["/BBox"]))
                f.append(b"/Contents " + lit(data(x)))
                if "/Resources" in x: f.append(b"/Resources " + resources(x["/Resources"], depth + 1, seen | ({ref} if ref is not None else set())))
                xs.append(name(k) + b" " + b" ".join(f) + b" >>")
        out.append(b"/XObject <<" + b"\n".join(xs) + b">>")
    gd = r.get("/ExtGState")
    if gd is not None:
        gs = []
        for k, v in gd.get_object().items():
            g = v.get_object()
            if not isinstance(g, DictionaryObject): continue
            e = [name(k) + b" <<"]
            if "/ca" in g: e.append(b"/ca " + num(g["/ca"].get_object()))
            if "/BM" in g:
                bm = g["/BM"].get_object()
                bm = bm[0] if isinstance(bm, ArrayObject) and len(bm) else bm
                e.append(b"/BM " + name(bm))
            sm = g.get("/SMask")
            if sm is not None and sm.get_object() != "/None": e.append(b"/SMask true")
            gs.append(b" ".join(e) + b" >>")
        out.append(b"/ExtGState <<" + b" ".join(gs) + b">>")
    return b" ".join(out) + b" >>"


def dump(pdf):
    r = PdfReader(pdf); out = [b"%pdftext-dump 1\n"]
    for p in r.pages:
        mb = [float(x) for x in p.mediabox]
        c = p.get_contents()
        content = c.get_data() if c is not None else b""
        out.append(b"<< /MediaBox [" + b" ".join(num(x) for x in mb) + b"] /Rotate " + num(int(p.get("/Rotate", 0) or 0)) +
                   b"\n/Contents " + lit(content) + b"\n/Resources " + resources(p.get("/Resources"), 0, frozenset()) + b"\n>>\n")
    return b"".join(out)


def main():
    a = sys.argv[1:]
    if a and a[0] == "--dir":
        src, dst = a[1], a[2]; os.makedirs(dst, exist_ok=True)
        for f in sorted(os.listdir(src)):
            if not f.endswith(".pdf"): continue
            open(os.path.join(dst, f[:-4] + ".dump"), "wb").write(dump(os.path.join(src, f)))
            pt = subprocess.run(["pdftotext", "-q", os.path.join(src, f), "-"], capture_output=True).stdout
            open(os.path.join(dst, f[:-4] + ".pt.txt"), "wb").write(pt)
        return
    open(a[1], "wb").write(dump(a[0]))


if __name__ == "__main__":
    main()
