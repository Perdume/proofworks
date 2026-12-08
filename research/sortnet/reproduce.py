#!/usr/bin/env python3
"""Re-derive known optimal/best depths from scratch with the sortnet pipeline (calibration).

    python3 research/sortnet/reproduce.py [--quick]

1. n=16, depth 9: hypercube prefix (4 layers) + greedy 5th layer symmetric under a bit-swapping
   involution (the plain reflection has no depth-9 completion, see RESULTS.md) + SAT for 4 layers.
2. n=28, depth 13 (Wang 2025 bound): nest(16-part, 12-part) of 5-layer symmetric prefixes grown
   by `sortnet search grow`, greedy 6th layer, SAT for layers 7-13. With --quick the two part
   prefixes are read from research/sortnet/calibration/ instead of being regrown (saves ~80 s).

Each found network is checked over all 2^n inputs by `sortnet search decode` before it counts.
"""
import argparse, os, subprocess, sys, tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.abspath(os.path.join(HERE, "..", ".."))
BIN = os.path.join(ROOT, "target", "release", "sortnet")


def sh(*args):
    p = subprocess.run(list(args), capture_output=True, text=True)
    if p.returncode != 0:
        print(p.stdout, p.stderr, file=sys.stderr)
        raise SystemExit(f"failed: {' '.join(args)}")
    return p.stdout


def solve(prefix, depth, work, flags=""):
    out = os.path.join(work, os.path.basename(prefix) + f".d{depth}.net")
    cmd = [sys.executable, os.path.join(HERE, "solve.py"), prefix, str(depth), "--timeout", "900", "--work", work, "--out", out]
    if flags:
        cmd.append("--enc-flags=" + flags)
    res = sh(*cmd)
    print("   ", res.strip().replace("\n", "\n    "))
    if not os.path.exists(out):
        raise SystemExit("no verified network")
    return out


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--quick", action="store_true")
    a = ap.parse_args()
    work = tempfile.mkdtemp(prefix="sortnet-repro-")
    print("[1] n=16 depth 9: green4 + symmetric greedy layer (tau=hyper1) + SAT 4 layers")
    sh(BIN, "search", "prefix", "green4", "--tau", "hyper1", "--beam", "32", "--keep", "1", "--out", work + "/g4")
    p = os.path.join(work, "g4", sorted(os.listdir(work + "/g4"))[0])
    net = solve(p, 4, work, "--tau hyper1")
    print("   ", sh(BIN, "records", net).strip())

    print("[2] n=28 depth 13: nest(16-part, 12-part) + greedy layer 6 + SAT 7 layers")
    if a.quick:
        p16 = os.path.join(HERE, "calibration", "part16_k0_o83.txt")
        p12 = os.path.join(HERE, "calibration", "part12_k4_o35.txt")
    else:
        sh(BIN, "search", "grow", "16", "--depth", "5", "--beam", "256", "--keep", "1", "--first-k", "0", "--out", work + "/p16")
        sh(BIN, "search", "grow", "12", "--depth", "5", "--beam", "256", "--keep", "1", "--first-k", "4", "--out", work + "/p12")
        p16 = os.path.join(work, "p16", sorted(os.listdir(work + "/p16"))[0])
        p12 = os.path.join(work, "p12", sorted(os.listdir(work + "/p12"))[0])
    print("    parts:", sh(BIN, "search", "outputs", p16).strip(), "|", sh(BIN, "search", "outputs", p12).strip())
    sh(BIN, "search", "prefix", f"nest:file:{p16}+file:{p12}", "--beam", "64", "--keep", "1", "--out", work + "/n28")
    p = os.path.join(work, "n28", sorted(os.listdir(work + "/n28"))[0])
    print("    6-layer prefix:", os.path.basename(p))
    net = solve(p, 7, work)
    print("   ", sh(BIN, "records", net).strip())
    print("reproduce: OK")


if __name__ == "__main__":
    main()
