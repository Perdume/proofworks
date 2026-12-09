#!/usr/bin/env python3
"""Cube-and-conquer refutation of "a fan-in-2 AND/OR circuit with exactly H gates computes THR_k^n".

The base CNF is maj_cnf.py's (same options). Cubes fix the operands and types of the first D
gates; every cube that unit propagation does not already refute gets its own CNF (base + the
cube's literals as unit clauses), solved by kissat --unsat with a DRAT proof that drat-trim
verifies (or, with --lrat, by CaDiCaL with an LRAT proof that lrat-check verifies).
A last CNF, base + one clause "not cube_i" per cube, shows the cubes cover every model of the
base; it is refuted the same way. All refuted => the base CNF is unsatisfiable.

usage: cube_prove.py N H OUTDIR [-k K] [--restrict FILE] [--rdepth R] [--depth D] [-j JOBS]
                     [--timeout S] [--sample M]   (--sample: solve M random cubes, no cover; a probe)
writes OUTDIR/<name>.cert (hashes, times, verdicts) and OUTDIR/<name>.cubes
"""
import argparse, hashlib, itertools, json, os, random, subprocess, sys, time
from multiprocessing import Pool

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import maj_cnf  # noqa: E402

CADICAL = os.environ.get("CADICAL", "/tmp/cadical/build/cadical")
LRATCHECK = os.environ.get("LRATCHECK", "/tmp/drat-trim/lrat-check")
KISSAT = os.environ.get("KISSAT", "/tmp/kissat/build/kissat")
DRATTRIM = os.environ.get("DRATTRIM", "/tmp/drat-trim/drat-trim")


def sha(path):
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()[:16]


def write_cnf(path, nvars, clauses, extra, comment):
    with open(path, "w") as f:
        f.write(f"c {comment}\np cnf {nvars} {len(clauses) + len(extra)}\n")
        f.write("".join(" ".join(map(str, c)) + " 0\n" for c in clauses))
        f.write("".join(" ".join(map(str, c)) + " 0\n" for c in extra))


def refute(job):
    """Solve one CNF with LRAT output and check it. Returns a result row."""
    tag, cnf, timeout, lrat = job
    prf = cnf[:-4] + (".lrat" if lrat else ".drat")
    cmd = ([CADICAL, "-q", "--lrat=true", "--binary=false", cnf, prf] if lrat
           else [KISSAT, "-q", "--unsat", cnf, prf])
    t0 = time.time()
    try:
        r = subprocess.run(cmd, capture_output=True, text=True, timeout=timeout)
        rc = r.returncode
    except subprocess.TimeoutExpired:
        rc = 124
    t1 = time.time()
    row = {"tag": tag, "rc": rc, "solve": round(t1 - t0, 2), "cnf": sha(cnf)}
    if rc == 20:
        if lrat:
            c = subprocess.run([LRATCHECK, cnf, prf], capture_output=True, text=True)
            ok = any(l.strip() == "c VERIFIED" for l in c.stdout.splitlines())
        else:
            c = subprocess.run([DRATTRIM, cnf, prf, "-t", "200000"], capture_output=True)
            ok = any(l.strip() == b"s VERIFIED" for l in c.stdout.replace(b"\r", b"\n").splitlines())
        row.update(check=round(time.time() - t1, 2), proof=sha(prf), verified=ok)
    if os.path.exists(prf):
        os.remove(prf)
    os.remove(cnf)
    return row


def enum_cubes(n, depth, meta, clauses, nvars):
    from pysat.solvers import Solver
    l, r, t = meta["l"], meta["r"], meta["t"]
    cubes = []
    with Solver(name="m22", bootstrap_with=clauses) as S:
        def rec(i, prefix):
            if i == n + depth:
                cubes.append(prefix)
                return
            for b in range(1, i):
                for a in range(0, b):
                    for ty in (0, 1):
                        lits = [l[i][a], r[i][b], t[i] if ty else -t[i]]
                        ok, _ = S.propagate(assumptions=prefix + lits)
                        if ok:
                            rec(i + 1, prefix + lits)
        rec(n, [])
    return cubes


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("n", type=int); ap.add_argument("h", type=int); ap.add_argument("out")
    ap.add_argument("-k", type=int)
    ap.add_argument("--restrict"); ap.add_argument("--rdepth", type=int, default=1)
    ap.add_argument("--depth", type=int, default=3)
    ap.add_argument("-j", type=int, default=os.cpu_count())
    ap.add_argument("--timeout", type=float, default=None)
    ap.add_argument("--sample", type=int, default=0)
    ap.add_argument("--seed", type=int, default=1)
    ap.add_argument("--lrat", action="store_true", help="CaDiCaL + LRAT instead of kissat + DRAT")
    a = ap.parse_args()
    os.makedirs(a.out, exist_ok=True)
    table = maj_cnf.thr_size_table(a.restrict) if a.restrict else None
    nvars, clauses, meta = maj_cnf.build(a.n, a.h, k=a.k, restrict=table, rdepth=a.rdepth)
    k = meta["k"]
    name = f"THR{k}_{a.n}_g{a.h}" + (f"_r{a.rdepth}" if table else "")
    base = os.path.join(a.out, name + "_base.cnf")
    comment = (f"THR_{k}^{a.n} exactly {a.h} gates, maj_cnf.py"
               + (f" --restrict {os.path.basename(a.restrict)} --rdepth {a.rdepth}" if table else ""))
    write_cnf(base, nvars, clauses, [], comment)
    base_sha = sha(base)
    t0 = time.time()
    cubes = enum_cubes(a.n, a.depth, meta, clauses, nvars)
    t_enum = time.time() - t0
    cfile = os.path.join(a.out, name + f"_d{a.depth}.cubes")
    with open(cfile, "w") as f:
        f.write("".join(" ".join(map(str, c)) + " 0\n" for c in cubes))
    print(f"{name}: base {base_sha}, {len(cubes)} cubes (depth {a.depth}) in {t_enum:.1f}s", flush=True)
    idx = list(range(len(cubes)))
    if a.sample:
        random.Random(a.seed).shuffle(idx)
        idx = sorted(idx[: a.sample])
    jobs = []
    for i in idx:
        p = os.path.join(a.out, f"{name}_c{i}.cnf")
        write_cnf(p, nvars, clauses, [[x] for x in cubes[i]], comment + f", cube {i}")
        jobs.append((f"cube{i}", p, a.timeout, a.lrat))
    if not a.sample:
        p = os.path.join(a.out, f"{name}_cover.cnf")
        write_cnf(p, nvars, clauses, [[-x for x in c] for c in cubes], comment + ", cover")
        jobs.append(("cover", p, a.timeout, a.lrat))
    rows = []
    t0 = time.time()
    with Pool(a.j) as pool:
        for row in pool.imap_unordered(refute, jobs):
            rows.append(row)
            st = {10: "SAT", 20: "UNSAT", 124: "TIMEOUT"}.get(row["rc"], f"rc{row['rc']}")
            print(f"[{time.time() - t0:8.1f}s] {row['tag']:>9} {st:7} {row['solve']:9.2f}s "
                  f"{'verified' if row.get('verified') else ''}", flush=True)
    rows.sort(key=lambda r: (r["tag"] == "cover", int(r["tag"][4:]) if r["tag"] != "cover" else 0))
    allok = (not a.sample) and all(r["rc"] == 20 and r.get("verified") for r in rows)
    cert = os.path.join(a.out, name + (f"_d{a.depth}.cert" if not a.sample else f"_d{a.depth}_sample.cert"))
    with open(cert, "w") as f:
        f.write(f"# {comment}: cube-and-conquer, research/medianet/exact/cube_prove.py --depth {a.depth}\n")
        f.write(f"# base_cnf_sha256 {base_sha}  cubes {len(cubes)}  cubes_sha256 {sha(cfile)}\n")
        f.write("# solver: " + ("cadical --lrat, lrat-check" if a.lrat else "kissat --unsat, drat-trim") + "\n")
        f.write("# columns: tag  status  solve_s  check_s  cnf_sha256  proof_sha256  checker\n")
        for r in rows:
            st = {10: "SAT", 20: "UNSAT", 124: "TIMEOUT"}.get(r["rc"], f"rc{r['rc']}")
            f.write(f"{r['tag']}  {st}  {r['solve']:.2f}  {r.get('check', '-')}  {r['cnf']}  "
                    f"{r.get('proof', '-')}  {'VERIFIED' if r.get('verified') else '-'}\n")
        tot = sum(r["solve"] for r in rows)
        f.write(f"# total solve {tot:.0f}s over {len(rows)} CNFs\n")
        if allok:
            f.write(f"THR_{k}^{a.n}: exactly {a.h} gates refuted (all cubes and cover UNSAT, proofs verified)\n")
    print(open(cert).read().splitlines()[-1])
    sys.exit(0 if allok or a.sample else 1)


if __name__ == "__main__":
    main()
