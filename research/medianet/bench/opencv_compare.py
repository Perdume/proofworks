#!/usr/bin/env python3
"""Compare medianet with OpenCV cv2.medianBlur on one core: throughput and bit-exactness.

usage: opencv_compare.py PATH/TO/medianet [W H]
Throughput: best of 7 runs on a random image (both filters are data-oblivious except
OpenCV's 7x7 u8 histogram path). Exactness: medianet's `filter` command on the same PGM
must match cv2.medianBlur byte for byte (both replicate borders).
"""
import os, subprocess, sys, tempfile, time
import cv2
import numpy as np

exe = sys.argv[1]
W, H = (int(sys.argv[2]), int(sys.argv[3])) if len(sys.argv) > 3 else (4096, 4096)
cv2.setNumThreads(1)
rng = np.random.default_rng(12345)
imgs = {
    "u8": rng.integers(0, 256, (H, W), dtype=np.uint8),
    "u16": rng.integers(0, 65536, (H, W), dtype=np.uint16),
    "f32": rng.random((H, W), dtype=np.float32),
}


def best(f, reps=7):
    t = float("inf")
    for _ in range(reps):
        t0 = time.perf_counter(); f(); t = min(t, time.perf_counter() - t0)
    return W * H / t / 1e6


print(f"OpenCV {cv2.__version__}, 1 thread, {W}x{H}, best of 7, Mpix/s")
for k in (3, 5, 7):
    row = []
    for t, img in imgs.items():
        if k > 5 and t != "u8":
            row.append(f"{t} n/a"); continue          # OpenCV supports ksize > 5 for 8-bit only
        row.append(f"{t} {best(lambda: cv2.medianBlur(img, k)):8.1f}")
    print(f"cv2.medianBlur {k}x{k}: " + "  ".join(row))

# bit-exactness through the CLI on PGM files
with tempfile.TemporaryDirectory() as d:
    for t in ("u8", "u16"):
        img = imgs[t][:517, :389]          # odd size: exercises the tails
        maxv = 255 if t == "u8" else 65535
        src = os.path.join(d, "in.pgm")
        body = img.astype(">u2").tobytes() if t == "u16" else img.tobytes()
        open(src, "wb").write(f"P5\n{img.shape[1]} {img.shape[0]}\n{maxv}\n".encode() + body)
        for k in (3, 5, 7):
            if k > 5 and t != "u8":
                continue
            dst = os.path.join(d, "out.pgm")
            subprocess.run([exe, "filter", str(k), src, dst], check=True)
            raw = open(dst, "rb").read()
            hdr = len(f"P5\n{img.shape[1]} {img.shape[0]}\n{maxv}\n")
            got = np.frombuffer(raw[hdr:], dtype=(">u2" if t == "u16" else np.uint8)).reshape(img.shape)
            want = cv2.medianBlur(img, k)
            print(f"exact {t} {k}x{k} {img.shape[1]}x{img.shape[0]}: mismatches={int((got != want).sum())}")
