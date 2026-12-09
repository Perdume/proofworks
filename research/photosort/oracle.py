#!/usr/bin/env python3
"""Check photosort against readers that share no code with it.

    python3 -I research/photosort/oracle.py                     the fixture album (needs Pillow, ffprobe, cargo)
    python3 -I research/photosort/oracle.py --zip OUT.zip --album DIR

Fixture album (apps/photosort/tests/fixtures/album, golden.json):

  sha256    hashlib gives every SHA-256 in golden.json
  exif      Pillow reads each JPEG's EXIF: the first valid of
            DateTimeOriginal / DateTimeDigitized / DateTime with its
            SubSecTime and OffsetTime partners, Make and Model; the engine's
            scan (`photosort scan`) says the same for every JPEG
  xmp       the PNG's XMP photoshop:DateCreated, read with a regular expression
  video     ffprobe's creation_time (mvhd, UTC) shifted to +09:00, and the
            MOV's com.apple.quicktime.creationdate / make / model
  names     the time in KakaoTalk_, Screenshot_ and Korean macOS names
  modified  the files with nothing else get the modified time golden.json sets
  thumbs    Pillow decodes the photos to the committed tests/thumbs/*.gray byte
            for byte (a Pillow upgrade that changes decoding shows up here)
  zip       `photosort zip` of the album, checked as below

A zip (--zip; the album is the folder the 원본 column's first part names):

  zipfile   testzip() passes; the list 정리 목록.csv is UTF-8 with a BOM and
            the nine columns; every member but the list is a row of it and
            every row with a new name is a member
  bytes     each member is its original file byte for byte, and the SHA-256
            column is hashlib's
  names     YYYY-MM-DD_HHMMSS[_N].ext under the folders, the time in the name
            is the 찍은 시각 column, and the member's DOS time is that time
            (seconds in twos); names are unique
"""
import csv
import hashlib
import io
import json
import os
import pathlib
import re
import shutil
import subprocess
import sys
import tempfile
import zipfile
from datetime import datetime, timedelta, timezone

ROOT = pathlib.Path(__file__).resolve().parents[2]
TESTS = ROOT / "apps" / "photosort" / "tests"
ALBUM = TESTS / "fixtures" / "album"
THUMBS = TESTS / "thumbs"
ZONE = timedelta(minutes=540)
HEADER = ["원본", "정리된 이름", "찍은 시각", "시각 근거", "기종", "크기(바이트)", "SHA-256", "결과", "비슷한 사진 묶음"]

failures = []


def check(cond, msg):
    if not cond:
        failures.append(msg)


def exif_facts(path):
    """Pillow's reading: (at 'YYYY-MM-DD HH:MM:SS', ms, offset minutes, make, model)."""
    from PIL import Image

    with Image.open(path) as im:
        e = im.getexif()
        sub = e.get_ifd(0x8769)
    look = lambda t: sub.get(t, e.get(t))  # noqa: E731
    at = ms = off = None
    for dt, ss, ot in ((0x9003, 0x9291, 0x9011), (0x9004, 0x9292, 0x9012), (0x0132, 0x9290, 0x9010)):
        v = look(dt)
        try:
            d = datetime.strptime(str(v).strip("\0 "), "%Y:%m:%d %H:%M:%S")
        except (TypeError, ValueError):
            continue
        at = d.strftime("%Y-%m-%d %H:%M:%S")
        s = look(ss)
        if s:
            digits = re.match(r"\d+", str(s).strip())
            if digits:
                ms = int((digits.group(0) + "00")[:3])
        o = look(ot)
        m = re.fullmatch(r"([+-])(\d\d):(\d\d)", str(o).strip("\0 ")) if o else None
        if m:
            off = (1 if m.group(1) == "+" else -1) * (int(m.group(2)) * 60 + int(m.group(3)))
        break
    text = lambda v: (str(v).strip("\0 ") or None) if v is not None else None  # noqa: E731
    return at, ms, off, text(e.get(0x010F)), text(e.get(0x0110))


def ffprobe_tags(path):
    out = subprocess.run(["ffprobe", "-v", "error", "-show_entries", "format_tags", "-of", "json", str(path)],
                         check=True, capture_output=True, text=True).stdout
    return json.loads(out).get("format", {}).get("tags", {})


def name_time(name):
    pats = [
        (r"KakaoTalk_(\d{8})_(\d{6})", lambda m: datetime.strptime(m[1] + m[2], "%Y%m%d%H%M%S")),
        (r"Screenshot_(\d{8})-(\d{6})", lambda m: datetime.strptime(m[1] + m[2], "%Y%m%d%H%M%S")),
        (r"스크린샷 (\d{4}-\d\d-\d\d) (오전|오후) (\d{1,2})\.(\d\d)\.(\d\d)",
         lambda m: datetime.strptime(f"{m[1]} {int(m[3]) % 12 + (12 if m[2] == '오후' else 0)}:{m[4]}:{m[5]}", "%Y-%m-%d %H:%M:%S")),
    ]
    for p, f in pats:
        m = re.search(p, name)
        if m:
            return f(m).strftime("%Y-%m-%d %H:%M:%S")
    return None


def thumb(path):
    from PIL import Image, ImageOps

    with Image.open(path) as im:
        return ImageOps.exif_transpose(im).convert("L").resize((72, 72), Image.BOX).tobytes()


def check_zip(zpath, album):
    album = pathlib.Path(album)
    base = album.parent
    z = zipfile.ZipFile(zpath)
    bad = z.testzip()
    check(bad is None, f"{zpath}: testzip fails at {bad}")
    infos = {i.filename: i for i in z.infolist()}
    check(len(infos) == len(z.infolist()), f"{zpath}: repeated member names")
    raw = z.read("정리 목록.csv")
    check(raw.startswith(b"\xef\xbb\xbf"), "list: no UTF-8 BOM")
    rows = list(csv.reader(io.StringIO(raw.decode("utf-8-sig"), newline="")))
    check(rows[0] == HEADER, f"list header {rows[0]}")
    # files sharing a stem in a folder (Live Photo HEIC + MOV, raw + JPEG) are named by one time
    unit = {}
    for r in rows[1:]:
        k = (os.path.dirname(r[0]), os.path.splitext(os.path.basename(r[0]))[0])
        unit.setdefault(k, set()).add(r[2])
    named = set()
    for r in rows[1:]:
        check(len(r) == len(HEADER), f"list row {r}")
        src, new, at = r[0], r[1], r[2]
        orig = (base / src).read_bytes()
        check(r[6] == hashlib.sha256(orig).hexdigest(), f"{src}: SHA-256 column")
        check(r[5] == str(len(orig)), f"{src}: size column")
        if not new:
            continue
        named.add(new)
        i = infos.get(new)
        check(i is not None, f"{new}: listed but not in the zip")
        if i is None:
            continue
        check(z.read(i) == orig, f"{new}: not the bytes of {src}")
        check(i.compress_type == zipfile.ZIP_STORED, f"{new}: compressed")
        m = re.fullmatch(r"(?:[^/]+/)*(\d{4})-(\d\d)-(\d\d)_(\d\d)(\d\d)(\d\d)(?:_(\d+))?\.[a-z0-9]+", new)
        if at:
            check(m is not None, f"{new}: name pattern")
            if m:
                k = (os.path.dirname(src), os.path.splitext(os.path.basename(src))[0])
                check(f"{m[1]}-{m[2]}-{m[3]} {m[4]}:{m[5]}:{m[6]}" in unit[k], f"{new}: name says another time than {sorted(unit[k])}")
            d = datetime.strptime(at, "%Y-%m-%d %H:%M:%S")
            want = (d.year, d.month, d.day, d.hour, d.minute, d.second - d.second % 2)
            check(i.date_time == want, f"{new}: DOS time {i.date_time}, want {want}")
    check(len(named) == len(rows[1:]) - sum(1 for r in rows[1:] if not r[1]), "new names repeat")
    extra = set(infos) - named - {"정리 목록.csv"}
    check(not extra, f"members not in the list: {sorted(extra)}")


def check_album():
    golden = json.loads((TESTS / "golden.json").read_text("utf-8"))
    files = sorted(p for p in ALBUM.rglob("*") if p.is_file())
    rel = lambda p: "album/" + p.relative_to(ALBUM).as_posix()  # noqa: E731
    check(sorted(map(rel, files)) == sorted(golden["times"]), "album files differ from golden.json")
    for p in files:
        check(hashlib.sha256(p.read_bytes()).hexdigest() == golden["sha256"][rel(p)], f"{rel(p)}: sha256")

    # the engine's scan, on a copy with the modified times golden.json sets
    tmp = pathlib.Path(tempfile.mkdtemp(prefix="photosort-oracle-"))
    try:
        album = tmp / "album"
        shutil.copytree(ALBUM, album)
        for p in golden["times"]:
            ms = golden["mtime_ms"].get(p, golden["default_mtime_ms"])
            os.utime(tmp / p, ns=(ms * 1_000_000, ms * 1_000_000))
        run = lambda *a: subprocess.run(["cargo", "run", "-q", "--release", "-p", "photosort", "--", *a],  # noqa: E731
                                        cwd=ROOT, check=True, capture_output=True, text=True).stdout
        scan = {j["path"]: j for j in map(json.loads, run("scan", "--zone", "+09:00", str(album)).splitlines())}
        check(len(scan) == len(files), "scan lists every file")
        counted = {}
        for p in files:
            r = rel(p)
            s = scan[r]
            w = s.get("when") or {}
            src = w.get("source")
            counted[src] = counted.get(src, 0) + 1
            check(f"{w.get('at')} {src}" == golden["times"][r], f"{r}: scan {w} vs golden {golden['times'][r]}")
            if p.suffix.lower() == ".jpg":
                at, ms, off, make, model = exif_facts(p)
                check((s.get("make"), s.get("model")) == (make, model), f"{r}: camera {s.get('make')} {s.get('model')} vs Pillow {make} {model}")
                if at:
                    check(src == "exif" and (w["at"], w.get("ms"), w.get("offset")) == (at, ms, off),
                          f"{r}: EXIF {w} vs Pillow {(at, ms, off)}")
                else:
                    check(src != "exif", f"{r}: the engine found EXIF time Pillow did not")
            elif p.suffix.lower() == ".png":
                x = re.search(rb'photoshop:DateCreated="(\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d)([+-]\d\d:\d\d)"', p.read_bytes())
                if x:
                    at = x[1].decode().replace("T", " ")
                    o = x[2].decode()
                    off = (1 if o[0] == "+" else -1) * (int(o[1:3]) * 60 + int(o[4:6]))
                    check((src, w["at"], w.get("offset")) == ("xmp", at, off), f"{r}: XMP {w} vs {at} {off}")
            elif p.suffix.lower() in (".mp4", ".mov"):
                tags = ffprobe_tags(p)
                apple = tags.get("com.apple.quicktime.creationdate")
                if apple:
                    d = datetime.strptime(apple, "%Y-%m-%dT%H:%M:%S%z")
                    off = int(d.utcoffset().total_seconds() // 60)
                    check((src, w["at"], w.get("offset")) == ("quicktime", d.strftime("%Y-%m-%d %H:%M:%S"), off), f"{r}: {w} vs {apple}")
                    check((s.get("make"), s.get("model")) == (tags.get("com.apple.quicktime.make"), tags.get("com.apple.quicktime.model")), f"{r}: camera")
                else:
                    u = datetime.strptime(tags["creation_time"][:19], "%Y-%m-%dT%H:%M:%S").replace(tzinfo=timezone.utc)
                    check((src, w["at"]) == ("mvhd", (u + ZONE).strftime("%Y-%m-%d %H:%M:%S")), f"{r}: {w} vs creation_time {u}")
            if src == "name":
                check(w["at"] == name_time(p.name), f"{r}: name time {name_time(p.name)}")
            if src == "modified":
                ms = golden["mtime_ms"].get(r, golden["default_mtime_ms"])
                local = datetime.fromtimestamp(ms / 1000, timezone.utc) + ZONE
                check(w["at"] == local.strftime("%Y-%m-%d %H:%M:%S"), f"{r}: modified {w} vs {local}")
        out = tmp / "out.zip"
        run("zip", "--zone", "+09:00", str(album), "-o", str(out))
        check_zip(out, album)
    finally:
        shutil.rmtree(tmp, ignore_errors=True)

    drift = []
    for p in files:
        if p.suffix.lower() in (".jpg", ".png"):
            t = THUMBS / (p.relative_to(ALBUM).as_posix().replace("/", "__") + ".gray")
            if thumb(p) != t.read_bytes():
                drift.append(t.name)
    check(not drift, f"Pillow decodes differently from the committed thumbnails: {drift}")
    print(f"photosort oracle: {len(files)} files ({', '.join(f'{v} {k}' for k, v in sorted(counted.items(), key=str))}), "
          f"Pillow EXIF, ffprobe, thumbnails and the CLI zip agree" if not failures else "")


def main():
    a = sys.argv[1:]
    if "--zip" in a:
        check_zip(a[a.index("--zip") + 1], a[a.index("--album") + 1])
        if not failures:
            print("zip ok")
    else:
        check_album()
    for f in failures:
        print("FAIL " + f)
    sys.exit(1 if failures else 0)


if __name__ == "__main__":
    main()
