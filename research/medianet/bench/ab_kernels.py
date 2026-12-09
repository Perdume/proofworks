#!/usr/bin/env python3
"""A/B two kernel sets of medianet in one process, interleaved, one thread (OP-02).

usage: ab_kernels.py A_KERNEL_DIR B_KERNEL_DIR [--rounds R] [--size WxH] [--cases 7u8,7u16,7f32]
                     [--isa avx512,avx2]

Copies crates/medianet twice into a scratch directory, replaces kernels/ with A_KERNEL_DIR and
B_KERNEL_DIR, builds the bench/shim C ABI library against each copy, loads both libraries
into this process and times the same numpy arrays with both, alternating per round. Outputs
of A and B are compared element for element first. Reports best Mpix/s of each and the median
over rounds of the per-round speed ratio B/A (this VM drifts 15-30% from minute to minute).
Needs no OpenCV.
"""
import argparse, ctypes, os, shutil, subprocess, tempfile, time
import numpy as np

here = os.path.dirname(os.path.abspath(__file__))
crate = os.path.normpath(os.path.join(here, "..", "..", "..", "crates", "medianet"))
ap = argparse.ArgumentParser()
ap.add_argument("a")
ap.add_argument("b")
ap.add_argument("--rounds", type=int, default=7)
ap.add_argument("--size", default="2048x2048")
ap.add_argument("--cases", default="7u8,7u16,7f32")
ap.add_argument("--isa", default="avx512,avx2")
args = ap.parse_args()

scratch = tempfile.mkdtemp(prefix="medianet_ab_")
libs = {}
for tag, kdir in (("A", args.a), ("B", args.b)):
    root = os.path.join(scratch, tag)
    shutil.copytree(crate, os.path.join(root, "medianet"), symlinks=True,
                    ignore=shutil.ignore_patterns("target"))
    shutil.rmtree(os.path.join(root, "medianet", "kernels"))
    shutil.copytree(kdir, os.path.join(root, "medianet", "kernels"))
    # the crate inherits edition/license/repository from the workspace: give the copy a
    # one-member workspace with the same [workspace.package] table
    wp = open(os.path.join(crate, "..", "..", "Cargo.toml")).read()
    wp = wp[wp.index("[workspace.package]"):]
    wp = wp[: wp.index("\n[", 1) + 1] if "\n[" in wp[1:] else wp
    open(os.path.join(root, "Cargo.toml"), "w").write('[workspace]\nmembers = ["medianet"]\nresolver = "3"\n\n' + wp)
    shim = os.path.join(root, "shim")
    shutil.copytree(os.path.join(here, "shim"), shim, ignore=shutil.ignore_patterns("target"))
    toml = open(os.path.join(shim, "Cargo.toml")).read().replace("../../../../crates/medianet", "../medianet")
    open(os.path.join(shim, "Cargo.toml"), "w").write(toml)
    subprocess.run(["cargo", "build", "-q", "--release", "--manifest-path", os.path.join(shim, "Cargo.toml")],
                   check=True, env=dict(os.environ, CARGO_TARGET_DIR=os.path.join(root, "target")))
    lib = ctypes.CDLL(os.path.join(root, "target", "release", "libmedianet_bench_shim.so"))
    lib.mn_filter.argtypes = [ctypes.c_uint32, ctypes.c_void_p, ctypes.c_void_p, ctypes.c_size_t, ctypes.c_size_t, ctypes.c_size_t]
    lib.mn_filter.restype = ctypes.c_int
    lib.mn_isa.restype = ctypes.c_uint32
    libs[tag] = lib

KIND = {"u8": (0, np.uint8), "u16": (1, np.uint16), "f32": (2, np.float32)}
ISA_ENV = {"avx512": "", "avx2": "avx2", "portable": "portable"}
isas = []
for isa in args.isa.split(","):
    os.environ["MEDIANET_ISA"] = ISA_ENV[isa]
    if ["portable", "avx2", "avx512"][libs["A"].mn_isa()] == isa:
        isas.append(isa)
os.environ["MEDIANET_ISA"] = ""


def best_of(f, budget=0.25, cap=50):
    f()
    t0 = time.perf_counter(); f(); one = time.perf_counter() - t0
    n = max(3, min(cap, int(budget / max(one, 1e-6))))
    t = one
    for _ in range(n):
        t0 = time.perf_counter(); f(); t = min(t, time.perf_counter() - t0)
    return t


W, H = map(int, args.size.split("x"))
rng = np.random.default_rng(12345)
print(f"A = {args.a}\nB = {args.b}\n{W}x{H}, 1 thread, {args.rounds} interleaved rounds, ISAs {isas}")
for case in args.cases.split(","):
    k, t = int(case[0]), case[1:]
    kind, dt = KIND[t]
    img = (rng.integers(0, 256 if t == "u8" else 65536, (H, W)).astype(dt) if t != "f32"
           else rng.random((H, W), dtype=np.float32))
    oa, ob = np.empty_like(img), np.empty_like(img)
    for isa in isas:
        os.environ["MEDIANET_ISA"] = ISA_ENV[isa]
        assert libs["A"].mn_filter(kind, img.ctypes.data, oa.ctypes.data, W, H, k) == 0
        assert libs["B"].mn_filter(kind, img.ctypes.data, ob.ctypes.data, W, H, k) == 0
        assert np.array_equal(oa, ob), f"{case} {isa}: A and B outputs differ"
        ta, tb = [], []
        for r in range(args.rounds):
            ta.append(best_of(lambda: libs["A"].mn_filter(kind, img.ctypes.data, oa.ctypes.data, W, H, k)))
            tb.append(best_of(lambda: libs["B"].mn_filter(kind, img.ctypes.data, ob.ctypes.data, W, H, k)))
        mp = lambda s: W * H / s / 1e6
        ratios = sorted(a / b for a, b in zip(ta, tb))
        print(f"{k}x{k} {t:<3} {isa:<6}  A {mp(min(ta)):8.1f}  B {mp(min(tb)):8.1f} Mpix/s   "
              f"B/A median round x{ratios[len(ratios) // 2]:.3f} (min x{ratios[0]:.3f}, max x{ratios[-1]:.3f})", flush=True)
os.environ["MEDIANET_ISA"] = ""
shutil.rmtree(scratch)
