"""Small Python mirror of crates/medianet/src/program.rs for research scripts.

A program is a list of instructions (a, b, mn, mx): read registers a and b, then write
min to register mn and max to register mx (None = that half is absent). Inputs are
registers 0..n-1. The `.mm` text format is the one parsed by the Rust crate.

Verification uses Python big integers as bitsets over the whole admissible 0-1 input set
(bit s of register r = value of r on input vector s), so a program check is one big-int
AND/OR per live op.
"""
import itertools


class Prog:
    def __init__(self, n, instrs, outputs, name="", pre=None, spec="median", comments=()):
        self.n, self.instrs, self.outputs = n, list(instrs), list(outputs)
        self.name, self.pre, self.spec, self.comments = name, pre, spec, list(comments)

    # -- liveness ---------------------------------------------------------------------------
    def liveness(self):
        live = set(self.outputs)
        res = [None] * len(self.instrs)
        for k in range(len(self.instrs) - 1, -1, -1):
            a, b, mn, mx = self.instrs[k]
            lmin = mn is not None and mn in live
            lmax = mx is not None and mx in live
            res[k] = (lmin, lmax)
            live.discard(mn); live.discard(mx)
            if lmin or lmax:
                live.add(a); live.add(b)
        return res

    def live_ops(self):
        return sum(x + y for x, y in self.liveness())

    def dce(self):
        out = []
        for (a, b, mn, mx), (lm, lx) in zip(self.instrs, self.liveness()):
            if lm or lx:
                out.append((a, b, mn if lm else None, mx if lx else None))
        return Prog(self.n, out, self.outputs, self.name, self.pre, self.spec, self.comments)

    def ranks(self):
        if self.spec == "median":
            return [(self.n - 1) // 2]
        if self.spec == "sort":
            return list(range(self.n))
        return list(self.spec)

    # -- verification ---------------------------------------------------------------------------
    def eval_bits(self, inputs):
        reg = dict(enumerate(inputs))
        for a, b, mn, mx in self.instrs:
            x, y = reg[a], reg[b]
            if mn is not None:
                reg[mn] = x & y
            if mx is not None:
                reg[mx] = x | y
        return [reg[o] for o in self.outputs]

    def verify(self, care=None):
        care = care or CareSet.for_prog(self)
        outs = self.eval_bits(care.inputs)
        for o, r in zip(outs, self.ranks()):
            if o != care.rank_mask(r):
                return False
        return True

    # -- text -----------------------------------------------------------------------------------
    def to_text(self):
        lines = ["# " + c for c in self.comments]
        lines += ["medianet 1", f"name {self.name}", f"n {self.n}"]
        lines.append("pre none" if self.pre is None else f"pre cols {self.pre[0]} {self.pre[1]}")
        if self.spec == "median":
            lines.append("spec median")
        elif self.spec == "sort":
            lines.append("spec sort")
        else:
            lines.append("spec ranks " + " ".join(map(str, self.spec)))
        lines.append(f"live {self.live_ops()}")
        for a, b, mn, mx in self.instrs:
            if mn == a and mx == b:
                lines.append(f"cx {a} {b}")
            else:
                if mn is not None:
                    assert mn not in (a, b) or mx is None
                    lines.append(f"min {mn} {a} {b}")
                if mx is not None:
                    lines.append(f"max {mx} {a} {b}")
        lines.append("out " + " ".join(map(str, self.outputs)))
        return "\n".join(lines) + "\n"

    def to_ssa(self):
        """Rename to SSA form: every live half writes a fresh register >= n."""
        p = self.dce()
        cur = list(range(p.n)) + [None] * 4096
        nxt = p.n
        out = []
        for a, b, mn, mx in p.instrs:
            ra, rb = cur[a], cur[b]
            if mn is not None:
                out.append((ra, rb, nxt, None)); cur[mn] = nxt; nxt += 1
            if mx is not None:
                out.append((ra, rb, None, nxt)); cur[mx] = nxt; nxt += 1
        return Prog(p.n, out, [cur[o] for o in p.outputs], p.name, p.pre, p.spec, p.comments)


def parse(text):
    n, pre, spec, name, instrs, outs, comments = 0, None, "median", "", [], [], []
    for raw in text.splitlines():
        line = raw.strip()
        if not line:
            continue
        if line.startswith("#"):
            comments.append(line[1:].strip()); continue
        t = line.split("#")[0].split()
        kw = t[0]
        if kw == "medianet":
            continue
        if kw == "name": name = t[1]
        elif kw == "n": n = int(t[1])
        elif kw == "pre": pre = None if t[1] == "none" else (int(t[2]), int(t[3]))
        elif kw == "spec": spec = t[1] if t[1] in ("median", "sort") else [int(x) for x in t[2:]]
        elif kw == "live": pass
        elif kw == "cx": a, b = int(t[1]), int(t[2]); instrs.append((a, b, a, b))
        elif kw == "min": instrs.append((int(t[2]), int(t[3]), int(t[1]), None))
        elif kw == "max": instrs.append((int(t[2]), int(t[3]), None, int(t[1])))
        elif kw == "out": outs = [int(x) for x in t[1:]]
    return Prog(n, instrs, outs, name, pre, spec, comments)


class CareSet:
    """All admissible 0-1 input vectors, as one bitset per input."""
    _cache = {}

    def __init__(self, n, pre):
        self.n, self.pre = n, pre
        if pre is None:
            vecs = list(itertools.product((0, 1), repeat=n))
        else:
            cols, h = pre
            colvals = [tuple([0] * (h - s) + [1] * s) for s in range(h + 1)]
            vecs = [sum((colvals[s] for s in st), ()) for st in itertools.product(range(h + 1), repeat=cols)]
        self.vecs = vecs
        self.size = len(vecs)
        self.weight = [sum(v) for v in vecs]
        self.inputs = [self._pack([v[i] for v in vecs]) for i in range(n)]
        self._rank = {}

    @staticmethod
    def _pack(bits):
        """List of 0/1 (bit s = bits[s]) -> Python int, in linear time."""
        buf = bytearray((len(bits) + 7) // 8)
        for s, b in enumerate(bits):
            if b:
                buf[s >> 3] |= 1 << (s & 7)
        return int.from_bytes(bytes(buf), "little")

    def rank_mask(self, r):
        # rank-r output is 1 iff weight >= n - r
        if r not in self._rank:
            self._rank[r] = self._pack([w >= self.n - r for w in self.weight])
        return self._rank[r]

    @classmethod
    def for_prog(cls, p):
        key = (p.n, p.pre)
        if key not in cls._cache:
            cls._cache[key] = CareSet(p.n, p.pre)
        return cls._cache[key]


def from_ce(n, pairs, name, spec="median", outputs=None, comments=()):
    instrs = [(a, b, a, b) for a, b in pairs]
    if outputs is None:
        outputs = [n // 2] if spec == "median" else list(range(n))
    return Prog(n, instrs, outputs, name, None, spec, comments)
