#!/usr/bin/env python3
"""Re-checks certs/SORT5_split.cert, the cube-and-conquer proof that M(5) >= 18 (prove_sort5_split.sh).

Each record line is one refuted formula:
  leaf  name  result  solve_s  proof_bytes  proof_sha256  check  check_s  cnf_sha256
leaf is 0..398 (split_cubes.py) or "cover" (the base formula with the negation of every leaf); cnf_sha256 is
the hash of the exact formula run_cubes_stream.sh solved ("p cnf" header, the base clauses, the cube's unit
clauses); check is lrat-check's verdict on the solver's LRAT proof.

Quick mode (seconds): rebuild the table, the base formula and the leaves as prove_sort5_split.sh does, compare
the base formula's hash with the record header, check that every leaf appears once with its name, UNSATISFIABLE
and VERIFIED, and that every formula hash matches the rebuilt formula.
--solve M: also re-solve the cover and the M fastest leaves with CaDiCaL (LRAT) and check the proofs with
lrat-check ($CADICAL, $LRAT_CHECK; defaults /tmp/cadical/build/cadical, /tmp/drat-trim/lrat-check).
--assemble OUT RESULTS.tsv...: write a record from run_cubes_stream.sh result files (any order, any split of the
leaves; the first UNSATISFIABLE VERIFIED line of each leaf wins) and list the leaves still open.

usage: check_split.py CERT [--solve M]
       check_split.py --assemble OUT RESULTS.tsv [RESULTS.tsv ...]"""
import hashlib, os, subprocess, sys, tempfile

here = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, here)


def rebuild(tmp):
    table = os.path.join(tmp, "table.txt")
    with open(table, "w") as f:
        for line in open(os.path.join(here, "fsearch", "TABLE.txt")):
            if line.startswith("#") or line.split()[:1] == ["5"] and line.split()[1] in ("10", "14", "15", "30"):
                continue
            f.write(line)
        f.write("5 10 13   # ranks 2,4: DRAT-certified part only (h <= 12 refuted)\n")
        f.write("5 14 15   # ranks 2,3,4: prove_sort5_lb17.sh\n")
    base, mp = os.path.join(tmp, "base.cnf"), os.path.join(tmp, "base.map")
    subprocess.run([sys.executable, os.path.join(here, "split_cnf.py"), "5", "15", table, base, "--rdepth", "2",
                    "--map", mp], check=True, stderr=subprocess.DEVNULL)
    import json
    import split_cubes
    leaves = split_cubes.leaves(json.load(open(mp)))
    return base, leaves


def formulas(base, leaves):
    """sha256 of every leaf formula and of the cover formula, as run_cubes_stream.sh builds them."""
    data = open(base, "rb").read()
    lines = data.split(b"\n")
    nv, nc = map(int, next(l for l in lines if l.startswith(b"p cnf")).split()[2:4])
    body = b"".join(l + b"\n" for l in lines if l and not l.startswith((b"c", b"p")))
    pre = {}
    out = []
    for _, units in leaves:
        k = len(units)
        if k not in pre:
            pre[k] = hashlib.sha256(f"p cnf {nv} {nc + k}\n".encode() + body)
        h = pre[k].copy()
        h.update("".join(f"{u} 0\n" for u in units).encode())
        out.append(h.hexdigest())
    neg = "".join(" ".join(str(-u) for u in units) + " 0\n" for _, units in leaves).encode()
    cover = f"p cnf {nv} {nc + len(leaves)}\n".encode() + body + neg
    return hashlib.sha256(data).hexdigest(), out, cover


def assemble(out, files):
    tmp = tempfile.mkdtemp()
    base, leaves = rebuild(tmp)
    bsha, _, _ = formulas(base, leaves)
    index = {name: i for i, (name, _) in enumerate(leaves)}
    best = {}
    for fn in files:
        for line in open(fn):
            f = line.rstrip("\n").split("\t")
            if len(f) != 9 or f[2] != "UNSATISFIABLE" or f[6] != "VERIFIED":
                continue
            name = f[1].split()
            if name and name[0].isdigit():   # run_cubes_stream.sh keeps the leaf index in the name column
                name = name[1:]
            name = " ".join(name)
            key = "cover" if name.startswith("cover") else index.get(name)
            if key is None:
                print("unknown cube:", f[1]); continue
            best.setdefault(key, [str(key), leaves[key][0] if key != "cover" else "-"] + f[2:])
    with open(out, "w") as g:
        g.write(f"# M(5) >= 18: split_cnf.py 5 15 (rdepth 2) refuted by cube-and-conquer, prove_sort5_split.sh\n")
        g.write(f"# base sha256 {bsha}\n")
        g.write("# leaf\tname\tresult\tsolve_s\tproof_bytes\tproof_sha256\tcheck\tcheck_s\tcnf_sha256\n")
        for key in list(range(len(leaves))) + ["cover"]:
            if key in best:
                g.write("\t".join(best[key]) + "\n")
    missing = [k for k in list(range(len(leaves))) + ["cover"] if k not in best]
    print(f"{len(best)} of {len(leaves) + 1} formulas refuted and verified; open: {missing}")
    return 0 if not missing else 1


def check(cert, solve):
    tmp = tempfile.mkdtemp()
    base, leaves = rebuild(tmp)
    bsha, shas, cover = formulas(base, leaves)
    hdr = [l for l in open(cert) if l.startswith("# base sha256 ")]
    ok = len(hdr) == 1 and hdr[0].split()[3] == bsha
    print(f"base formula sha256 {bsha[:16]}: {'matches the record' if ok else 'DIFFERS FROM THE RECORD'}")
    rec = {}
    for line in open(cert):
        if line.startswith("#"):
            continue
        f = line.rstrip("\n").split("\t")
        if f[0] in rec:
            print("duplicate line", f[0]); ok = False
        rec[f[0]] = f
    bad = []
    for i, (name, units) in enumerate(leaves):
        f = rec.get(str(i))
        if not f or f[1] != name or f[2] != "UNSATISFIABLE" or f[6] != "VERIFIED" or f[8] != shas[i]:
            bad.append(i)
    csha = hashlib.sha256(cover).hexdigest()
    f = rec.get("cover")
    cover_ok = bool(f) and f[2] == "UNSATISFIABLE" and f[6] == "VERIFIED" and f[8] == csha
    extra = set(rec) - {str(i) for i in range(len(leaves))} - {"cover"}
    ok &= not bad and cover_ok and not extra
    print(f"leaves: {len(leaves) - len(bad)} of {len(leaves)} UNSATISFIABLE, VERIFIED, formula hash matches"
          + (f"; bad {bad[:20]}" if bad else ""))
    print(f"cover (base + negation of all {len(leaves)} leaves): {'ok' if cover_ok else 'MISSING OR WRONG'}")
    solve_h = sum(float(r[3]) for r in rec.values()) / 3600
    print(f"solver time in the record: {solve_h:.1f} h (lrat-check reads the proof while it is written); "
          f"proof bytes {sum(int(r[4]) for r in rec.values()):,}")
    if solve:
        cad = os.environ.get("CADICAL", "/tmp/cadical/build/cadical")
        lrat = os.environ.get("LRAT_CHECK", "/tmp/drat-trim/lrat-check")
        data = open(base).read().split("\n")
        nv, nc = map(int, next(l for l in data if l.startswith("p cnf")).split()[2:4])
        body = "".join(l + "\n" for l in data if l and not l.startswith(("c", "p")))
        order = sorted(range(len(leaves)), key=lambda i: float(rec[str(i)][3]) if str(i) in rec else 1e18)[:solve]
        jobs = [("cover", cover.decode())] + [
            (str(i), f"p cnf {nv} {nc + len(leaves[i][1])}\n" + body + "".join(f"{u} 0\n" for u in leaves[i][1]))
            for i in order]
        for key, text in jobs:
            cnf, prf = os.path.join(tmp, "f.cnf"), os.path.join(tmp, "f.lrat")
            open(cnf, "w").write(text)
            r = subprocess.run([cad, "-q", "--lrat", "--no-binary", cnf, prf], capture_output=True, text=True)
            v = subprocess.run([lrat, cnf, prf], capture_output=True, text=True).stdout
            good = "s UNSATISFIABLE" in r.stdout and "c VERIFIED" in v.splitlines()
            print(f"re-solved {key}: {'UNSATISFIABLE, VERIFIED' if good else 'FAILED'}")
            ok &= good
            os.remove(prf)
    print("SORT5_split.cert: OK" if ok else "SORT5_split.cert: FAILED")
    return 0 if ok else 1


if __name__ == "__main__":
    if sys.argv[1] == "--assemble":
        sys.exit(assemble(sys.argv[2], sys.argv[3:]))
    m = int(sys.argv[sys.argv.index("--solve") + 1]) if "--solve" in sys.argv else 0
    sys.exit(check(sys.argv[1], m))
