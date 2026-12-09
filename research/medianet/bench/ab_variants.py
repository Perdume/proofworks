#!/usr/bin/env python3
"""A/B of the 5x5 row variants of OP-03 (research/medianet/RESULTS.md 4.3), interleaved with
OpenCV in one process, one thread.

The variants are selected by the MEDIANET_X5 environment variable, which only exists at
commits c6e3b20 (generic, regs, nopf, t0near, t1near, t0ahead, t1ahead, strip) and 25d1565
(generic, strip; every pixel type, both ISAs) of the claude/medianet-5x5-f32-avx2 branch;
the merged code has no switch. Check out one of those commits, then e.g.

    python3 research/medianet/bench/ab_variants.py --variants generic,strip --type f32 --isa avx2

For i32/u32/f64 (no OpenCV 5x5) the baseline column is medianet's `generic` variant.
"""
import argparse, ctypes, os, subprocess, sys, time
import numpy as np, cv2
ap = argparse.ArgumentParser()
ap.add_argument("--rounds", type=int, default=5)
ap.add_argument("--sizes", default="640x480,1920x1080,4096x4096")
ap.add_argument("--variants", default="generic,regs")
ap.add_argument("--isa", default="avx2")
ap.add_argument("--type", default="f32")
ap.add_argument("--k", type=int, default=5)
args = ap.parse_args()
shim = os.path.join(os.path.dirname(os.path.abspath(__file__)), "shim")
subprocess.run(["cargo", "build", "-q", "--release", "--manifest-path", shim + "/Cargo.toml"], check=True)
lib = ctypes.CDLL(shim + "/target/release/libmedianet_bench_shim.so")
lib.mn_filter.argtypes = [ctypes.c_uint32, ctypes.c_void_p, ctypes.c_void_p, ctypes.c_size_t, ctypes.c_size_t, ctypes.c_size_t]
cv2.setNumThreads(1)
os.environ["MEDIANET_ISA"] = {"avx2": "avx2", "avx512": "", "portable": "portable"}[args.isa]
def best_of(f, budget=0.25, cap=50):
    f(); t0 = time.perf_counter(); f(); one = time.perf_counter() - t0
    n = max(3, min(cap, int(budget / max(one, 1e-6)))); t = one
    for _ in range(n):
        t0 = time.perf_counter(); f(); t = min(t, time.perf_counter() - t0)
    return t
kind, dt = {"u8": (0, np.uint8), "u16": (1, np.uint16), "f32": (2, np.float32), "i16": (3, np.int16), "u32": (4, np.uint32), "i32": (5, np.int32), "f64": (6, np.float64)}[args.type]
HAS_CV = args.type in ("u8", "u16", "f32", "i16")
rng = np.random.default_rng(12345)
vs = args.variants.split(",")
k = args.k
for size in args.sizes.split(","):
    W, H = map(int, size.split("x"))
    if args.type in ("f32", "f64"): img = rng.random((H, W)).astype(dt)
    else: img = rng.integers(0, 256 if args.type == "u8" else 65536, (H, W)).astype(dt) if args.type in ("u8","u16") else rng.integers(-2**15, 2**15, (H, W)).astype(dt)
    ref = np.empty_like(img); out = np.empty_like(img)
    if HAS_CV: cv2.medianBlur(img, k, ref)
    else:
        os.environ["MEDIANET_X5"] = "generic"; lib.mn_filter(kind, img.ctypes.data, ref.ctypes.data, W, H, k)
    call = lambda: lib.mn_filter(kind, img.ctypes.data, out.ctypes.data, W, H, k)
    for v in vs:
        os.environ["MEDIANET_X5"] = v; out[:] = 0; call()
        bad = int((out != ref).sum()) if args.type != "f32" else int((np.abs(out - ref) > 0).sum())
        if bad: print(f"  {v}: {bad} pixels differ from OpenCV")
    t = {"cv": []} | {v: [] for v in vs}
    for r in range(args.rounds):
        if HAS_CV: t["cv"].append(best_of(lambda: cv2.medianBlur(img, k, ref)))
        else:
            os.environ["MEDIANET_X5"] = "generic"; t["cv"].append(best_of(call))
        for v in vs:
            os.environ["MEDIANET_X5"] = v
            t[v].append(best_of(call))
    mp = lambda s: W * H / s / 1e6
    line = f"{size:>10} {k}x{k} {args.type} {args.isa}  {'opencv' if HAS_CV else 'generic'} {mp(min(t['cv'])):7.1f}"
    for v in vs:
        rs = sorted(c / m for c, m in zip(t["cv"], t[v]))
        line += f" | {v} {mp(min(t[v])):7.1f} x{rs[len(rs)//2]:.2f}"
    print(line, flush=True)
