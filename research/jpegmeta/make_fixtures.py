#!/usr/bin/env python3
"""Build the jpegmeta fixtures and record what Pillow reads from each.

    python3 research/jpegmeta/make_fixtures.py <out-dir>

Writes <out-dir>/<name> for every fixture and <out-dir>/facts.tsv:

    name  format  width  height  orientation  dpi_x  dpi_y  exif_gps  expect_gps  lat  lon
          taken  taken_tag  subsec_ms  make  model  notes

format, width, height, orientation, dpi and exif_gps (a GPS IFD with a tag
besides GPSVersionID) are what Pillow reports; lat / lon are computed from
Pillow's GPS IFD; taken (ISO 8601), taken_tag, subsec_ms, make and model are
computed from Pillow's EXIF by the rule jpegmeta documents (jmfix.taken); the
HEIC rows, which Pillow cannot open, are the truth by construction; expect_gps is the truth by construction (it is also true
for location hidden in XMP, a secondary image after EOI, or a motion-photo
video, which Pillow's getexif() does not look at). `-` means absent.

The shapes imitate real cameras and phones: Samsung-style EXIF without JFIF
(little-endian, maker note, GPS, IFD1 thumbnail), iPhone-style big-endian
EXIF with XMP, ICC and an MPF index to a secondary image after EOI that
carries its own GPS, a Google motion photo (video with a QuickTime location
atom after EOI), progressive scans with a comment between them, restart
markers with fill bytes, a 70 KB ICC profile split over two APP2 segments,
CMYK with APP14 Adobe, IPTC in APP13, JFIF in dots per cm; PNG with eXIf,
XMP, text, tIME, iCCP, palette + tRNS, APNG, an ImageMagick raw-profile EXIF;
WebP lossy / lossless / animated with EXIF, XMP and ICCP; AVIF from Pillow
and a HEIC ftyp header.
"""
import io
import os
import struct
import sys

from PIL import Image, PngImagePlugin

from jmfix import COLUMNS, SRGB, XMP_ID, app, dms, drop_app0, gps_ifd, insert_after_soi, jpeg_bytes, picture, pillow_facts, segments, tiff, xmp_packet

OUT = sys.argv[1] if len(sys.argv) > 1 else "fixtures"
os.makedirs(OUT, exist_ok=True)
FACTS = []


def record(name, data, expect_gps, notes="", truth=None):
    """truth: the facts by construction, for files Pillow cannot open (HEIC)."""
    with open(os.path.join(OUT, name), "wb") as f:
        f.write(data)
    FACTS.append((name, expect_gps, notes, truth))


# ---------------------------------------------------------------- JPEG fixtures

# 1. Samsung-style: no JFIF, little-endian EXIF, maker note, GPS with altitude, IFD1 thumbnail
thumb = jpeg_bytes(picture(16, 12), quality=70)
exif = tiff(
    [
        (0x010F, 2, "samsung"),
        (0x0110, 2, "SM-S928N"),
        (0x0112, 3, 6),
        (0x011A, 5, [(72, 1)]),
        (0x011B, 5, [(72, 1)]),
        (0x0128, 3, 2),
        (0x0132, 2, "2026:12:09 09:41:05"),
    ],
    exif=[(0x9003, 2, "2026:12:09 09:41:05"), (0x927C, 7, list(range(40))), (0xA002, 4, 64), (0xA003, 4, 48)],
    gps=gps_ifd(37.566535, 126.977969, alt=38.2),
    ifd1=[(0x0103, 3, 6), (0x011A, 5, [(72, 1)]), (0x011B, 5, [(72, 1)]), (0x0128, 3, 2)],
    thumb=thumb,
)
j = drop_app0(jpeg_bytes(picture(64, 48), quality=90))
record("phone-samsung.jpg", insert_after_soi(j, app(0xE1, b"Exif\0\0" + exif)), True, "II EXIF, GPS, maker note, thumbnail, no JFIF")

# 2. iPhone-style: big-endian EXIF (orientation 6, GPS south/east), XMP, ICC, MPF -> secondary image after EOI with its own GPS
exif_mm = tiff(
    [(0x010F, 2, "Apple"), (0x0110, 2, "iPhone 17 Pro"), (0x0112, 3, 6), (0x011A, 5, [(72, 1)]), (0x011B, 5, [(72, 1)]), (0x0128, 3, 2)],
    exif=[(0x9003, 2, "2026:12:09 09:41:05"), (0x9011, 2, "+11:00"), (0x9291, 2, "123")],
    gps=gps_ifd(-33.856784, 151.215297),
    be=True,
)
sec_exif = tiff([(0x0112, 3, 1)], gps=gps_ifd(-33.856784, 151.215297), be=True)
secondary = insert_after_soi(drop_app0(jpeg_bytes(picture(16, 16, "L"), quality=60)), app(0xE1, b"Exif\0\0" + sec_exif))


def mpf(primary_len, sec_off, sec_len):
    entries = struct.pack(">LLLHH", 0x20030000, primary_len, 0, 0, 0) + struct.pack(">LLLHH", 0x00000000, sec_len, sec_off, 0, 0)
    t = tiff([(0xB000, 7, list(b"0100")), (0xB001, 4, 2), (0xB002, 7, list(entries))], be=True)
    return b"MPF\0" + t


main = drop_app0(jpeg_bytes(picture(64, 48), quality=88, icc_profile=SRGB, xmp=xmp_packet()))
placeholder = app(0xE2, mpf(0, 0, 0))
prim = insert_after_soi(main, app(0xE1, b"Exif\0\0" + exif_mm))
# MPF goes after the ICC APP2 and the XMP APP1 (as iPhones do); find the last APPn before DQT
last_app = max(b for a, b, m in segments(prim) if 0xE0 <= m <= 0xEF)
prim = prim[:last_app] + placeholder + prim[last_app:]
mpf_tiff_abs = last_app + 4 + 4
sec_off = len(prim) - mpf_tiff_abs
prim = prim[:last_app] + app(0xE2, mpf(len(prim), sec_off, len(secondary))) + prim[last_app + len(placeholder) :]
record("phone-iphone.jpg", prim + secondary, True, "MM EXIF, XMP, ICC, MPF index, secondary image with GPS after EOI")

# 3. Progressive with JFIF 96 dpi, EXIF (no GPS), XMP, a comment, and a second comment between scans
j = jpeg_bytes(picture(80, 60), quality=85, progressive=True, dpi=(96, 96), comment=b"holiday", xmp=xmp_packet(), exif=b"Exif\0\0" + tiff([(0x0112, 3, 1), (0x0131, 2, "Editor 1.0")], exif=[(0x9003, 2, "0000:00:00 00:00:00"), (0x9004, 2, "2025:01:02 03:04:05"), (0x9012, 2, "-05:00"), (0x9292, 2, "7")]))
first_sos = segments(j)[-1][0]
second = j.index(b"\xFF\xDA", first_sos + 2)
j = j[:second] + app(0xFE, b"between scans") + j[second:]
record("progressive.jpg", j, False, "progressive, COM between scans, JFIF dpi")

# 4. Restart markers, fill bytes before DHT, EXIF dpi only (no JFIF), XMP with GPS (editor-style location)
j = drop_app0(jpeg_bytes(picture(64, 64), quality=80, restart_marker_rows=1))
dht = [a for a, b, m in segments(j) if m == 0xC4][0]
j = j[:dht] + b"\xFF\xFF\xFF" + j[dht:]
exif = tiff([(0x011A, 5, [(300, 1)]), (0x011B, 5, [(300, 1)]), (0x0128, 3, 2)], exif=[(0xA002, 4, 64)])
xmp = xmp_packet(' exif:GPSLatitude="37,33.99N" exif:GPSLongitude="126,58.68E"')
record("restart-xmpgps.jpg", insert_after_soi(j, app(0xE1, b"Exif\0\0" + exif), app(0xE1, XMP_ID + xmp)), True, "RST markers, fill bytes, EXIF 300 dpi, GPS only in XMP")

# 5. A 70 KB ICC profile (sRGB padded) split over two APP2 segments; JFIF in dots per cm
big_icc = SRGB + bytes(70000 - len(SRGB))
j = jpeg_bytes(picture(48, 32), quality=75, icc_profile=big_icc, dpi=(300, 300))
a = segments(j)[0][0]
assert j[a + 4 : a + 9] == b"JFIF\0"
j = j[: a + 11] + bytes([2]) + struct.pack(">HH", 118, 118) + j[a + 16 :]
record("icc-split.jpg", j, False, "ICC over two APP2, JFIF 118 dots/cm")

# 6. CMYK with APP14 Adobe, EXIF orientation 3, IPTC in APP13
iptc = b"\x1c\x02\x00\x00\x02\x00\x04" + b"\x1c\x02\x5a\x00\x05Seoul" + b"\x1c\x02\x78\x00\x0bfixture cap"
irb = b"8BIM\x04\x04\x00\x00" + struct.pack(">L", len(iptc)) + iptc + (b"\0" if len(iptc) & 1 else b"")
j = jpeg_bytes(picture(40, 40, "CMYK"), quality=90, exif=b"Exif\0\0" + tiff([(0x0112, 3, 3)]))
record("cmyk-adobe-iptc.jpg", insert_after_soi(j, app(0xED, b"Photoshop 3.0\0" + irb)), False, "CMYK, APP14 Adobe, IPTC")

# 7. Google motion photo: XMP MotionPhoto, MP4 after EOI with a QuickTime location atom
xyz = b"+37.5665+126.9780/"
udta = struct.pack(">L", 8 + 4 + len(xyz) + 8) + b"udta" + struct.pack(">L", 8 + 4 + len(xyz)) + b"\xa9xyz" + struct.pack(">HH", len(xyz), 0x15C7) + xyz
moov = struct.pack(">L", 8 + len(udta)) + b"moov" + udta
mp4 = struct.pack(">L", 20) + b"ftypmp42" + b"\0\0\0\0" + b"isom" + moov
j = jpeg_bytes(picture(64, 48), quality=85, xmp=xmp_packet(' xmlns:GCamera="http://ns.google.com/photos/1.0/camera/" GCamera:MotionPhoto="1"'))
record("motion-photo.jpg", j + mp4, True, "video after EOI with a location atom")

# 8. Grey, JFIF aspect only (no dpi), nothing else
record("plain-grey.jpg", jpeg_bytes(picture(33, 17, "L"), quality=95), False, "grey, odd size, no metadata")

# ---------------------------------------------------------------- PNG fixtures

# 9. eXIf (orientation 8, GPS), XMP iTXt with GPS, tEXt, zTXt, tIME, iCCP, pHYs 72 dpi
info = PngImagePlugin.PngInfo()
info.add_text("Comment", "holiday")
info.add_text("Description", "long text " * 20, zip=True)
info.add_itxt("XML:com.adobe.xmp", xmp_packet(' exif:GPSLatitude="37,33.99N"').decode())
info.add(b"tIME", struct.pack(">HBBBBB", 2026, 12, 9, 9, 41, 5))
b = io.BytesIO()
picture(30, 20).save(b, "PNG", pnginfo=info, dpi=(72, 72), icc_profile=SRGB, exif=tiff([(0x0112, 3, 8), (0x0132, 2, "2024:02:29 23:59:59"), (0x010F, 2, "  ")], gps=gps_ifd(35.6812, 139.7671)))
record("meta.png", b.getvalue(), True, "eXIf GPS, XMP, text, zTXt, tIME, iCCP, pHYs")

# 10. palette + tRNS, a private ancillary chunk, pHYs 300 dpi
im = picture(24, 24).convert("P", palette=Image.ADAPTIVE, colors=16)
info = PngImagePlugin.PngInfo()
info.add(b"prVt", b"private data")
b = io.BytesIO()
im.save(b, "PNG", transparency=3, pnginfo=info, dpi=(300, 300))
record("palette-trns.png", b.getvalue(), False, "palette, tRNS, private chunk")

# 11. APNG, two frames, eXIf orientation 6
b = io.BytesIO()
frames = [picture(20, 20), picture(20, 20).transpose(Image.FLIP_LEFT_RIGHT)]
frames[0].save(b, "PNG", save_all=True, append_images=frames[1:], duration=100, exif=tiff([(0x0112, 3, 6)]))
record("anim.png", b.getvalue(), False, "APNG, eXIf")

# 12. ImageMagick-style uncompressed raw-profile EXIF with GPS in tEXt
raw = b"Exif\0\0" + tiff([(0x0112, 3, 1)], gps=gps_ifd(51.5007, -0.1246))
hexs = raw.hex()
text = "\nexif\n" + "%8d" % len(raw) + "\n" + "\n".join(hexs[i : i + 72] for i in range(0, len(hexs), 72)) + "\n"
info = PngImagePlugin.PngInfo()
info.add_text("Raw profile type exif", text)
b = io.BytesIO()
picture(16, 16).save(b, "PNG", pnginfo=info)
record("rawprofile.png", b.getvalue(), True, "tEXt raw profile EXIF with GPS")

# ---------------------------------------------------------------- WebP fixtures

b = io.BytesIO()
picture(48, 32).save(b, "WEBP", quality=80, icc_profile=SRGB, xmp=xmp_packet(), exif=tiff([(0x0112, 3, 6)], gps=gps_ifd(48.8584, 2.2945)))
record("lossy.webp", b.getvalue(), True, "VP8X, ICCP, EXIF GPS, XMP")
b = io.BytesIO()
picture(30, 18).save(b, "WEBP", lossless=True, exif=tiff([(0x0112, 3, 6), (0x010F, 2, "camera")]))
record("lossless.webp", b.getvalue(), False, "VP8L, EXIF")
b = io.BytesIO()
frames[0].save(b, "WEBP", save_all=True, append_images=frames[1:], duration=100, exif=tiff([(0x0112, 3, 1), (0x0132, 2, "2026:13:01 00:00:00"), (0x0110, 2, "Pixel 10 ")], gps=gps_ifd(40.6892, -74.0445)))
record("anim.webp", b.getvalue(), True, "animated, EXIF GPS")
b = io.BytesIO()
picture(17, 9).save(b, "WEBP", quality=70)
record("simple.webp", b.getvalue(), False, "VP8 only")

# ---------------------------------------------------------------- HEIC / AVIF (recognised only)

b = io.BytesIO()
avif_exif = tiff(
    [(0x010F, 2, "Apple"), (0x0110, 2, "iPhone 17 Pro"), (0x0112, 3, 6)],
    exif=[(0x9003, 2, "2026:03:02 14:30:15"), (0x9011, 2, "+09:00"), (0x9291, 2, "45")],
    gps=gps_ifd(37.5665, 126.978),
    be=True,
)
picture(16, 16).save(b, "AVIF", quality=60, exif=avif_exif)
record("tiny.avif", b.getvalue(), True, "AVIF from Pillow, EXIF item, orientation as irot")


def box(t, body):
    return struct.pack(">L", 8 + len(body)) + t + body


def full(t, v, body):
    return box(t, bytes([v, 0, 0, 0]) + body)


def heif(exif_tiff, irot=None, idat=False, iinf_v=0, infe_v=2):
    """A HEIC container shaped like a phone's: ftyp, meta (hdlr, pitm, iloc, iinf, iprp), mdat.
    Item 1 is the (fake) coded image, item 2 the Exif item (4-byte offset, Exif\\0\\0, TIFF)."""
    ftyp = box(b"ftyp", b"heic" + b"\0\0\0\0" + b"mif1heic")
    hvc = b"\x00\x00\x00\x10fake hevc data!!"
    exif_data = struct.pack(">L", 6) + b"Exif\0\0" + exif_tiff

    def infe(i, typ):
        head = struct.pack(">HH", i, 0) if infe_v == 2 else struct.pack(">LH", i, 0)
        return full(b"infe", infe_v, head + typ + b"\0")

    iinf = full(b"iinf", iinf_v, (struct.pack(">H", 2) if iinf_v == 0 else struct.pack(">L", 2)) + infe(1, b"hvc1") + infe(2, b"Exif"))
    props = full(b"ispe", 0, struct.pack(">LL", 4032, 3024)) + (box(b"irot", bytes([irot])) if irot is not None else b"")
    assoc = bytes([1] + ([0x82] if irot is not None else []))
    iprp = box(b"iprp", box(b"ipco", props) + full(b"ipma", 0, struct.pack(">LHB", 1, 1, len(assoc)) + assoc))

    def meta(off_hvc, off_exif):
        items = struct.pack(">HHHH", 1, 0, 0, 1) + struct.pack(">LL", off_hvc, len(hvc))
        items += struct.pack(">HHHH", 2, 1 if idat else 0, 0, 1) + struct.pack(">LL", off_exif, len(exif_data))
        iloc = full(b"iloc", 1, bytes([0x44, 0x00]) + struct.pack(">H", 2) + items)
        body = full(b"hdlr", 0, b"\0\0\0\0pict" + bytes(13)) + full(b"pitm", 0, struct.pack(">H", 1)) + iloc + iinf + iprp
        if idat:
            body += box(b"idat", exif_data)
        return full(b"meta", 0, body)

    m = meta(0, 0)
    off_hvc = len(ftyp) + len(m) + 8
    m = meta(off_hvc, 0 if idat else off_hvc + len(hvc))
    return ftyp + m + box(b"mdat", hvc + (b"" if idat else exif_data))


def latlon(lat, lon):
    f = lambda v: sum(n / d / k for (n, d), k in zip(v, (1, 60, 3600)))
    return "%.9f" % (f(dms(lat)) * (1 if lat >= 0 else -1)), "%.9f" % (f(dms(lon)) * (1 if lon >= 0 else -1))


HEIC = dict(format="heic", width=0, height=0, orientation="-", dpi_x="-", dpi_y="-", exif_gps=0, lat="-", lon="-", taken="-", taken_tag="-", subsec_ms="-", make="-", model="-")
la, lo = latlon(35.1796, 129.0756)
iphone_exif = tiff(
    [(0x010F, 2, "Apple"), (0x0110, 2, "iPhone 17 Pro"), (0x0112, 3, 6)],
    exif=[(0x9003, 2, "2026:03:02 14:30:15"), (0x9011, 2, "+09:00"), (0x9291, 2, "045")],
    gps=gps_ifd(35.1796, 129.0756),
    be=True,
)
record(
    "iphone.heic",
    heif(iphone_exif, irot=3),
    True,
    "HEIC: iinf v0 / infe v2, iloc file offsets, irot 3, MM EXIF item",
    dict(HEIC, orientation=6, exif_gps=1, lat=la, lon=lo, taken="2026-03-02T14:30:15+09:00", taken_tag="DateTimeOriginal", subsec_ms=45, make="Apple", model="iPhone 17 Pro"),
)
record(
    "samsung-idat.heic",
    heif(tiff([(0x010F, 2, "samsung"), (0x0112, 3, 6), (0x0132, 2, "2025:12:31 23:59:59")], exif=[(0x9010, 2, "+09:00")]), idat=True, iinf_v=1, infe_v=3),
    False,
    "HEIC: iinf v1 / infe v3, Exif in idat, no irot (EXIF orientation 6 is ignored)",
    dict(HEIC, orientation=1, taken="2025-12-31T23:59:59+09:00", taken_tag="DateTime", make="samsung"),
)
heic = struct.pack(">L", 24) + b"ftypheic" + b"\0\0\0\0" + b"mif1heic" + struct.pack(">L", 8) + b"free"
record("header-only.heic", heic, False, "ftyp heic header only", HEIC)

# ---------------------------------------------------------------- facts from Pillow


with open(os.path.join(OUT, "facts.tsv"), "w") as f:
    f.write("# name\t" + "\t".join(COLUMNS) + "\tnotes\n")
    for name, expect, notes, truth in FACTS:
        row = dict(truth) if truth is not None else pillow_facts(os.path.join(OUT, name))
        row["expect_gps"] = int(expect)
        f.write("\t".join([name] + [str(row[c]) for c in COLUMNS] + [notes]) + "\n")
print("%d fixtures in %s" % (len(FACTS), OUT))
