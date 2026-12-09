"""Helpers shared by make_fixtures.py and the live oracles: a TIFF/EXIF writer,
JPEG marker surgery, deterministic pictures, and what Pillow reads from a file."""
import datetime
import io
import random
import re
import struct

from PIL import Image, ImageCms

RNG = random.Random(20261209)

# ---------------------------------------------------------------- TIFF / EXIF


def _val(typ, v, bo):
    if typ == 2:  # ASCII
        b = v if isinstance(v, bytes) else v.encode() + b"\0"
        return b, len(b)
    if typ in (1, 7):
        b = bytes(v)
        return b, len(b)
    if typ == 3:
        v = v if isinstance(v, list) else [v]
        return b"".join(struct.pack(bo + "H", x) for x in v), len(v)
    if typ == 4:
        v = v if isinstance(v, list) else [v]
        return b"".join(struct.pack(bo + "L", x) for x in v), len(v)
    if typ == 5:
        return b"".join(struct.pack(bo + "LL", n, d) for n, d in v), len(v)
    raise ValueError(typ)


def tiff(ifd0, exif=None, gps=None, ifd1=None, thumb=None, be=False):
    """IFDs are lists of (tag, type, value). Pointers 0x8769 / 0x8825 and the
    thumbnail offset 0x0201 are filled in here."""
    bo = ">" if be else "<"
    ifd0 = list(ifd0)
    if exif is not None:
        ifd0.append((0x8769, 4, 0))
    if gps is not None:
        ifd0.append((0x8825, 4, 0))
    if ifd1 is not None and thumb is not None:
        ifd1 = list(ifd1) + [(0x0201, 4, 0), (0x0202, 4, len(thumb))]
    order = [("ifd0", ifd0)] + [(k, v) for k, v in (("exif", exif), ("gps", gps), ("ifd1", ifd1)) if v is not None]

    def size(entries):
        s = 2 + 12 * len(entries) + 4
        for t, typ, v in entries:
            b, _ = _val(typ, v, bo)
            if len(b) > 4:
                s += len(b) + (len(b) & 1)
        return s

    offs = {}
    pos = 8
    for name, es in order:
        offs[name] = pos
        pos += size(es)
    thumb_off = pos
    ptr = {0x8769: offs.get("exif"), 0x8825: offs.get("gps"), 0x0201: thumb_off}
    out = bytearray(b"MM\0*" if be else b"II*\0") + struct.pack(bo + "L", 8)
    for i, (name, es) in enumerate(order):
        es = sorted(((t, typ, ptr[t] if t in ptr and ptr[t] is not None and t != 0x0202 else v) for t, typ, v in es))
        base = offs[name]
        data_at = base + 2 + 12 * len(es) + 4
        table = struct.pack(bo + "H", len(es))
        data = b""
        for t, typ, v in es:
            b, count = _val(typ, v, bo)
            if len(b) > 4:
                table += struct.pack(bo + "HHL", t, typ, count) + struct.pack(bo + "L", data_at + len(data))
                data += b + (b"\0" if len(b) & 1 else b"")
            else:
                table += struct.pack(bo + "HHL", t, typ, count) + b.ljust(4, b"\0")
        nxt = offs["ifd1"] if name == "ifd0" and "ifd1" in offs else 0
        table += struct.pack(bo + "L", nxt)
        assert len(out) == base, (name, len(out), base)
        out += table + data
    if thumb is not None:
        out += thumb
    return bytes(out)


def dms(x):
    x = abs(x)
    d = int(x)
    m = int((x - d) * 60)
    s = round(((x - d) * 60 - m) * 60 * 10000)
    return [(d, 1), (m, 1), (s, 10000)]


def gps_ifd(lat, lon, alt=None):
    g = [
        (0x0000, 1, [2, 3, 0, 0]),
        (0x0001, 2, b"N\0" if lat >= 0 else b"S\0"),
        (0x0002, 5, dms(lat)),
        (0x0003, 2, b"E\0" if lon >= 0 else b"W\0"),
        (0x0004, 5, dms(lon)),
        (0x0007, 5, [(9, 1), (41, 1), (5, 1)]),
        (0x001D, 2, "2026:12:09"),
    ]
    if alt is not None:
        g += [(0x0005, 1, [0]), (0x0006, 5, [(int(alt * 100), 100)])]
    return g


# ---------------------------------------------------------------- pixels and JPEG surgery


def picture(w, h, mode="RGB"):
    im = Image.new("RGB", (w, h))
    px = im.load()
    for y in range(h):
        for x in range(w):
            px[x, y] = ((x * 255) // max(1, w - 1), (y * 255) // max(1, h - 1), (x * y + RNG.randrange(40)) & 0xFF)
    return im.convert(mode) if mode != "RGB" else im


def jpeg_bytes(im, **kw):
    b = io.BytesIO()
    im.save(b, "JPEG", **kw)
    return b.getvalue()


def segments(j):
    """(start, end, marker) of the marker segments before the first SOS, then ('scan', start)."""
    out = []
    p = 2
    while True:
        assert j[p] == 0xFF
        m = j[p + 1]
        ln = struct.unpack(">H", j[p + 2 : p + 4])[0]
        out.append((p, p + 2 + ln, m))
        if m == 0xDA:
            return out
        p += 2 + ln


def drop_app0(j):
    s = [x for x in segments(j) if x[2] == 0xE0]
    if not s:
        return j
    a, b, _ = s[0]
    return j[:a] + j[b:]


def app(marker, payload):
    return bytes([0xFF, marker]) + struct.pack(">H", 2 + len(payload)) + payload


def insert_after_soi(j, *segs):
    return j[:2] + b"".join(segs) + j[2:]


XMP_ID = b"http://ns.adobe.com/xap/1.0/\0"


def xmp_packet(extra=""):
    return (
        '<?xpacket begin="﻿" id="W5M0MpCehiHzreSzNTczkc9d"?><x:xmpmeta xmlns:x="adobe:ns:meta/">'
        '<rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#"><rdf:Description rdf:about="" '
        'xmlns:xmp="http://ns.adobe.com/xap/1.0/" xmlns:exif="http://ns.adobe.com/exif/1.0/" '
        'xmp:CreatorTool="jpegmeta fixture"' + extra + "/></rdf:RDF></x:xmpmeta><?xpacket end=\"w\"?>"
    ).encode()


# littlecms stamps the creation time into the header: pin it (and clear the profile ID) so runs agree
SRGB = bytearray(ImageCms.ImageCmsProfile(ImageCms.createProfile("sRGB")).tobytes())
SRGB[24:36] = struct.pack(">6H", 2026, 12, 9, 0, 0, 0)
SRGB[84:100] = bytes(16)
SRGB = bytes(SRGB)

_DT = re.compile(r"(\d{4}):(\d{2}):(\d{2}) (\d{2}):(\d{2}):(\d{2}) *$")
_OFF = re.compile(r"\s*([+-])(\d{2}):(\d{2})\s*$")
_SUB = re.compile(r"\s*(\d+)\s*$")


def _text(v):
    if v is None:
        return None
    if isinstance(v, bytes):
        v = v.decode("latin-1")
    return str(v).split("\0", 1)[0]


def taken(ex):
    """(iso, tag name, subsec ms) by the rule jpegmeta documents, computed from Pillow's EXIF."""
    e = ex.get_ifd(0x8769)
    for dt, off, sub, name in (
        (0x9003, 0x9011, 0x9291, "DateTimeOriginal"),
        (0x9004, 0x9012, 0x9292, "DateTimeDigitized"),
        (0x0132, 0x9010, 0x9290, "DateTime"),
    ):
        dirs = (ex, e) if dt == 0x0132 else (e, ex)
        v = _text(next((d[dt] for d in dirs if dt in d), None))
        m = _DT.match(v or "")
        if not m:
            continue
        try:
            t = datetime.datetime(*map(int, m.groups()))
        except ValueError:
            continue
        iso = t.strftime("%Y-%m-%dT%H:%M:%S") if t.year >= 1000 else "%04d" % t.year + t.strftime("-%m-%dT%H:%M:%S")
        o = _OFF.match(_text(next((d[off] for d in (e, ex) if off in d), None)) or "")
        if o and int(o.group(2)) <= 23 and int(o.group(3)) <= 59:
            iso += "%s%s:%s" % o.groups()
        s = _SUB.match(_text(next((d[sub] for d in (e, ex) if sub in d), None)) or "")
        return iso, name, int((s.group(1) + "000")[:3]) if s else None
    return None, None, None


def name_of(ex, tag):
    v = _text(ex.get(tag))
    v = v.strip() if v is not None else None
    return v or None


def pillow_facts(path):
    im = Image.open(path)
    im.load()
    fmt = {"MPO": "jpeg", "JPEG": "jpeg", "PNG": "png", "WEBP": "webp", "AVIF": "avif"}.get(im.format, im.format.lower())
    ex = im.getexif()
    o = ex.get(0x0112)
    dpi = im.info.get("dpi")
    if fmt == "jpeg" and dpi is not None and im.info.get("jfif_unit") not in (1, 2) and ex.get(0x011A) is None:
        dpi = None  # Pillow's 72 fallback for EXIF without resolution; jpegmeta reports none
    g = ex.get_ifd(0x8825)
    has = any(k != 0 for k in g)
    lat = lon = "-"
    if 2 in g and 4 in g:
        f = lambda v: float(v[0]) + float(v[1]) / 60 + float(v[2]) / 3600
        la, lo = f(g[2]), f(g[4])
        if g.get(1) == "S":
            la = -la
        if g.get(3) == "W":
            lo = -lo
        lat, lon = "%.9f" % la, "%.9f" % lo
    dx, dy = ("%.4f" % float(dpi[0]), "%.4f" % float(dpi[1])) if dpi else ("-", "-")
    iso, tag, ms = taken(ex)
    return dict(
        format=fmt, width=im.width, height=im.height, orientation=o if o is not None else "-", dpi_x=dx, dpi_y=dy,
        exif_gps=int(has), lat=lat, lon=lon, taken=iso or "-", taken_tag=tag or "-",
        subsec_ms="-" if ms is None else ms, make=name_of(ex, 0x010F) or "-", model=name_of(ex, 0x0110) or "-",
    )


COLUMNS = ["format", "width", "height", "orientation", "dpi_x", "dpi_y", "exif_gps", "expect_gps", "lat", "lon", "taken", "taken_tag", "subsec_ms", "make", "model"]
