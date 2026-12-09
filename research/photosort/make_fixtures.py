#!/usr/bin/env python3
"""Make the photosort fixtures: a dropped folder `album/` that holds every case
the gate checks, plus the grey thumbnails Pillow decodes from it.

    python3 -I research/photosort/make_fixtures.py     (needs Pillow and ffmpeg)

Writes apps/photosort/tests/fixtures/album/... and apps/photosort/tests/thumbs/*.gray
(72x72 grey, EXIF orientation applied, box filter: what the page feeds the
dHash, decoded by Pillow instead of the browser). The pictures are synthetic
scenes from fixed seeds, so the files are the same on every run except the two
videos, which carry ffmpeg's version in their encoder tag.

| file | case |
|---|---|
| phone/IMG_0001.JPG | EXIF DateTimeOriginal 14:30:15 +09:00, SubSec 120, Apple iPhone 15 |
| phone/IMG_0002.JPG | the same second, SubSec 480 -> _2 |
| phone/IMG_0003.JPG | the same second, no SubSec -> _3 |
| phone/IMG_0004.HEIC + .MOV | Live Photo: HEIC with its EXIF as an item, MOV with com.apple.quicktime.creationdate |
| phone/IMG_0006.JPG | stored sideways with Orientation 6 |
| phone/IMG_0001.AAE | sidecar: not a photo or a video |
| edited/IMG_0006 (rotated).jpg | the same photo saved upright, same EXIF time |
| edited/sideways copy.jpg | the same photo lying on its side, no metadata |
| backup/IMG_0001.JPG | byte for byte phone/IMG_0001.JPG |
| kakao/KakaoTalk_20260305_091500123.jpg | IMG_0001 at half size, re-saved, no metadata: time from the name |
| camera/DSC00042.JPG | SONY ILCE-7M3, DateTimeOriginal without offset |
| camera/DSC00043.JPG | DateTimeOriginal 0000:00:00 00:00:00, DateTimeDigitized set |
| screens/Screenshot_20260306-201530_Chrome.png | time from the name |
| screens/스크린샷 2026-03-07 오후 3.04.05.png | time from a Korean macOS name |
| screens/capture.png | XMP photoshop:DateCreated |
| video/20260308_101010.mp4 | mvhd creation time 01:10:10 UTC |
| scans/old photo.jpg | nothing: the modified time (set by the tests) |
"""
import pathlib
import random
import shutil
import struct
import subprocess
import tempfile

from PIL import Image, ImageDraw, ImageFilter, ImageOps, PngImagePlugin

ROOT = pathlib.Path(__file__).resolve().parents[2]
TESTS = ROOT / "apps" / "photosort" / "tests"
ALBUM = TESTS / "fixtures" / "album"
THUMBS = TESTS / "thumbs"
SIDE = 72


def scene(seed, w=640, h=480, noise=0.06):
    """A photo-like synthetic picture: a sky-to-ground gradient, shapes, a little noise."""
    r = random.Random(seed)
    top = tuple(r.randrange(40, 220) for _ in range(3))
    bottom = tuple(r.randrange(20, 200) for _ in range(3))
    im = Image.new("RGB", (w, h))
    px = im.load()
    for y in range(h):
        t = y / (h - 1)
        c = tuple(int(top[k] * (1 - t) + bottom[k] * t) for k in range(3))
        for x in range(w):
            px[x, y] = c
    d = ImageDraw.Draw(im)
    for _ in range(14):
        x0, y0 = r.randrange(-80, w), r.randrange(-80, h)
        x1, y1 = x0 + r.randrange(40, 320), y0 + r.randrange(40, 260)
        col = tuple(r.randrange(0, 256) for _ in range(3))
        if r.random() < 0.5:
            d.ellipse([x0, y0, x1, y1], fill=col)
        else:
            d.rectangle([x0, y0, x1, y1], fill=col)
    im = im.filter(ImageFilter.GaussianBlur(2))
    if not noise:
        return im
    return Image.blend(im, Image.effect_noise((w, h), 12).convert("RGB"), noise)


def exif(make=None, model=None, dto=None, dtd=None, offset=None, subsec=None, orientation=None):
    e = Image.Exif()
    if make:
        e[0x010F] = make
    if model:
        e[0x0110] = model
    if orientation:
        e[0x0112] = orientation
    ifd = e.get_ifd(0x8769)
    if dto:
        ifd[0x9003] = dto
    if dtd:
        ifd[0x9004] = dtd
    if offset:
        ifd[0x9011] = offset
    if subsec:
        ifd[0x9291] = subsec
    return e


def jpeg(path, im, e=None, quality=88):
    path.parent.mkdir(parents=True, exist_ok=True)
    kw = {"quality": quality, "optimize": False}
    if e is not None:
        kw["exif"] = e.tobytes()
    im.save(path, "JPEG", **kw)


def box(typ, body):
    return struct.pack(">I", len(body) + 8) + typ + body


def full(typ, ver, body):
    return box(typ, bytes([ver, 0, 0, 0]) + body)


def heic(path, tiff):
    """A HEIF container whose EXIF is an item stored in mdat (as iPhones write it)."""
    ftyp = box(b"ftyp", b"heic" + b"\0\0\0\0" + b"mif1heic")
    item = struct.pack(">I", 6) + b"Exif\0\0" + tiff
    hevc = bytes(range(64))  # stands for the coded picture: browsers other than Safari do not decode HEIC anyway

    def infe(i, t):
        return full(b"infe", 2, struct.pack(">HH", i, 0) + t + b"\0")

    def meta(off_pic, off_exif):
        iloc = bytes([0x44, 0x00]) + struct.pack(">H", 2)
        for i, off, ln in ((1, off_pic, len(hevc)), (2, off_exif, len(item))):
            iloc += struct.pack(">HHHHII", i, 0, 0, 1, off, ln)
        hdlr = full(b"hdlr", 0, b"\0\0\0\0pict" + b"\0" * 13)
        return full(b"meta", 0, hdlr + full(b"pitm", 0, struct.pack(">H", 1)) + full(b"iinf", 0, struct.pack(">H", 2) + infe(1, b"hvc1") + infe(2, b"Exif")) + full(b"iloc", 1, iloc))

    m = meta(0, 0)
    at = len(ftyp) + len(m) + 8
    data = ftyp + meta(at, at + len(hevc)) + box(b"mdat", hevc + item)
    path.write_bytes(data)


def tiff_of(e):
    b = e.tobytes()
    return b[6:] if b.startswith(b"Exif\0\0") else b


def video(path, fmt, creation_utc, apple=None):
    path.parent.mkdir(parents=True, exist_ok=True)
    args = ["ffmpeg", "-v", "error", "-y", "-f", "lavfi", "-i", "testsrc=size=96x64:rate=10:duration=0.3",
            "-c:v", "libx264", "-pix_fmt", "yuv420p", "-preset", "veryfast", "-fflags", "+bitexact",
            "-flags:v", "+bitexact", "-metadata", f"creation_time={creation_utc}"]
    if apple:
        args += ["-movflags", "use_metadata_tags", "-metadata", f"com.apple.quicktime.creationdate={apple}",
                 "-metadata", "com.apple.quicktime.make=Apple", "-metadata", "com.apple.quicktime.model=iPhone 15"]
    args += ["-f", fmt, str(path)]
    subprocess.run(args, check=True)


def thumb(path):
    with Image.open(path) as im:
        im = ImageOps.exif_transpose(im).convert("L").resize((SIDE, SIDE), Image.BOX)
        return im.tobytes()


def main():
    if ALBUM.exists():
        shutil.rmtree(ALBUM)
    if THUMBS.exists():
        shutil.rmtree(THUMBS)
    ALBUM.mkdir(parents=True)
    THUMBS.mkdir(parents=True)
    a = ALBUM
    iphone = dict(make="Apple", model="iPhone 15", offset="+09:00")
    s1, s2, s3, s4 = scene(1), scene(2), scene(3), scene(4)
    jpeg(a / "phone/IMG_0001.JPG", s1, exif(dto="2026:03:02 14:30:15", subsec="120", **iphone))
    jpeg(a / "phone/IMG_0002.JPG", s2, exif(dto="2026:03:02 14:30:15", subsec="480", **iphone))
    jpeg(a / "phone/IMG_0003.JPG", s3, exif(dto="2026:03:02 14:30:15", **iphone))
    heic(a / "phone/IMG_0004.HEIC", tiff_of(exif(dto="2026:03:03 08:00:00", **iphone)))
    video(a / "phone/IMG_0004.MOV", "mov", "2026-03-02T23:00:01Z", apple="2026-03-03T08:00:01+0900")
    # stored lying on its side; Orientation 6 says "turn 90 degrees clockwise to view"
    jpeg(a / "phone/IMG_0006.JPG", s4.transpose(Image.Transpose.ROTATE_90), exif(dto="2026:03:04 18:20:00", orientation=6, **iphone))
    (a / "phone/IMG_0001.AAE").write_text('<?xml version="1.0" encoding="UTF-8"?>\n<plist version="1.0"><dict><key>adjustmentFormatIdentifier</key><string>com.apple.photo</string></dict></plist>\n')
    jpeg(a / "edited/IMG_0006 (rotated).jpg", s4, exif(dto="2026:03:04 18:20:00", orientation=1, **iphone))
    jpeg(a / "edited/sideways copy.jpg", s4.transpose(Image.Transpose.ROTATE_270), None, quality=80)
    (a / "backup").mkdir()
    shutil.copyfile(a / "phone/IMG_0001.JPG", a / "backup/IMG_0001.JPG")
    jpeg(a / "kakao/KakaoTalk_20260305_091500123.jpg", s1.resize((320, 240), Image.LANCZOS), None, quality=70)
    jpeg(a / "camera/DSC00042.JPG", scene(5), exif(make="SONY", model="ILCE-7M3", dto="2026:02:14 10:00:00"))
    jpeg(a / "camera/DSC00043.JPG", scene(6), exif(make="SONY", model="ILCE-7M3", dto="0000:00:00 00:00:00", dtd="2026:02:14 10:05:00"))
    (a / "screens").mkdir()
    scene(7, 270, 480, noise=0).save(a / "screens/Screenshot_20260306-201530_Chrome.png", optimize=False)
    scene(8, 270, 480, noise=0).save(a / "screens/스크린샷 2026-03-07 오후 3.04.05.png", optimize=False)
    info = PngImagePlugin.PngInfo()
    info.add_itxt("XML:com.adobe.xmp", '<x:xmpmeta xmlns:x="adobe:ns:meta/"><rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#"><rdf:Description xmlns:photoshop="http://ns.adobe.com/photoshop/1.0/" photoshop:DateCreated="2026-03-08T07:00:00+09:00"/></rdf:RDF></x:xmpmeta>')
    scene(9, 270, 480, noise=0).save(a / "screens/capture.png", pnginfo=info, optimize=False)
    video(a / "video/20260308_101010.mp4", "mp4", "2026-03-08T01:10:10Z")
    jpeg(a / "scans/old photo.jpg", scene(10), None)
    for p in sorted(a.rglob("*")):
        if p.suffix.lower() in (".jpg", ".png"):
            rel = p.relative_to(a).as_posix().replace("/", "__")
            (THUMBS / (rel + ".gray")).write_bytes(thumb(p))
    total = sum(p.stat().st_size for p in a.rglob("*") if p.is_file())
    print(f"{sum(1 for p in a.rglob('*') if p.is_file())} files, {total:,} bytes in {a.relative_to(ROOT)}")


if __name__ == "__main__":
    main()
