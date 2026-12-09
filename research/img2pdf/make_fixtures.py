#!/usr/bin/env python3
"""Build the img2pdf fixtures (apps/img2pdf/tests/fixtures).

    python3 -I research/img2pdf/make_fixtures.py

Writes, with Pillow:

  orient-1.jpg .. orient-8.jpg  a 60x40 picture with four coloured quarters
      (top-left red, top-right green, bottom-left blue, bottom-right yellow),
      stored turned so that its EXIF orientation N shows it upright; every
      orientation gives a different corner pattern, so a page shown the wrong
      way is caught
  scan300.jpg   100x141 grey "scan" saved at 300 dpi (JFIF): original size
  rgb.png, gray.png, gray16.png   PNG the engine takes as it is
  shot-rgba.png  an opaque RGBA screenshot-like PNG (transparency channel:
      refused, the app draws it on white and writes an RGB PNG)
  interlaced.png gray.png with the interlace flag set (refused)

and copies phone-like fixtures from crates/jpegmeta/tests/data/fixtures
(Samsung and iPhone EXIF with GPS, GPS only in XMP, a motion photo with a
location after the picture, CMYK with Adobe APP14, progressive, palette with
tRNS, PNG with eXIf GPS, WebP, a HEIC header).
"""
import io
import os
import shutil
import struct
import zlib

from PIL import Image, ImageOps

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
OUT = os.path.join(ROOT, "apps", "img2pdf", "tests", "fixtures")
JM = os.path.join(ROOT, "crates", "jpegmeta", "tests", "data", "fixtures")
COPY = [
    "phone-samsung.jpg", "phone-iphone.jpg", "restart-xmpgps.jpg", "motion-photo.jpg",
    "cmyk-adobe-iptc.jpg", "progressive.jpg", "plain-grey.jpg", "meta.png",
    "palette-trns.png", "lossy.webp", "header-only.heic",
]
QUARTERS = [(220, 30, 30), (30, 170, 60), (40, 60, 210), (240, 210, 40)]  # TL TR BL BR

# what exif_transpose does for each orientation, and the inverse we store
SHOW = {2: Image.FLIP_LEFT_RIGHT, 3: Image.ROTATE_180, 4: Image.FLIP_TOP_BOTTOM, 5: Image.TRANSPOSE,
        6: Image.ROTATE_270, 7: Image.TRANSVERSE, 8: Image.ROTATE_90}
STORE = {**SHOW, 6: Image.ROTATE_90, 8: Image.ROTATE_270}


def upright(w=60, h=40):
    im = Image.new("RGB", (w, h))
    px = im.load()
    for y in range(h):
        for x in range(w):
            px[x, y] = QUARTERS[(2 if y >= h // 2 else 0) + (1 if x >= w // 2 else 0)]
    return im


def save(name, data):
    with open(os.path.join(OUT, name), "wb") as f:
        f.write(data)


def png_chunk(ty, body):
    return struct.pack(">I", len(body)) + ty + body + struct.pack(">I", zlib.crc32(ty + body))


def main():
    os.makedirs(OUT, exist_ok=True)
    up = upright()
    for o in range(1, 9):
        stored = up if o == 1 else up.transpose(STORE[o])
        exif = Image.Exif()
        exif[0x0112] = o
        b = io.BytesIO()
        stored.save(b, "JPEG", quality=95, subsampling=0, exif=exif.tobytes())
        shown = ImageOps.exif_transpose(Image.open(io.BytesIO(b.getvalue())))
        assert shown.size == up.size, (o, shown.size)
        save(f"orient-{o}.jpg", b.getvalue())

    scan = Image.new("L", (100, 141), 245)
    for y in range(20, 121, 12):
        for x in range(12, 88):
            scan.putpixel((x, y), 40)
    b = io.BytesIO()
    scan.save(b, "JPEG", quality=85, dpi=(300, 300))
    save("scan300.jpg", b.getvalue())

    b = io.BytesIO()
    upright(48, 32).save(b, "PNG")
    save("rgb.png", b.getvalue())
    g = Image.linear_gradient("L").resize((40, 30))
    b = io.BytesIO()
    g.save(b, "PNG")
    save("gray.png", b.getvalue())
    gray = b.getvalue()
    g16 = Image.new("I;16", (20, 12))
    for y in range(12):
        for x in range(20):
            g16.putpixel((x, y), (x * 3000 + y * 500) % 65536)
    b = io.BytesIO()
    g16.save(b, "PNG")
    save("gray16.png", b.getvalue())
    shot = upright(36, 64).convert("RGBA")
    b = io.BytesIO()
    shot.save(b, "PNG")
    save("shot-rgba.png", b.getvalue())
    # interlace flag on: IHDR byte 12 (offset 8 + 8 + 12 = 28), CRC recomputed
    ihdr = bytearray(gray[16:29])
    ihdr[12] = 1
    save("interlaced.png", gray[:8] + png_chunk(b"IHDR", bytes(ihdr)) + gray[33:])

    for n in COPY:
        shutil.copyfile(os.path.join(JM, n), os.path.join(OUT, n))
    print(f"{len(os.listdir(OUT))} fixtures in {os.path.relpath(OUT, ROOT)}")


if __name__ == "__main__":
    main()
