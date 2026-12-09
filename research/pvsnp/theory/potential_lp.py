#!/usr/bin/env python3
"""Can re-weighting the potential of Mishra & Santhanam (ECCC TR26-260) beat 3.5n?

The paper's potential is W = alpha*s + beta*q + sum_x wt(x) with
wt(deg 0) = 0, wt(deg 1) = w1, wt(deg >= 2) = w2, and (alpha, beta, w1, w2) =
(2, 3, 6, 7). Lemma 4.2 shows dW <= c*da with c = 14 in every case, which gives
s >= (c - max(w1, w2)) / alpha * n - O(d) = 3.5n.

Below, every case bound of the paper is rewritten with symbolic weights (the
printed arithmetic, term by term; see POTENTIAL_3_5N.md for the quotes). Each
case is a linear constraint on (alpha, beta, w1, w2, c). We check three things
with exact rational arithmetic:

 1. the paper's weights satisfy every constraint with c = 14;
 2. a dual certificate: two of the Case 8 constraints alone imply
    c - max(w1, w2) <= 3.5 * alpha, for every choice of weights;
 3. a random search over 40,000 weight vectors finds none that satisfies all
    constraints with (c - max(w1, w2)) / alpha > 3.5.

Exit status 0 iff all three hold.
"""
import random
import sys
from fractions import Fraction as F


def case_constraints(a, b, w1, w2):
    """Return list of (name, value, kind): kind 'le0' means value <= 0 is
    required (da = 0 steps); kind 'rate' means value is the decrease per unit
    of a, i.e. we need value >= c."""
    out = []
    # Case 1 (deletions, da = 0): an isolated parameter may gain a child
    out.append(("1:D1/D3", -a + (w2 - w1), "le0"))
    out.append(("1:D4", -a - w1 + w2, "le0"))
    # Case 2: AND on unpaired isolated z and w
    out.append(("2:unpaired-w", w1 + w1 + a, "rate"))               # -6-6-2
    out.append(("2:paired-w", -b - w1 - a + w2, "le0"))              # -3-6-2+7
    # Case 3: paired parameter of degree 0 or >= 2
    out.append(("3:deg0", -b, "le0"))
    out.append(("3:deg2", -b - 2 * a + w2, "le0"))                   # -3-4+7
    # Case 4: partners share a child
    out.append(("4", -b - a, "le0"))
    # Case 5: fix r, delete H_r (+1), then D4 on p (-1)
    out.append(("5", (-b - a + w1) + (-a - w1 + w2), "le0"))
    # Case 6: AND with a paired input
    out.append(("6:unpaired-w", w2 + b + 2 * a, "rate"))              # -7-3-4
    out.append(("6:paired-w", -2 * b - 2 * a + w2, "le0"))           # -6-4+7
    # Case 7: deg x = deg y = 2, shared second child
    out.append(("7", 2 * w2 + 2 * a, "rate"))                         # -7-7-4
    # Case 8: dW <= -w2 - a*(deg x + k) + k1*(w2 - w1) [- (w2 - w1) if deg x = 2: y drops 7 -> 6]
    for degx in (2, 3, 4, 5):
        for k in (1, 2, 3, 4):
            for k1 in range(0, k + 1):
                if degx == 2 and k == 1 and k1 == 1:
                    continue  # bottleneck, handled by Cases 9 and 10
                dec = w2 + a * (degx + k) - k1 * (w2 - w1)
                if degx == 2:
                    dec += (w2 - w1)
                out.append((f"8:deg{degx},k{k},k1{k1}", dec, "rate"))
    # Case 9: x, y, z lose 7, 7, 6; four deletions; da = -2
    out.append(("9", (2 * w2 + w1 + 4 * a) / 2, "rate"))
    # Case 10: two gates, x and y lose 7 each, z (6) replaced, new pair +3, w +7
    out.append(("10", 2 * a + 2 * w2 + w1 - b - w2, "rate"))
    return out


def feasible_rate(a, b, w1, w2):
    """Largest c allowed by the 'rate' constraints, or None if a 'le0' fails."""
    cs = case_constraints(a, b, w1, w2)
    if any(v > 0 for _, v, kind in cs if kind == "le0"):
        return None
    return min(v for _, v, kind in cs if kind == "rate")


def main():
    ok = True
    # 1. the paper's weights
    a, b, w1, w2 = F(2), F(3), F(6), F(7)
    c = feasible_rate(a, b, w1, w2)
    tight = [n for n, v, k in case_constraints(a, b, w1, w2) if k == "rate" and v == c]
    print(f"paper weights (2,3,6,7): best c = {c}, bound = {(c - max(w1, w2)) / a}n")
    print("  tight cases:", ", ".join(tight))
    ok &= c == 14 and (c - max(w1, w2)) / a == F(7, 2)
    # 2. dual certificate. Case 8 (deg 3, k 1, k1 1): c <= w1 + 4a.
    #    Case 8 (deg 2, k 1, k1 0): c <= 2*w2 - w1 + 3a.
    #    If w2 >= w1: sum -> 2c <= 2*w2 + 7a -> c - w2 <= 3.5a.
    #    If w1 >  w2: second -> c <= w1 + 3a + 2(w2 - w1) < w1 + 3a -> c - w1 < 3a.
    for _ in range(1000):
        a = F(random.randint(1, 50), random.randint(1, 10))
        w1 = F(random.randint(-50, 200), random.randint(1, 10))
        w2 = F(random.randint(-50, 200), random.randint(1, 10))
        c1 = w1 + 4 * a
        c2 = 2 * w2 - w1 + 3 * a
        cmax = min(c1, c2)
        if (cmax - max(w1, w2)) / a > F(7, 2):
            ok = False
            print("certificate violated", a, w1, w2)
    print("dual certificate (Case 8 pair) holds on 1000 random rational points:", ok)
    # 3. random search over all constraints
    best = None
    rnd = random.Random(1)
    for _ in range(40000):
        a = F(2)
        b = F(rnd.randint(0, 400), 20)
        w1 = F(rnd.randint(0, 400), 20)
        w2 = F(rnd.randint(0, 400), 20)
        c = feasible_rate(a, b, w1, w2)
        if c is None:
            continue
        val = (c - max(w1, w2)) / a
        if best is None or val > best[0]:
            best = (val, b, w1, w2, c)
    print(f"random search: best bound {best[0]}n = {float(best[0]):.4f}n at beta={best[1]}, w1={best[2]}, w2={best[3]}, c={best[4]}")
    ok &= best[0] <= F(7, 2)
    print("RESULT:", "PASS" if ok else "FAIL")
    sys.exit(0 if ok else 1)


if __name__ == "__main__":
    main()
