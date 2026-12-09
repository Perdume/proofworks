#!/usr/bin/env python3
"""Restriction lemma for min/max (AND/OR) circuit size, and the checks it needs (OP-02).

Lemma. Let f be computed on an admissible set A (here: k sorted columns), and let rho fix m
inputs to constants so that the vectors of A that agree with rho are again sorted columns
(each column loses some bottom entries, fixed to 0 = -inf, and some top entries, fixed to
1 = +inf). If every fixed input is essential for f on A and f|rho is not constant, then

        L(f) >= L(f|rho) + m.

Proof. Take a minimum circuit K for f. Call a node constant under rho if it is a fixed input,
or a gate with two constant operands, or AND with a 0 operand, or OR with a 1 operand; call a
gate a copy if it has exactly one constant operand and is not constant (AND(1, y), OR(0, y)).
Let D be the constant and copy gates; dropping them (constants propagate, a copy is replaced
by its other operand) leaves a circuit for f|rho with |K| - |D| gates (the output is not
constant because f|rho is not). Every constant node is read by at least one gate of K: a
fixed input because it is essential, a constant gate because a minimum circuit has no unread
gate except the output. Every reader of a constant node is in D. Counting the edges from
constant nodes into D: at least m + |D_const| (one per constant node), at most
2|D_const| + |D_copy| (a copy gate reads one constant, a constant gate at most two). So
m <= |D_const| + |D_copy| = |D|, and L(f|rho) <= |K| - |D| <= L(f) - m.

The restricted problem is a threshold on sorted columns of smaller heights, whose exact size
is in reach of SAT (maj_cnf.py --heights ... and its DRAT certificates).

usage:
  sel_reduction.py                      the sel3x3 instance behind SEL3x3_lb12.cert
  sel_reduction.py K SPEC CERT_L        kxk median, SPEC = b:t per column (b bottom entries
                                        fixed to 0, t top entries fixed to 1), CERT_L = proven
                                        lower bound of the restricted problem; prints the bound
Checks: every fixed input essential (by column weights, plus full enumeration when k <= 5),
the restricted set and function (by enumeration when k <= 5, else by column weights), f|rho
not constant. Exit 0 when every check passes.
"""
import itertools
import sys


def admissible(heights):
    cols = [[tuple([0] * (h - w) + [1] * w) for w in range(h + 1)] for h in heights]
    return [sum((cols[c][w] for c, w in enumerate(st)), ())
            for st in itertools.product(*[range(h + 1) for h in heights])]


def check_restriction(k, spec, verbose=True):
    """spec: list of (b, t) per column. Returns (ok, m, heights', threshold')."""
    n, t = k * k, (k * k + 1) // 2
    ok = True

    def check(cond, msg):
        nonlocal ok
        if verbose or not cond:
            print(("ok    " if cond else "FAIL  ") + msg)
        ok &= bool(cond)

    check(len(spec) == k and all(b >= 0 and tt >= 0 and b + tt <= k for b, tt in spec), "spec well formed")
    m = sum(b + tt for b, tt in spec)
    heights = [k - b - tt for b, tt in spec]
    t2 = t - sum(tt for _, tt in spec)
    # essential inputs, by column weights: input (c, i) (row i ascending) is 1 iff w_c >= k - i;
    # it is essential iff the other columns can sum to exactly t - (k - i)
    def essential(c, i):
        need = t - (k - i)
        return 0 <= need <= (k - 1) * k
    fixed = [(c, i) for c, (b, tt) in enumerate(spec) for i in list(range(b)) + list(range(k - tt, k))]
    check(len(fixed) == m, f"{m} fixed inputs")
    check(all(essential(c, i) for c, i in fixed), "every fixed input is essential (column-weight argument)")
    check(0 < t2 <= sum(heights), f"f|rho = [weight >= {t2}] on columns {[h for h in heights if h]} is not constant")
    if k <= 5:
        adm = admissible([k] * k)
        f = {v: int(sum(v) >= t) for v in adm}
        idx = {(c, i): c * k + i for c in range(k) for i in range(k)}
        for c, i in fixed:
            x = idx[c, i]
            check(any(v[x] == 0 and v[:x] + (1,) + v[x + 1:] in f and f[v] != f[v[:x] + (1,) + v[x + 1:]]
                      for v in adm), f"input (col {c}, row {i}) essential by enumeration")
        val = {idx[c, i]: (0 if i < spec[c][0] else 1) for c, i in fixed}
        sub = [v for v in adm if all(v[x] == y for x, y in val.items())]
        keep = [x for x in range(n) if x not in val]
        proj = sorted(tuple(v[x] for x in keep) for v in sub)
        check(proj == sorted(admissible([h for h in heights if h])),
              f"vectors agreeing with rho = sorted columns {[h for h in heights if h]} ({len(proj)} vectors)")
        check(all(f[v] == int(sum(v[x] for x in keep) >= t2) for v in sub), f"f|rho = [weight >= {t2}] by enumeration")
    return ok, m, [h for h in heights if h], t2


def sel3x3_main():
    # sel3x3 with a0 = -inf (column A bottom) and b2 = +inf (column B top)
    ok, m, hs, t2 = check_restriction(3, [(1, 0), (0, 1), (0, 0)])
    ok &= (m == 2 and hs == [2, 2, 3] and t2 == 4)
    print(f"restricted problem: median of 7 on sorted columns {hs} (threshold {t2}); "
          f"L(sel3x3) >= L(that) + {m}")
    print("lemma: all checks pass" if ok else "lemma: CHECK FAILED")
    return ok


def main():
    if len(sys.argv) == 1:
        sys.exit(0 if sel3x3_main() else 1)
    k = int(sys.argv[1])
    spec = [tuple(int(x) for x in part.split(":")) for part in sys.argv[2].split(",")]
    lb = int(sys.argv[3])
    ok, m, hs, t2 = check_restriction(k, spec)
    print(f"sel{k}x{k} >= {lb} + {m} = {lb + m}  (restricted: [weight >= {t2}] on sorted columns {hs})")
    sys.exit(0 if ok else 1)


if __name__ == "__main__":
    main()
