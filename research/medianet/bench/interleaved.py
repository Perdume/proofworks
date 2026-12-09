#!/usr/bin/env python3
"""medianet vs OpenCV cv2.medianBlur in one process, interleaved, one thread.

usage: interleaved.py [--rounds R] [--sizes WxH,...] [--cases 3u8,5u16,...] [--isa avx512,avx2]

Builds the C ABI shim in ./shim (cargo, release) and calls medianet through ctypes on the
same numpy arrays OpenCV filters, so both see identical memory, alignment and cache state.
Each round measures every case once per contender (best of N calls); the VM this was
developed on drifts by 15-30% from minute to minute, so the report gives the best of all
rounds for each contender and the median over rounds of the per-round ratio. Every
medianet output is checked byte for byte against OpenCV first (u8 and u16 only; OpenCV's
float path rounds -0.0 differently).

OpenCV dispatches medianBlur to AVX-512 (AVX512-SKX) on CPUs that have it; the header line
prints OpenCV's CPU feature line (`?` marks a disabled feature). For the AVX2-against-AVX2
comparison run the script with OPENCV_CPU_DISABLE=AVX512-SKX,AVX512-CLX (OpenCV reads it
at import; the underscore spelling AVX512_SKX is not recognised and changes nothing).

The ctypes call costs about 2 us more than the cv2 binding's (measured with a 1x1 image),
which only matters for images below ~0.1 Mpix; it is subtracted from neither side.
"""
import argparse, ctypes, os, subprocess, sys, time
import numpy as np
import cv2

here = os.path.dirname(os.path.abspath(__file__))
ap = argparse.ArgumentParser()
ap.add_argument("--rounds", type=int, default=5)
ap.add_argument("--sizes", default="4096x4096")
ap.add_argument("--cases", default="3u8,3u16,3f32,5u8,5u16,5f32,7u8")
ap.add_argument("--isa", default="avx512,avx2")
args = ap.parse_args()

subprocess.run(["cargo", "build", "-q", "--release", "--manifest-path", os.path.join(here, "shim", "Cargo.toml")], check=True)
lib = ctypes.CDLL(os.path.join(here, "shim", "target", "release", "libmedianet_bench_shim.so"))
lib.mn_filter.argtypes = [ctypes.c_uint32, ctypes.c_void_p, ctypes.c_void_p, ctypes.c_size_t, ctypes.c_size_t, ctypes.c_size_t]
lib.mn_filter.restype = ctypes.c_int
lib.mn_isa.restype = ctypes.c_uint32
cv2.setNumThreads(1)

KIND = {"u8": (0, np.uint8), "u16": (1, np.uint16), "f32": (2, np.float32)}
ISA_ENV = {"avx512": "", "avx2": "avx2", "portable": "portable"}
isas = []
for isa in args.isa.split(","):
    os.environ["MEDIANET_ISA"] = ISA_ENV[isa]
    got = ["portable", "avx2", "avx512"][lib.mn_isa()]
    if got == isa:
        isas.append(isa)
    else:
        print(f"note: this CPU cannot run the {isa} path (gets {got}); skipped")
os.environ["MEDIANET_ISA"] = ""


def best_of(f, budget=0.25, cap=50):
    f()  # warm
    t0 = time.perf_counter(); f(); one = time.perf_counter() - t0
    n = max(3, min(cap, int(budget / max(one, 1e-6))))
    t = one
    for _ in range(n):
        t0 = time.perf_counter(); f(); t = min(t, time.perf_counter() - t0)
    return t


print(f"OpenCV {cv2.__version__}, numpy {np.__version__}, 1 thread, {args.rounds} interleaved rounds")
print(f"OpenCV CPU features: {cv2.getCPUFeaturesLine()}")
rng = np.random.default_rng(12345)
for size in args.sizes.split(","):
    W, H = map(int, size.split("x"))
    for case in args.cases.split(","):
        k, t = int(case[0]), case[1:]
        kind, dt = KIND[t]
        img = rng.integers(0, 256 if t == "u8" else 65536, (H, W)).astype(dt) if t != "f32" else rng.random((H, W), dtype=np.float32)
        ref = np.empty_like(img); out = np.empty_like(img)
        cv2.medianBlur(img, k, ref)
        sp, dp = img.ctypes.data, out.ctypes.data
        call = lambda: lib.mn_filter(kind, sp, dp, W, H, k)
        if t != "f32":
            for isa in isas:
                os.environ["MEDIANET_ISA"] = ISA_ENV[isa]
                out[:] = 0
                assert call() == 0
                bad = int((out != ref).sum())
                assert bad == 0, f"{size} {case} {isa}: {bad} pixels differ from OpenCV"
        times = {"opencv": []} | {isa: [] for isa in isas}
        for r in range(args.rounds):
            times["opencv"].append(best_of(lambda: cv2.medianBlur(img, k, ref)))
            for isa in isas:
                os.environ["MEDIANET_ISA"] = ISA_ENV[isa]
                times[isa].append(best_of(call))
        os.environ["MEDIANET_ISA"] = ""
        mp = lambda s: W * H / s / 1e6
        line = f"{size:>10} {k}x{k} {t:<3}  opencv {mp(min(times['opencv'])):8.1f}"
        for isa in isas:
            ratios = sorted(c / m for c, m in zip(times["opencv"], times[isa]))
            line += f"  | {isa} {mp(min(times[isa])):8.1f}  x{mp(min(times[isa])) / mp(min(times['opencv'])):5.2f} (median round x{ratios[len(ratios) // 2]:.2f})"
        print(line, flush=True)
