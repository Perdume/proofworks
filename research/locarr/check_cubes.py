#!/usr/bin/env python3
"""Re-checks a cube-and-conquer record (research/locarr/k13n12/results.tsv).

Each line of the record is one solved piece of the split of encode_la.py k N:
  split  index  cols  base  result  solve_s  proof_bytes  proof_sha256  check  check_s  cnf_sha256
split is d2 or d3 (cubes.py depth, its numbering), base is plain (encode_la.py k N) or minrow
(encode_la.py k N --minrow); cnf_sha256 is the hash of the exact formula run_cubes.sh solved
(base clauses + the cube's unit clauses). The line "cover - - plain ..." is the proof that
the depth-3 cubes cover the base formula (cubes.py cover.cnf).

Quick mode (seconds): regenerate both base formulas and the depth-2 and depth-3 cube lists,
compare them with the hashes in the record header, check that every line's columns are the
cube with that index, rebuild every solved formula and compare its SHA-256, then count how
many depth-3 cubes are closed (solved themselves, or their depth-2 parent is) and print the
open ones per parent.
--solve M: also re-solve the cover and the M fastest UNSAT lines with CaDiCaL (LRAT) and check the proofs
with lrat-check ($CADICAL, $LRAT_CHECK; defaults /tmp/cadical/build/cadical,
/tmp/drat-trim/lrat-check). A record without a verified cover line fails: closed cubes prove
nothing about the cases they may miss.

--write-open FILE: write the open cubes as a cubes.txt for run_cubes.sh (to resume).

usage: check_cubes.py results.tsv [--solve M] [--write-open FILE]
"""
import hashlib
import os
import subprocess
import sys
import tempfile
import time

here = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, here)
import cubes as cubemod  # noqa: E402


def base_cnf(k, N, minrow, path):
    cmd = [sys.executable, os.path.join(here, "encode_la.py"), str(k), str(N), "-o", path]
    if minrow:
        cmd.append("--minrow")
    subprocess.run(cmd, check=True)
    data = open(path, "rb").read()
    lines = data.split(b"\n")
    hdr = next(l for l in lines if l.startswith(b"p cnf"))
    nv, nc = map(int, hdr.split()[2:4])
    body = b"".join(l + b"\n" for l in lines if l and not l.startswith(b"c") and not l.startswith(b"p"))
    return hashlib.sha256(data).hexdigest(), nv, nc, body


def cover_cnf(base_path_data, n3_units):
    """cubes.py cover.cnf: the base formula and the negation of every depth-3 cube."""
    lines = base_path_data.decode().split("\n")
    hdr_i = next(i for i, l in enumerate(lines) if l.startswith("p cnf"))
    nv, nc = map(int, lines[hdr_i].split()[2:4])
    body = "\n".join(l for l in lines[hdr_i + 1 :] if l) + "\n"
    comments = "\n".join(lines[:hdr_i]) + "\n"
    neg = "".join(" ".join(str(-u) for u in us) + " 0\n" for us in n3_units)
    n = len(n3_units)
    return (comments + f"c cover: base and the negation of all {n} cubes\np cnf {nv} {nc + n}\n" + body + neg).encode()


def units_of(cols, k, N):
    return [(1 + r * k + c) * (1 if cols[c][r] else -1) for r in range(N) for c in range(len(cols))]


def cube_cnf(base, units):
    _, nv, nc, body = base
    return f"p cnf {nv} {nc + len(units)}\n".encode() + body + "".join(f"{u} 0\n" for u in units).encode()


def cube_sha256(base, units, cache):
    """SHA-256 of cube_cnf(base, units) without building it: the header and the base clauses
    are hashed once per (base, number of units) and the hash state is copied for each cube."""
    _, nv, nc, body = base
    key = (id(base), len(units))
    if key not in cache:
        h = hashlib.sha256(f"p cnf {nv} {nc + len(units)}\n".encode())
        h.update(body)
        cache[key] = h
    h = cache[key].copy()
    h.update("".join(f"{u} 0\n" for u in units).encode())
    return h.hexdigest()


def colstr(cols):
    return " ".join("".join(map(str, c)) for c in cols)


def main():
    path = sys.argv[1]
    solve = int(sys.argv[sys.argv.index("--solve") + 1]) if "--solve" in sys.argv else 0
    head, rows = {}, []
    for line in open(path, encoding="utf-8"):
        if line.startswith("#"):
            if "=" in line:
                key, val = line[1:].strip().split("=", 1)
                head[key.strip()] = val.strip()
            continue
        if not line.strip() or line.startswith("split\t"):
            continue
        rows.append(line.rstrip("\n").split("\t"))
    k, N = int(head["k"]), int(head["N"])
    fail = 0
    tmp = tempfile.mkdtemp(prefix="locarr-cubes-")
    bases, raw = {}, {}
    for name, minrow in (("plain", False), ("minrow", True)):
        p = os.path.join(tmp, name + ".cnf")
        bases[name] = base_cnf(k, N, minrow, p)
        raw[name] = open(p, "rb").read()
        os.remove(p)
        if bases[name][0] != head[f"base_{name}_sha256"]:
            print(f"FAIL base {name}: {bases[name][0][:16]} != recorded {head[f'base_{name}_sha256'][:16]}")
            fail += 1
    lists = {d: cubemod.cubes(k, N, d) for d in (2, 3)}
    for d in (2, 3):
        txt = "".join(f"{i} {colstr(c)}\n" for i, c in enumerate(lists[d])).encode()
        got = hashlib.sha256(txt).hexdigest()
        if got != head[f"cubes_d{d}_sha256"] or len(lists[d]) != int(head[f"cubes_d{d}"]):
            print(f"FAIL depth-{d} cube list: {len(lists[d])} cubes, hash {got[:16]}")
            fail += 1
    closed2, closed3, cover = set(), set(), None
    work = []  # (solve_s, split, index, base): formulas are rebuilt only for --solve
    hcache = {}
    for r in rows:
        split, idx, cols, base, result = r[0], r[1], r[2], r[3], r[4]
        if split == "cover":
            data = cover_cnf(raw[base], [units_of(c, k, N) for c in lists[3]])
            if hashlib.sha256(data).hexdigest() != r[10]:
                print(f"FAIL cover: formula hash differs from the recorded {r[10][:16]}")
                fail += 1
                continue
            if result == "UNSATISFIABLE" and r[8] == "VERIFIED":
                cover = "UNSAT, LRAT verified"
                work.append((-1.0, "cover", 0, base))
            continue
        d, i = int(split[1]), int(idx)
        if colstr(lists[d][i]) != cols:
            print(f"FAIL {split} {i}: columns {cols} are not cube {i} ({colstr(lists[d][i])})")
            fail += 1
            continue
        if cube_sha256(bases[base], units_of(lists[d][i], k, N), hcache) != r[10]:
            print(f"FAIL {split} {i}: formula hash differs from the recorded {r[10][:16]}")
            fail += 1
            continue
        if result == "UNSATISFIABLE" and r[8] == "VERIFIED":
            (closed2 if d == 2 else closed3).add(i)
            work.append((float(r[5]), split, i, base))
        elif result == "SATISFIABLE":
            print(f"NOTE {split} {i}: SATISFIABLE, an array exists")
    parent = {colstr(c[:2]): j for j, c in enumerate(lists[2])}
    open3 = [i for i, c in enumerate(lists[3]) if i not in closed3 and parent[colstr(c[:2])] not in closed2]
    by_parent = {}
    for i in open3:
        p = parent[colstr(lists[3][i][:2])]
        by_parent[p] = by_parent.get(p, 0) + 1
    n3 = len(lists[3])
    print(f"k={k} N={N}: depth-2 prefixes {len(lists[2])}, depth-3 cubes {n3}; cover proof: {cover or 'none'}")
    print(f"closed: {len(closed3)} depth-3 cubes solved, {len(closed2)} depth-2 prefixes solved "
          f"({n3 - len(open3) - len(closed3)} more depth-3 cubes closed through them); open: {len(open3)} of {n3}")
    print("open cubes per depth-2 prefix: " + (", ".join(f"{p}:{c}" for p, c in sorted(by_parent.items())) or "none"))
    if "--write-open" in sys.argv:
        # a cubes.txt of the open cubes only, for run_cubes.sh (collect_cubes.py maps them back)
        with open(sys.argv[sys.argv.index("--write-open") + 1], "w") as f:
            for j, i in enumerate(open3):
                us = units_of(lists[3][i], k, N)
                f.write(f"{j} {colstr(lists[3][i])} | " + " ".join(map(str, us)) + "\n")
        print(f"wrote the {len(open3)} open cubes to {sys.argv[sys.argv.index('--write-open') + 1]}")
    if solve and cover is None:
        print("FAIL cover: the record has no verified proof that the cubes cover every case")
        fail += 1
    elif solve:
        cadical = os.environ.get("CADICAL", "/tmp/cadical/build/cadical")
        lrat = os.environ.get("LRAT_CHECK", "/tmp/drat-trim/lrat-check")
        for secs, split, i, base in sorted(work, key=lambda w: w[0])[: solve + (cover is not None)]:
            if split == "cover":
                data = cover_cnf(raw[base], [units_of(c, k, N) for c in lists[3]])
            else:
                data = cube_cnf(bases[base], units_of(lists[int(split[1])][i], k, N))
            cnf, proof = os.path.join(tmp, "c.cnf"), os.path.join(tmp, "c.lrat")
            open(cnf, "wb").write(data)
            t0 = time.time()
            out = subprocess.run([cadical, "-q", "--lrat", "--no-binary", cnf, proof], capture_output=True, text=True)
            t1 = time.time()
            ok = "s UNSATISFIABLE" in out.stdout
            chk = subprocess.run([lrat, cnf, proof], capture_output=True, text=True)
            ok = ok and "c VERIFIED" in chk.stdout.replace("\r", "").splitlines()
            print(f"{'ok  ' if ok else 'FAIL'} {split} {i} ({base}): CaDiCaL {t1 - t0:.1f}s, lrat-check {time.time() - t1:.1f}s")
            fail += 0 if ok else 1
            os.remove(cnf)
            os.remove(proof)
    os.rmdir(tmp)
    if fail:
        sys.exit(1)
    print("gate: cube record consistent" + (f", {solve} cubes re-solved and proof-checked" if solve else ""))


if __name__ == "__main__":
    main()
