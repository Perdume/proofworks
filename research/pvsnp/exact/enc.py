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
    def __init__(self, n, f, s):
        """f: list of 2**n output bits, row r has input i = bit i of r."""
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

    def cube_units(self, block, closed):
        """Unit clauses fixing the first len(block) gates' pairs; if closed,
        the next gate (if any) reads at least one gate wire."""
        units = []
        for g, (j, k) in enumerate(block):
            units.append(self.sel[g][(j, k)])
        m = len(block)
        if closed and m < self.s:
            # gate m must have k >= n: forbid all input-input pairs
            for (j, k), x in self.sel[m].items():
                if k < self.n:
                    units.append(-x)
        return units

    def dimacs(self, extra_units=()):
        out = [f"p cnf {self.nv} {len(self.clauses) + len(extra_units)}"]
        out.extend(" ".join(map(str, c)) + " 0" for c in self.clauses)
        out.extend(f"{u} 0" for u in extra_units)
        return "\n".join(out) + "\n"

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
