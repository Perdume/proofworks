#!/usr/bin/env python3
"""Live oracle for jpegmeta outputs: decode with Pillow (and ImageMagick when
installed) and compare with the original, then check that what should be gone
is gone.

    python3 research/jpegmeta/oracle.py <fixtures-dir> <dump-dir> [jpegmeta-binary]

<dump-dir> holds `<stem>.<mode>.<ext>` files written by the fixture tests
(JPEGMETA_DUMP) or by fresh.py; the original is `<fixtures-dir>/<stem>.<ext>`.
Modes: default, all, location, orientation, keeptrailer, none, dpi300,
mpfmoved. With a binary, `jpegmeta inspect --json` of every original must be
valid JSON that agrees with Pillow.
"""
import json
import os
import shutil
import subprocess
import sys

from PIL import Image

from jmfix import pillow_facts

FIX, DUMP = sys.argv[1], sys.argv[2]
BIN = sys.argv[3] if len(sys.argv) > 3 else None
fails = []


def fail(msg):
    fails.append(msg)


def frames(path):
    """Every frame decoded by Pillow: (mode, size, pixels)."""
    im = Image.open(path)
    out = []
    for k in range(getattr(im, "n_frames", 1)):
        im.seek(k)
        f = im.convert("RGBA") if im.mode == "P" else im.copy()
        out.append((f.mode, f.size, f.tobytes()))
        if im.format == "MPO":
            break  # MPO frame 1 is the secondary image (a depth or gain map), checked separately
    return out


def magick_sigs(paths):
    """ImageMagick's pixel signature (SHA-256 of the decoded pixels) of the first frame of each file."""
    if not shutil.which("identify"):
        return None
    sig = {}
    for k in range(0, len(paths), 200):
        batch = paths[k : k + 200]
        r = subprocess.run(["identify", "-format", "%i\t%#\n"] + batch, capture_output=True, text=True)
        if r.returncode != 0:  # one bad file fails the batch: ask one by one
            for p in batch:
                q = subprocess.run(["identify", "-format", "%#\n", p], capture_output=True, text=True)
                sig[p] = q.stdout.splitlines()[0] if q.returncode == 0 and q.stdout else "decode error"
            continue
        for line in r.stdout.splitlines():
            p, s = line.split("\t")
            sig.setdefault(p.split("[")[0], s)
    return sig


def private_left(im):
    ex = im.getexif()
    left = []
    if len(ex):
        left.append("EXIF %s" % sorted(ex))
    for k in ("xmp", "comment", "Raw profile type exif", "XML:com.adobe.xmp", "Comment", "Description"):
        if im.info.get(k):
            left.append(k)
    return left


checked = 0
pairs = []
for name in sorted(os.listdir(DUMP)):
    stem, mode, ext = name.rsplit(".", 2)
    orig = os.path.join(FIX, stem + "." + ext)
    out = os.path.join(DUMP, name)
    if not os.path.exists(orig):
        fail("%s: no original %s" % (name, orig))
        continue
    pairs.append((orig, out))
    a, b = Image.open(orig), Image.open(out)
    try:
        fa, fb = frames(orig), frames(out)
    except Exception as e:  # noqa: BLE001
        fail("%s: Pillow cannot decode the output: %s" % (name, e))
        continue
    if fa != fb:
        fail("%s: Pillow decodes different pixels" % name)
    a.load()
    b.load()
    o_a, o_b = a.getexif().get(0x0112), b.getexif().get(0x0112)
    g_b = {k: v for k, v in b.getexif().get_ifd(0x8825).items() if k != 0}
    if mode in ("default", "all"):
        left = private_left(b)
        if left:
            fail("%s: still has %s" % (name, left))
        icc_a, icc_b = a.info.get("icc_profile"), b.info.get("icc_profile")
        if mode == "default" and icc_a != icc_b:
            fail("%s: ICC profile changed" % name)
        if mode == "all" and icc_b:
            fail("%s: ICC profile left" % name)
    if mode in ("default", "all", "location", "orientation") and g_b:
        fail("%s: GPS left %s" % (name, g_b))
    if mode == "location":
        if o_a != o_b:
            fail("%s: orientation %s -> %s" % (name, o_a, o_b))
        for tag in (0x010F, 0x0110):
            if a.getexif().get(tag) != b.getexif().get(tag):
                fail("%s: camera tag %x changed" % (name, tag))
    if mode == "orientation":
        keys = set(b.getexif())
        want = o_a if o_a not in (None, 1) else None
        if o_b != want or keys - {0x0112}:
            fail("%s: orientation-only EXIF is %s (want orientation %s)" % (name, dict(b.getexif()), want))
    if mode == "dpi300":
        d = b.info.get("dpi")
        if not d or round(float(d[0])) != 300 or round(float(d[1])) != 300:
            fail("%s: Pillow reads dpi %s" % (name, d))
    if mode in ("mpfmoved", "keeptrailer") and b.format == "MPO":
        if b.n_frames != a.n_frames:
            fail("%s: %d frames, original %d" % (name, b.n_frames, a.n_frames))
        b.seek(1)
        b.load()
        a.seek(1)
        a.load()
        if a.tobytes() != b.tobytes():
            fail("%s: secondary image differs" % name)
    checked += 1

sigs = magick_sigs(sorted({p for pr in pairs for p in pr}))
magick = 0
if sigs is not None:
    for orig, out in pairs:
        if sigs.get(orig) != sigs.get(out):
            fail("%s: ImageMagick pixel signature differs" % os.path.basename(out))
        magick += 1

jsons = 0
if BIN:
    for name in sorted(os.listdir(FIX)):
        if name.endswith(".tsv"):
            continue
        p = os.path.join(FIX, name)
        r = subprocess.run([BIN, "inspect", "--json", p], capture_output=True, text=True)
        try:
            j = json.loads(r.stdout)
        except ValueError as e:
            fail("%s: inspect --json is not JSON: %s" % (name, e))
            continue
        if name.endswith(".heic"):  # Pillow cannot open HEIC; the fixture tests check them
            jsons += 1
            continue
        pf = pillow_facts(p)
        fmt, w, h, o, dx, has = pf["format"], pf["width"], pf["height"], pf["orientation"], pf["dpi_x"], pf["exif_gps"]
        if j["format"] != fmt or (fmt not in ("avif",) and (j["width"], j["height"]) != (w, h)):
            fail("%s: json format/size %s %sx%s vs Pillow %s %sx%s" % (name, j["format"], j["width"], j["height"], fmt, w, h))
        if (j["orientation"] if j["orientation"] is not None else "-") != o:
            fail("%s: json orientation %s vs Pillow %s" % (name, j["orientation"], o))
        jd = "-" if j["dpi"] is None else "%.4f" % j["dpi"]["x"]
        if jd != dx and not (jd != "-" and dx != "-" and abs(float(jd) - float(dx)) < 1e-3):
            fail("%s: json dpi %s vs Pillow %s" % (name, jd, dx))
        if has and not j["has_gps"]:
            fail("%s: Pillow sees GPS, json does not" % name)
        for key, pk in (("taken", "taken"), ("taken_tag", "taken_tag"), ("taken_subsec_ms", "subsec_ms"), ("make", "make"), ("model", "model")):
            got = "-" if j[key] is None else j[key]
            if str(got) != str(pf[pk]):
                fail("%s: json %s %r vs Pillow %r" % (name, key, got, pf[pk]))
        jsons += 1

print(
    "oracle: %d outputs decoded by Pillow to the original pixels and checked per mode%s%s"
    % (checked, ", %d ImageMagick pixel signatures compared" % magick if sigs is not None else " (ImageMagick not installed)", ", %d inspect --json agree with Pillow" % jsons if BIN else "")
)
for f in fails:
    print("FAIL", f)
sys.exit(1 if fails else 0)
