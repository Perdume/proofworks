#!/usr/bin/env python3
"""A fresh random corpus through the jpegmeta CLI, judged by Pillow and ImageMagick.

    python3 research/jpegmeta/fresh.py <work-dir> <count> <seed> <jpegmeta-binary>

Each file gets a random format (JPEG / PNG / WebP), size, colour mode and a
random mix of metadata: EXIF in either byte order with a random orientation,
resolution, GPS position, thumbnail; XMP with or without GPS; ICC; comments;
IPTC; for JPEG also progressive scans, restart markers, and an image or a
motion-photo video after EOI that carries a location. The binary inspects
it (has_gps, orientation and position must match the construction), strips
it with a random mode and writes 300 DPI; then oracle.py decodes everything
with Pillow and ImageMagick and checks it against the original.
"""
import io
import json
import os
import random
import shutil
import struct
import subprocess
import sys

from PIL import Image, PngImagePlugin

from jmfix import SRGB, XMP_ID, app, drop_app0, gps_ifd, insert_after_soi, picture, tiff, xmp_packet

WORK, COUNT, SEED, BIN = sys.argv[1], int(sys.argv[2]), int(sys.argv[3]), sys.argv[4]
R = random.Random(SEED)
ORIG = os.path.join(WORK, "orig")
DUMP = os.path.join(WORK, "dump")
shutil.rmtree(WORK, ignore_errors=True)
os.makedirs(ORIG)
os.makedirs(DUMP)
fails = []


def rand_pos():
    return round(R.uniform(-89, 89), 6), round(R.uniform(-179, 179), 6)


def rand_datetime():
    """Mostly real times, sometimes the broken values cameras write."""
    r = R.random()
    if r < 0.1:
        return "0000:00:00 00:00:00"
    if r < 0.15:
        return "    :  :     :  :  "
    if r < 0.2:
        return "2026:02:30 12:00:00"
    if r < 0.25:
        return "2026-03-02 14:30:15"
    y = R.choice([1999, 2000, 2024, 2026, 2100])
    return "%04d:%02d:%02d %02d:%02d:%02d" % (y, R.randint(1, 12), R.randint(1, 28), R.randint(0, 23), R.randint(0, 59), R.randint(0, 59))


def make(i):
    fmt = R.choices(["jpeg", "png", "webp", "avif"], [6, 3, 2, 1])[0]
    w, h = R.randint(8, 96), R.randint(8, 96)
    mode = R.choice(["RGB", "RGB", "L", "CMYK"] if fmt == "jpeg" else ["RGB", "RGBA", "L", "P"] if fmt == "png" else ["RGB", "RGBA"])
    im = picture(w, h, "RGB").convert(mode)
    want = {"gps": False, "orientation": None, "pos": None}
    exif = None
    if R.random() < 0.7:
        o = R.randint(1, 8) if R.random() < 0.8 else None
        ifd0 = []
        if R.random() < 0.8:
            ifd0.append((0x010F, 2, R.choice(["samsung", "Apple", "Canon", "Google", "  ", "NIKON CORPORATION  "])))
        if R.random() < 0.6:
            ifd0.append((0x0110, 2, R.choice(["SM-S928N", "iPhone 17 Pro", "Pixel 10", "", "EOS R6 "])))
        if o is not None:
            ifd0.append((0x0112, 3, o))
            want["orientation"] = o
        if R.random() < 0.5:
            r = R.choice([72, 96, 300, 350])
            ifd0 += [(0x011A, 5, [(r, 1)]), (0x011B, 5, [(r, 1)]), (0x0128, 3, R.choice([2, 3]))]
        gps = None
        if R.random() < 0.6:
            lat, lon = rand_pos()
            gps = gps_ifd(lat, lon, alt=R.choice([None, 12.5]))
            want["gps"] = True
            want["pos"] = (lat, lon)
        thumb = None
        ifd1 = None
        if fmt == "jpeg" and R.random() < 0.4:
            b = io.BytesIO()
            picture(12, 8).save(b, "JPEG", quality=60)
            thumb = b.getvalue()
            ifd1 = [(0x0103, 3, 6)]
        sub = []
        for dt, off, ss, where in ((0x9003, 0x9011, 0x9291, sub), (0x9004, 0x9012, 0x9292, sub), (0x0132, 0x9010, 0x9290, ifd0)):
            if R.random() < 0.5:
                where.append((dt, 2, rand_datetime()))
                if R.random() < 0.4:
                    sub.append((off, 2, R.choice(["+09:00", "-05:30", "+00:00", "+9:00", "Z", "+24:00"])))
                if R.random() < 0.3:
                    sub.append((ss, 2, R.choice(["5", "45", "123", "123456", "", "x1"])))
        exif = tiff(ifd0, exif=sub or [(0xA002, 4, w)], gps=gps, ifd1=ifd1, thumb=thumb, be=R.random() < 0.5)
        want["thumb"] = thumb
    xmp_gps = R.random() < 0.2
    xmp = xmp_packet(' exif:GPSLatitude="1,2N"') if xmp_gps else xmp_packet() if R.random() < 0.4 else None
    if xmp_gps:
        want["gps"] = True
    icc = SRGB if R.random() < 0.4 and mode != "CMYK" else None
    b = io.BytesIO()
    if fmt == "jpeg":
        kw = dict(quality=R.randint(40, 95), progressive=R.random() < 0.3)
        if R.random() < 0.2:
            kw["restart_marker_rows"] = 1
        if R.random() < 0.3:
            kw["dpi"] = (R.choice([72, 96, 300]),) * 2
        if R.random() < 0.3:
            kw["comment"] = b"random comment"
        if icc:
            kw["icc_profile"] = icc
        if xmp:
            kw["xmp"] = xmp
        im.save(b, "JPEG", **kw)
        d = b.getvalue()
        if exif is not None:
            if R.random() < 0.5:
                d = drop_app0(d)
            d = insert_after_soi(d, app(0xE1, b"Exif\0\0" + exif))
        if R.random() < 0.2:
            iptc = b"\x1c\x02\x5a\x00\x05Seoul"
            d = insert_after_soi(d, app(0xED, b"Photoshop 3.0\0" + b"8BIM\x04\x04\x00\x00" + struct.pack(">L", len(iptc)) + iptc + b"\0"))
        t = R.random()
        if t < 0.1:
            lat, lon = rand_pos()
            sb = io.BytesIO()
            picture(8, 8).save(sb, "JPEG")
            d += insert_after_soi(drop_app0(sb.getvalue()), app(0xE1, b"Exif\0\0" + tiff([(0x0112, 3, 1)], gps=gps_ifd(lat, lon))))
            want["gps"] = True
        elif t < 0.15:
            d += struct.pack(">L", 16) + b"ftypmp42\0\0\0\0" + struct.pack(">L", 30) + b"\xa9xyz" + b"\0\x12\x15\xc7+37.5665+126.9780/"
            want["gps"] = True
        ext = "jpg"
    elif fmt == "png":
        info = PngImagePlugin.PngInfo()
        if R.random() < 0.4:
            info.add_text("Comment", "random", zip=R.random() < 0.5)
        if xmp:
            info.add_itxt("XML:com.adobe.xmp", xmp.decode())
        kw = dict(pnginfo=info)
        if exif is not None:
            kw["exif"] = exif
        if icc and mode in ("RGB", "RGBA"):
            kw["icc_profile"] = icc
        if R.random() < 0.4:
            kw["dpi"] = (R.choice([72, 300]),) * 2
        im.save(b, "PNG", **kw)
        d = b.getvalue()
        ext = "png"
    elif fmt == "avif":
        kw = dict(quality=R.randint(40, 95))
        if exif is not None:
            kw["exif"] = exif
        im.convert("RGB").save(b, "AVIF", **kw)
        d = b.getvalue()
        ext = "avif"
        # libavif turns the EXIF orientation into irot / imir; Pillow and jpegmeta read those
        want["gps"] = want["pos"] is not None  # no XMP written here
        want["orientation"] = None if want["orientation"] in (None, 1) else want["orientation"]
    else:
        kw = dict(quality=R.randint(40, 95), lossless=R.random() < 0.3)
        if exif is not None:
            kw["exif"] = exif
        if xmp:
            kw["xmp"] = xmp
        if icc:
            kw["icc_profile"] = icc
        im.save(b, "WEBP", **kw)
        d = b.getvalue()
        ext = "webp"
    name = "f%04d" % i
    with open(os.path.join(ORIG, name + "." + ext), "wb") as f:
        f.write(d)
    return name, ext, want


thumbs = 0
modes = {"default": [], "all": ["--drop-icc"], "location": ["--location-only"], "orientation": ["--exif=orientation"]}
for i in range(COUNT):
    name, ext, want = make(i)
    src = os.path.join(ORIG, name + "." + ext)
    r = subprocess.run([BIN, "inspect", "--json", src], capture_output=True, text=True)
    if r.returncode != 0:
        fails.append("%s: inspect failed: %s" % (name, r.stderr.strip()))
        continue
    j = json.loads(r.stdout)
    if j["has_gps"] != want["gps"]:
        fails.append("%s: has_gps %s, built %s" % (name, j["has_gps"], want["gps"]))
    if j["orientation"] != want["orientation"] and ext != "avif":
        fails.append("%s: orientation %s, built %s" % (name, j["orientation"], want["orientation"]))
    if want["pos"]:
        g = j["gps"]
        if not g or abs(g["lat"] - want["pos"][0]) > 1e-5 or abs(g["lon"] - want["pos"][1]) > 1e-5:
            fails.append("%s: position %s, built %s" % (name, g, want["pos"]))
    # the EXIF thumbnail comes back as the very bytes built into the file (JPEG only here)
    r = subprocess.run([BIN, "thumbnail", src, "-"], capture_output=True)
    if want.get("thumb") is not None and ext == "jpg":
        if r.returncode != 0 or r.stdout != want["thumb"]:
            fails.append("%s: thumbnail exit %d, %d bytes, built %d" % (name, r.returncode, len(r.stdout), len(want["thumb"])))
        else:
            thumbs += 1
    elif r.returncode != 1:
        fails.append("%s: thumbnail exit %d where none was built" % (name, r.returncode))
    if ext == "avif":
        continue  # recognised and read, not edited
    m = R.choice(list(modes))
    r = subprocess.run([BIN, "strip"] + modes[m] + [src, os.path.join(DUMP, "%s.%s.%s" % (name, m, ext))], capture_output=True, text=True)
    if r.returncode != 0:
        fails.append("%s: strip %s failed: %s" % (name, m, r.stderr.strip()))
    if ext != "webp":
        r = subprocess.run([BIN, "dpi", "300", src, os.path.join(DUMP, "%s.dpi300.%s" % (name, ext))], capture_output=True, text=True)
        if r.returncode != 0:
            fails.append("%s: dpi failed: %s" % (name, r.stderr.strip()))

print("fresh: %d random files (seed %d) built, inspected and stripped by the CLI; %d EXIF thumbnails read back byte for byte" % (COUNT, SEED, thumbs))
for f in fails:
    print("FAIL", f)
o = subprocess.run([sys.executable, os.path.join(os.path.dirname(os.path.abspath(__file__)), "oracle.py"), ORIG, DUMP, BIN])
sys.exit(1 if fails or o.returncode else 0)
