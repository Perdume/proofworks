#!/usr/bin/env python3
"""Make the original photos the photofit browser test (apps/photofit/tests/e2e.js)
feeds the page. They are generated, not committed: a 12-megapixel phone photo is
several megabytes.

    python3 -I research/photofit/make_originals.py OUTDIR

Writes, with a fixed seed (Pillow and numpy):
  phone_o6.jpg  4032x3024 stored, EXIF orientation 6 (upright 3024x4032), GPS,
                camera make/model; upright it is red on top, skin in the middle,
                blue at the bottom, so the test can tell which way up the result is
  scan.png      1200x1600 PNG with an eXIf chunk carrying GPS
  web.webp      1000x1300 WebP with EXIF GPS
  small.jpg     300x390, no metadata (the page has to enlarge it)
  wide.jpg      4000x2000 landscape, no metadata
and prints one line per file: name, bytes, stored size, orientation.
"""
import pathlib
import sys

import numpy as np
from PIL import Image


def portrait(w, h, seed):
    """Red band on top, a skin-coloured oval, blue band at the bottom, camera noise."""
    rng = np.random.default_rng(seed)
    y, x = np.mgrid[0:h, 0:w]
    img = np.zeros((h, w, 3), np.float32)
    img[:] = (210, 214, 220)
    img[y < h * 0.18] = (205, 40, 45)
    face = ((x - w / 2) / (w * 0.32)) ** 2 + ((y - h * 0.47) / (h * 0.3)) ** 2 < 1
    img[face] = (228, 185, 152)
    img[y > h * 0.82] = (40, 62, 205)
    img += rng.normal(0, 14, img.shape)
    return Image.fromarray(np.clip(img, 0, 255).astype(np.uint8), "RGB")


def gps_exif(lat, lon, orientation=None):
    ex = Image.Exif()
    ex[0x010F] = "Example"
    ex[0x0110] = "Test Phone 12"
    ex[0x0132] = "2026:12:01 09:30:00"
    if orientation:
        ex[0x0112] = orientation
    g = ex.get_ifd(0x8825)

    def dms(v):
        v = abs(v)
        d = int(v)
        m = int((v - d) * 60)
        s = round(((v - d) * 60 - m) * 60, 2)
        return (float(d), float(m), float(s))

    g[1] = "N" if lat >= 0 else "S"
    g[2] = dms(lat)
    g[3] = "E" if lon >= 0 else "W"
    g[4] = dms(lon)
    return ex


def main(out):
    out.mkdir(parents=True, exist_ok=True)
    up = portrait(3024, 4032, 1)
    # orientation 6 = "rotate 90 degrees clockwise to view": store it turned the other way
    up.rotate(90, expand=True).save(out / "phone_o6.jpg", "JPEG", quality=92, exif=gps_exif(37.5665, 126.978, 6).tobytes())
    portrait(1200, 1600, 2).save(out / "scan.png", "PNG", exif=gps_exif(35.1796, 129.0756).tobytes())
    portrait(1000, 1300, 3).save(out / "web.webp", "WEBP", quality=90, exif=gps_exif(33.4996, 126.5312).tobytes())
    portrait(300, 390, 4).save(out / "small.jpg", "JPEG", quality=90)
    portrait(4000, 2000, 5).save(out / "wide.jpg", "JPEG", quality=90)
    for p in sorted(out.iterdir()):
        with Image.open(p) as im:
            o = im.getexif().get(0x0112)
            print(f"{p.name}\t{p.stat().st_size}\t{im.size[0]}x{im.size[1]}\t{o}")


if __name__ == "__main__":
    if len(sys.argv) != 2:
        sys.exit(__doc__)
    main(pathlib.Path(sys.argv[1]))
