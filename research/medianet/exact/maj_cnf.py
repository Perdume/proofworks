#!/usr/bin/env python3
"""Exact-synthesis CNF for "is there a fan-in-2 AND/OR circuit with exactly g gates computing MAJ_n?"

By the 0-1 principle, a min/max straight-line program returns the median of n values for every
input iff the same program read as an AND/OR circuit computes MAJ_n (threshold k = (n+1)/2) on
0-1 inputs. Monotonicity lets us check only the two weight slices k-1 and k: a monotone function
that agrees with MAJ_n there agrees everywhere. So the care set is C(n,k-1) + C(n,k) rows.

Encoding (separate left/right operand selectors, operand-value auxiliaries):
  l[i][a], r[i][b]  one-hot operand choice of gate i, a < b < i
  t[i]              gate type, 0 = AND (min), 1 = OR (max)
  L[i][row], R[i][row], x[i][row]   operand values and gate value on each care row

Symmetry breaking and pruning, every rule keeps at least one optimal circuit:
  * first gate is AND(x0, x1)        (input symmetry of MAJ_n plus self-duality AND<->OR)
  * no dead gates                    (a minimal circuit has none)
  * colex order of adjacent independent gates: if gate i+1 does not read gate i then
    (b_i, a_i, t_i) <lex (b_{i+1}, a_{i+1}, t_{i+1})       (Knuth 7.1.2 normal chains)
  * input order: input j is first read no later than input j+1 (inputs are interchangeable)
  * --distinct: no two nodes agree on every care row and no gate is constant on the care set
    (a minimal circuit has no such pair: replacing one by the other keeps a monotone circuit
    that is right on the slices, hence computes MAJ_n, with fewer gates)

Because rules such as --distinct exclude padded circuits, UNSAT at g-1 alone does not prove a
lower bound of g; prove_lower_bound.sh refutes every h < g separately.

Generalized (OP-02): --cols C H restricts the inputs to C sorted columns of height H
(column-major, each column ascending, n = C*H), the admissible set of a selection kernel
such as sel3x3; --heights h1,h2,.. gives columns of unequal heights. --ranks R1,R2,.. asks for several outputs (rank r = the (r+1)-th smallest;
e.g. --ranks 0,1,2 on n = 3 is sort3). In these modes:
  * care rows are the admissible vectors of weight t-1 and t for every threshold t = n - r
    (the slice argument holds on the admissible set too: thresholding keeps columns sorted,
    every admissible vector of weight >= t dominates an admissible one of weight t, and
    every one of weight <= t-1 is dominated by one of weight t-1);
  * the input-symmetry rules (first gate, input order) are off: the inputs are no longer
    interchangeable. Colex order, no dead gates and --distinct stay (they only use the
    topological order and minimality). Columns of equal height are interchangeable, so the
    first gate reading column c comes no later than the first gate reading column c+1,
    no gate reads two inputs of one column, and (for self-dual targets) at most g/2 gates
    are AND; at most g - e + 1 operand slots re-read a node (2g slots, e + g - 1 nodes
    that must be read at least once, e = number of essential inputs);
  * "every input is read" is added only for inputs that are essential on the care rows
    (two care rows that differ only in that input and disagree on a target);
  * with several outputs each output picks its gate with a one-hot selector, and a gate
    that is an output does not count as dead.

Output: DIMACS on stdout (or -o FILE); a JSON side file with the variable map (-m FILE) lets
decode_circuit.py turn a model into a .mm program.
"""
import argparse, itertools, json, os, sys


def admissible(n, cols=None):
    """All admissible 0-1 vectors: every vector, or sorted columns with the given heights
    (column-major, each column ascending)."""
    if cols is None:
        return list(itertools.product((0, 1), repeat=n))
    assert sum(cols) == n
    colvals = [[tuple([0] * (H - w) + [1] * w) for w in range(H + 1)] for H in cols]
    return [sum((colvals[c][w] for c, w in enumerate(st)), ())
            for st in itertools.product(*[range(H + 1) for H in cols])]


def col_ranges(cols):
    out, at = [], 0
    for H in cols:
        out.append(range(at, at + H))
        at += H
    return out


def build(n, g, distinct=True, input_order=True, cube=None, k=None, restrict=None, rdepth=1,
          structural=False, cols=None, ranks=None, col_order=True, col_pairs=True, dual_count=True,
          reread=True, comparator=False):
    maj = cols is None and ranks is None           # symmetric target: MAJ_n, or THR_k^n with -k
    if maj:
        if k is None:
            assert n % 2 == 1 and n >= 3
            k = (n + 1) // 2
        assert n >= 2 and 1 <= k <= n
        self_dual = 2 * k == n + 1
        rows = [r for r in itertools.product((0, 1), repeat=n) if sum(r) in (k - 1, k)]
        thr = [k]
    else:
        assert k is None and not restrict, "-k and --restrict apply to symmetric targets only"
        k = (n + 1) // 2
        thr = [n - r for r in (ranks if ranks is not None else [(n - 1) // 2])]
        ws = set(w for t in thr for w in (t - 1, t))
        rows = [r for r in admissible(n, cols) if sum(r) in ws]
        input_order = False
    multi = len(thr) > 1
    R = len(rows)
    nv = [0]
    clauses = []

    def new():
        nv[0] += 1
        return nv[0]

    def add(c):
        clauses.append(c)

    N = n + g
    gates = range(n, N)
    l = {i: {a: new() for a in range(i - 1)} for i in gates}      # left operand a in [0, i-2]
    r = {i: {b: new() for b in range(1, i)} for i in gates}       # right operand b in [1, i-1]
    t = {i: new() for i in gates}
    x = {i: [new() for _ in range(R)] for i in gates}
    Lv = {i: [new() for _ in range(R)] for i in gates}
    Rv = {i: [new() for _ in range(R)] for i in gates}

    def amo(vs):
        # pairwise for small groups, sequential counter otherwise
        if len(vs) <= 6:
            for a, b in itertools.combinations(vs, 2):
                add([-a, -b])
            return
        s = [new() for _ in vs[:-1]]
        add([-vs[0], s[0]])
        for j in range(1, len(vs) - 1):
            add([-vs[j], s[j]])
            add([-s[j - 1], s[j]])
            add([-vs[j], -s[j - 1]])
        add([-vs[-1], -s[-1]])

    for i in gates:
        lv, rv = list(l[i].values()), list(r[i].values())
        add(lv); amo(lv)
        add(rv); amo(rv)
        for a, la in l[i].items():                     # a < b
            for b, rb in r[i].items():
                if b <= a:
                    add([-la, -rb])
        for row in range(R):
            for a, la in l[i].items():
                if a < n:
                    add([-la, Lv[i][row] if rows[row][a] else -Lv[i][row]])
                else:
                    add([-la, -Lv[i][row], x[a][row]]); add([-la, Lv[i][row], -x[a][row]])
            for b, rb in r[i].items():
                if b < n:
                    add([-rb, Rv[i][row] if rows[row][b] else -Rv[i][row]])
                else:
                    add([-rb, -Rv[i][row], x[b][row]]); add([-rb, Rv[i][row], -x[b][row]])
            y, p, q, ti = x[i][row], Lv[i][row], Rv[i][row], t[i]
            add([ti, -y, p]); add([ti, -y, q]); add([ti, y, -p, -q])          # AND
            add([-ti, y, -p]); add([-ti, y, -q]); add([-ti, -y, p, q])        # OR

    if maj:
        # first gate reads (x0, x1); it is an AND only when the target is self-dual (AND<->OR
        # dualization maps a circuit for THR_k^n to one for THR_{n-k+1}^n)
        add([l[n][0]]); add([r[n][1]])
        if self_dual:
            add([-t[n]])
    o = {}
    if not multi:
        # output = last gate
        for row in range(R):
            add([x[N - 1][row] if sum(rows[row]) >= thr[0] else -x[N - 1][row]])
    else:
        # output j = one-hot choice of gate; the last gate is an output (else it is dead)
        for j, tj in enumerate(thr):
            o[j] = {i: new() for i in gates}
            add(list(o[j].values())); amo(list(o[j].values()))
            for i, oi in o[j].items():
                for row in range(R):
                    add([-oi, x[i][row] if sum(rows[row]) >= tj else -x[i][row]])
        add([o[j][N - 1] for j in o])
    # no dead gates
    for i in gates:
        if i < N - 1:
            add([l[j][i] for j in gates if j > i + 1 and i in l[j]] + [r[j][i] for j in gates if j > i]
                + [o[j][i] for j in o])
    # every input is read (implied by correctness when the input is essential on the care rows)
    rowset = set(rows)
    n_read = 0                                     # inputs every correct circuit reads
    for a in range(n):
        if not maj:
            ess = False
            for rw in rows:
                if rw[a] == 0:
                    rw1 = rw[:a] + (1,) + rw[a + 1:]
                    if rw1 in rowset and any((sum(rw) >= tj) != (sum(rw1) >= tj) for tj in thr):
                        ess = True
                        break
            if not ess:
                continue
        n_read += 1
        add([l[j][a] for j in gates if a in l[j]] + [r[j][a] for j in gates if a in r[j]])
    # colex order of adjacent independent gates: key = (b, a, t), strictly increasing
    for i in gates:
        j = i + 1
        if j >= N:
            break
        for v, rjv in r[j].items():
            if v == i:
                continue                                   # gate j reads gate i: no constraint
            for w, riw in r[i].items():
                if w > v:
                    add([-rjv, -riw])                      # b_i <= b_j
            if v in r[i]:
                riv = r[i][v]
                for u, lju in l[j].items():
                    for w, liw in l[i].items():
                        if w > u:
                            add([-rjv, -riv, -lju, -liw])  # b equal -> a_i <= a_j
                    if u in l[i]:
                        add([-rjv, -riv, -lju, -l[i][u], -t[i]])   # same pair -> AND then OR
                        add([-rjv, -riv, -lju, -l[i][u], t[j]])
    if input_order:
        # first use of input j is no later than first use of input j+1. Valid together with
        # the colex rule and the first-gate rule: the lexicographically smallest key sequence
        # over input relabelings, topological orders and dualization satisfies all three.
        U = {}
        for j in range(n):
            prev = None
            for i in gates:
                u = new()
                here = ([l[i][j]] if j in l[i] else []) + ([r[i][j]] if j in r[i] else [])
                for h in here:
                    add([-h, u])
                if prev is not None:
                    add([-prev, u])
                add([-u] + here + ([prev] if prev is not None else []))
                U[j, i] = u
                prev = u
        for j in range(n - 1):
            for i in gates:
                add([-U[j + 1, i], U[j, i]])
    if cols is not None and col_order:
        # column first-use order: the first gate reading column c comes no later than the
        # first gate reading column c+1. Valid with colex: take a minimal circuit whose
        # (column relabeling, topological order) has the lexicographically smallest key
        # sequence. Colex holds (else swap two adjacent independent gates), and if column
        # c+1 were used first, swapping the labels of columns c and c+1 lowers the key of
        # that first gate (its column-(c+1) operand drops by H) and keeps every earlier key.
        cr = col_ranges(cols)
        U = {}
        for c in range(len(cols)):
            prev = None
            for i in gates:
                u = new()
                here = [l[i][a] for a in cr[c] if a in l[i]] + [r[i][a] for a in cr[c] if a in r[i]]
                for h_ in here:
                    add([-h_, u])
                if prev is not None:
                    add([-prev, u])
                add([-u] + here + ([prev] if prev is not None else []))
                U[c, i] = u
                prev = u
        for c in range(len(cols) - 1):
            if cols[c] != cols[c + 1]:
                continue                       # only columns of equal height are interchangeable
            for i in gates:
                add([-U[c + 1, i], U[c, i]])
    if cols is not None and col_pairs:
        # no gate reads two inputs of one column: on every admissible vector the lower one is
        # the min and the upper one the max, so such a gate equals an input (excluded by
        # --distinct; stated directly because it helps the solver)
        colof = [c for c, rg in enumerate(col_ranges(cols)) for _ in rg]
        for i in gates:
            for a, la in l[i].items():
                for b, rb in r[i].items():
                    if b < n and a < b and colof[a] == colof[b]:
                        add([-la, -rb])
    if dual_count and not maj and sorted(n + 1 - tt for tt in thr) == sorted(thr):
        # at most floor(g/2) AND gates. The targets are self-dual and the admissible set is
        # closed under complement + reversing each column, so the dual of a minimal circuit
        # (AND <-> OR, input (c, i) -> (c, H-1-i)) is minimal too; one of the two has no more
        # ANDs than ORs. That set is closed under column relabeling and reordering, so the
        # lexicographic argument for colex and column order runs inside it.
        K = g // 2
        ands = [t[i] for i in gates]          # literal -t[i] = AND
        # sequential counter: at most K of the -t[i] are true
        S = [[new() for _ in range(K)] for _ in ands]
        for j, ti in enumerate(ands):
            xj = -ti
            if K == 0:
                add([-xj]); continue
            add([-xj, S[j][0]])
            if j > 0:
                for q in range(K):
                    add([-S[j - 1][q], S[j][q]])
                for q in range(1, K):
                    add([-xj, -S[j - 1][q - 1], S[j][q]])
                add([-xj, -S[j - 1][K - 1]])
    if reread and not maj and not multi:
        # read counting (implied, stated for the solver): the g gates have 2g operand slots;
        # every essential input (n_read of them) and every gate except the output is read at
        # least once, so at most 2g - (n_read + g - 1) = g - n_read + 1 slots re-read a node
        # that an earlier gate already read.
        K = g - n_read + 1
        Z = []
        for v in range(N - 1):
            seen = None                                   # v read by some gate before i
            for i in gates:
                if i <= v:
                    continue
                rd = ([l[i][v]] if v in l[i] else []) + ([r[i][v]] if v in r[i] else [])
                if not rd:
                    continue
                if seen is not None:
                    for h_ in rd:
                        z = new()
                        add([-h_, -seen, z])
                        Z.append(z)
                nseen = new()
                for h_ in rd:
                    add([-h_, nseen])
                if seen is not None:
                    add([-seen, nseen])
                seen = nseen
        if K < 0:
            add([])
        elif K == 0:
            for z in Z:
                add([-z])
        else:
            S = [[new() for _ in range(K)] for _ in Z]
            for j, z in enumerate(Z):
                add([-z, S[j][0]])
                if j > 0:
                    for q in range(K):
                        add([-S[j - 1][q], S[j][q]])
                    for q in range(1, K):
                        add([-z, -S[j - 1][q - 1], S[j][q]])
                    add([-z, -S[j - 1][K - 1]])
    if distinct:
        nodes_vals = {}
        for a in range(n):
            nodes_vals[a] = [bool(rows[row][a]) for row in range(R)]
        for i in gates:
            add(list(x[i]))                                # not constant 0
            add([-v for v in x[i]])                        # not constant 1
            for a in range(i):
                if a < n:
                    # differs from input a somewhere: some row where x != input a
                    add([(-x[i][row] if nodes_vals[a][row] else x[i][row]) for row in range(R)])
                else:
                    d = [new() for _ in range(R)]
                    for row in range(R):
                        add([-d[row], x[i][row], x[a][row]])
                        add([-d[row], -x[i][row], -x[a][row]])
                    add(d)
    if comparator:
        # Input comparator normal form (LEMMAS.md L7, symmetric targets only): if some gate is
        # AND(x_a, x_b) and some gate is OR(x_a, x_b), no other gate reads x_a or x_b. HA/HO are
        # only implied by the gate patterns; the solver may leave them false when a pattern is absent.
        assert maj, "--comparator needs a symmetric target (MAJ_n or THR_k^n)"
        for a in range(n):
            for b in range(a + 1, n):
                HA, HO = new(), new()
                for i in gates:
                    if a in l[i] and b in r[i]:
                        add([-l[i][a], -r[i][b], t[i], HA])       # gate i = AND(x_a, x_b)
                        add([-l[i][a], -r[i][b], -t[i], HO])      # gate i = OR(x_a, x_b)
                for j in gates:
                    if a in l[j]:                                 # j reads x_a on the left: right is x_b
                        add([-HA, -HO, -l[j][a]] + ([r[j][b]] if b in r[j] else []))
                    if a in r[j]:                                 # left operand < a: not the pair
                        add([-HA, -HO, -r[j][a]])
                    if b in r[j]:                                 # j reads x_b on the right: left is x_a
                        add([-HA, -HO, -r[j][b]] + ([l[j][a]] if a in l[j] else []))
                    if b in l[j]:                                 # right operand > b: not the pair
                        add([-HA, -HO, -l[j][b]])
    if cube:
        for lit in cube:
            add([lit])
    if restrict:
        add_restrictions(n, g, k, rows, x, gates, restrict, rdepth, new, add, l, r, t, structural)
    meta = {"n": n, "g": g, "k": k, "rows": R, "l": {i: l[i] for i in gates}, "r": {i: r[i] for i in gates},
            "t": t, "vars": nv[0], "clauses": len(clauses)}
    if not maj:
        meta.update({"cols": list(cols) if cols else None, "thresholds": thr,
                     "outputs": {j: o[j] for j in o} if multi else None})
    return nv[0], clauses, meta


def thr_size_table(path):
    """Proven lower bounds on the size of THR_k^n, from a file of lines "n k size" (# comments)."""
    tab = {}
    for line in open(path):
        line = line.split("#")[0].split()
        if len(line) >= 3:
            tab[int(line[0]), int(line[1])] = int(line[2])
    return tab


def add_restrictions(n, g, k, rows, x, gates, table, depth, new, add, l=None, r=None, t=None, structural=False):
    """Restriction counting constraints (gate elimination made exact by small known sizes).

    Fix a set F of inputs (|F| <= depth) to constants c, with o ones. The circuit then computes
    THR_{k-o}^{n-|F|} on the free inputs, and the care rows consistent with c are exactly the two
    middle slices of that function. On those rows, call gate j "new" if its value vector is not
    constant, differs from every free input and differs from every earlier gate. Keeping one new
    gate per vector class and wiring each to the class representatives of its operands gives a
    monotone fan-in-2 circuit that is right on the two slices, so it computes THR_{k-o}^{n-|F|}
    and has at least table[n-|F|, k-o] gates. Hence at least that many gates are new: the
    constraint is implied by correctness and removes no circuit. Only proven lower bounds may go
    in the table (THR certificates, research/medianet/exact/certs/THR*.cert)."""
    import itertools
    R = len(rows)
    D = {}

    def diff(j, m, row):
        key = (j, m, row)
        if key not in D:
            d = new()
            add([-d, x[j][row], x[m][row]])
            add([-d, -x[j][row], -x[m][row]])
            D[key] = d
        return D[key]

    gl = list(gates)
    for f in range(1, depth + 1):
        for F in itertools.combinations(range(n), f):
            for c in itertools.product((0, 1), repeat=f):
                o = sum(c)
                n2, k2 = n - f, k - o
                if n2 < 2 or k2 < 1 or k2 > n2:
                    continue
                s = table.get((n2, k2), 0)
                if s <= 0:
                    continue
                if s > g:                      # fewer gates than the restricted function needs:
                    v = new()                  # contradiction by unit propagation
                    add([v]); add([-v])
                    continue
                S = [row for row in range(R) if all(rows[row][a] == b for a, b in zip(F, c))]
                free = [a for a in range(n) if a not in F]
                newv = []
                for j in gl:
                    v = new()
                    newv.append(v)
                    add([-v] + [x[j][row] for row in S])
                    add([-v] + [-x[j][row] for row in S])
                    for a in free:
                        add([-v] + [(-x[j][row] if rows[row][a] else x[j][row]) for row in S])
                    for m in gl:
                        if m >= j:
                            break
                        add([-v] + [diff(j, m, row) for row in S])
                if structural:
                    # Selector-level shortcuts of the same fact. On S a fixed input is a constant;
                    # Z[j] marks gates that are that constant on S through a chain of ANDs (fixed 0)
                    # or ORs (fixed 1) starting at a fixed input. A gate reading a fixed input or a
                    # Z gate is constant or a copy of its other operand on S, so it is not new.
                    for a, b in zip(F, c):
                        Z = {}
                        for jj, j in enumerate(gl):
                            Z[j] = new()
                            same = -t[j] if b == 1 else t[j]       # literal "j is NOT the absorbing type"
                            reads = []
                            for src in [a] + [m for m in gl if m < j]:
                                for sv in ([l[j][src]] if src in l[j] else []) + ([r[j][src]] if src in r[j] else []):
                                    reads.append((sv, None if src == a else Z[src]))
                            for sv, z in reads:
                                cond = [-sv] + ([-z] if z is not None else [])
                                add(cond + [-newv[jj]])            # reads a constant: not new
                                add(cond + [same, Z[j]])           # absorbing gate: constant too
                # at least s of newv true  <=>  at most M = g - s of them false (sequential counter)
                M = g - s
                lits = [-v for v in newv]
                if M == 0:
                    for v in newv:
                        add([v])
                    continue
                reg = [[new() for _ in range(M)] for _ in lits]
                for i, lit in enumerate(lits):
                    add([-lit, reg[i][0]])
                    if i > 0:
                        for b in range(M):
                            add([-reg[i - 1][b], reg[i][b]])
                        for b in range(1, M):
                            add([-lit, -reg[i - 1][b - 1], reg[i][b]])
                        add([-lit, -reg[i - 1][M - 1]])


def write_dimacs(f, nvars, clauses, comment=""):
    if comment:
        f.write("c " + comment + "\n")
    f.write(f"p cnf {nvars} {len(clauses)}\n")
    f.write("".join(" ".join(map(str, c)) + " 0\n" for c in clauses))


if __name__ == "__main__":
    ap = argparse.ArgumentParser()
    ap.add_argument("n", type=int)
    ap.add_argument("g", type=int)
    ap.add_argument("-o", "--out")
    ap.add_argument("-m", "--map")
    ap.add_argument("--no-distinct", action="store_true")
    ap.add_argument("--no-input-order", action="store_true")
    ap.add_argument("-k", type=int, help="threshold (default: majority, (n+1)/2)")
    ap.add_argument("--restrict", help="file of proven THR size lower bounds 'n k size' -> add "
                    "restriction counting constraints (see add_restrictions)")
    ap.add_argument("--rdepth", type=int, default=1, help="fix up to this many inputs (default 1)")
    ap.add_argument("--structural", action="store_true", help="selector-level clauses for the "
                    "restriction constraints (gates reading a fixed input, or an AND/OR of one, are not new)")
    ap.add_argument("--cols", nargs=2, type=int, metavar=("C", "H"),
                    help="inputs are C sorted columns of height H (n must be C*H)")
    ap.add_argument("--heights", help="comma-separated column heights (sorted columns of "
                    "unequal height, e.g. 1,3,3); replaces --cols")
    ap.add_argument("--ranks", help="comma-separated output ranks (default: the median)")
    ap.add_argument("--comparator", action="store_true", help="input comparator normal form (LEMMAS.md "
                    "L7): when AND(x_a,x_b) and OR(x_a,x_b) are both gates, nothing else reads x_a or x_b")
    ap.add_argument("--no-extra", action="store_true", help="drop the column-order, same-column, "
                    "AND-count and re-read rules (cross-check that the bound does not rest on them)")
    a = ap.parse_args()
    cols = (a.cols[1],) * a.cols[0] if a.cols else None
    if a.heights:
        cols = tuple(int(x) for x in a.heights.split(","))
    ranks = [int(x) for x in a.ranks.split(",")] if a.ranks else None
    table = thr_size_table(a.restrict) if a.restrict else None
    nvars, cls, meta = build(a.n, a.g, distinct=not a.no_distinct, input_order=not a.no_input_order,
                             k=a.k, restrict=table, rdepth=a.rdepth, structural=a.structural,
                             cols=cols, ranks=ranks, col_order=not a.no_extra, col_pairs=not a.no_extra,
                             dual_count=not a.no_extra, reread=not a.no_extra, comparator=a.comparator)
    out = open(a.out, "w") if a.out else sys.stdout
    if cols is not None or ranks is not None:
        head = (f"n={a.n} cols={cols} ranks={ranks or 'median'} exact synthesis, AND/OR fan-in 2, "
                f"exactly {a.g} gates, distinct={not a.no_distinct}, extra rules={not a.no_extra}, "
                f"care rows={meta['rows']}")
    else:
        if a.k is None and not table:
            title = f"MAJ_{a.n} exact synthesis"
        else:
            title = f"THR_{meta['k']}^{a.n} exact synthesis"
        extra = (f", restrict={os.path.basename(a.restrict)} depth {a.rdepth}" + (" structural" if a.structural else "")
                 if table else "") + (", comparator" if a.comparator else "")
        head = (f"{title}, AND/OR fan-in 2, exactly {a.g} gates, "
                f"distinct={not a.no_distinct}, input_order={not a.no_input_order}, care rows={meta['rows']}{extra}")
    write_dimacs(out, nvars, cls, head)
    if a.map:
        json.dump(meta, open(a.map, "w"))
    what = f"MAJ_{a.n}" if cols is None and ranks is None else f"n={a.n} cols={cols} ranks={ranks}"
    print(f"{what} g={a.g}: vars={nvars} clauses={len(cls)}", file=sys.stderr)
