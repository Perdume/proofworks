# Oracle for the files the safecopy page saves (Pillow, pypdf with cryptography; not the bundle's code).
#
#   python3 -I research/safecopy/oracle.py --tsv crates/safecopy/tests/data/photo/photos.tsv \
#       [--jpeg copy.jpg] [--png copy.png] [--pdf copy.pdf] [--locked copy.pdf --password PW] [--mm 85.6x54]
#
# Each file is the straightened card (card-photo.jpg's card, 856x540 card pixels in photos.tsv) covered with
# the resident-card template. For each file it checks, and exits 1 if any check fails:
#   JPEG  no APP1 (EXIF/XMP), no APPn but JFIF and an ICC colour profile, no COM, nothing after EOI; so no
#         thumbnail and no GPS
#   PNG   no text, eXIf, iCCP or time chunks, nothing after IEND
#   both  the hidden digits and the address (photos.tsv boxes, mapped to the copy) are one flat colour:
#         luma std <= 1.0 and mean below 8 (black) or above 247 (white); the front digits are still there
#         (std > 20), the photo box sits where the card has it (mean luma in the grey range) and every edge
#         of the copy is card paper, not desk: the card was straightened, not covered whole
#   PDF   pypdf opens it strictly, one page of (85.6 + 10) mm x (54 + 10) mm, no text, no /Info, exactly
#         one image, a DCT JPEG that passes the JPEG checks above
#   locked  /Encrypt with AESV3 (R 6); pypdf refuses no password and a wrong one, opens with --password,
#         and the page passes the PDF checks
import argparse, io, struct, sys
import numpy as np
from PIL import Image

FAILS = []


def check(cond, what):
    if not cond:
        FAILS.append(what)
    return cond


def tsv(path):
    rows = {}
    for line in open(path, encoding="utf-8"):
        if line.startswith("#") or not line.strip():
            continue
        c = line.rstrip("\n").split("\t")
        if c[0] in ("back", "address"):
            rows[c[0]] = tuple(int(v) for v in c[1:5])
    return rows


def jpeg_segments(b):
    """(marker, payload) up to SOS, and the bytes after EOI."""
    assert b[:2] == b"\xff\xd8", "no SOI"
    i, segs = 2, []
    while i < len(b):
        if b[i] != 0xFF:
            raise ValueError("bad marker at %d" % i)
        while b[i] == 0xFF:
            i += 1
        m = b[i]
        i += 1
        if m == 0xDA:
            break
        n = struct.unpack(">H", b[i:i + 2])[0]
        segs.append((m, b[i + 2:i + n]))
        i += n
    end = b.rfind(b"\xff\xd9")
    return segs, len(b) - (end + 2)


def png_chunks(b):
    assert b[:8] == b"\x89PNG\r\n\x1a\n", "not PNG"
    i, out = 8, []
    while i < len(b):
        n = struct.unpack(">I", b[i:i + 4])[0]
        t = b[i + 4:i + 8].decode("latin-1")
        out.append(t)
        i += 12 + n
        if t == "IEND":
            break
    return out, len(b) - i


def luma(im):
    return np.asarray(im.convert("RGB"), dtype=float) @ [.299, .587, .114]


def pixels(name, im, rows):
    a = luma(im)
    h, w = a.shape
    sx, sy = w / 856.0, h / 540.0
    check(abs(sx - sy) / sx < 0.01, f"{name}: copy {w}x{h} is not the card's shape")
    for key in ("back", "address"):
        x, y, bw, bh = rows[key]
        x0, y0, x1, y1 = int(x * sx) - 3, int(y * sy) - 3, int((x + bw) * sx) + 4, int((y + bh) * sy) + 4
        r = a[y0:y1, x0:x1]
        flat = r.std() <= 1.0 and (r.mean() < 8 or r.mean() > 247)
        check(flat, f"{name}: {key} not covered flat (std {r.std():.2f}, mean {r.mean():.1f})")
        print(f"  {name}: {key} covered, std {r.std():.3f} mean {r.mean():.1f}")
    front = a[int(170 * sy):int(215 * sy), int(70 * sx):int(230 * sx)]
    check(front.std() > 20, f"{name}: the front digits are gone (std {front.std():.1f})")
    # straightened: every edge of the copy is card paper (luma ~220), not the desk around it (~90)
    m = 6
    for edge, strip in (("top", a[m:m + 10, w // 10:w - w // 10]), ("bottom", a[h - m - 10:h - m, w // 10:w - w // 10]),
                        ("left", a[h // 10:h - h // 10, m:m + 10]), ("right", a[h // 10:h - h // 10, w - m - 10:w - m])):
        check(strip.mean() > 170, f"{name}: the {edge} edge is not the card (mean {strip.mean():.1f}): not straightened")
    photo = a[int(100 * sy):int(300 * sy), int(640 * sx):int(790 * sx)]
    check(110 < photo.mean() < 185, f"{name}: the photo box is not where it should be (mean {photo.mean():.1f})")


def jpeg_file(name, b, rows):
    segs, after = jpeg_segments(b)
    markers = [m for m, _ in segs]
    check(0xE1 not in markers, f"{name}: APP1 (EXIF/XMP) present")
    # Chrome's encoder writes JFIF and its sRGB profile (APP2 ICC_PROFILE, 472 bytes): neither says anything
    # about the photo
    allowed = lambda m, p: (m == 0xE0 and p.startswith(b"JFIF\0")) or (m == 0xE2 and p.startswith(b"ICC_PROFILE\0"))
    check(all(allowed(m, p) for m, p in segs if 0xE0 <= m <= 0xEF), f"{name}: an APPn other than JFIF and ICC")
    check(0xFE not in markers, f"{name}: a comment")
    check(after == 0, f"{name}: {after} bytes after EOI")
    check(b.find(b"Exif\0\0") < 0, f"{name}: Exif header somewhere")
    im = Image.open(io.BytesIO(b))
    check(not im.info.get("exif") and len(im.getexif()) == 0, f"{name}: Pillow reads EXIF")
    pixels(name, im, rows)


def png_file(name, b, rows):
    chunks, after = png_chunks(b)
    bad = [c for c in chunks if c in ("tEXt", "iTXt", "zTXt", "eXIf", "iCCP", "tIME")]
    check(not bad, f"{name}: chunks {bad}")
    check(after == 0, f"{name}: {after} bytes after IEND")
    pixels(name, Image.open(io.BytesIO(b)), rows)


def pdf_file(name, b, rows, mm, password=None):
    from pypdf import PdfReader
    r = PdfReader(io.BytesIO(b), strict=True)
    if password is not None:
        check(r.is_encrypted, f"{name}: not encrypted")
        enc = r.trailer["/Encrypt"].get_object()
        check(enc.get("/R") == 6 and enc["/CF"]["/StdCF"]["/CFM"] == "/AESV3", f"{name}: not AES-256 (R6)")
        for wrong in ("", password + "x", password[:-1]):
            rr = PdfReader(io.BytesIO(b), strict=True)
            check(rr.decrypt(wrong) == 0, f"{name}: opens with a wrong password {wrong!r}")
        check(r.decrypt(password) != 0, f"{name}: does not open with the password")
    else:
        check(not r.is_encrypted, f"{name}: encrypted")
    check(len(r.pages) == 1, f"{name}: {len(r.pages)} pages")
    p = r.pages[0]
    w_mm = float(p.mediabox.width) / 72 * 25.4
    h_mm = float(p.mediabox.height) / 72 * 25.4
    check(abs(w_mm - (mm[0] + 10)) < 0.2 and abs(h_mm - (mm[1] + 10)) < 0.3, f"{name}: page {w_mm:.1f} x {h_mm:.1f} mm")
    check(p.extract_text().strip() == "", f"{name}: text on the page")
    check("/Info" not in r.trailer, f"{name}: /Info present")
    imgs = list(p.images)
    check(len(imgs) == 1, f"{name}: {len(imgs)} images")
    xo = p["/Resources"]["/XObject"]
    streams = [xo[k].get_object() for k in xo]
    check(len(streams) == 1 and streams[0].get("/Filter") == "/DCTDecode", f"{name}: the image is not one DCT JPEG")
    if streams:
        jpeg_file(name + " (image)", streams[0].get_data(), rows)
    print(f"  {name}: {w_mm:.1f} x {h_mm:.1f} mm, 1 page, no text, 1 JPEG" + (", AES-256 password only" if password else ""))


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--tsv", required=True)
    ap.add_argument("--jpeg")
    ap.add_argument("--png")
    ap.add_argument("--pdf")
    ap.add_argument("--locked")
    ap.add_argument("--password")
    ap.add_argument("--mm", default="85.6x54")
    a = ap.parse_args()
    rows = tsv(a.tsv)
    mm = tuple(float(v) for v in a.mm.split("x"))
    if a.jpeg:
        jpeg_file("jpeg", open(a.jpeg, "rb").read(), rows)
    if a.png:
        png_file("png", open(a.png, "rb").read(), rows)
    if a.pdf:
        pdf_file("pdf", open(a.pdf, "rb").read(), rows, mm)
    if a.locked:
        pdf_file("locked", open(a.locked, "rb").read(), rows, mm, a.password)
    for f in FAILS:
        print("FAIL " + f)
    print("oracle: " + ("ok" if not FAILS else f"{len(FAILS)} failures"))
    sys.exit(1 if FAILS else 0)


if __name__ == "__main__":
    main()
