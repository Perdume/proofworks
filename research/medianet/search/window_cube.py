#!/usr/bin/env python3
"""window_cube: decide "can this window be done with g ops?" by cube-and-conquer (OP-08).

A window here is a single-output convex piece of a min/max program, given by the 0-1 patterns
its inputs take on the care set and the output value each pattern needs (resynth.window_io +
resynth3.Care.analyze). The question is the one of synth2.synth_exact: is there an AND/OR
circuit with exactly g gates, no dead gate and no two equal values on the patterns? Each rule
holds for every minimum circuit, so refuting every g below the window's size proves the window
optimal for the values it reads, and one satisfying g gives a smaller program at once.

Additions over synth2 (every one keeps at least one circuit of each size, so a refutation is
still a refutation):
  * input symmetry: when swapping window inputs i < j maps the pattern table onto itself, the
    first gate that reads j comes no earlier than the first gate that reads i (lex-leader
    argument of maj_cnf.py: in the lexicographically smallest (relabeling, topological
    order) both colex and this rule hold; relabeling j -> i lowers the key of the first gate
    that reads j and keeps every earlier key);
  * read counting: 2g operand slots, every essential input and every gate but the output read
    at least once, so at most 2g - (e + g - 1) slots re-read a node.
Cubes fix the operands and types of the first D gates (unit-propagation filtered, as in
exact/cube_prove.py); a cover CNF (base + no cube) shows the cubes are exhaustive.

usage:
  window_cube.py suffix PROGRAM.mm L G OUTDIR [--depth D] [-j J] [--timeout S] [--proof lrat|drat|none]
  window_cube.py spec SPEC.json G OUTDIR ...      (SPEC: {"m":.., "patterns":[[0,1,..],..], "out":[0/1,..]})

Every SAT answer is decoded, checked on the window patterns, spliced into the program and
checked on the whole care set (carebits); the smaller program is written to OUTDIR/found_*.mm.
"""
import argparse, hashlib, itertools, json, os, subprocess, sys, time
from multiprocessing import Pool

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)

KISSAT = os.environ.get("KISSAT", "/tmp/kissat/build/kissat")
CADICAL = os.environ.get("CADICAL", "/tmp/cadical/build/cadical")
DRATTRIM = os.environ.get("DRATTRIM", "/tmp/drat-trim/drat-trim")
LRATCHECK = os.environ.get("LRATCHECK", "/tmp/drat-trim/lrat-check")


def sha(path):
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()[:16]


# ----------------------------------------------------------------------------- specs
def spec_suffix(prog_path, L):
    from resynth3 import Care
    from resynth import SSA, parse, window_io
    p = parse(open(prog_path).read())
    s = SSA.from_prog(p)
    care = Care(p.n, p.pre, int(os.environ.get("THREADS", "2")))
    assert care.eval(s)
    users = s.users()
    N = len(s.ops)
    win = list(range(s.n + N - L, s.n + N))
    ins, outs = window_io(s, users, win)
    assert outs == [s.out], outs
    pats, allowed = care.analyze(ins, outs)
    out = []
    for al in allowed:
        assert len(al) == 1
        out.append(list(al)[0][0])
    return {"m": len(ins), "patterns": [[int(b) for b in pt] for pt in pats], "out": out,
            "ins": ins, "prog": prog_path, "L": L}


def symmetries(spec):
    """Pairs (i, j), i < j, whose transposition maps the (pattern -> output) table onto itself."""
    m = spec["m"]
    table = {tuple(p): o for p, o in zip(spec["patterns"], spec["out"])}
    pairs = []
    for i, j in itertools.combinations(range(m), 2):
        ok = True
        for p, o in table.items():
            q = list(p)
            q[i], q[j] = q[j], q[i]
            if table.get(tuple(q)) != o:
                ok = False
                break
        if ok:
            pairs.append((i, j))
    return pairs


def essential(spec):
    """Inputs every correct circuit reads: two patterns differing only there, other outputs."""
    table = {tuple(p): o for p, o in zip(spec["patterns"], spec["out"])}
    ess = []
    for a in range(spec["m"]):
        for p, o in table.items():
            if p[a] == 0:
                q = p[:a] + (1,) + p[a + 1:]
                if q in table and table[q] != o:
                    ess.append(a)
                    break
    return ess


# ----------------------------------------------------------------------------- encoding
def encode(spec, g, sym=True, reread=True):
    m, P = spec["m"], len(spec["patterns"])
    pats, outv = spec["patterns"], spec["out"]
    top = [0]

    def new():
        top[0] += 1
        return top[0]

    cl = []
    N = m + g
    gates = range(m, N)
    l = {i: {a: new() for a in range(i - 1)} for i in gates}
    r = {i: {b: new() for b in range(1, i)} for i in gates}
    t = {i: new() for i in gates}
    x = {i: [new() for _ in range(P)] for i in gates}

    def val(node, p):
        return bool(pats[p][node]) if node < m else x[node][p]

    def amo(vs):
        if len(vs) <= 6:
            for a_, b_ in itertools.combinations(vs, 2):
                cl.append([-a_, -b_])
            return
        s = [new() for _ in vs[:-1]]
        cl.append([-vs[0], s[0]])
        for j in range(1, len(vs) - 1):
            cl.append([-vs[j], s[j]]); cl.append([-s[j - 1], s[j]]); cl.append([-vs[j], -s[j - 1]])
        cl.append([-vs[-1], -s[-1]])

    for i in gates:
        lv, rv = list(l[i].values()), list(r[i].values())
        cl.append(lv); amo(lv)
        cl.append(rv); amo(rv)
        for a, la in l[i].items():
            for b, rb in r[i].items():
                if b <= a:
                    cl.append([-la, -rb])
        for p in range(P):
            Lv, Rv = new(), new()
            for a, la in l[i].items():
                v = val(a, p)
                if isinstance(v, bool):
                    cl.append([-la, Lv if v else -Lv])
                else:
                    cl.append([-la, -Lv, v]); cl.append([-la, Lv, -v])
            for b, rb in r[i].items():
                v = val(b, p)
                if isinstance(v, bool):
                    cl.append([-rb, Rv if v else -Rv])
                else:
                    cl.append([-rb, -Rv, v]); cl.append([-rb, Rv, -v])
            y, ti = x[i][p], t[i]
            cl += [[ti, -y, Lv], [ti, -y, Rv], [ti, y, -Lv, -Rv], [-ti, y, -Lv], [-ti, y, -Rv], [-ti, -y, Lv, Rv]]
    # colex order of adjacent independent gates: key (b, a, t) strictly increasing
    for i in gates:
        j = i + 1
        if j >= N:
            break
        for v, rjv in r[j].items():
            if v == i:
                continue
            for w, riw in r[i].items():
                if w > v:
                    cl.append([-rjv, -riw])
            if v in r[i]:
                riv = r[i][v]
                for u, lju in l[j].items():
                    for w, liw in l[i].items():
                        if w > u:
                            cl.append([-rjv, -riv, -lju, -liw])
                    if u in l[i]:
                        cl.append([-rjv, -riv, -lju, -l[i][u], -t[i]])
                        cl.append([-rjv, -riv, -lju, -l[i][u], t[j]])
    # output = last gate
    for p in range(P):
        cl.append([x[N - 1][p] if outv[p] else -x[N - 1][p]])
    # no dead gates
    for i in gates:
        if i < N - 1:
            cl.append([l[j][i] for j in gates if j > i + 1 and i in l[j]] + [r[j][i] for j in gates if j > i])
    ess = essential(spec)
    for a in ess:
        cl.append([l[j][a] for j in gates if a in l[j]] + [r[j][a] for j in gates if a in r[j]])
    # distinct values
    for i in gates:
        cl.append(list(x[i]))
        cl.append([-v for v in x[i]])
        for a in range(i):
            ds = []
            for p in range(P):
                va = val(a, p)
                if isinstance(va, bool):
                    ds.append(-x[i][p] if va else x[i][p])
                else:
                    d = new()
                    cl.append([-d, x[i][p], va]); cl.append([-d, -x[i][p], -va])
                    ds.append(d)
            cl.append(ds)
    pairs = symmetries(spec) if sym else []
    if pairs:
        U = {}
        for j in sorted(set(itertools.chain(*pairs))):
            prev = None
            for i in gates:
                u = new()
                here = ([l[i][j]] if j in l[i] else []) + ([r[i][j]] if j in r[i] else [])
                for h_ in here:
                    cl.append([-h_, u])
                if prev is not None:
                    cl.append([-prev, u])
                cl.append([-u] + here + ([prev] if prev is not None else []))
                U[j, i] = u
                prev = u
        for a, b in pairs:
            for i in gates:
                cl.append([-U[b, i], U[a, i]])
    if reread:
        K = 2 * g - (len(ess) + g - 1)
        Z = []
        for v in range(N - 1):
            seen = None
            for i in gates:
                if i <= v:
                    continue
                rd = ([l[i][v]] if v in l[i] else []) + ([r[i][v]] if v in r[i] else [])
                if not rd:
                    continue
                if seen is not None:
                    for h_ in rd:
                        z = new()
                        cl.append([-h_, -seen, z])
                        Z.append(z)
                nseen = new()
                for h_ in rd:
                    cl.append([-h_, nseen])
                if seen is not None:
                    cl.append([-seen, nseen])
                seen = nseen
        if K < 0:
            cl.append([])
        elif K == 0:
            for z in Z:
                cl.append([-z])
        else:
            S = [[new() for _ in range(K)] for _ in Z]
            for j, z in enumerate(Z):
                cl.append([-z, S[j][0]])
                if j > 0:
                    for q in range(K):
                        cl.append([-S[j - 1][q], S[j][q]])
                    for q in range(1, K):
                        cl.append([-z, -S[j - 1][q - 1], S[j][q]])
                    cl.append([-z, -S[j - 1][K - 1]])
    meta = {"m": m, "g": g, "l": l, "r": r, "t": t, "sym": pairs, "essential": ess}
    return top[0], cl, meta


def decode(meta, model):
    ms = set(v for v in model if v > 0)
    ops = []
    for i in range(meta["m"], meta["m"] + meta["g"]):
        a = [k for k, v in meta["l"][i].items() if v in ms][0]
        b = [k for k, v in meta["r"][i].items() if v in ms][0]
        ops.append(("max" if meta["t"][i] in ms else "min", a, b))
    return ops


def check_window(spec, ops):
    m = spec["m"]
    for p, o in zip(spec["patterns"], spec["out"]):
        v = list(p)
        for kind, a, b in ops:
            v.append(max(v[a], v[b]) if kind == "max" else min(v[a], v[b]))
        if v[-1] != o:
            return False
    return True


def splice_suffix(spec, ops, outdir, tag):
    """Replace the last L ops of the program by `ops`, check on the full care set, write .mm."""
    from resynth3 import Care
    from resynth import SSA, parse
    p = parse(open(spec["prog"]).read())
    s = SSA.from_prog(p)
    N, L, m, ins = len(s.ops), spec["L"], spec["m"], spec["ins"]
    base = s.n + N - L
    newops = list(s.ops[: N - L])
    for kind, a, b in ops:
        def mp(x):
            return ins[x] if x < m else base + (x - m)
        newops.append((kind, mp(a), mp(b)))
    s2 = SSA(s.n, newops, base + len(ops) - 1, s.pre)
    care = Care(p.n, p.pre, int(os.environ.get("THREADS", "2")))
    ok = care.eval(s2)
    prog = s2.to_prog(f"{p.name}-suffix{L}-{len(ops)}", [f"OP-08 window_cube.py suffix {L} -> {len(ops)} ({tag})"])
    path = os.path.join(outdir, f"found_suffix{L}_g{len(ops)}_{tag}.mm")
    with open(path, "w") as f:
        f.write(prog.to_text())
    return ok, path


# ----------------------------------------------------------------------------- cubes and jobs
class Cuber:
    def __init__(self, meta, clauses):
        from pysat.solvers import Solver
        self.meta = meta
        self.S = Solver(name="m22", bootstrap_with=clauses)

    def extend(self, prefix):
        m, l, r, t = self.meta["m"], self.meta["l"], self.meta["r"], self.meta["t"]
        i = m + len(prefix) // 3
        out = []
        if i not in l:
            return out
        for b in range(1, i):
            for a in range(0, b):
                for ty in (0, 1):
                    lits = [l[i][a], r[i][b], t[i] if ty else -t[i]]
                    ok, _ = self.S.propagate(assumptions=prefix + lits)
                    if ok:
                        out.append(prefix + lits)
        return out

    def cubes(self, depth):
        level = [[]]
        for _ in range(depth):
            level = [c for p in level for c in self.extend(p)]
        return level


CTX = {}


def run_job(job):
    tag, path, extra, timeout, proof = job
    with open(path, "wb") as f:
        f.write(f"c {CTX['comment']}, {tag}\np cnf {CTX['nvars']} {CTX['ncl'] + len(extra)}\n".encode())
        f.write(CTX["body"])
        f.write("".join(" ".join(map(str, c)) + " 0\n" for c in extra).encode())
    prf = path[:-4] + (".lrat" if proof == "lrat" else ".drat")
    if proof == "lrat":
        cmd = [CADICAL, "-q", "--lrat=true", "--binary=false", path, prf]
    elif proof == "drat":
        cmd = [KISSAT, "-q", path, prf]
    else:
        cmd = [KISSAT, "-q", path]
    t0 = time.time()
    model = None
    try:
        res = subprocess.run(cmd, capture_output=True, text=True, timeout=timeout)
        rc = res.returncode
        if rc == 10:
            model = [int(x) for ln in res.stdout.splitlines() if ln.startswith("v ")
                     for x in ln[2:].split() if x != "0"]
    except subprocess.TimeoutExpired:
        rc = 124
    row = {"tag": tag, "rc": rc, "solve": round(time.time() - t0, 2), "cnf": sha(path)}
    if rc == 20 and proof != "none":
        t1 = time.time()
        if proof == "lrat":
            c = subprocess.run([LRATCHECK, path, prf], capture_output=True, text=True)
            ok = any(ln.strip() == "c VERIFIED" for ln in c.stdout.splitlines())
        else:
            c = subprocess.run([DRATTRIM, path, prf, "-t", "200000"], capture_output=True)
            ok = any(ln.strip() == b"s VERIFIED" for ln in c.stdout.replace(b"\r", b"\n").splitlines())
        row.update(check=round(time.time() - t1, 2), proof=sha(prf), verified=ok)
    if os.path.exists(prf):
        os.remove(prf)
    os.remove(path)
    if model is not None:
        row["model"] = model
    return row


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("mode", choices=["suffix", "spec"])
    ap.add_argument("args", nargs="+")
    ap.add_argument("--depth", type=int, default=2)
    ap.add_argument("-j", type=int, default=4)
    ap.add_argument("--timeout", type=float, default=None)
    ap.add_argument("--proof", choices=["lrat", "drat", "none"], default="lrat")
    ap.add_argument("--no-sym", action="store_true")
    ap.add_argument("--no-reread", action="store_true")
    ap.add_argument("--dump", action="store_true", help="write the base CNF and the cubes, solve nothing")
    a = ap.parse_args()
    if a.mode == "suffix":
        prog, L, g, out = a.args[0], int(a.args[1]), int(a.args[2]), a.args[3]
        spec = spec_suffix(prog, L)
        name = f"{os.path.basename(prog)[:-3]}_suffix{L}_g{g}"
    else:
        spec = json.load(open(a.args[0]))
        g, out = int(a.args[1]), a.args[2]
        name = f"{os.path.basename(a.args[0])[:-5]}_g{g}"
    os.makedirs(out, exist_ok=True)
    nvars, cls, meta = encode(spec, g, sym=not a.no_sym, reread=not a.no_reread)
    comment = (f"window_cube.py {a.mode} {name}: m={spec['m']} patterns={len(spec['patterns'])} exactly {g} gates,"
               f" sym={meta['sym']} reread={not a.no_reread}")
    base = os.path.join(out, name + "_base.cnf")
    body = "".join(" ".join(map(str, c)) + " 0\n" for c in cls).encode()
    with open(base, "wb") as f:
        f.write(f"c {comment}\np cnf {nvars} {len(cls)}\n".encode() + body)
    print(f"{name}: m={spec['m']} P={len(spec['patterns'])} essential={meta['essential']} sym={meta['sym']} "
          f"vars={nvars} clauses={len(cls)} base={sha(base)}", flush=True)
    t0 = time.time()
    cuber = Cuber(meta, cls)
    cubes = cuber.cubes(a.depth)
    print(f"{len(cubes)} cubes at depth {a.depth} ({time.time() - t0:.1f}s)", flush=True)
    cfile = os.path.join(out, name + f"_d{a.depth}.cubes")
    with open(cfile, "w") as f:
        for i, c in enumerate(cubes):
            f.write(f"c{i}  " + " ".join(map(str, c)) + " 0\n")
    if a.dump:
        return
    CTX.update(nvars=nvars, ncl=len(cls), body=body, comment=comment)
    jobs = [(f"cube:c{i}", os.path.join(out, f"{name}_c{i}.cnf"), [[x] for x in c], a.timeout, a.proof)
            for i, c in enumerate(cubes)]
    jobs.append(("cover:top", os.path.join(out, f"{name}_cover.cnf"), [[-x for x in c] for c in cubes], a.timeout, a.proof))
    journal = open(os.path.join(out, name + f"_d{a.depth}.journal"), "a")
    found = []
    stat = {}
    t_start = time.time()
    with Pool(a.j) as pool:
        for row in pool.imap_unordered(run_job, jobs):
            st = {10: "SAT", 20: "UNSAT", 124: "TIMEOUT"}.get(row["rc"], f"rc{row['rc']}")
            if st == "UNSAT" and a.proof != "none" and not row.get("verified"):
                st = "UNSAT-UNCHECKED"
            row["status"] = st
            stat[st] = stat.get(st, 0) + 1
            model = row.pop("model", None)
            journal.write(json.dumps(row) + "\n"); journal.flush()
            print(f"[{time.time() - t_start:8.1f}s] {row['tag']:>14} {st:8} {row['solve']:8.2f}s"
                  + (f" (+{row['check']}s check)" if "check" in row else ""), flush=True)
            if st == "SAT":
                ops = decode(meta, model)
                okw = check_window(spec, ops)
                msg = f"SAT {row['tag']}: window check {okw}: {ops}"
                if okw and a.mode == "suffix":
                    okp, path = splice_suffix(spec, ops, out, row["tag"].split(":")[1])
                    msg += f"; full care-set check {okp}; wrote {path}"
                print(msg, flush=True)
                found.append(msg)
                pool.terminate()
                break
    print(f"summary {name}: {stat}, wall {time.time() - t_start:.0f}s"
          + (f"; FOUND {found}" if found else ""), flush=True)
    if not found and stat.get("UNSAT", 0) == len(jobs):
        print(f"{name}: exactly {g} gates refuted (all {len(cubes)} cubes and the cover UNSAT, proofs verified)")


if __name__ == "__main__":
    main()
