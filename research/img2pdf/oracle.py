#!/usr/bin/env python3
"""Check img2pdf PDFs with pypdf and poppler, independently of the Rust code.

    python3 -I research/img2pdf/oracle.py                 every case in apps/img2pdf/tests/golden.json
    python3 -I research/img2pdf/oracle.py --pdf OUT.pdf --opts JSON --files a.jpg,b.png [--turns 0,1] [--converted 0,1]

For each page of each PDF:

  readers   pypdf (strict) opens it; `pdfinfo` reports the page count with
            nothing on stderr; `pdfimages -list` lists one picture per page
            with its size; `pdftotext` runs
  paper     the MediaBox is the paper the options ask for (A4, Letter, or the
            picture's size at its DPI), turned by the automatic orientation
  bytes     JPEG pages: the stream holds the source's picture segments (DQT,
            DHT, SOFn, DRI, SOS with its data, EOI) byte for byte, keeps only
            JFIF / ICC / Adobe besides them, and decodes (Pillow) to exactly
            the source's pixels; `pdfimages -all` extracts the same bytes.
            PNG pages: pypdf decodes the stream to exactly the source's pixels
  privacy   no EXIF, XMP, comment, or data after the picture anywhere in the file
  upright   `pdftoppm` renders the page; the picture area (placed by an
            independent Python version of the layout) matches the source as a
            browser shows it (Pillow exif_transpose, then the quarter turns)
            with a mean difference under 24 of 255 per channel, and, for the
            four-colour orient-*.jpg fixtures, every other orientation is at
            least three times as far off

--converted marks pictures the app re-encoded in the browser (only the
readers, paper, privacy and upright checks apply to them; upright uses a
looser bound).

    python3 -I research/img2pdf/oracle.py --stats OUT.pdf

prints, for the browser tests, one JSON line per page after checking the
readers: page size, picture size, filter, mean colour and the largest
difference between colour channels of the decoded picture (0 for grey).
"""
import io
import json
import os
import subprocess
import sys
import tempfile

from PIL import Image, ImageChops, ImageOps, ImageStat
from pypdf import PdfReader

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
APP = os.path.join(ROOT, "apps", "img2pdf", "tests")
PT_PER_MM = 72 / 25.4
TURN = {0: None, 1: Image.ROTATE_270, 2: Image.ROTATE_180, 3: Image.ROTATE_90}
ALL8 = [None, Image.FLIP_LEFT_RIGHT, Image.ROTATE_180, Image.FLIP_TOP_BOTTOM,
        Image.TRANSPOSE, Image.ROTATE_270, Image.TRANSVERSE, Image.ROTATE_90]


def jpeg_segments(d):
    """[(marker, bytes)] up to and including EOI, and what follows EOI."""
    assert d[:2] == b"\xff\xd8", "not a JPEG"
    out = [(0xD8, d[:2])]
    i = 2
    while i < len(d):
        s = i
        while d[i] == 0xFF and d[i + 1] == 0xFF:
            i += 1
        assert d[i] == 0xFF, f"marker expected at {i}"
        m = d[i + 1]
        if m == 0xD9:
            out.append((m, d[s:i + 2]))
            return out, d[i + 2:]
        if 0xD0 <= m <= 0xD7 or m == 0x01:
            i += 2
            continue
        n = int.from_bytes(d[i + 2:i + 4], "big")
        j = i + 2 + n
        if m == 0xDA:  # entropy-coded data runs to the next marker that is not RSTn or stuffing
            while not (d[j] == 0xFF and d[j + 1] not in (0x00, *range(0xD0, 0xD8)) and d[j + 1] != 0xFF):
                j += 1
        out.append((m, d[s:j]))
        i = j
    raise AssertionError("no EOI")


def picture_bytes(d):
    segs, _ = jpeg_segments(d)
    return b"".join(b for m, b in segs if not (0xE0 <= m <= 0xEF or m == 0xFE or m == 0xD8))


def kept_app(d):
    segs, trailer = jpeg_segments(d)
    apps = []
    for m, b in segs:
        if 0xE0 <= m <= 0xEF or m == 0xFE:
            body = b[4:]
            tag = {0xE0: "JFIF", 0xE2: "ICC" if body.startswith(b"ICC_PROFILE") else "APP2", 0xEE: "Adobe"}.get(m, f"APP{m - 0xE0}" if m != 0xFE else "COM")
            if m == 0xE0 and not body.startswith(b"JFIF"):
                tag = "APP0"
            if m == 0xEE and not body.startswith(b"Adobe"):
                tag = "APP14"
            apps.append(tag)
    return apps, trailer


def upright(path):
    """The source as a browser shows it: turned by EXIF for JPEG and PNG (eXIf);
    Chromium does not turn WebP by its EXIF orientation, and the app puts in
    the PDF what the browser shows."""
    im = Image.open(path)
    return im if im.format == "WEBP" else ImageOps.exif_transpose(im)


def shown(path, turns):
    """The source as a browser shows it, after the user's quarter turns."""
    im = upright(path)
    if im.mode.startswith("I"):
        im = im.convert("I").point(lambda v: v * (1 / 256)).convert("L")  # 16-bit grey, top byte
    im = im.convert("RGB")
    if TURN[turns % 4] is not None:
        im = im.transpose(TURN[turns % 4])
    return im


def dpi_of(path):
    """The DPI a file declares: JFIF density in inch or cm units, else EXIF
    X/YResolution, else PNG pHYs; None when it declares none (Pillow would
    say 72 for a JPEG with EXIF but no resolution tags; nothing is declared)."""
    im = Image.open(path)
    if im.format == "JPEG":
        unit, dens = im.info.get("jfif_unit"), im.info.get("jfif_density")
        if unit in (1, 2) and dens and dens[0] and dens[1]:
            k = 2.54 if unit == 2 else 1.0
            return dens[0] * k, dens[1] * k
        ex = im.getexif()
        if 0x011A in ex and 0x011B in ex:
            k = 2.54 if ex.get(0x0128, 2) == 3 else 1.0
            return float(ex[0x011A]) * k, float(ex[0x011B]) * k
        return None
    d = im.info.get("dpi")
    if d and d[0] >= 1 and d[1] >= 1:
        return float(d[0]), float(d[1])
    return None


def layout(opts, size, dpi, swapped):
    """Page (w, h) and picture box (x, y, w, h) in points, y from the bottom."""
    dw, dh = size
    margin = float(opts.get("margin_mm", 0)) * PT_PER_MM
    if opts.get("paper") == "original":
        dx, dy = dpi or (96.0, 96.0)
        if swapped:
            dx, dy = dy, dx
        w, h = dw * 72 / dx, dh * 72 / dy
        return (w + 2 * margin, h + 2 * margin), (margin, margin, w, h)
    pw, ph = (210 * PT_PER_MM, 297 * PT_PER_MM) if opts.get("paper", "a4") == "a4" else (612.0, 792.0)
    orient = opts.get("orient", "auto")
    land = dw > dh if orient == "auto" else orient == "landscape"
    if land:
        pw, ph = ph, pw
    m = margin if 2 * margin < min(pw, ph) - 2 else 0
    bw, bh = pw - 2 * m, ph - 2 * m
    s = min(bw / dw, bh / dh) if opts.get("fit", "contain") == "contain" else max(bw / dw, bh / dh)
    w, h = dw * s, dh * s
    return (pw, ph), (m + (bw - w) / 2, m + (bh - h) / 2, w, h)


def run(cmd):
    return subprocess.run(cmd, capture_output=True)


def diff(a, b):
    return sum(ImageStat.Stat(ImageChops.difference(a, b)).mean) / 3


def check_pdf(pdf_path, files, turns, opts, converted=None, label=""):
    converted = converted or [False] * len(files)
    data = open(pdf_path, "rb").read()
    fails = []
    notes = []

    def need(ok, what):
        if not ok:
            fails.append(f"{label}: {what}")

    for marker in (b"Exif\x00\x00", b"<x:xmpmeta", b"http://ns.adobe.com/xap/1.0/", b"ftypqt"):
        need(marker not in data, f"{marker!r} found in the PDF")
    r = PdfReader(pdf_path, strict=True)
    need(len(r.pages) == len(files), f"pypdf reads {len(r.pages)} pages, want {len(files)}")
    info = run(["pdfinfo", pdf_path])
    need(info.returncode == 0 and not info.stderr.strip(), f"pdfinfo: {info.returncode} {info.stderr[:200]!r}")
    need(f"Pages:           {len(files)}".encode() in info.stdout, "pdfinfo page count")
    need(run(["pdftotext", pdf_path, "-"]).returncode == 0, "pdftotext failed")
    lst = run(["pdfimages", "-list", pdf_path]).stdout.decode().splitlines()[2:]
    need(len(lst) == len(files), f"pdfimages lists {len(lst)} pictures")
    with tempfile.TemporaryDirectory() as tmp:
        run(["pdfimages", "-all", pdf_path, os.path.join(tmp, "x")])
        extracted = sorted(os.listdir(tmp))
        for k, (f, t) in enumerate(zip(files, turns)):
            page = r.pages[k]
            src = Image.open(f)
            look = shown(f, t)
            swapped = src.size != upright(f).size
            if t % 2:
                swapped = not swapped
            (pw, ph), (bx, by, bw, bh) = layout(opts, look.size, dpi_of(f), swapped)
            mb = [float(v) for v in page.mediabox]
            need(abs(mb[2] - pw) < 0.01 and abs(mb[3] - ph) < 0.01, f"page {k + 1}: MediaBox {mb}, want {pw:.3f} x {ph:.3f}")
            xo = page["/Resources"]["/XObject"]["/Im1"].get_object()
            raw = xo._data
            cols = lst[k].split() if k < len(lst) else []
            need(len(cols) > 4 and (int(cols[3]), int(cols[4])) == src.size, f"page {k + 1}: pdfimages size {cols[3:5]} vs {src.size}")
            if not converted[k] and src.format == "JPEG":
                d = open(f, "rb").read()
                need(xo["/Filter"] == "/DCTDecode", f"page {k + 1}: filter {xo['/Filter']}")
                need(picture_bytes(raw) == picture_bytes(d), f"page {k + 1}: picture segments differ from the source")
                apps, trailer = kept_app(raw)
                need(set(apps) <= {"JFIF", "ICC", "Adobe"} and not trailer, f"page {k + 1}: kept {apps}, trailer {len(trailer)}")
                a, b = Image.open(io.BytesIO(raw)), Image.open(f)
                need(a.mode == b.mode and a.tobytes() == b.tobytes(), f"page {k + 1}: decoded pixels differ")
                ex = [e for e in extracted if e.startswith(f"x-{k:03d}")]
                need(len(ex) == 1 and open(os.path.join(tmp, ex[0]), "rb").read() == raw,
                     f"page {k + 1}: pdfimages -all extracted {ex}, not the same bytes")
            elif not converted[k] and src.format == "PNG":
                need(xo["/Filter"] == "/FlateDecode", f"page {k + 1}: filter {xo['/Filter']}")
                got = page.images[0].image
                want = Image.open(f)
                if want.mode == "P":
                    want, got = want.convert("RGB"), got.convert("RGB")
                if want.mode.startswith("I;16"):
                    # pypdf's image view reads 16-bit samples as 8-bit ones: compare the
                    # decoded stream (Flate + PNG predictors) with the big-endian samples
                    need(xo.get_data() == want.tobytes("raw", "I;16B"), f"page {k + 1}: decoded 16-bit samples differ")
                else:
                    need(got.size == want.size and got.convert(want.mode).tobytes() == want.tobytes(),
                         f"page {k + 1}: decoded pixels differ ({got.mode} {want.mode})")
            # render and compare the picture area
            res = 600 * 72 / max(pw, ph)
            out = os.path.join(tmp, f"r{k}")
            rr = run(["pdftoppm", "-r", f"{res:.4f}", "-f", str(k + 1), "-l", str(k + 1), "-png", "-singlefile", pdf_path, out])
            need(rr.returncode == 0, f"page {k + 1}: pdftoppm {rr.stderr[:200]!r}")
            img = Image.open(out + ".png").convert("RGB")
            sx, sy = img.width / pw, img.height / ph
            # the visible part: the box clipped to the page (cover) and the area inside the margins
            margin = float(opts.get("margin_mm", 0)) * PT_PER_MM if opts.get("paper") != "original" else 0
            if 2 * margin >= min(pw, ph) - 2:
                margin = 0
            vx0, vy0 = max(bx, margin), max(by, margin)
            vx1, vy1 = min(bx + bw, pw - margin), min(by + bh, ph - margin)
            crop = (round(vx0 * sx) + 1, round((ph - vy1) * sy) + 1, round(vx1 * sx) - 1, round((ph - vy0) * sy) - 1)
            got = img.crop(crop)

            def ref(im):
                # the same visible window of the reference
                full = im.resize((max(1, round(bw * sx)), max(1, round(bh * sy))), Image.BILINEAR)
                ox, oy = round((vx0 - bx) * sx) + 1, round((by + bh - vy1) * sy) + 1
                return full.crop((ox, oy, ox + got.width, oy + got.height))

            dc = diff(got, ref(look))
            bound = 24 if not converted[k] else 40
            if src.mode == "CMYK":
                bound = 40  # Pillow and poppler turn CMYK into RGB differently
            need(dc < bound, f"page {k + 1}: rendered picture differs from the upright source by {dc:.1f}")
            if os.path.basename(f).startswith("orient-") and not converted[k]:
                base = ImageOps.exif_transpose(Image.open(f)).convert("RGB")
                wrong = []
                for op in ALL8:
                    im = base if op is None else base.transpose(op)
                    if TURN[t % 4] is not None:
                        im = im.transpose(TURN[t % 4])
                    if im.tobytes() == look.tobytes():
                        continue
                    wrong.append(diff(got, ref(im)))
                need(min(wrong) > 3 * dc, f"page {k + 1}: another orientation is as close ({min(wrong):.1f} vs {dc:.1f})")
                notes.append(f"p{k + 1} {dc:.1f}/{min(wrong):.1f}")
            else:
                notes.append(f"p{k + 1} {dc:.1f}")
    return fails, notes


def stats(pdf_path):
    data = open(pdf_path, "rb").read()
    r = PdfReader(pdf_path, strict=True)
    info = run(["pdfinfo", pdf_path])
    assert info.returncode == 0 and not info.stderr.strip(), info.stderr
    assert f"Pages:           {len(r.pages)}".encode() in info.stdout
    for marker in (b"Exif\x00\x00", b"<x:xmpmeta"):
        assert marker not in data, marker
    for page in r.pages:
        xo = page["/Resources"]["/XObject"]["/Im1"].get_object()
        im = page.images[0].image.convert("RGB")
        st = ImageStat.Stat(im)
        sat = max(max(abs(a - b) for a, b in ((p[0], p[1]), (p[1], p[2]), (p[0], p[2]))) for p in im.resize((64, 64)).getdata())
        print(json.dumps({
            "page": [round(float(v), 3) for v in page.mediabox[2:]],
            "size": [int(xo["/Width"]), int(xo["/Height"])],
            "filter": str(xo["/Filter"]),
            "mean": [round(v, 1) for v in st.mean],
            "sat": sat,
            "bytes": len(xo._data),
        }))


def main():
    args = sys.argv[1:]
    if args and args[0] == "--stats":
        return stats(args[1])
    if args and args[0] == "--pdf":
        kv = dict(zip(args[0::2], args[1::2]))
        files = kv["--files"].split(",")
        turns = [int(t) for t in kv.get("--turns", ",".join("0" * len(files))).split(",")]
        conv = [c == "1" for c in kv.get("--converted", ",".join("0" * len(files))).split(",")]
        fails, notes = check_pdf(kv["--pdf"], files, turns, json.loads(kv["--opts"]), conv, os.path.basename(kv["--pdf"]))
        print(" ".join(notes))
    else:
        golden = json.load(open(os.path.join(APP, "golden.json")))
        fails = []
        for case in golden["cases"]:
            files = [os.path.join(APP, "fixtures", f) for f in case["files"]]
            pdf = os.path.join(APP, "expected", case["name"] + ".pdf")
            f, notes = check_pdf(pdf, files, case["turns"], case["opts"], label=case["name"])
            fails += f
            print(f"{case['name']}: {len(files)} pages, mean differences {' '.join(notes)}")
    for f in fails:
        print("FAIL " + f)
    if fails:
        sys.exit(1)
    print("oracle: pypdf and poppler agree with every page")


if __name__ == "__main__":
    main()
