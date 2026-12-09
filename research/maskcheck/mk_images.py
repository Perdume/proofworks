# maskcheck image fixtures, made with the P32 generator (research/nondev/probes10/p32_imgmask.py).
#
#   python3 -I research/maskcheck/mk_images.py <outdir>            write the fixtures
#   python3 -I research/maskcheck/mk_images.py <outdir> --check    rebuild and compare bytes
#
# Box fragments: the P32 card (seed 999, front 900101, back 1234567) masked one way, saved as JPEG, read
# back, and cut to the box plus a 12 px margin, in grey (luma .299/.587/.114 rounded). images.tsv lists
# each file with its box inside the fragment and the verdict a correct checker gives:
#   opaque black at JPEG quality 50/60/75/85/95 -> opaque; semi 80/90/95/98 %, mosaic 8/12/16 px,
#   blur 3/6 px, and the unmasked card -> not opaque (the kind is the method).
# Thumbnail pair: the masked card at half size (428x270) and two 160x101 EXIF-size thumbnails, one made
# before masking (what ImageMagick -draw and Pillow save(exif=info['exif']) keep) and one made after.
import os, sys, io
import numpy as np
from PIL import Image
HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(HERE, "..", "nondev", "probes10"))
import p32_imgmask as I

M = 12  # margin around the box


def gray(im):
    a = np.asarray(im.convert("RGB"), dtype=float) @ [.299, .587, .114]
    return np.clip(np.round(a), 0, 255).astype(np.uint8)


def pgm(a):
    h, w = a.shape
    return b"P5\n%d %d\n255\n" % (w, h) + a.tobytes()


def build():
    out = {}
    rows = []
    im = I.card("900101", "1234567", 999)
    bx = I.box("900101")
    x0, y0, x1, y1 = bx
    cut = (x0 - M, y0 - M, x1 + M, y1 + M)
    cases = [("opaque-q%d" % q, "opaque", 0, q, "opaque") for q in (50, 60, 75, 85, 95)]
    cases += [("semi-%d" % int(p * 100), "alpha", p, 85, "semi") for p in (.80, .90, .95, .98)]
    cases += [("mosaic-%d" % n, "mosaic", n, 85, "mosaic") for n in (8, 12, 16)]
    cases += [("blur-%d" % r, "blur", r, 85, "blur") for r in (3, 6)]
    cases += [("none", "none", 0, 85, "none")]
    for name, kind, p, q, want in cases:
        src = im if kind == "none" else I.apply(im, bx, kind, p)
        a = gray(I.jpeg(src, q))[cut[1]:cut[3], cut[0]:cut[2]]
        out[name + ".pgm"] = pgm(a)
        rows.append("%s.pgm\t%d\t%d\t%d\t%d\t%s\t%d" % (name, M, M, x1 - x0, y1 - y0, want, p if kind == "mosaic" else 0))
    out["images.tsv"] = ("# file\tx\ty\tw\th\twant\tblock\n" + "\n".join(rows) + "\n").encode()
    # thumbnails
    masked = I.apply(im, bx, "opaque", 0)
    main = I.jpeg(masked, 92).resize((428, 270), Image.BICUBIC)
    old = I.jpeg(im.resize((160, 101), Image.BICUBIC), 90)
    new = I.jpeg(masked.resize((160, 101), Image.BICUBIC), 90)
    out["thumb-main.pgm"] = pgm(gray(main))
    out["thumb-old.pgm"] = pgm(gray(old))
    out["thumb-new.pgm"] = pgm(gray(new))
    out["thumb.tsv"] = ("# main box (x y w h, in thumb-main.pgm pixels)\n%d\t%d\t%d\t%d\n" % (x0 // 2, y0 // 2, (x1 - x0 + 1) // 2, (y1 - y0 + 1) // 2)).encode()
    return out


def main():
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
    print("mk_images: %d files %s" % (len(files), "checked, %d differ" % bad if check else "written"))
    sys.exit(1 if bad else 0)


main()
