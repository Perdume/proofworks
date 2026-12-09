#!/usr/bin/env python3
"""Cross-check the IoU gate with a real JPEG codec.

usage: pillow_check.py <dir from INKMASK_PILLOW_DIR> <inkmask binary> <seed>

The Rust tests draw each scene and stop before sensor noise and their own JPEG
round trip. Here numpy adds Gaussian noise (the scene's sigma), Pillow
(libjpeg) encodes it at a random quality 50..95 with 4:2:0 chroma and decodes
it, the inkmask CLI cuts it with default options, and numpy scores
`alpha >= 128` against the true mask. Bars per kind are the gate's
(crates/inkmask/tests/gate.rs, `bars`).
"""
import io
import os
import subprocess
import sys

import numpy as np
from PIL import Image

BARS = {  # mean IoU, lowest IoU
    "round-seal": (0.98, 0.95),
    "square-seal": (0.98, 0.95),
    "seal-over-text": (0.98, 0.92),
    "sign-blue": (0.96, 0.88),
    "sign-black": (0.96, 0.88),
}


def read_pam(path):
    data = open(path, "rb").read()
    head, _, rest = data.partition(b"ENDHDR\n")
    f = dict(line.split(b" ", 1) for line in head.split(b"\n")[1:] if b" " in line)
    w, h, d = int(f[b"WIDTH"]), int(f[b"HEIGHT"]), int(f[b"DEPTH"])
    return np.frombuffer(rest[: w * h * d], np.uint8).reshape(h, w, d)


def main():
    d, binary, seed = sys.argv[1], sys.argv[2], int(sys.argv[3])
    rng = np.random.default_rng(seed)
    rows = [l.split("\t") for l in open(os.path.join(d, "list.tsv")).read().splitlines()]
    res = {}
    for name, kind, sigma in rows:
        clean = np.asarray(Image.open(os.path.join(d, name + ".ppm")).convert("RGB"), np.float64)
        noisy = np.clip(clean + rng.normal(0, float(sigma), clean.shape), 0, 255).round().astype(np.uint8)
        q = int(rng.integers(50, 96))
        buf = io.BytesIO()
        Image.fromarray(noisy).save(buf, "JPEG", quality=q, subsampling=2)
        dec = np.asarray(Image.open(io.BytesIO(buf.getvalue())).convert("RGB"))
        src = os.path.join(d, name + ".jpeg.ppm")
        Image.fromarray(dec).save(src)
        out = os.path.join(d, name + ".out.pam")
        subprocess.run([binary, src, out], check=True)
        alpha = read_pam(out)[:, :, 3] >= 128
        truth = np.asarray(Image.open(os.path.join(d, name + ".truth.pgm"))) > 127
        care = np.asarray(Image.open(os.path.join(d, name + ".care.pgm"))) > 127
        if kind == "blank":
            res.setdefault(kind, []).append(int((alpha & care).sum()))
            continue
        inter = (alpha & truth & care).sum()
        union = ((alpha | truth) & care).sum()
        res.setdefault(kind, []).append(inter / union if union else 1.0)
    fails = []
    for kind, v in res.items():
        if kind == "blank":
            print(f"pillow: {kind:<14} n={len(v):<4} ink pixels on blank paper: {sum(v)}")
            if sum(v):
                fails.append(kind)
            continue
        mean, low = float(np.mean(v)), float(np.min(v))
        print(f"pillow: {kind:<14} n={len(v):<4} IoU mean {mean:.4f} min {low:.4f} (Pillow {Image.__version__} JPEG q50..95, seed {seed})")
        bm, bl = BARS[kind]
        if mean < bm or low < bl:
            fails.append(f"{kind}: mean {mean:.4f} (bar {bm}) min {low:.4f} (bar {bl})")
    if fails:
        print("pillow: FAIL", fails)
        sys.exit(1)


main()
