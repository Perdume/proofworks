#!/usr/bin/env python3
"""CNF encoding of "an s-gate B2 circuit computes f" (n inputs, one output).

Circuit model (Knuth 7.1.2, Kulikov et al. 2022): wires 0..n-1 are the inputs,
wire n+i is gate i. A gate reads two earlier wires (j < k) and applies any of
the 16 two-input functions; negation is free (it folds into a consumer's table).
Size = number of gates.

The encoding only admits circuits in a canonical form. NORMAL_FORM.md proves
that every minimum circuit of a function that is not a literal can be put into
that form without changing its size, so UNSAT of the encoding for every s' <= s
means size(f) > s. The canonical form:

  N1  every gate is *normal*: table(0,0) = 0. Then every wire is 0 on the
      all-zero row, so the output gate computes f XOR f(0).
  N2  every gate is *non-degenerate*: not constant, not a projection.
  N3  the output is the last gate and every other gate is read by a later gate.
  N4  pairs (k, j) (k = larger wire index) are lexicographically
      non-decreasing along the gate list; equal pairs have strictly
      increasing table codes.
  N5  (only for symmetric f, through cubes) the gates that read two primary
      inputs come first, and their pair list is the lexicographically least
      under relabelling of the inputs. See cubes.py.

Variables (1-based DIMACS):
  sel[g][(j,k)]  gate g reads wires j<k
  t[g][c]        table bit of gate g for inputs (a,b) with c = 2a+b in {1,2,3}
                 (bit 0 is fixed to 0 by N1); a = value of wire j, b = of wire k
  v[w][r]        value of gate wire w on row r (inputs are constants)
"""
import itertools
import sys


class Enc:
    def __init__(self, n, f, s, ge=None, ge_mode=1):
        """f: list of 2**n output bits, row r has input i = bit i of r.

        ge: optional {(x, c): e} gate-elimination budgets (GATE_ELIM.md): fixing
        input x to c may remove at most e gates, because size(f|x=c) >= s - e.
        ge_mode 1: removed = readers of x and consumers of readers that turn
        constant (GATE_ELIM.md, rule 1). ge_mode 2: removed = every gate that,
        on the subcube x = c, is constant or equals an earlier wire or its
        negation (GATE_ELIM.md, rule 2; contains rule 1).
        """
        self.ge = ge or {}
        self.ge_mode = ge_mode
        self._eq = None
        self.n, self.s = n, s
        self.rows = 1 << n
        assert len(f) == self.rows
        self.f = f
        self.nv = 0
        self.clauses = []
        self.sel = []      # per gate: dict (j,k) -> var
        self.t = []        # per gate: [None, t1, t2, t3]
        self.v = {}        # (wire, row) -> var, for gate wires only
        for g in range(s):
            w = n + g
            self.sel.append({(j, k): self.new() for k in range(w) for j in range(k)})
            self.t.append([None, self.new(), self.new(), self.new()])
            for r in range(self.rows):
                self.v[(w, r)] = self.new()
        self.build()
        for (x, c), e in sorted(self.ge.items()):
            if ge_mode == 1:
                self.add_ge(x, c, e)
            elif ge_mode == 2:
                self.add_ge2(x, c, e)
            else:
                raise ValueError(f"ge_mode {ge_mode}")

    def at_most(self, xs, k):
        """Sequential counter: at most k of xs are true."""
        if k >= len(xs):
            return
        if k == 0:
            for x in xs:
                self.add([-x])
            return
        prev = None
        for i, x in enumerate(xs):
            cur = [self.new() for _ in range(k)]  # cur[j]: at least j+1 true among xs[..i]
            self.add([-x, cur[0]])
            if prev:
                for j in range(k):
                    self.add([-prev[j], cur[j]])
                for j in range(1, k):
                    self.add([-x, -prev[j - 1], cur[j]])
                self.add([-x, -prev[k - 1]])
            prev = cur

    def add_ge(self, x, c, e):
        """Gates removed when input x is fixed to c: every reader of x, and every
        consumer of a reader that becomes constant. At most e of them."""
        n, s = self.n, self.s
        d = [self.new() for _ in range(s)]      # d[g]: gate g is removed (forced side only)
        kc = [self.new() for _ in range(s)]     # kc[g]: g reads x and is constant once x = c
        for g in range(s):
            t = self.t[g]
            for (j, k), sx in self.sel[g].items():
                if x not in (j, k):
                    continue
                self.add([-sx, d[g]])
                if j == x:   # x is argument a; restricted values T(c,0), T(c,1)
                    if c == 0:   # T(0,0)=0, T(0,1)=t1
                        self.add([-sx, t[1], kc[g]])
                    else:        # T(1,0)=t2, T(1,1)=t3
                        self.add([-sx, t[2], t[3], kc[g]])
                        self.add([-sx, -t[2], -t[3], kc[g]])
                else:        # x is argument b; restricted values T(0,c), T(1,c)
                    if c == 0:   # T(0,0)=0, T(1,0)=t2
                        self.add([-sx, t[2], kc[g]])
                    else:        # T(0,1)=t1, T(1,1)=t3
                        self.add([-sx, t[1], t[3], kc[g]])
                        self.add([-sx, -t[1], -t[3], kc[g]])
        for g in range(s):
            w = n + g
            for h in range(g + 1, s):
                for (j, k), sx in self.sel[h].items():
                    if w in (j, k):
                        self.add([-sx, -kc[g], d[h]])
        # e < 0 means no circuit of size s exists at all; we still only add
        # "at most 0" so that the refutation is derived (and checked) in the
        # proof rather than being an empty clause in the formula.
        self.at_most(d, max(e, 0))

    def eq_lit(self, g, w, r):
        """Literal for "gate wire g and earlier wire w agree on row r"."""
        if w < self.n:
            return self.v[(g, r)] if (r >> w) & 1 else -self.v[(g, r)]
        if self._eq is None:
            self._eq = {}
        key = (g, w, r)
        if key not in self._eq:
            e, a, b = self.new(), self.v[(g, r)], self.v[(w, r)]
            self.add([-e, -a, b])
            self.add([-e, a, -b])
            self.add([e, a, b])
            self.add([e, -a, -b])
            self._eq[key] = e
        return self._eq[key]

    def add_ge2(self, x, c, e):
        """Rule 2 (GATE_ELIM.md): on the subcube x = c, a gate that is constant
        or equal to an earlier wire or to its negation can be removed. rm[g] is
        forced true whenever gate g is such a gate; at most e of them."""
        n, s = self.n, self.s
        rows = [r for r in range(self.rows) if (r >> x) & 1 == c]
        rm = [self.new() for _ in range(s)]
        for g in range(s):
            gw = n + g
            vs = [self.v[(gw, r)] for r in rows]
            self.add([rm[g]] + vs)                  # constant 0 on the subcube
            self.add([rm[g]] + [-y for y in vs])    # constant 1
            for w in range(gw):
                if w == x:      # x is constant there: covered by the two clauses above
                    continue
                eqs = [self.eq_lit(gw, w, r) for r in rows]
                self.add([rm[g]] + [-y for y in eqs])   # g = w on the subcube
                self.add([rm[g]] + eqs)                 # g = not w on the subcube
        self.at_most(rm, max(e, 0))

    def new(self):
        self.nv += 1
        return self.nv

    def add(self, cl):
        self.clauses.append(cl)

    # literal for "wire w has value a on row r": True/False for inputs, else int
    def lit(self, w, r, a):
        if w < self.n:
            return ((r >> w) & 1) == a
        x = self.v[(w, r)]
        return x if a else -x

    def build(self):
        n, s = self.n, self.s
        f0 = self.f[0]
        for g in range(s):
            w = n + g
            sel = self.sel[g]
            t = self.t[g]
            # exactly one pair
            sv = list(sel.values())
            self.add(sv)
            for a, b in itertools.combinations(sv, 2):
                self.add([-a, -b])
            # N2: non-degenerate normal tables: forbid 000 (const), 011 (=a? see below), 101
            # code c = 2a+b ; table bits (t1,t2,t3) = values at (a,b)=(0,1),(1,0),(1,1)
            # projection on a: values (0,1,1) -> t1=0,t2=1,t3=1
            # projection on b: values (1,0,1) -> t1=1,t2=0,t3=1
            self.add([t[1], t[2], t[3]])
            self.add([t[1], -t[2], -t[3]])
            self.add([-t[1], t[2], -t[3]])
            # semantics
            for (j, k), sx in sel.items():
                for r in range(self.rows):
                    vw = self.v[(w, r)]
                    for a in (0, 1):
                        la = self.lit(j, r, a)
                        if la is False:
                            continue
                        for b in (0, 1):
                            lb = self.lit(k, r, b)
                            if lb is False:
                                continue
                            base = [-sx]
                            if la is not True:
                                base.append(-la)
                            if lb is not True:
                                base.append(-lb)
                            c = 2 * a + b
                            if c == 0:
                                self.add(base + [-vw])
                            else:
                                self.add(base + [-vw, t[c]])
                                self.add(base + [vw, -t[c]])
        # N3: output is last gate; every other gate is read later
        last = n + s - 1
        for r in range(self.rows):
            want = self.f[r] ^ f0
            x = self.v[(last, r)]
            self.add([x] if want else [-x])
        for g in range(s - 1):
            w = n + g
            users = [self.sel[h][(j, k)] for h in range(g + 1, s)
                     for (j, k) in self.sel[h] if j == w or k == w]
            self.add(users)
        # N4: pair order (k major, j minor), equal pairs -> increasing table code
        for g in range(s - 1):
            A, B = self.sel[g], self.sel[g + 1]
            for (j2, k2), y in B.items():
                for (j1, k1), x in A.items():
                    if (k1, j1) > (k2, j2):
                        self.add([-x, -y])
            ta, tb = self.t[g], self.t[g + 1]
            codes = [c for c in itertools.product((0, 1), repeat=3)
                     if c not in ((0, 0, 0), (0, 1, 1), (1, 0, 1))]
            bad = [(ca, cb) for ca in codes for cb in codes if ca >= cb]
            for pair, x in A.items():
                y = B[pair]
                for ca, cb in bad:
                    cl = [-x, -y]
                    for i in range(3):
                        cl.append(-ta[i + 1] if ca[i] else ta[i + 1])
                        cl.append(-tb[i + 1] if cb[i] else tb[i + 1])
                    self.add(cl)

    def cube_units(self, pairs, closed_at):
        """Unit clauses fixing the first len(pairs) gates' pairs; if closed_at
        is m, gate m reads at least one gate wire (end of the input block)."""
        units = []
        for g, (j, k) in enumerate(pairs):
            units.append(self.sel[g][(j, k)])
        m = closed_at
        if m is not None and len(pairs) <= m < self.s:
            # gate m must have k >= n: forbid all input-input pairs
            for (j, k), x in self.sel[m].items():
                if k < self.n:
                    units.append(-x)
        return units

    def dimacs(self, extra_units=()):
        if getattr(self, "_body", None) is None or self._body_len != len(self.clauses):
            self._body = "".join(" ".join(map(str, c)) + " 0\n" for c in self.clauses)
            self._body_len = len(self.clauses)
        head = f"p cnf {self.nv} {len(self.clauses) + len(extra_units)}\n"
        return head + self._body + "".join(f"{u} 0\n" for u in extra_units)

    def decode(self, model):
        """model: set of true vars -> list of (j, k, table4) ; table4 bit c=2a+b"""
        pos = set(x for x in model if x > 0)
        gates = []
        for g in range(self.s):
            (j, k), = [p for p, x in self.sel[g].items() if x in pos]
            tab = 0
            for c in (1, 2, 3):
                if self.t[g][c] in pos:
                    tab |= 1 << c
            gates.append((j, k, tab))
        return gates


def evaluate(n, gates, neg_out):
    """Evaluate circuit on all rows. Returns list of output bits."""
    out = []
    for r in range(1 << n):
        val = [(r >> i) & 1 for i in range(n)]
        for (j, k, tab) in gates:
            val.append((tab >> (2 * val[j] + val[k])) & 1)
        out.append(val[-1] ^ neg_out)
    return out


def symmetric(n, prof):
    """prof: string/list of n+1 bits, prof[w] = f on inputs of weight w."""
    prof = [int(c) for c in prof]
    assert len(prof) == n + 1
    return [prof[bin(r).count("1")] for r in range(1 << n)]


if __name__ == "__main__":
    n, prof, s = int(sys.argv[1]), sys.argv[2], int(sys.argv[3])
    e = Enc(n, symmetric(n, prof), s)
    sys.stdout.write(e.dimacs())
