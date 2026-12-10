"""Mixed binary-ternary string rewriting systems that simulate Collatz-type maps.

Symbols (one character each; the paper's glyphs in brackets):
    B  start marker [|>], stands for the leading binary digit 1   (value 1)
    f  binary 0      x -> 2x          t  binary 1      x -> 2x+1
    0  ternary 0     x -> 3x          1  ternary 1     x -> 3x+1     2  ternary 2  x -> 3x+2
    E  end marker [<|]                x -> x
    D  odd end marker [*]             x -> 2x+1   (systems on odd numbers)

A canonical string is B w E (or B w D): its value is read left to right starting from 1.
This follows Yolcu, Aaronson and Heule, "An Automated Approach to the Collatz Conjecture"
(CADE 2021 / JAR 2023, arXiv:2105.14697), Section 3.3 and Section 4.
"""
from fractions import Fraction

DIGITS = {"f": (2, 0), "t": (2, 1), "0": (3, 0), "1": (3, 1), "2": (3, 2)}
ENDS = {"E": (1, 0), "D": (2, 1)}
START = "B"

# Auxiliary rules X = A u B (swap the base of adjacent positions, value preserved).
AUX_A = ["f0>0f", "f1>0t", "f2>1f", "t0>1t", "t1>2f", "t2>2t"]
AUX_B = ["B0>Bt", "B1>Bff", "B2>Bft"]
AUX = AUX_A + AUX_B


def parse_rule(s):
    l, r = s.split(">")
    return (l, r)


def affine(s):
    """Affine map x -> a*x + b of a string without B, read left to right; x is the value of
    everything to its left. With a leading B the result is a constant (a = 0)."""
    a, b = 1, 0
    for i, ch in enumerate(s):
        if ch == START:
            if i != 0:
                raise ValueError("B not at start: " + s)
            a, b = 0, 1
        elif ch in DIGITS:
            m, c = DIGITS[ch]
            a, b = m * a, m * b + c
        elif ch in ENDS:
            if i != len(s) - 1:
                raise ValueError("end marker not at end: " + s)
            m, c = ENDS[ch]
            a, b = m * a, m * b + c
        else:
            raise ValueError("bad symbol %r" % ch)
    return a, b


def value(s):
    a, b = affine(s)
    assert a == 0
    return b


# ---- maps -------------------------------------------------------------------------------
# A branch is (modulus, residue, p, q, s): on n == residue (mod modulus), G(n) = (p*n + q)/s.

def collatz_C_branch(res, mod):
    return (mod, res, 1, 0, 2) if res % 2 == 0 else (mod, res, 3, 1, 1)


def collatz_T_branch(res, mod):
    return (mod, res, 1, 0, 2) if res % 2 == 0 else (mod, res, 3, 1, 2)


def S_branch(res, mod):
    """Yolcu et al.'s accelerated map S on odd numbers (Section 4.4)."""
    assert res % 2 == 1
    if res % 4 == 3:
        return (mod, res, 3, 1, 2)
    if res % 8 == 1:
        return (mod, res, 3, 1, 4)
    if res % 8 == 5:
        return (mod, res, 1, -1, 4)
    raise ValueError


def bits(n, k):
    """k binary digits of n (most significant first) as f/t symbols."""
    return "".join("t" if (n >> i) & 1 else "f" for i in range(k - 1, -1, -1))


def tail_string(c, a):
    """String w with affine(w)(x) = a*x + c for a = 2^j * 3^e with e in {0,1}, 0 <= c < a.
    Writes the ternary digit (if any) first, then j binary digits."""
    j = 0
    aa = a
    while aa % 2 == 0:
        aa //= 2
        j += 1
    assert aa in (1, 3) and 0 <= c < a, (c, a)
    if aa == 1:
        return bits(c, j)
    hi, lo = divmod(c, 2 ** j)
    return str(hi) + bits(lo, j)


def dynamic_rule(branch, k, end="E"):
    """Rule that applies one branch on numbers whose last k binary digits are fixed.
    For end == 'E' the residue is taken mod 2^k of the value; for end == 'D' the string
    w D represents 2*val(w)+1, so the residue is mod 2^(k+1) and must be odd."""
    mod, res, p, q, s = branch
    if end == "E":
        assert mod == 2 ** k
        lhs = bits(res, k) + "E"
        # value = 2^k x + res ; image = (p*(2^k x + res) + q)/s
        num_a, num_c = p * 2 ** k, p * res + q
    else:
        assert mod == 2 ** (k + 1) and res % 2 == 1
        lhs = bits(res >> 1, k) + "D"
        num_a, num_c = p * 2 ** (k + 1), p * res + q
    assert num_a % s == 0 and num_c % s == 0, (branch, k)
    A, Cc = num_a // s, num_c // s
    if end == "E":
        rhs = tail_string(Cc, A) + "E" if A > 1 or Cc else "E"
        # A must be 2^j or 3*2^j; if A == 1 then Cc == 0 and rhs is just E
    else:
        # image must be odd: A x + Cc = 2*(A/2 x + (Cc-1)/2) + 1
        assert A % 2 == 0 and Cc % 2 == 1
        rhs = tail_string((Cc - 1) // 2, A // 2) + "D"
    rule = (lhs, rhs)
    check_dynamic(rule, branch)
    return rule


# ---- semantic checks ----------------------------------------------------------------------

def check_aux(rule):
    l, r = rule
    if affine(l) != affine(r):
        raise AssertionError("aux rule changes value: %s>%s" % rule)


def check_dynamic(rule, branch):
    """For every prefix value x: value(r)(x) == G(value(l)(x)) on the branch's class."""
    l, r = rule
    mod, res, p, q, s = branch
    al, bl = affine(l)
    ar, br = affine(r)
    if al % mod != 0 or bl % mod != res % mod:
        raise AssertionError("lhs %s not inside class %d mod %d" % (l, res, mod))
    # s*(ar x + br) == p*(al x + bl) + q  as polynomials in x
    if s * ar != p * al or s * br != p * bl + q:
        raise AssertionError("rule %s>%s does not apply the branch" % rule)


# ---- catalog --------------------------------------------------------------------------------

def system_T():
    """The 11-rule SRS T for the Collatz map T(n) = n/2 | (3n+1)/2 (Section 3.3)."""
    d = [dynamic_rule(collatz_T_branch(0, 2), 1), dynamic_rule(collatz_T_branch(1, 2), 1)]
    return d, [parse_rule(x) for x in AUX]


def system_S():
    """The SRS S simulating the map S on odd numbers (Section 4.4)."""
    d = [dynamic_rule(S_branch(1, 8), 2, "D"), dynamic_rule(S_branch(5, 8), 2, "D"),
         dynamic_rule(S_branch(3, 4), 1, "D")]
    return d, [parse_rule(x) for x in AUX]


def system_split(kind, k):
    """Dynamic rules for every residue class mod 2^k.
    kind 'C': Collatz map C (n/2, 3n+1) on every class (even and odd split);
    kind 'Ceven': C with even classes split and one odd rule t E -> 2 f E;
    kind 'Todd': T with odd classes split and one even rule f E -> E."""
    mod = 2 ** k
    rules = {}
    if kind == "C":
        for r in range(mod):
            rules[r] = dynamic_rule(collatz_C_branch(r, mod), k)
    elif kind == "Ceven":
        for r in range(0, mod, 2):
            rules[r] = dynamic_rule(collatz_C_branch(r, mod), k)
        rules["odd"] = dynamic_rule(collatz_C_branch(1, 2), 1)
    elif kind == "Todd":
        for r in range(1, mod, 2):
            rules[r] = dynamic_rule(collatz_T_branch(r, mod), k)
        rules["even"] = dynamic_rule(collatz_T_branch(0, 2), 1)
    else:
        raise ValueError(kind)
    return rules


def avoid_system(k, avoid, kind=None):
    """SRS whose termination (on canonical strings) means: every nonconvergent Collatz
    trajectory contains some n with n mod 2^k in `avoid`."""
    avoid = sorted(set(avoid))
    if kind is None:
        if all(r % 2 == 0 for r in avoid):
            kind = "Ceven"
        elif all(r % 2 == 1 for r in avoid):
            kind = "Todd"
        else:
            kind = "C"
    rules = system_split(kind, k)
    dyn = [rl for key, rl in rules.items() if key not in avoid]
    return dyn, [parse_rule(x) for x in AUX], kind


def rule_str(rule):
    return rule[0] + ">" + rule[1]


if __name__ == "__main__":
    d, x = system_T()
    print("T:", [rule_str(r) for r in d + x])
    d, x = system_S()
    print("S:", [rule_str(r) for r in d + x])
    for kind in ("Ceven", "Todd"):
        for k in (2, 3):
            print(kind, k, {key: rule_str(r) for key, r in system_split(kind, k).items()})
    print("C 4", {key: rule_str(r) for key, r in system_split("C", 4).items()})
    for x_ in AUX:
        check_aux(parse_rule(x_))
    print("aux ok")
