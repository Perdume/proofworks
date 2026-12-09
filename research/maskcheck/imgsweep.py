# maskcheck photo sweep (verify-full): P32 cards masked every way, judged by the maskcheck CLI.
#
#   python3 -I research/maskcheck/imgsweep.py <maskcheck binary> <workdir> [cards]
#
# For each card (P32 generator, random number, random JPEG quality 50-95) and each method, the card is
# masked, saved as JPEG, read back as grey and written as PGM. Then:
#   box     `maskcheck image --json --box <the box>`: opaque must be called opaque and nothing else may be
#           (the brief's hard rule); the kind (semi, mosaic, blur, none) is tallied.
#   find    `maskcheck image --json` with no box: is the box found (IoU >= 0.5 with the right kind)? what
#           else is reported (flat rectangles such as the card's photo field come back opaque: harmless;
#           anything not opaque on an unmasked card is a false alarm)?
#   thumb   the masked card with a 160x101 thumbnail made before masking must alarm, one made after must not.
# Exit 1 when a hard rule breaks (opaque/not-opaque wrong, a thumbnail verdict wrong, a false alarm on an
# unmasked card).
import os, sys, io, json, random, subprocess, time
import numpy as np
from PIL import Image
HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(HERE, "..", "nondev", "probes10"))
import p32_imgmask as I

METHODS = [("opaque", "opaque", 0), ("semi-80", "alpha", .80), ("semi-90", "alpha", .90), ("semi-95", "alpha", .95), ("semi-98", "alpha", .98),
           ("mosaic-8", "mosaic", 8), ("mosaic-12", "mosaic", 12), ("mosaic-16", "mosaic", 16), ("blur-3", "blur", 3), ("blur-6", "blur", 6), ("none", "none", 0)]
WANT = {"opaque": "opaque", "alpha": "semi-transparent", "mosaic": "mosaic", "blur": "blurred", "none": "not-masked"}


def gray(im):
    return np.clip(np.round(np.asarray(im.convert("RGB"), dtype=float) @ [.299, .587, .114]), 0, 255).astype(np.uint8)


def pgm(path, a):
    open(path, "wb").write(b"P5\n%d %d\n255\n" % (a.shape[1], a.shape[0]) + a.tobytes())


def run(binary, args):
    p = subprocess.run([binary] + args, capture_output=True, text=True)
    if p.returncode not in (0, 1):
        sys.exit("maskcheck %s: exit %d %s" % (" ".join(args), p.returncode, p.stderr))
    return json.loads(p.stdout)


def iou(a, b):
    ax0, ay0, aw, ah = a; bx0, by0, bw, bh = b
    x0, y0, x1, y1 = max(ax0, bx0), max(ay0, by0), min(ax0 + aw, bx0 + bw), min(ay0 + ah, by0 + bh)
    i = max(0, x1 - x0) * max(0, y1 - y0)
    return i / (aw * ah + bw * bh - i) if i else 0.0


def share(a, b):  # the share of box a inside box b
    ax0, ay0, aw, ah = a; bx0, by0, bw, bh = b
    x0, y0, x1, y1 = max(ax0, bx0), max(ay0, by0), min(ax0 + aw, bx0 + bw), min(ay0 + ah, by0 + bh)
    return max(0, x1 - x0) * max(0, y1 - y0) / (aw * ah) if aw * ah else 0.0


def main():
    binary, work = sys.argv[1], sys.argv[2]
    cards = int(sys.argv[3]) if len(sys.argv) > 3 else 40
    os.makedirs(work, exist_ok=True)
    rng = random.Random(2026)
    box_kind = {m: {} for m, _, _ in METHODS}
    hard = []
    found = {m: 0 for m, _, _ in METHODS}
    extra_opaque = 0
    false_alarm = 0
    thumbs = [0, 0]
    pieces = 0
    missed = []
    t0 = time.time()
    for c in range(cards):
        front = "%02d%02d%02d" % (rng.randint(60, 99), rng.randint(1, 12), rng.randint(1, 28))
        back = str(rng.randint(1, 2)) + "".join(rng.choice("0123456789") for _ in range(6))
        q = rng.choice((50, 60, 75, 85, 95))
        im = I.card(front, back, 5000 + c)
        bx = I.box(front)
        x0, y0, x1, y1 = bx
        b = [x0, y0, x1 - x0, y1 - y0]
        for name, kind, p in METHODS:
            src = im if kind == "none" else I.apply(im, bx, kind, p)
            path = os.path.join(work, "c.pgm")
            pgm(path, gray(I.jpeg(src, q)))
            r = run(binary, ["image", "--json", "--box", "%d,%d,%d,%d" % tuple(b), path])
            k = r["boxes"][0]["kind"]
            box_kind[name][k] = box_kind[name].get(k, 0) + 1
            if (k == "opaque") != (kind == "opaque"):
                hard.append("card %d q%d %s: box called %s" % (c, q, name, k))
            f = run(binary, ["image", "--json", path])
            hit = False
            for cand in f["boxes"]:
                inside = share(cand["box"], b)
                if iou(cand["box"], b) >= 0.5 and cand["kind"] == WANT[kind]:
                    hit = True
                elif cand["kind"] == "opaque":
                    extra_opaque += 1
                elif inside >= 0.5 and cand["kind"] == WANT[kind]:
                    pieces += 1
                elif iou(cand["box"], b) < 0.5:
                    false_alarm += 1
                    hard.append("card %d q%d %s: find reported %s at %s" % (c, q, name, cand["kind"], cand["box"]))
            found[name] += hit
            if not hit and kind not in ("blur", "none"):
                missed.append("card %d q%d %s" % (c, q, name))
        # thumbnails: made before masking (leak) and after (fine)
        masked = I.apply(im, bx, "opaque", 0)
        main_p = os.path.join(work, "m.pgm"); pgm(main_p, gray(I.jpeg(masked, q)))
        for i, src in enumerate((im, masked)):
            tp = os.path.join(work, "t.pgm"); pgm(tp, gray(I.jpeg(src.resize((160, 101), Image.BICUBIC), 90)))
            r = run(binary, ["thumb", "--json", "--box", "%d,%d,%d,%d" % tuple(b), main_p, tp])
            ok = (not r["ok"]) if i == 0 else r["ok"]
            thumbs[i] += ok
            if not ok:
                hard.append("card %d: thumbnail made %s masking judged wrong" % (c, "before" if i == 0 else "after"))
    print("imgsweep: %d cards x %d methods, JPEG quality 50-95, %.1fs" % (cards, len(METHODS), time.time() - t0))
    print("  box verdicts (the box given):")
    for name, _, _ in METHODS:
        print("    %-10s %s" % (name, ", ".join("%s %d" % kv for kv in sorted(box_kind[name].items()))))
    print("  found without a box (IoU >= 0.5, right kind): " + ", ".join("%s %d/%d" % (m, found[m], cards) for m, _, _ in METHODS if m != "none"))
    print("  missed: " + (", ".join(missed) or "none"))
    print("  other boxes reported: %d opaque (flat fields such as the photo area), %d pieces of a found cover, %d not opaque elsewhere (false alarms)" % (extra_opaque, pieces, false_alarm))
    print("  thumbnails: made before masking alarmed %d/%d, made after quiet %d/%d" % (thumbs[0], cards, thumbs[1], cards))
    for h in hard[:20]:
        print("  FAIL", h)
    sys.exit(1 if hard else 0)


main()
