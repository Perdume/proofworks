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
import argparse, collections, hashlib, itertools, json, os, random, subprocess, sys, time
from multiprocessing import Pool

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import maj_cnf  # noqa: E402

CADICAL = os.environ.get("CADICAL", "/tmp/cadical/build/cadical")
LRATCHECK = os.environ.get("LRATCHECK", "/tmp/drat-trim/lrat-check")
KISSAT = os.environ.get("KISSAT", "/tmp/kissat/build/kissat")
DRATTRIM = os.environ.get("DRATTRIM", "/tmp/drat-trim/drat-trim")
SOLVER_OF = {"drat-trim": "kissat --unsat + drat-trim", "lrat-check": "cadical --lrat + lrat-check"}


def sha(path):
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()[:16]


def clause_bytes(clauses):
    return "".join(" ".join(map(str, c)) + " 0\n" for c in clauses).encode()


def cnf_bytes(nvars, clauses, extra, comment, body=None):
    """DIMACS bytes of base clauses + extra; `body` = clause_bytes(clauses), if already known."""
    return (f"c {comment}\np cnf {nvars} {len(clauses) + len(extra)}\n".encode()
            + (clause_bytes(clauses) if body is None else body) + clause_bytes(extra))


def write_cnf(path, nvars, clauses, extra, comment, body=None):
    with open(path, "wb") as f:
        f.write(cnf_bytes(nvars, clauses, extra, comment, body))


def cnf_comment(k, n, h, restrict, rdepth, structural):
    return (f"THR_{k}^{n} exactly {h} gates, maj_cnf.py"
            + (f" --restrict {os.path.basename(restrict)} --rdepth {rdepth}" if restrict else "")
            + (" --structural" if structural else ""))


CTX = {}   # nvars, clauses, comment, body (clause bytes): set before the worker pool forks


def refute(job):
    """Write one CNF (base + extra clauses), solve it with a proof, check the proof."""
    tag, cnf, timeout, lrat, extra = job
    write_cnf(cnf, CTX["nvars"], CTX["clauses"], extra, CTX["comment"] + f", {tag.replace(':', ' ')}",
              CTX["body"])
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
        row.update(check=round(time.time() - t1, 2), proof=sha(prf), verified=ok,
                   checker="lrat-check" if lrat else "drat-trim")
    if os.path.exists(prf):
        os.remove(prf)
    os.remove(cnf)
    return row


class Cuber:
    """Unit-propagation-filtered enumeration of operand/type choices, one gate at a time."""

    def __init__(self, n, meta, clauses):
        from pysat.solvers import Solver
        self.n, self.l, self.r, self.t = n, meta["l"], meta["r"], meta["t"]
        self.S = Solver(name="m22", bootstrap_with=clauses)

    def extend(self, prefix):
        i = self.n + len(prefix) // 3
        out = []
        if i not in self.l:
            return out
        for b in range(1, i):
            for a in range(0, b):
                for ty in (0, 1):
                    lits = [self.l[i][a], self.r[i][b], self.t[i] if ty else -self.t[i]]
                    ok, _ = self.S.propagate(assumptions=prefix + lits)
                    if ok:
                        out.append(prefix + lits)
        return out

    def cubes(self, depth):
        level = [[]]
        for _ in range(depth):
            level = [c for p in level for c in self.extend(p)]
        return level


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("n", type=int); ap.add_argument("h", type=int); ap.add_argument("out")
    ap.add_argument("-k", type=int)
    ap.add_argument("--restrict"); ap.add_argument("--rdepth", type=int, default=1)
    ap.add_argument("--structural", action="store_true")
    ap.add_argument("--depth", type=int, default=3)
    ap.add_argument("-j", type=int, default=os.cpu_count())
    ap.add_argument("--timeout", type=float, default=None)
    ap.add_argument("--split", type=float, default=None,
                    help="a cube still open after this many seconds is split on the next gate "
                         "(its sub-cubes plus a cover proof replace it)")
    ap.add_argument("--max-depth", type=int, default=8)
    ap.add_argument("--sample", type=int, default=0)
    ap.add_argument("--seed", type=int, default=1)
    ap.add_argument("--lrat", action="store_true", help="CaDiCaL + LRAT instead of kissat + DRAT")
    ap.add_argument("--resume", action="store_true", help="keep finished jobs from OUT/<name>.journal")
    a = ap.parse_args()
    os.makedirs(a.out, exist_ok=True)
    table = maj_cnf.thr_size_table(a.restrict) if a.restrict else None
    nvars, clauses, meta = maj_cnf.build(a.n, a.h, k=a.k, restrict=table, rdepth=a.rdepth,
                                         structural=a.structural)
    k = meta["k"]
    name = f"THR{k}_{a.n}_g{a.h}" + (f"_r{a.rdepth}" if table else "") + ("s" if a.structural else "")
    base = os.path.join(a.out, name + "_base.cnf")
    comment = cnf_comment(k, a.n, a.h, a.restrict, a.rdepth, a.structural)
    write_cnf(base, nvars, clauses, [], comment)
    base_sha = sha(base)
    t0 = time.time()
    cuber = Cuber(a.n, meta, clauses)
    cubes = cuber.cubes(a.depth)
    t_enum = time.time() - t0
    cfile = os.path.join(a.out, name + f"_d{a.depth}.cubes")
    print(f"{name}: base {base_sha}, {len(cubes)} cubes (depth {a.depth}) in {t_enum:.1f}s", flush=True)

    allcubes = {}          # tag -> literals (every cube ever created, for the cubes file)
    status = {}            # tag -> "UNSAT" (verified) | "SPLIT" | other
    children = {}          # tag -> list of sub-cube tags
    rows = []
    CTX.update(nvars=nvars, clauses=clauses, comment=comment, body=clause_bytes(clauses))
    pool = Pool(a.j)
    pending = [0]
    t_start = time.time()
    journal = os.path.join(a.out, name + f"_d{a.depth}.journal")
    done_jobs = set()

    def submit(kind, tag, lits, subs, timeout):
        if (kind, tag) in done_jobs:
            return
        p = os.path.join(a.out, f"{name}_{tag}.cnf")
        if kind == "cube":
            extra = [[x] for x in lits]
        else:                                   # cover of `lits` by `subs`
            extra = [[x] for x in lits] + [[-x for x in c] for c in subs]
        pending[0] += 1
        pool.apply_async(refute, ((f"{kind}:{tag}", p, timeout, a.lrat, extra),), callback=done)

    results = []

    def done(row):
        results.append(row)

    def register_split(tag):
        lits = allcubes[tag]
        subs = cuber.extend(lits)
        ctags = []
        for j, c in enumerate(subs):
            ct = f"{tag}.{j}"
            allcubes[ct] = c
            ctags.append(ct)
        children[tag] = ctags
        return subs, ctags

    def handle(row, replay=False):
        kind, tag = row["tag"].split(":", 1)
        if replay:
            st = row["status"]
        else:
            st = {10: "SAT", 20: "UNSAT", 124: "TIMEOUT"}.get(row["rc"], f"rc{row['rc']}")
            if st == "UNSAT" and not row.get("verified"):
                st = "UNSAT-UNCHECKED"
            lits = allcubes.get(tag, [])
            if kind == "cube" and st == "TIMEOUT" and a.split and len(lits) // 3 < a.max_depth and not a.sample:
                st = "SPLIT"
        if kind == "cube" and st == "SPLIT":
            subs, ctags = register_split(tag)
            if not replay:
                submit("cover", tag, allcubes[tag], subs, None)
                for ct in ctags:
                    submit("cube", ct, allcubes[ct], None,
                           None if (len(allcubes[ct]) // 3 >= a.max_depth) else a.split)
        row["status"] = st
        row["kind"] = kind
        if kind == "cube":
            status[tag] = st
        else:
            status["cover:" + tag] = st
        if st in ("UNSAT", "SPLIT"):
            done_jobs.add((kind, tag))
        rows.append(row)
        if not replay:
            with open(journal, "a") as jf:
                jf.write(json.dumps(row) + "\n")
            print(f"[{time.time() - t_start:8.1f}s] {kind:5} {tag:>14} {st:8} {row['solve']:9.2f}s"
                  + (f" (+{row.get('check', 0)}s check)" if 'check' in row else ""), flush=True)

    idx = list(range(len(cubes)))
    if a.sample:
        random.Random(a.seed).shuffle(idx)
        idx = sorted(idx[: a.sample])
    for i in idx:
        allcubes[f"c{i}"] = cubes[i]
    allcubes["top"] = []
    if a.resume and os.path.exists(journal):
        old_rows = [json.loads(l) for l in open(journal) if l.strip()]
        for row in old_rows:                  # parents come before their children in the journal
            if row["status"] in ("UNSAT", "SPLIT"):
                handle(row, replay=True)
        print(f"resumed {len(rows)} finished jobs from {os.path.basename(journal)}", flush=True)
    elif os.path.exists(journal):
        os.remove(journal)
    for i in idx:
        submit("cube", f"c{i}", cubes[i], None, a.split or a.timeout)
    if not a.sample:
        submit("cover", "top", [], cubes, None)
    for tag in list(children):                # open work under splits found in the journal
        submit("cover", tag, allcubes[tag], [allcubes[c] for c in children[tag]], None)
        for ct in children[tag]:
            if ct not in children:
                submit("cube", ct, allcubes[ct], None,
                       None if (len(allcubes[ct]) // 3 >= a.max_depth) else a.split)
    while pending[0]:
        while results:
            row = results.pop(0)
            pending[0] -= 1
            handle(row)
        time.sleep(0.2)
    pool.close(); pool.join()

    with open(cfile, "w") as f:
        for tag in sorted(allcubes, key=lambda t: [int(x) if x.isdigit() else -1 for x in t.lstrip("c").replace("top", "-1").split(".")]):
            f.write(tag + "  " + " ".join(map(str, allcubes[tag])) + " 0\n")

    def resolved(tag):
        st = status.get(tag)
        if st == "UNSAT":
            return True
        if st == "SPLIT":
            return status.get("cover:" + tag) == "UNSAT" and all(resolved(c) for c in children[tag])
        return False

    allok = (not a.sample) and status.get("cover:top") == "UNSAT" and all(resolved(f"c{i}") for i in range(len(cubes)))
    cert = os.path.join(a.out, name + (f"_d{a.depth}.cert" if not a.sample else f"_d{a.depth}_sample.cert"))
    with open(cert, "w") as f:
        f.write(f"# {comment}: cube-and-conquer, research/medianet/exact/cube_prove.py --depth {a.depth}"
                + (f" --split {a.split:g} --max-depth {a.max_depth}" if a.split else "") + "\n")
        f.write(f"# base_cnf_sha256 {base_sha}  cubes {len(cubes)} (+{len(allcubes) - len(cubes) - 1} from splits)"
                f"  cubes_sha256 {sha(cfile)}\n")
        used = collections.Counter(r.get("checker", "drat-trim") for r in rows if "check" in r)
        f.write("# solver: " + (", ".join(f"{SOLVER_OF[c]} ({used[c]} proofs)" for c in sorted(used)) if used
                                else SOLVER_OF["lrat-check" if a.lrat else "drat-trim"]) + "\n")
        f.write("# a SPLIT cube is replaced by its sub-cubes <tag>.<j> plus 'cover <tag>' (cube AND no sub-cube)\n")
        f.write("# columns: kind  tag  status  solve_s  check_s  cnf_sha256  proof_sha256  checker\n")
        def key(r):
            t = r["tag"].split(":", 1)[1]
            return (t == "top", [int(x) for x in t.lstrip("c").split(".")] if t != "top" else [], r["kind"] == "cover")
        for r in sorted(rows, key=key):
            f.write(f"{r['kind']}  {r['tag'].split(':', 1)[1]}  {r['status']}  {r['solve']:.2f}  {r.get('check', '-')}  "
                    f"{r['cnf']}  {r.get('proof', '-')}  "
                    f"{r.get('checker', 'drat-trim') if 'check' in r else '-'}\n")
        tot = sum(r["solve"] for r in rows)
        f.write(f"# total solve {tot:.0f}s over {len(rows)} CNFs, wall {time.time() - t_start:.0f}s on {a.j} jobs\n")
        if allok:
            f.write(f"THR_{k}^{a.n}: exactly {a.h} gates refuted (all cubes and covers UNSAT, proofs verified)\n")
        elif not a.sample:
            f.write(f"THR_{k}^{a.n}: exactly {a.h} gates NOT refuted\n")
    print(open(cert).read().splitlines()[-1])
    sys.exit(0 if allok or a.sample else 1)


if __name__ == "__main__":
    main()
