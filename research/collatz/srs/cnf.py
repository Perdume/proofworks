"""Tiny Tseitin circuit builder for unsigned bit-vector arithmetic (LSB first).

Bits are DIMACS literals. Literal `T` (variable 1) is forced true; `-T` is false. All gates
fold constants so that multiplying by known zero bits costs nothing.
"""


class CNF:
    def __init__(self):
        self.n = 1
        self.T = 1
        self.F = -1
        self.clauses = [[1]]

    def var(self):
        self.n += 1
        return self.n

    def add(self, cl):
        self.clauses.append(cl)

    # ---- gates ----------------------------------------------------------------------------
    def AND(self, a, b):
        T, F = self.T, self.F
        if a == F or b == F or a == -b:
            return F
        if a == T:
            return b
        if b == T or a == b:
            return a
        o = self.var()
        self.clauses += [[-o, a], [-o, b], [o, -a, -b]]
        return o

    def OR(self, a, b):
        return -self.AND(-a, -b)

    def ORN(self, xs):
        xs = [x for x in xs if x != self.F]
        if any(x == self.T for x in xs):
            return self.T
        if not xs:
            return self.F
        if len(xs) == 1:
            return xs[0]
        o = self.var()
        self.clauses.append([-o] + xs)
        for x in xs:
            self.clauses.append([o, -x])
        return o

    def XOR(self, a, b):
        T, F = self.T, self.F
        if a == F:
            return b
        if b == F:
            return a
        if a == T:
            return -b
        if b == T:
            return -a
        if a == b:
            return F
        if a == -b:
            return T
        o = self.var()
        self.clauses += [[-o, a, b], [-o, -a, -b], [o, -a, b], [o, a, -b]]
        return o

    def MAJ(self, a, b, c):
        T, F = self.T, self.F
        consts = [x for x in (a, b, c) if x in (T, F)]
        if consts:
            # fold: maj(T,x,y)=x|y ; maj(F,x,y)=x&y
            rest = [x for x in (a, b, c)]
            k = rest.index(consts[0])
            others = rest[:k] + rest[k + 1:]
            return self.OR(*others) if consts[0] == T else self.AND(*others)
        if a == b:
            return a
        if a == c:
            return a
        if b == c:
            return b
        o = self.var()
        self.clauses += [[-o, a, b], [-o, a, c], [-o, b, c], [o, -a, -b], [o, -a, -c], [o, -b, -c]]
        return o

    # ---- bit-vectors ------------------------------------------------------------------------
    def const(self, v):
        out = []
        while v:
            out.append(self.T if v & 1 else self.F)
            v >>= 1
        return out

    def fresh(self, w):
        return [self.var() for _ in range(w)]

    def trim(self, x):
        while x and x[-1] == self.F:
            x = x[:-1]
        return x

    def addv(self, x, y):
        x, y = self.trim(x), self.trim(y)
        if not x:
            return y
        if not y:
            return x
        w = max(len(x), len(y))
        out = []
        c = self.F
        for i in range(w):
            a = x[i] if i < len(x) else self.F
            b = y[i] if i < len(y) else self.F
            out.append(self.XOR(self.XOR(a, b), c))
            c = self.MAJ(a, b, c)
        out.append(c)
        return self.trim(out)

    def sumv(self, xs):
        xs = [self.trim(x) for x in xs]
        xs = [x for x in xs if x]
        if not xs:
            return []
        while len(xs) > 1:
            xs.sort(key=len)
            nxt = []
            for i in range(0, len(xs) - 1, 2):
                nxt.append(self.addv(xs[i], xs[i + 1]))
            if len(xs) % 2:
                nxt.append(xs[-1])
            xs = nxt
        return xs[0]

    def mulv(self, x, y):
        x, y = self.trim(x), self.trim(y)
        if not x or not y:
            return []
        if len(x) < len(y):
            x, y = y, x
        parts = []
        for i, yb in enumerate(y):
            if yb == self.F:
                continue
            parts.append([self.F] * i + [self.AND(xb, yb) for xb in x])
        return self.sumv(parts)

    def cmp(self, x, y):
        """Return (gt, ge) literals for unsigned x ? y."""
        x, y = self.trim(x), self.trim(y)
        w = max(len(x), len(y))
        gt, eq = self.F, self.T
        for i in range(w - 1, -1, -1):
            a = x[i] if i < len(x) else self.F
            b = y[i] if i < len(y) else self.F
            gt = self.OR(gt, self.AND(eq, self.AND(a, -b)))
            eq = self.AND(eq, -self.XOR(a, b))
        return gt, self.OR(gt, eq)

    def nonzero(self, x):
        return self.ORN(self.trim(x))

    def model_value(self, x, model):
        v = 0
        for i, b in enumerate(x):
            if b == self.T or (b != self.F and model[abs(b) - 1] == b):
                v |= 1 << i
        return v

    # ---- max-plus (arctic) values: (finite flag, bit-vector) --------------------------------
    def maxv(self, x, y):
        """max of two (fin, bv) arctic values; -inf when both infinite."""
        fx, vx = x
        fy, vy = y
        if fx == self.F:
            return y
        if fy == self.F:
            return x
        gt, ge = self.cmp(vx, vy)
        # pick x if fx and (not fy or x>=y)
        pickx = self.AND(fx, self.OR(-fy, ge))
        w = max(len(vx), len(vy))
        out = []
        for i in range(w):
            a = vx[i] if i < len(vx) else self.F
            b = vy[i] if i < len(vy) else self.F
            out.append(self.OR(self.AND(pickx, a), self.AND(-pickx, b)))
        return (self.OR(fx, fy), self.trim(out))
