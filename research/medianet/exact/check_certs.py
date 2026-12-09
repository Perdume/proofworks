#!/usr/bin/env python3
"""Re-check the certificate records in certs/ against the encoder in this directory.

For every record listed in certs/MANIFEST.txt this regenerates each CNF the record names (chain
steps, the satisfiable step of a THR record, the base CNF, every cube and every cover CNF of a
cube-and-conquer record) and compares its sha256 with the recorded one, so a record can only
pass if it was made by the encoder as committed. With --solve T it also re-solves, with a fresh
DRAT proof checked by drat-trim, every step whose recorded solve time is at most T seconds, and
with --cubes N it re-solves N random cubes (recorded time <= T) of each cube record.

usage: check_certs.py [--solve T] [--cubes N] [--only NAME ...]
"""
import argparse, hashlib, os, random, subprocess, sys, tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
CERTS = os.path.join(HERE, "certs")
sys.path.insert(0, HERE)
import maj_cnf, cube_prove  # noqa: E402

KISSAT = os.environ.get("KISSAT", "/tmp/kissat/build/kissat")
DRATTRIM = os.environ.get("DRATTRIM", "/tmp/drat-trim/drat-trim")


def h16(b):
    return hashlib.sha256(b).hexdigest()[:16]


def maj_cnf_bytes(n, h, k, opts):
    cmd = [sys.executable, os.path.join(HERE, "maj_cnf.py"), str(n), str(h)] + (["-k", str(k)] if k else []) + opts
    return subprocess.run(cmd, capture_output=True, cwd=CERTS, check=True).stdout


def resolve(cnf_bytes, kissat_opts=("--unsat",)):
    with tempfile.TemporaryDirectory() as d:
        c, p = os.path.join(d, "x.cnf"), os.path.join(d, "x.drat")
        open(c, "wb").write(cnf_bytes)
        rc = subprocess.run([KISSAT, "-q", *kissat_opts, c, p], capture_output=True).returncode
        if rc != 20:
            return f"solver rc {rc}"
        out = subprocess.run([DRATTRIM, c, p, "-t", "200000"], capture_output=True).stdout
        return "ok" if b"s VERIFIED" in out.replace(b"\r", b"\n") else "proof NOT VERIFIED"


def opt_val(opts, name, default=None):
    return opts[opts.index(name) + 1] if name in opts else default


def check_chain(path, n, k, opts, a, log):
    bad = 0
    for line in open(path):
        f = line.split()
        if not f or f[0].startswith("#") or not f[0].isdigit() or len(f) < 5:
            continue
        h, st = int(f[0]), f[1]
        if st not in ("UNSAT", "SAT") or (len(f) > 5 and f[5] == "cubes"):
            continue                       # cube-and-conquer steps are checked with their own record
        want = f[4]
        b = maj_cnf_bytes(n, h, k, opts)
        if h16(b) != want:
            log(f"  h={h}: CNF hash {h16(b)} != recorded {want}"); bad += 1; continue
        if a.solve is not None and st == "UNSAT" and float(f[2]) <= a.solve:
            r = resolve(b)
            if r != "ok":
                log(f"  h={h}: re-solve {r}"); bad += 1
    return bad


def check_cubes(path, n, h, k, opts, a, log):
    restrict = opt_val(opts, "--restrict")
    rdepth = int(opt_val(opts, "--rdepth", 1))
    structural = "--structural" in opts
    table = maj_cnf.thr_size_table(os.path.join(CERTS, restrict)) if restrict else None
    nv, cl, meta = maj_cnf.build(n, h, k=k, restrict=table, rdepth=rdepth, structural=structural)
    comment = cube_prove.cnf_comment(meta["k"], n, h, restrict, rdepth, structural)
    lines = open(path).read().splitlines()
    base_want = lines[1].split()[2]
    body = cube_prove.clause_bytes(cl)
    base = cube_prove.cnf_bytes(nv, cl, [], comment, body)
    bad = 0
    if h16(base) != base_want:
        log(f"  base CNF hash {h16(base)} != recorded {base_want}"); return 1
    cubes_file = path[: -len(".cert")] + ".cubes"
    cubes = {}
    for line in open(cubes_file):
        tag, *lits = line.split()
        cubes[tag] = [int(x) for x in lits[:-1]]
    kids = {}
    for tag in cubes:
        if tag != "top":
            parent = tag.rsplit(".", 1)[0] if "." in tag else "top"
            kids.setdefault(parent, []).append(tag)
    rows = [l.split() for l in lines if l and not l.startswith("#") and l.split()[0] in ("cube", "cover")]
    leaves = []
    for kind, tag, st, solve, check, want, proof, *_checker in rows:
        lits = cubes[tag]
        extra = [[x] for x in lits]
        if kind == "cover":
            extra += [[-x for x in cubes[c]] for c in kids[tag]]
        b = cube_prove.cnf_bytes(nv, cl, extra, comment + f", {kind} {tag}", body)
        if h16(b) != want:
            log(f"  {kind} {tag}: CNF hash {h16(b)} != recorded {want}"); bad += 1
        elif st == "UNSAT":
            leaves.append((float(solve), kind, tag, extra))
    if a.cubes:
        pick = [x for x in leaves if a.solve is None or x[0] <= a.solve]
        random.Random(len(pick)).shuffle(pick)
        for solve, kind, tag, extra in pick[: a.cubes]:
            r = resolve(cube_prove.cnf_bytes(nv, cl, extra, comment + f", {kind} {tag}", body))
            if r != "ok":
                log(f"  {kind} {tag}: re-solve {r}"); bad += 1
            else:
                log(f"  {kind} {tag}: re-solved ({solve:.1f}s recorded), DRAT verified")
    return bad


def check_circuits(log):
    """Every circuits/THR<k>_<n>*.mm computes THR_k^n on all 2^n inputs; returns {(n, k): size}."""
    import itertools, re
    best = {}
    d = os.path.join(HERE, "circuits")
    for name in sorted(os.listdir(d)):
        m = re.match(r"THR(\d+)_(\d+)", name)
        if not m:
            continue
        k, n = int(m.group(1)), int(m.group(2))
        ops, out = [], None
        for line in open(os.path.join(d, name)):
            f = line.split()
            if f and f[0] in ("min", "max"):
                ops.append((f[0], int(f[1]), int(f[2]), int(f[3])))
            elif f and f[0] == "out":
                out = int(f[1])
        need, st = set(), [out]
        deps = {dd: (a, b) for _, dd, a, b in ops}
        while st:
            v = st.pop()
            if v >= n and v not in need:
                need.add(v); st += list(deps[v])
        for bits in itertools.product((0, 1), repeat=n):
            v = dict(enumerate(bits))
            for op, dd, a, b in ops:
                v[dd] = min(v[a], v[b]) if op == "min" else max(v[a], v[b])
            if v[out] != (sum(bits) >= k):
                log(f"{name}: WRONG on {bits}"); return None
        best[n, k] = min(best.get((n, k), 99), len(need))
        log(f"{name}: THR_{k}^{n} on all {2 ** n} inputs, {len(need)} live ops")
    return best


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--solve", type=float, default=None)
    ap.add_argument("--cubes", type=int, default=0)
    ap.add_argument("--only", nargs="*")
    a = ap.parse_args()
    total_bad = 0
    if not a.only:
        if check_circuits(print) is None:
            total_bad += 1
    for line in open(os.path.join(CERTS, "MANIFEST.txt")):
        line = line.split("#")[0].split()
        if not line:
            continue
        name, kind, n, h, k, *opts = line
        if a.only and name not in a.only:
            continue
        n = int(n); k = None if k == "-" else int(k)
        path = os.path.join(CERTS, name)
        msgs = []
        if kind == "cubes":
            bad = check_cubes(path, n, int(h), k, opts, a, msgs.append)
        else:
            bad = check_chain(path, n, k, opts, a, msgs.append)
        total_bad += bad
        print(f"{name}: {'OK' if not bad else f'{bad} problem(s)'}")
        for m in msgs:
            print(m)
    sys.exit(1 if total_bad else 0)


if __name__ == "__main__":
    main()
