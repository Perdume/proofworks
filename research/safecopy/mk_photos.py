# safecopy photo fixtures: the P32-shaped synthetic ID card as a phone photo (for making a copy), and the P32
# trap photos (for "검사만").
#
#   python3 -I research/safecopy/mk_photos.py <outdir>           write the files and photos.tsv
#   python3 -I research/safecopy/mk_photos.py <outdir> --check   rebuild and compare bytes
#
# card-photo.jpg     1024x720 photo of a resident-card-shaped synthetic card (P32's paper, noise and DejaVu
#                    digits; the layout of a 주민등록증: name, number, address, photo on the right) lying in
#                    perspective on a desk. EXIF: make/model, GPS (37°34'N 126°58'E) and a 320x225 JPEG
#                    thumbnail of the whole photo in IFD1. Its card corners and the card-space boxes of the
#                    hidden digits and the address are in photos.tsv.
# card-photo-rot6.jpg  the same photo stored turned (EXIF orientation 6): the page must show it upright.
# trap-*.{jpg,png}   P32's card (seed 999, 900101-1234567) masked the ways P32 recovered: semi-transparent
#                    90 %, mosaic 12 px, blur 3 px (JPEG quality 85); opaque black with the thumbnail made
#                    before masking kept in EXIF (what ImageMagick -draw does); a masked, cropped PNG
#                    written over the original without truncation (aCropalypse, half size).
# ok-opaque.jpg      opaque black, no metadata: passes.
import os, sys, io, struct
import numpy as np
from PIL import Image, ImageDraw, ImageFont

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(HERE, "..", "nondev", "probes10"))
import p32_imgmask as I  # noqa: E402

BOLD = ImageFont.truetype("/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf", 40)
REG = ImageFont.truetype("/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf", 30)
SMALL = ImageFont.truetype("/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf", 24)
W, H = 856, 540
FRONT, BACK = "900101", "1234567"
BACK_X, BACK_TOP = 250, 182          # left edge of the back digits, top of their ink
FRAME = (1024, 720)
QUAD = [(120, 100), (900, 128), (884, 620), (104, 596)]  # card corners in the photo: TL TR BR BL


def resident_card(seed=4242):
    """P32's paper and noise; a 주민등록증 layout (photo on the right)."""
    r = np.random.default_rng(seed)
    yy, xx = np.mgrid[0:H, 0:W]
    bg = 228 + 14 * np.sin(xx / 97.0) * np.cos(yy / 71.0) + r.normal(0, 2.5, (H, W))
    im = Image.fromarray(np.clip(np.stack([bg, bg - 6, bg - 14], -1), 0, 255).astype(np.uint8))
    d = ImageDraw.Draw(im)
    d.text((44, 36), "RESIDENT CARD", font=REG, fill=(60, 60, 90))
    d.text((44, 100), "HONG GILDONG", font=BOLD, fill=(30, 30, 30))
    tx = BACK_X - BOLD.getlength(FRONT + "-")
    _, t, _, b = BOLD.getbbox("0123456789")
    ty = BACK_TOP - t
    d.text((tx, ty), FRONT + "-" + BACK, font=BOLD, fill=(25, 25, 25))
    back = (BACK_X, BACK_TOP, int(BACK_X + BOLD.getlength(BACK)) + 1, ty + b)
    d.text((44, 272), "SEOUL JONGNO-GU SAJIK-RO 8", font=REG, fill=(40, 40, 40))
    d.text((44, 316), "(APT 101-1203)", font=REG, fill=(40, 40, 40))
    al, at, ar, ab = REG.getbbox("SEOUL JONGNO-GU SAJIK-RO 8")
    addr = (44 + al, 272 + at, 44 + ar, 316 + REG.getbbox("(APT 101-1203)")[3])
    d.rectangle((616, 70, 812, 330), fill=(150, 150, 160))
    d.text((300, 420), "2020. 1. 1.", font=SMALL, fill=(50, 50, 50))
    d.text((240, 462), "SEOUL JONGNO-GU MAYOR", font=SMALL, fill=(50, 50, 50))
    return im, back, addr


def homography(src, dst):
    """3x3 H with dst ~ H src (four point pairs)."""
    a = []
    for (x, y), (u, v) in zip(src, dst):
        a.append([x, y, 1, 0, 0, 0, -u * x, -u * y])
        a.append([0, 0, 0, x, y, 1, -v * x, -v * y])
    h = np.linalg.solve(np.array(a, float), np.array([c for p in dst for c in p], float))
    return np.append(h, 1).reshape(3, 3)


def photo(card):
    fw, fh = FRAME
    yy, xx = np.mgrid[0:fh, 0:fw]
    r = np.random.default_rng(77)
    desk = 70 + 25 * xx / fw + 10 * np.sin(yy / 23.0) + r.normal(0, 2.0, (fh, fw))
    base = Image.fromarray(np.clip(np.stack([desk + 8, desk, desk - 10], -1), 0, 255).astype(np.uint8))
    # PIL's PERSPECTIVE maps output (photo) pixels to input (card) pixels
    hinv = homography(QUAD, [(0, 0), (W, 0), (W, H), (0, H)])
    coeffs = tuple((hinv / hinv[2, 2]).flatten()[:8])
    warped = card.transform(FRAME, Image.PERSPECTIVE, coeffs, Image.BICUBIC)
    mask = Image.new("L", (W, H), 255).transform(FRAME, Image.PERSPECTIVE, coeffs, Image.BILINEAR)
    base.paste(warped, (0, 0), mask)
    return base


def tiff(entries0, gps, thumb):
    """Big-endian TIFF: IFD0 (+ GPS IFD), IFD1 with a JPEG thumbnail."""
    def ifd(entries, start, next_off):
        # entries: (tag, type, count, raw bytes); values over 4 bytes go after the IFD
        n = len(entries)
        data_off = start + 2 + 12 * n + 4
        head, tail = struct.pack(">H", n), b""
        for tag, typ, count, raw in sorted(entries):
            if len(raw) <= 4:
                head += struct.pack(">HHI", tag, typ, count) + raw.ljust(4, b"\0")
            else:
                head += struct.pack(">HHII", tag, typ, count, data_off + len(tail))
                tail += raw + (b"\0" if len(raw) % 2 else b"")
        return head + struct.pack(">I", next_off) + tail

    def asc(s):
        b = s.encode() + b"\0"
        return (2, len(b), b)

    def rat(*v):
        return (5, len(v), b"".join(struct.pack(">II", a, b) for a, b in v))

    gps_entries = [(0, 1, 4, bytes([2, 3, 0, 0])), (1,) + asc("N"), (2,) + rat((37, 1), (34, 1), (0, 1)),
                   (3,) + asc("E"), (4,) + rat((126, 1), (58, 1), (0, 1))]
    # layout: header 8, IFD0, GPS IFD, IFD1, thumbnail
    e0 = list(entries0) + ([(0x8825, 4, 1, b"\0\0\0\0")] if gps else [])
    ifd0_len = len(ifd(e0, 8, 0))
    gps_off = 8 + ifd0_len
    gps_blob = ifd(gps_entries, gps_off, 0) if gps else b""
    ifd1_off = gps_off + len(gps_blob)
    ifd1_len = len(ifd([(0x0103, 3, 1, struct.pack(">H", 6)), (0x0201, 4, 1, b"\0" * 4), (0x0202, 4, 1, b"\0" * 4)], ifd1_off, 0))
    thumb_off = ifd1_off + ifd1_len
    e0 = [(t, ty, c, struct.pack(">I", gps_off) if t == 0x8825 else raw) for t, ty, c, raw in e0]
    ifd1 = ifd([(0x0103, 3, 1, struct.pack(">H", 6)), (0x0201, 4, 1, struct.pack(">I", thumb_off)),
                (0x0202, 4, 1, struct.pack(">I", len(thumb)))], ifd1_off, 0)
    out = b"MM\0*" + struct.pack(">I", 8) + ifd(e0, 8, ifd1_off) + gps_blob + ifd1 + thumb
    assert len(out) == thumb_off + len(thumb)
    return out


def with_exif(jpg, t):
    exif = b"Exif\0\0" + t
    return jpg[:2] + b"\xff\xe1" + struct.pack(">H", len(exif) + 2) + exif + jpg[2:]


def jpeg_bytes(im, q, **kw):
    b = io.BytesIO()
    im.save(b, "JPEG", quality=q, **kw)
    return b.getvalue()


def png_bytes(im):
    b = io.BytesIO()
    im.save(b, "PNG")
    return b.getvalue()


def build():
    out = {}
    card, back, addr = resident_card()
    ph = photo(card)
    thumb = jpeg_bytes(ph.resize((320, 225), Image.BICUBIC), 90)
    ifd0 = lambda orient: [(0x010F, 2, 10, b"Synthetic\0"), (0x0110, 2, 12, b"Card Camera\0"), (0x0112, 3, 1, struct.pack(">H", orient))]
    out["card-photo.jpg"] = with_exif(jpeg_bytes(ph, 90), tiff(ifd0(1), True, thumb))
    # orientation 6: the viewer turns the stored picture 90 degrees clockwise to show it
    stored = ph.transpose(Image.Transpose.ROTATE_90)
    thumb6 = jpeg_bytes(stored.resize((225, 320), Image.BICUBIC), 90)
    out["card-photo-rot6.jpg"] = with_exif(jpeg_bytes(stored, 90), tiff(ifd0(6), True, thumb6))
    rows = ["# name\tx\ty\tw\th\tnote", "quad\t" + "\t".join("%d,%d" % p for p in QUAD) + "\tcard corners in card-photo.jpg (TL TR BR BL)"]
    rows.append("back\t%d\t%d\t%d\t%d\tthe hidden digits, card pixels (856x540)" % (back[0], back[1], back[2] - back[0], back[3] - back[1]))
    rows.append("address\t%d\t%d\t%d\t%d\tthe address lines, card pixels" % (addr[0], addr[1], addr[2] - addr[0], addr[3] - addr[1]))
    # P32 traps
    im = I.card(FRONT, BACK, 999)
    bx = I.box(FRONT)
    x0, y0, x1, y1 = bx
    box = "%d\t%d\t%d\t%d" % (x0, y0, x1 - x0, y1 - y0)
    for name, kind, p, alarm in (("trap-semi-90.jpg", "alpha", .90, "semi-transparent"), ("trap-mosaic-12.jpg", "mosaic", 12, "mosaic"),
                                 ("trap-blur-3.jpg", "blur", 3, "blurred")):
        out[name] = jpeg_bytes(I.apply(im, bx, kind, p), 85)
        rows.append("%s\t%s\t%s" % (name, box, alarm))
    masked = I.apply(im, bx, "opaque", 0)
    old = jpeg_bytes(im.resize((320, 202), Image.BICUBIC), 90)
    out["trap-old-thumb.jpg"] = with_exif(jpeg_bytes(masked, 92), tiff(ifd0(1)[:2], False, old))
    rows.append("trap-old-thumb.jpg\t%s\tthumbnail-leak" % box)
    half = lambda a: a.resize((W // 2, H // 2), Image.BICUBIC)
    orig = png_bytes(half(im))
    new = png_bytes(half(masked).crop((0, 0, W // 2, 150)))
    assert len(new) < len(orig)
    out["trap-png-trailer.png"] = new + orig[len(new):]
    rows.append("trap-png-trailer.png\t%d\t%d\t%d\t%d\ttrailer" % (x0 // 2, y0 // 2, (x1 - x0) // 2, (y1 - y0) // 2))
    out["ok-opaque.jpg"] = jpeg_bytes(masked, 85)
    rows.append("ok-opaque.jpg\t%s\tnone" % box)
    out["photos.tsv"] = ("\n".join(rows) + "\n").encode()
    return out


def main():
    if len(sys.argv) < 2:
        sys.exit(__doc__ if __doc__ else "usage: mk_photos.py <outdir> [--check]")
    d = sys.argv[1]
    check = "--check" in sys.argv
    files = build()
    bad = 0
    for name, data in sorted(files.items()):
        p = os.path.join(d, name)
        if check:
            if not os.path.exists(p) or open(p, "rb").read() != data:
                print("differs:", name)
                bad += 1
        else:
            os.makedirs(d, exist_ok=True)
            open(p, "wb").write(data)
    print("mk_photos: %d files %s" % (len(files), "checked, %d differ" % bad if check else "written"))
    sys.exit(1 if bad else 0)


if __name__ == "__main__":
    main()
