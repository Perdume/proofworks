#!/usr/bin/env python3
"""Re-check the certificate records in certs/ against the encoder in this directory.

For every record listed in certs/MANIFEST.txt this regenerates each CNF the record names (chain
steps, the satisfiable step of a THR record, the base CNF, every cube and every cover CNF of a
cube-and-conquer record) and compares its sha256 with the recorded one, so a record can only
pass if it was made by the encoder as committed. It must also hold every refutation its claim
needs: each h < G of a chain (a step done by cubes names its cube record), and of a cube record
the cover of the top cubes and each cube, refuted itself or split into sub-cubes that are all
refuted and have their own cover. The sizes for fewer inputs that an encoding counts on
(--restrict TABLE) must be proved by other records of the manifest, or be the n - 1 of
LEMMAS.md L3. With --solve T it also re-solves, with a fresh DRAT proof checked by drat-trim,
every step whose recorded solve time is at most T seconds, and with --cubes N it re-solves N
random cubes (recorded time <= T) of each cube record.

A full run starts with --self-check: copies of committed records with a row missing, and a table
with a size that nothing proves, must fail.

usage: check_certs.py [--solve T] [--cubes N] [--only NAME ...] | --self-check
"""
import argparse, hashlib, os, random, shutil, subprocess, sys, tempfile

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


def read_manifest():
    """{record: (kind, n, G or h, k, maj_cnf.py options)} in the order of certs/MANIFEST.txt."""
    out = {}
    for line in open(os.path.join(CERTS, "MANIFEST.txt")):
        line = line.split("#")[0].split()
        if line:
            name, kind, n, g, k, *opts = line
            out[name] = (kind, int(n), int(g), None if k == "-" else int(k), opts)
    return out


def check_chain(path, n, goal, k, opts, manifest, a, log):
    """(number of problems, what the record proves): every h < goal is refuted."""
    bad, refuted, by_cubes = 0, set(), ""
    for line in open(path):
        f = line.split()
        if not f or f[0].startswith("#") or not f[0].isdigit() or len(f) < 5:
            continue
        h, st, want = int(f[0]), f[1], f[4]
        if st not in ("UNSAT", "SAT"):
            continue
        if f[5:7] == ["cubes", "VERIFIED"]:   # refuted by its own cube record, which the manifest lists
            if manifest.get(f[7]) != ("cubes", n, h, k, opts) or cube_base(os.path.join(CERTS, f[7])) != want:
                log(f"  h={h}: {f[7]} is not a cube record of this formula in the manifest"); bad += 1
            refuted.add(h); by_cubes += f", h = {h} by {f[7]}"; continue
        if st == "UNSAT" and f[6:] == ["s", "VERIFIED"]:
            refuted.add(h)
        b = maj_cnf_bytes(n, h, k, opts)
        if h16(b) != want:
            log(f"  h={h}: CNF hash {h16(b)} != recorded {want}"); bad += 1; continue
        if a.solve is not None and st == "UNSAT" and float(f[2]) <= a.solve:
            r = resolve(b)
            if r != "ok":
                log(f"  h={h}: re-solve {r}"); bad += 1
    gaps = [f"h = {h}" for h in range(1, goal) if h not in refuted]
    if gaps:
        log(f"  not refuted: {', '.join(gaps)}; the bound {goal} needs every h < {goal}"); bad += len(gaps)
    return bad, f"every h < {goal} refuted{by_cubes}"


def cube_base(path):
    """The base CNF hash in the header of a cube record."""
    return open(path).read().splitlines()[1].split()[2]


def open_parts(status, kids, tag="top"):
    """The refutations a cube record lacks below `tag`. A cube is closed when it is refuted, or when it
    is SPLIT, all its sub-cubes are closed and `cover <tag>` is refuted (the sub-cubes are all its
    cases); `top` is the base formula, split into the top cubes."""
    out = [] if status.get(("cover", tag)) == "UNSAT" else [f"cover {tag}"]
    for c in kids.get(tag, []):
        if status.get(("cube", c)) == "SPLIT":
            out += open_parts(status, kids, c)
        elif status.get(("cube", c)) != "UNSAT":
            out.append(f"cube {c}")
    return out


def check_cubes(path, n, h, k, opts, a, log):
    """(number of problems, what the record proves): h is refuted by a complete tree of cubes and covers."""
    restrict = opt_val(opts, "--restrict")
    rdepth = int(opt_val(opts, "--rdepth", 1))
    structural = "--structural" in opts
    table = maj_cnf.thr_size_table(os.path.join(CERTS, restrict)) if restrict else None
    nv, cl, meta = maj_cnf.build(n, h, k=k, restrict=table, rdepth=rdepth, structural=structural)
    comment = cube_prove.cnf_comment(meta["k"], n, h, restrict, rdepth, structural)
    lines = open(path).read().splitlines()
    base_want = cube_base(path)
    body = cube_prove.clause_bytes(cl)
    base = cube_prove.cnf_bytes(nv, cl, [], comment, body)
    bad = 0
    if h16(base) != base_want:
        log(f"  base CNF hash {h16(base)} != recorded {base_want}"); return 1, ""
    cubes_file = path[: -len(".cert")] + ".cubes"
    if h16(open(cubes_file, "rb").read()) != lines[1].split()[-1]:
        log("  the .cubes file is not the one in the header (cubes_sha256)"); bad += 1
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
    leaves, status = [], {}
    for kind, tag, st, solve, check, want, proof, *_checker in rows:
        status[kind, tag] = st if st != "UNSAT" or proof != "-" else "no proof"
        lits = cubes[tag]
        extra = [[x] for x in lits]
        if kind == "cover":
            extra += [[-x for x in cubes[c]] for c in kids.get(tag, [])]
        b = cube_prove.cnf_bytes(nv, cl, extra, comment + f", {kind} {tag}", body)
        if h16(b) != want:
            log(f"  {kind} {tag}: CNF hash {h16(b)} != recorded {want}"); bad += 1
        elif st == "UNSAT":
            leaves.append((float(solve), kind, tag, extra))
    gaps = open_parts(status, kids)
    if gaps:
        log(f"  not refuted: {', '.join(gaps[:10])}{f' and {len(gaps) - 10} more' if len(gaps) > 10 else ''}"); bad += len(gaps)
    if a.cubes:
        pick = [x for x in leaves if a.solve is None or x[0] <= a.solve]
        random.Random(len(pick)).shuffle(pick)
        for solve, kind, tag, extra in pick[: a.cubes]:
            r = resolve(cube_prove.cnf_bytes(nv, cl, extra, comment + f", {kind} {tag}", body))
            if r != "ok":
                log(f"  {kind} {tag}: re-solve {r}"); bad += 1
            else:
                log(f"  {kind} {tag}: re-solved ({solve:.1f}s recorded), DRAT verified")
    count = [sum(key[0] == kind and st == "UNSAT" for key, st in status.items()) for kind in ("cube", "cover")]
    return bad, f"h = {h} refuted by {count[0]} cubes and {count[1]} cover{'s' if count[1] > 1 else ''}"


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


def unproved_sizes(opts, manifest):
    """The lines "s(k,n) >= size" of the --restrict table that no record of the manifest proves for THR_k^n
    or its dual (LEMMAS.md L2). The encoder uses them for fewer inputs than its own, so this is no circle."""
    proved = {}
    for kind, n, g, k, o in manifest.values():
        if kind != "cubes" and {x for x in o if x.startswith("--")} <= {"--restrict", "--rdepth", "--structural"}:
            k = k or (n + 1) // 2
            for j in (k, n + 1 - k):
                proved[n, j] = max(g, proved.get((n, j), 0))
    table = opt_val(opts, "--restrict")
    sizes = maj_cnf.thr_size_table(os.path.join(CERTS, table)) if table else {}
    return [f"s({k},{n}) >= {size}" for (n, k), size in sizes.items()
            if size > (n - 1 if k in (1, n) else proved.get((n, k), 0))]


def check_record(name, manifest, a, log, certs=CERTS):
    kind, n, g, k, opts = manifest[name]
    path = os.path.join(certs, name)
    if kind == "cubes":
        bad, proves = check_cubes(path, n, g, k, opts, a, log)
    else:
        bad, proves = check_chain(path, n, g, k, opts, manifest, a, log)
    guesses = unproved_sizes(opts, manifest)
    if guesses:
        log(f"  {opt_val(opts, '--restrict')}: no record proves {', '.join(guesses)}")
    return bad + len(guesses), proves


# Rows whose absence leaves a claim unproved: a cube, the cover of the top cubes, a split cube, one
# of its sub-cubes, its cover, a step of a chain, a chain step done by cubes.
HOLES = [("THR3_6_g13_r1s_d3.cert", ["cube  c17  ", "cover  top  "]),
         ("THR3_6_g13_r1s_d3.cert", ["cube  c17  "]),
         ("THR3_6_g13_r1s_d3.cert", ["cover  top  "]),
         ("THR3_6_g14_r1s_d3.cert", ["cube  c4  "]),
         ("THR3_6_g14_r1s_d3.cert", ["cube  c4.0.1  "]),
         ("THR3_6_g14_r1s_d3.cert", ["cover  c4.0  "]),
         ("MAJ5_lb10.cert", ["7  UNSAT  "]),
         ("THR3_6.cert", ["13  UNSAT  "])]


def self_check(manifest, log):
    """Copies of the committed records with these rows missing must fail, and so must a table with a
    size that nothing proves; returns how many do not."""
    accepted = 0
    quick = argparse.Namespace(solve=None, cubes=0)
    for name, rows in HOLES:
        with tempfile.TemporaryDirectory() as d:
            for f in (name, name[: -len(".cert")] + ".cubes"):
                if os.path.exists(os.path.join(CERTS, f)):
                    shutil.copy(os.path.join(CERTS, f), d)
            lines = open(os.path.join(d, name)).read().splitlines(True)
            left = [l for l in lines if not l.startswith(tuple(rows))]
            assert len(lines) - len(left) == len(rows), f"{name} has no row for each of {rows}"
            open(os.path.join(d, name), "w").writelines(left)
            msgs = []
            bad, _ = check_record(name, manifest, quick, msgs.append, d)
        what = f"self-check: {name} without {' and '.join(' '.join(r.split()[:2]) for r in rows)}"
        log(f"{what}: {'refused, ' + msgs[-1].strip() if bad else 'ACCEPTED, though it proves nothing'}")
        accepted += not bad
    with tempfile.TemporaryDirectory() as d:
        table = os.path.join(d, "table.txt")
        text = open(os.path.join(CERTS, "table7_s15.txt")).read()
        assert "\n6 3 15\n" in text
        open(table, "w").write(text.replace("\n6 3 15\n", "\n6 3 16\n"))
        guesses = unproved_sizes(["--restrict", table], manifest)
    log("self-check: table7_s15.txt with 16 for s(3,6): "
        + (f"refused, no record proves {', '.join(guesses)}" if guesses else "ACCEPTED, though nothing proves it"))
    return accepted + (not guesses)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--solve", type=float, default=None)
    ap.add_argument("--cubes", type=int, default=0)
    ap.add_argument("--only", nargs="*")
    ap.add_argument("--self-check", action="store_true")
    a = ap.parse_args()
    manifest = read_manifest()
    unknown = [x for x in a.only or [] if x not in manifest]
    if unknown:
        ap.error(f"not in certs/MANIFEST.txt: {' '.join(unknown)}")
    total_bad = 0
    if a.self_check or not a.only:
        total_bad += self_check(manifest, print)
    if a.self_check:
        sys.exit(1 if total_bad else 0)
    if not a.only:
        if check_circuits(print) is None:
            total_bad += 1
    for name in manifest:
        if a.only and name not in a.only:
            continue
        msgs = []
        bad, proves = check_record(name, manifest, a, msgs.append)
        total_bad += bad
        print(f"{name}: {f'OK, {proves}' if not bad else f'{bad} problem(s)'}")
        for m in msgs:
            print(m)
    sys.exit(1 if total_bad else 0)


if __name__ == "__main__":
    main()
