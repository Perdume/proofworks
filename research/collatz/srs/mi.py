"""Matrix interpretations (natural and arctic) for termination of string rewriting on
canonical strings  START w END, found with SAT (pysat) and re-checked with exact integers.

Interpretation, direction L (leftmost symbol outermost):
    interior symbol a :  x -> M_a x + v_a        (M_a, v_a over N; d x d, d)
    start symbol      :  y -> r . y              (row vector over N; r[0] >= 1)
    end symbol        :  the constant vector e   (over N)
A canonical string START w END is mapped to the natural number r . [w](e).
Direction R reverses every string first, so the end marker becomes the outermost functional.

Natural (Endrullis, Waldmann, Zantema 2008): monotone iff M_a[0][0] >= 1. A rule l -> r is
weakly decreasing iff all coefficients of [l] are >= those of [r]; strictly iff in addition the
first component of the constant part is >. Arctic (Koprowski, Waldmann 2009): max-plus over
N u {-inf}; monotone iff M_a[0][0] is finite; weak iff >= everywhere; strict iff >> everywhere
(x >> y iff x > y or x = y = -inf). Start functionals need r[0] finite and the value is the
first... see check_step_arctic for the exact arctic conditions used.
"""

from cnf import CNF

NEG = None  # arctic -inf


def split(s, starts, ends):
    hs = s[0] in starts
    he = s[-1] in ends
    lo = 1 if hs else 0
    hi = len(s) - 1 if he else len(s)
    return (s[0] if hs else None), s[lo:hi], (s[-1] if he else None)


def orient(rules, direction):
    if direction == "L":
        return rules
    return [(l[::-1], r[::-1]) for l, r in rules]


# ============================================================================================
# exact checking (independent of the SAT encoding)
# ============================================================================================

def _matmul(A, B):
    d = len(A)
    return [[sum(A[i][k] * B[k][j] for k in range(d)) for j in range(d)] for i in range(d)]


def _matvec(A, x):
    return [sum(A[i][k] * x[k] for k in range(len(x))) for i in range(len(A))]


def _vadd(x, y):
    return [a + b for a, b in zip(x, y)]


def eval_side_nat(s, interp, starts, ends, d):
    st, mid, en = split(s, starts, ends)
    M = [[int(i == j) for j in range(d)] for i in range(d)]
    v = [0] * d
    for ch in reversed(mid):
        Ma, va = interp[ch]
        M = _matmul(Ma, M)
        v = _vadd(_matvec(Ma, v), va)
    if en is not None:
        e = interp[en]
        vec = _vadd(_matvec(M, e), v)
        if st is None:
            return ("vec", vec)
        r = interp[st]
        return ("scal", sum(a * b for a, b in zip(r, vec)))
    if st is None:
        return ("aff", M, v)
    r = interp[st]
    row = [sum(r[k] * M[k][j] for k in range(d)) for j in range(d)]
    return ("row", row, sum(a * b for a, b in zip(r, v)))


def compare_nat(L, R):
    """Return (weak, strict) for two evaluated sides of the same shape."""
    kind = L[0]
    assert kind == R[0], (L, R)
    if kind == "aff":
        _, Ml, vl = L
        _, Mr, vr = R
        weak = all(a >= b for ra, rb in zip(Ml, Mr) for a, b in zip(ra, rb)) and \
            all(a >= b for a, b in zip(vl, vr))
        return weak, weak and vl[0] > vr[0]
    if kind == "vec":
        weak = all(a >= b for a, b in zip(L[1], R[1]))
        return weak, weak and L[1][0] > R[1][0]
    if kind == "row":
        weak = all(a >= b for a, b in zip(L[1], R[1])) and L[2] >= R[2]
        return weak, weak and L[2] > R[2]
    return L[1] >= R[1], L[1] > R[1]


def check_step_nat(rules, interp, starts, ends, d):
    """Exact check; returns the list of strictly decreasing rules, or raises."""
    for ch, val in interp.items():
        if ch in starts:
            assert len(val) == d and val[0] >= 1 and min(val) >= 0, ch
        elif ch in ends:
            assert len(val) == d and min(val) >= 0, ch
        else:
            M, v = val
            assert M[0][0] >= 1 and min(min(r) for r in M) >= 0 and min(v) >= 0, ch
    strict = []
    for l, r in rules:
        w, s = compare_nat(eval_side_nat(l, interp, starts, ends, d),
                           eval_side_nat(r, interp, starts, ends, d))
        if not w:
            raise AssertionError("rule %s>%s not weakly decreasing" % (l, r))
        if s:
            strict.append((l, r))
    return strict


# ---- arctic ---------------------------------------------------------------------------------

def a_add(x, y):  # max
    if x is NEG:
        return y
    if y is NEG:
        return x
    return max(x, y)


def a_mul(x, y):  # plus
    if x is NEG or y is NEG:
        return NEG
    return x + y


def a_ge(x, y):
    if y is NEG:
        return True
    if x is NEG:
        return False
    return x >= y


def a_gg(x, y):  # x >> y
    if y is NEG:
        return True
    if x is NEG:
        return False
    return x > y


def _amatmul(A, B):
    d = len(A)
    out = []
    for i in range(d):
        row = []
        for j in range(d):
            acc = NEG
            for k in range(d):
                acc = a_add(acc, a_mul(A[i][k], B[k][j]))
            row.append(acc)
        out.append(row)
    return out


def _amatvec(A, x):
    out = []
    for i in range(len(A)):
        acc = NEG
        for k in range(len(x)):
            acc = a_add(acc, a_mul(A[i][k], x[k]))
        out.append(acc)
    return out


def eval_side_arc(s, interp, starts, ends, d):
    st, mid, en = split(s, starts, ends)
    M = [[0 if i == j else NEG for j in range(d)] for i in range(d)]
    v = [NEG] * d
    for ch in reversed(mid):
        Ma, va = interp[ch]
        M = _amatmul(Ma, M)
        v = [a_add(a, b) for a, b in zip(_amatvec(Ma, v), va)]
    if en is not None:
        e = interp[en]
        vec = [a_add(a, b) for a, b in zip(_amatvec(M, e), v)]
        if st is None:
            return ("vec", vec)
        r = interp[st]
        acc = NEG
        for a, b in zip(r, vec):
            acc = a_add(acc, a_mul(a, b))
        return ("scal", acc)
    if st is None:
        return ("aff", M, v)
    r = interp[st]
    row = []
    for j in range(d):
        acc = NEG
        for k in range(d):
            acc = a_add(acc, a_mul(r[k], M[k][j]))
        row.append(acc)
    c = NEG
    for a, b in zip(r, v):
        c = a_add(c, a_mul(a, b))
    return ("row", row, c)


def compare_arc(L, R):
    kind = L[0]
    flat = lambda X: [x for row in X for x in row] if kind == "aff" else None
    if kind == "aff":
        xs = flat(L[1]) + L[2]
        ys = flat(R[1]) + R[2]
    elif kind == "vec":
        xs, ys = L[1], R[1]
    elif kind == "row":
        xs, ys = L[1] + [L[2]], R[1] + [R[2]]
    else:
        xs, ys = [L[1]], [R[1]]
    weak = all(a_ge(a, b) for a, b in zip(xs, ys))
    strict = all(a_gg(a, b) for a, b in zip(xs, ys))
    return weak, strict


def check_step_arc(rules, interp, starts, ends, d):
    """Arctic naturals, interior symbols are pure matrices (no constant vector). The value of a
    canonical string r (x) M_w (x) e is a natural number (finite: r[0], M[0][0], e[0] finite).
    If [l] >> [r] entrywise then p (x) [l] (x) q >> p (x) [r] (x) q for every row p and column q,
    so the value strictly drops; >= entrywise gives a weak drop."""
    for ch, val in interp.items():
        if ch in starts:
            assert val[0] is not NEG, ch
        elif ch in ends:
            assert val[0] is not NEG, ch
        else:
            M, v = val
            assert M[0][0] is not NEG and all(x is NEG for x in v), ch
    strict = []
    for l, r in rules:
        w, s = compare_arc(eval_side_arc(l, interp, starts, ends, d),
                           eval_side_arc(r, interp, starts, ends, d))
        if not w:
            raise AssertionError("rule %s>%s not weakly decreasing" % (l, r))
        if s:
            strict.append((l, r))
    return strict


# ============================================================================================
# SAT encoding
# ============================================================================================

class Encoder:
    def __init__(self, rules, starts, ends, d, b, kind="natural", shape="full"):
        self.c = CNF()
        self.rules = rules
        self.starts, self.ends = starts, ends
        self.d, self.b, self.kind = d, b, kind
        syms = sorted({ch for l, r in rules for ch in l + r})
        self.syms = syms
        c = self.c
        self.unk = {}
        if kind == "natural":
            self.zero = []
            for ch in syms:
                if ch in starts:
                    row = [c.fresh(b) for _ in range(d)]
                    c.add(c.trim(row[0]))  # r[0] >= 1
                    self.unk[ch] = row
                elif ch in ends:
                    self.unk[ch] = [c.fresh(b) for _ in range(d)]
                else:
                    M = [[c.fresh(b) for _ in range(d)] for _ in range(d)]
                    if shape == "upper":
                        for i in range(d):
                            for j in range(i):
                                M[i][j] = []
                    v = [c.fresh(b) for _ in range(d)]
                    c.add(list(M[0][0]))  # M[0][0] >= 1
                    self.unk[ch] = (M, v)
        else:
            # arctic: entry = (finite literal, b-bit value); -inf when finite literal false
            def ent():
                f = c.var()
                bits = c.fresh(b)
                for x in bits:  # canonical: -inf entries carry value 0
                    c.add([f, -x])
                return (f, bits)
            for ch in syms:
                if ch in starts or ch in ends:
                    vec = [ent() for _ in range(d)]
                    c.add([vec[0][0]])
                    self.unk[ch] = vec
                else:
                    # pure max-plus matrices (no constant vector): strictness then survives
                    # every context, see check_step_arc
                    M = [[ent() for _ in range(d)] for _ in range(d)]
                    v = [(c.F, []) for _ in range(d)]
                    c.add([M[0][0][0]])
                    self.unk[ch] = (M, v)
        self.memo = {}

    # ---- natural ----
    def n_matmul(self, A, B):
        c, d = self.c, self.d
        return [[c.sumv([c.mulv(A[i][k], B[k][j]) for k in range(d)]) for j in range(d)]
                for i in range(d)]

    def n_matvec(self, A, x):
        c, d = self.c, self.d
        return [c.sumv([c.mulv(A[i][k], x[k]) for k in range(d)]) for i in range(len(A))]

    def n_aff(self, mid):
        if mid in self.memo:
            return self.memo[mid]
        c, d = self.c, self.d
        if mid == "":
            res = ([[c.const(int(i == j)) for j in range(d)] for i in range(d)], [[] for _ in range(d)])
        else:
            Ma, va = self.unk[mid[0]]
            M, v = self.n_aff(mid[1:])
            res = (self.n_matmul(Ma, M), [c.addv(x, y) for x, y in zip(self.n_matvec(Ma, v), va)])
        self.memo[mid] = res
        return res

    def n_vec(self, mid, en):
        key = ("vec", mid, en)
        if key in self.memo:
            return self.memo[key]
        c = self.c
        if mid == "":
            res = self.unk[en]
        else:
            Ma, va = self.unk[mid[0]]
            x = self.n_vec(mid[1:], en)
            res = [c.addv(p, q) for p, q in zip(self.n_matvec(Ma, x), va)]
        self.memo[key] = res
        return res

    def n_side(self, s):
        c, d = self.c, self.d
        st, mid, en = split(s, self.starts, self.ends)
        if en is not None:
            vec = self.n_vec(mid, en)
            if st is None:
                return ("vec", vec)
            r = self.unk[st]
            return ("scal", c.sumv([c.mulv(a, x) for a, x in zip(r, vec)]))
        M, v = self.n_aff(mid)
        if st is None:
            return ("aff", M, v)
        r = self.unk[st]
        row = [c.sumv([c.mulv(r[k], M[k][j]) for k in range(d)]) for j in range(d)]
        return ("row", row, c.sumv([c.mulv(a, x) for a, x in zip(r, v)]))

    def n_compare(self, L, R):
        c = self.c
        kind = L[0]
        if kind == "aff":
            pairs = [(a, b) for ra, rb in zip(L[1], R[1]) for a, b in zip(ra, rb)] + list(zip(L[2], R[2]))
            key = (L[2][0], R[2][0])
        elif kind == "vec":
            pairs = list(zip(L[1], R[1]))
            key = (L[1][0], R[1][0])
        elif kind == "row":
            pairs = list(zip(L[1], R[1])) + [(L[2], R[2])]
            key = (L[2], R[2])
        else:
            pairs = [(L[1], R[1])]
            key = (L[1], R[1])
        ges = [c.cmp(a, b)[1] for a, b in pairs]
        gt = c.cmp(*key)[0]
        return ges, gt

    # ---- arctic ----
    def a_mul(self, x, y):
        c = self.c
        f = c.AND(x[0], y[0])
        if f == c.F:
            return (c.F, [])
        return (f, c.addv(x[1], y[1]))  # value meaningful only when f

    def a_sum(self, xs):
        c = self.c
        acc = (c.F, [])
        for x in xs:
            acc = c.maxv(acc, x)
        return acc

    def a_matmul(self, A, B):
        d = self.d
        return [[self.a_sum([self.a_mul(A[i][k], B[k][j]) for k in range(d)]) for j in range(d)]
                for i in range(d)]

    def a_matvec(self, A, x):
        d = self.d
        return [self.a_sum([self.a_mul(A[i][k], x[k]) for k in range(d)]) for i in range(len(A))]

    def a_aff(self, mid):
        if mid in self.memo:
            return self.memo[mid]
        c, d = self.c, self.d
        if mid == "":
            res = ([[(c.T, []) if i == j else (c.F, []) for j in range(d)] for i in range(d)],
                   [(c.F, []) for _ in range(d)])
        else:
            Ma, va = self.unk[mid[0]]
            M, v = self.a_aff(mid[1:])
            res = (self.a_matmul(Ma, M), [c.maxv(x, y) for x, y in zip(self.a_matvec(Ma, v), va)])
        self.memo[mid] = res
        return res

    def a_vec(self, mid, en):
        key = ("vec", mid, en)
        if key in self.memo:
            return self.memo[key]
        c = self.c
        if mid == "":
            res = self.unk[en]
        else:
            Ma, va = self.unk[mid[0]]
            x = self.a_vec(mid[1:], en)
            res = [c.maxv(p, q) for p, q in zip(self.a_matvec(Ma, x), va)]
        self.memo[key] = res
        return res

    def a_side(self, s):
        d = self.d
        st, mid, en = split(s, self.starts, self.ends)
        if en is not None:
            vec = self.a_vec(mid, en)
            if st is None:
                return ("vec", vec)
            r = self.unk[st]
            return ("scal", [self.a_sum([self.a_mul(a, x) for a, x in zip(r, vec)])])
        M, v = self.a_aff(mid)
        if st is None:
            return ("aff", [x for row in M for x in row] + v)
        r = self.unk[st]
        row = [self.a_sum([self.a_mul(r[k], M[k][j]) for k in range(d)]) for j in range(d)]
        return ("row", row + [self.a_sum([self.a_mul(a, x) for a, x in zip(r, v)])])

    def a_compare(self, L, R):
        """ges: x >= y ; ggs: x >> y, entrywise."""
        c = self.c
        ges, ggs = [], []
        for (fx, vx), (fy, vy) in zip(L[1], R[1]):
            gt, ge = c.cmp(vx, vy)
            ges.append(c.OR(-fy, c.AND(fx, ge)))
            ggs.append(c.OR(-fy, c.AND(fx, gt)))
        return ges, ggs

    # ---- build ----
    def build(self, removable=None):
        """Every rule weakly decreasing; at least one rule of `removable` strictly."""
        c = self.c
        if removable is None:
            removable = self.rules
        self.strict_lits = {}
        for rule in self.rules:
            l, r = rule
            if self.kind == "natural":
                ges, gt = self.n_compare(self.n_side(l), self.n_side(r))
                for g in ges:
                    c.add([g])
                self.strict_lits[rule] = gt
            else:
                ges, ggs = self.a_compare(self.a_side(l), self.a_side(r))
                for g in ges:
                    c.add([g])
                o = c.var()
                for g in ggs:
                    c.add([-o, g])
                self.strict_lits[rule] = o
        c.add([self.strict_lits[r] for r in removable])

    def decode(self, model):
        c = self.c
        val = lambda bv: c.model_value(bv, model)
        lit = lambda x: x == c.T or (x != c.F and model[abs(x) - 1] == x)
        out = {}
        for ch, u in self.unk.items():
            if self.kind == "natural":
                if ch in self.starts or ch in self.ends:
                    out[ch] = [val(x) for x in u]
                else:
                    M, v = u
                    out[ch] = ([[val(x) for x in row] for row in M], [val(x) for x in v])
            else:
                av = lambda e: val(e[1]) if lit(e[0]) else NEG
                if ch in self.starts or ch in self.ends:
                    out[ch] = [av(x) for x in u]
                else:
                    M, v = u
                    out[ch] = ([[av(x) for x in row] for row in M], [av(x) for x in v])
        return out


def solve_cnf(cnf, solver="cadical195", negative=False, shuffle=None):
    """Solve without a time limit (callers run this in a child process and kill it).
    negative: initial phase false for every variable (MiniSat-style negative branching, which
    Yolcu et al. found effective with sparse interpretations); shuffle: seed for a random
    clause order (diversity across parallel runs)."""
    from pysat.solvers import Solver
    clauses = cnf.clauses
    if shuffle is not None:
        import random
        clauses = list(clauses)
        random.Random(shuffle).shuffle(clauses)
    s = Solver(name=solver, bootstrap_with=clauses)
    try:
        if negative:
            s.set_phases([-v for v in range(1, cnf.n + 1)])
        res = s.solve()
        model = s.get_model() if res else None
    finally:
        s.delete()
    return res, model


def find_step(rules, starts, ends, d, b, kind, direction, timeout=None, removable=None, shape="full",
              solver="cadical195", negative=False, shuffle=None):
    """One relative-termination step; returns (res, interp, strict_rules, size)."""
    o_rules = orient(rules, direction)
    o_starts, o_ends = (starts, ends) if direction == "L" else (ends, starts)
    o_rem = None if removable is None else orient(removable, direction)
    enc = Encoder(o_rules, o_starts, o_ends, d, b, kind, shape)
    enc.build(o_rem)
    res, model = solve_cnf(enc.c, solver, negative, shuffle)
    if not res:
        return res, None, None, (enc.c.n, len(enc.c.clauses))
    interp = enc.decode(model)
    check = check_step_nat if kind == "natural" else check_step_arc
    strict_o = check(o_rules, interp, o_starts, o_ends, d)
    strict = orient(strict_o, direction)  # orient is an involution
    return True, interp, strict, (enc.c.n, len(enc.c.clauses))
