#!/usr/bin/env python3
"""Cube-and-conquer for the symmetric Ramsey formulas of sym_campaign.py, with
a certificate that `ramsey cube-check` verifies.

    python3 research/ramsey/cube.py solve  --n 43 --p 3 --k 10 --degree --sb2 --dir D --budget 570
    python3 research/ramsey/cube.py status --dir D
    python3 research/ramsey/cube.py pack   --dir D --out cert.cubes && xz -9 cert.cubes

`solve` keeps a decision tree over the orbit variables in D/tree.json. A leaf
is either refuted by unit propagation from the formula, refuted by CaDiCaL on
the formula plus the cube literals as unit clauses (its DRAT proof goes to
D/leaves/<id>.drat), or, when the solver runs out of its time limit, split on
the variable that a one-step lookahead ranks best. The state is written after
every event, so the command can be stopped at any time and run again.

`pack` writes the certificate that `ramsey cube-check` reads: each leaf's
cube as a `c cube L1 .. Lm 0` line followed by its DRAT refutation of the
formula plus those units (`0` alone for a leaf refuted by propagation). The
checker rebuilds the formula from its parameters, checks every section, and
checks that the cubes are the leaves of a complete decision tree.

(Weakening every lemma by the negated cube gives one plain DRAT proof instead,
but a forward checker then re-propagates the cube for every lemma: for 5:4
that was over 10 minutes against 22 s for the per-cube check.)

Requires python-sat.
"""
import argparse
import json
import os
import subprocess
import sys
import time

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import sym_campaign  # noqa: E402
import sym_cnf_ref  # noqa: E402

BIN = sym_campaign.BIN


# ---------------------------------------------------------------- state

def load(d):
    with open(os.path.join(d, "tree.json")) as fh:
        return json.load(fh)


def save(d, st):
    tmp = os.path.join(d, "tree.json.tmp")
    with open(tmp, "w") as fh:
        json.dump(st, fh)
    os.replace(tmp, os.path.join(d, "tree.json"))


def init(a):
    os.makedirs(os.path.join(a.dir, "leaves"), exist_ok=True)
    if os.path.exists(os.path.join(a.dir, "tree.json")):
        return load(a.dir)
    opts = sym_campaign.options(a.degree, 2 if a.sb2 else a.sb)
    dimacs = subprocess.run([BIN, "sym-cnf", str(a.n), str(a.s), str(a.t), str(a.p), str(a.k)] + opts,
                            check=True, capture_output=True, text=True).stdout
    nv, cls = sym_campaign.parse_dimacs(dimacs)
    ne, nv2, cls2 = sym_cnf_ref.build(a.n, a.p, a.k, (18, 24) if a.degree else None, s=a.s, t=a.t,
                                      sb=2 if a.sb2 else a.sb)
    norm = lambda cs: sorted(tuple(sorted(c)) for c in cs)  # noqa: E731
    if nv != nv2 or norm(cls) != norm(cls2):
        sys.exit("generators disagree")
    with open(os.path.join(a.dir, "formula.cnf"), "w") as fh:
        fh.write(dimacs)
    st = {"n": a.n, "s": a.s, "t": a.t, "p": a.p, "k": a.k, "opts": opts, "orbit_vars": ne,
          "vars": nv, "clauses": len(cls), "leaf_limit": a.leaf_limit, "next_id": 1,
          # node id -> {"cube": [...], "state": open|running|split|up|unsat, "children": [...]}
          "nodes": {"0": {"cube": [], "state": "open", "tries": 0}}}
    save(a.dir, st)
    return st


# ---------------------------------------------------------------- lookahead

class Prop:
    """Unit propagation on the formula through PySAT (Glucose 4)."""

    def __init__(self, cnf_path):
        from pysat.solvers import Solver
        with open(cnf_path) as fh:
            self.nv, cls = sym_campaign.parse_dimacs(fh.read())
        self.s = Solver(name="glucose4", bootstrap_with=cls)

    def up(self, assumptions):
        ok, lits = self.s.propagate(assumptions=assumptions, phase_saving=0)
        return ok, lits

    def split_var(self, cube, orbit_vars):
        ok, base = self.up(cube)
        if not ok:
            return None, "conflict"
        fixed = {abs(x) for x in base}
        best, best_score = None, -1
        for v in range(1, orbit_vars + 1):
            if v in fixed:
                continue
            okp, lp = self.up(cube + [v])
            okn, ln = self.up(cube + [-v])
            if not okp or not okn:
                # One side fails by propagation: splitting here makes that side a free leaf.
                return v, "failed-literal"
            score = (len(lp) - len(base) + 1) * (len(ln) - len(base) + 1)
            if score > best_score:
                best, best_score = v, score
        return best, best_score


# ---------------------------------------------------------------- solving

def worker(cnf_path, cube, seed, proof_path):
    import random
    from pysat.solvers import Solver
    with open(cnf_path) as fh:
        nv, cls = sym_campaign.parse_dimacs(fh.read())
    cls += [[x] for x in cube]
    random.Random(seed).shuffle(cls)
    s = Solver(name="cadical195", bootstrap_with=cls, with_proof=True)
    if s.solve():
        print("SAT " + " ".join(str(x) for x in s.get_model()), flush=True)
        return
    with open(proof_path + ".tmp", "w") as fh:
        for line in s.get_proof():
            fh.write(line)
            fh.write("\n")
    os.replace(proof_path + ".tmp", proof_path)
    print("UNSAT", flush=True)


def solve(a):
    st = init(a)
    d = a.dir
    cnf = os.path.join(d, "formula.cnf")
    prop = Prop(cnf)
    nodes = st["nodes"]
    for nd in nodes.values():
        if nd["state"] == "running":
            nd["state"] = "open"
    deadline = time.time() + a.budget
    running = {}  # id -> (Popen, start, limit)
    log = open(os.path.join(d, "log.jsonl"), "a")

    def event(**kw):
        kw["t"] = round(time.time(), 1)
        log.write(json.dumps(kw) + "\n")
        log.flush()

    def split(nid):
        nd = nodes[nid]
        v, why = prop.split_var(nd["cube"], st["orbit_vars"])
        if v is None:
            nd["state"] = "up"
            return
        kids = []
        for lit in (v, -v):
            cid = str(st["next_id"])
            st["next_id"] += 1
            ok, _ = prop.up(nd["cube"] + [lit])
            nodes[cid] = {"cube": nd["cube"] + [lit], "state": "open" if ok else "up", "tries": 0}
            kids.append(cid)
        nd["state"] = "split"
        nd["children"] = kids
        event(ev="split", id=nid, var=v, why=why, kids=[nodes[c]["state"] for c in kids])

    # Pre-split to the requested depth.
    changed = True
    while changed:
        changed = False
        for nid in list(nodes):
            nd = nodes[nid]
            if nd["state"] == "open" and len(nd["cube"]) < a.depth:
                split(nid)
                changed = True
    save(d, st)

    while True:
        # Reap finished workers.
        for nid in list(running):
            pr, t0, lim = running[nid]
            nd = nodes[nid]
            rc = pr.poll()
            el = time.time() - t0
            if rc is None and el < lim and time.time() < deadline:
                continue
            if rc is None:
                pr.kill()
                pr.wait()
                del running[nid]
                if el >= lim:
                    nd["tries"] += 1
                    nd["spent"] = round(nd.get("spent", 0) + el, 1)
                    event(ev="timeout", id=nid, depth=len(nd["cube"]), s=round(el, 1))
                    if nd["tries"] >= a.tries:
                        split(nid)
                    else:
                        nd["state"] = "open"
                else:
                    nd["state"] = "open"  # budget over; try again next run
                save(d, st)
                continue
            out = pr.stdout.read()
            del running[nid]
            line = (out.strip().splitlines() or ["ERROR"])[-1]
            nd["spent"] = round(nd.get("spent", 0) + el, 1)
            if line.startswith("UNSAT"):
                nd["state"] = "unsat"
                nd["proof_bytes"] = os.path.getsize(os.path.join(d, "leaves", nid + ".drat"))
                event(ev="unsat", id=nid, depth=len(nd["cube"]), s=round(el, 1))
            elif line.startswith("SAT"):
                nd["state"] = "sat"
                nd["model"] = line
                event(ev="SAT", id=nid)
                save(d, st)
                print("SAT in cube", nid, flush=True)
            else:
                nd["state"] = "open"
                event(ev="error", id=nid, out=out[-300:])
            save(d, st)
        if time.time() >= deadline:
            break
        # Start new workers.
        todo = sorted((nid for nid, nd in nodes.items() if nd["state"] == "open"),
                      key=lambda x: (len(nodes[x]["cube"]), int(x)))
        while todo and len(running) < a.jobs:
            nid = todo.pop(0)
            nd = nodes[nid]
            nd["state"] = "running"
            lim = a.leaf_limit * (2 ** nd["tries"])
            seed = nd["tries"] + 1
            pr = subprocess.Popen([sys.executable, os.path.abspath(__file__), "--worker", cnf,
                                   json.dumps(nd["cube"]), str(seed), os.path.join(d, "leaves", nid + ".drat")],
                                  stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True)
            running[nid] = (pr, time.time(), lim)
        if not running:
            break
        time.sleep(0.5)
    for nid, (pr, _, _) in running.items():
        pr.kill()
        pr.wait()
        nodes[nid]["state"] = "open"
    save(d, st)
    status(a)


def status(a):
    st = load(a.dir)
    cnt = {}
    for nd in st["nodes"].values():
        cnt[nd["state"]] = cnt.get(nd["state"], 0) + 1
    leaves = [nd for nd in st["nodes"].values() if nd["state"] in ("up", "unsat", "open", "running", "sat")]
    depth = max(len(nd["cube"]) for nd in leaves) if leaves else 0
    spent = sum(nd.get("spent", 0) for nd in st["nodes"].values())
    done = all(nd["state"] in ("split", "up", "unsat") for nd in st["nodes"].values())
    print(json.dumps({"p": st["p"], "k": st["k"], "nodes": len(st["nodes"]), "states": cnt, "max_depth": depth,
                      "cpu_s": round(spent), "complete": done}), flush=True)
    return done


# ---------------------------------------------------------------- packing

def pack(a):
    """Write the certificate: for each leaf a `c cube L.. 0` header and its proof."""
    st = load(a.dir)
    nodes = st["nodes"]
    bad = [nid for nid, nd in nodes.items() if nd["state"] not in ("split", "up", "unsat")]
    if bad:
        sys.exit(f"tree not complete: {len(bad)} nodes open")
    stats = {"cubes": 0, "up_cubes": 0, "proof_bytes": 0}
    with open(a.out, "w") as out:
        stack = ["0"]
        while stack:
            nid = stack.pop()
            nd = nodes[nid]
            if nd["state"] == "split":
                stack.extend(reversed(nd["children"]))
                continue
            stats["cubes"] += 1
            out.write("c cube " + " ".join(map(str, nd["cube"] + [0])) + "\n")
            if nd["state"] == "up":
                stats["up_cubes"] += 1
                out.write("0\n")
                continue
            with open(os.path.join(a.dir, "leaves", nid + ".drat")) as fh:
                for line in fh:
                    out.write(line)
            stats["proof_bytes"] += nd["proof_bytes"]
    print(json.dumps(stats), flush=True)


def main():
    if len(sys.argv) > 1 and sys.argv[1] == "--worker":
        worker(sys.argv[2], json.loads(sys.argv[3]), int(sys.argv[4]), sys.argv[5])
        return
    ap = argparse.ArgumentParser()
    ap.add_argument("cmd", choices=["solve", "status", "pack"])
    ap.add_argument("--dir", required=True)
    ap.add_argument("--n", type=int, default=43)
    ap.add_argument("--s", type=int, default=5)
    ap.add_argument("--t", type=int, default=5)
    ap.add_argument("--p", type=int)
    ap.add_argument("--k", type=int)
    ap.add_argument("--degree", action="store_true")
    ap.add_argument("--sb", action="store_true")
    ap.add_argument("--sb2", action="store_true")
    ap.add_argument("--depth", type=int, default=0, help="split every cube to this depth before solving")
    ap.add_argument("--leaf-limit", type=float, default=60.0, help="solver limit per leaf attempt (doubles per retry)")
    ap.add_argument("--tries", type=int, default=1, help="attempts per leaf before it is split")
    ap.add_argument("--jobs", type=int, default=4)
    ap.add_argument("--budget", type=float, default=570.0, help="wall-clock seconds for this run")
    ap.add_argument("--out")
    a = ap.parse_args()
    if a.cmd == "solve":
        solve(a)
    elif a.cmd == "status":
        status(a)
    else:
        pack(a)


if __name__ == "__main__":
    main()
