#!/usr/bin/env python3
"""Oracle corpora for crates/checkdigit, independent of the Rust code.

Writes
  crates/checkdigit/tests/data/oracle.tsv    scheme, string, valid (0/1), check of the payload ('-' if n/a)
  crates/checkdigit/tests/data/profiles.tsv  scheme, length, words, class, total, undetected, method

Validity comes from python-stdnum 2.2 (requirements.txt) wherever it has the scheme; the rest
(kr-brn, kr-crn, kr-frn, vin, mod661-26, mod1271-36, cd32, cd36, q10-l3) are written here from the
published formulas, in a different style from the Rust automata (explicit weights, no shared tables
except Verhoeff's/Damm's, which come from stdnum).

Profiles are computed two ways, neither shared with Rust:
  brute  enumerate every well-formed string of a small length, call the validator above as a black
         box on the string and on every error variant;
  dp     a forward pair-state program over automata written here (decimal schemes, lengths up to 13);
         each automaton is first checked against the black-box validator on every string of length
         <= 5 and on 3,000 random strings per length.
Run: python3 -I gen.py   (about a minute)."""
import itertools
import os
import sys

from stdnum import damm, ean, isbn, issn, luhn, verhoeff, iso6346, casrn
from stdnum.iso7064 import mod_11_2, mod_11_10, mod_37_2, mod_37_36, mod_97_10
from stdnum.kr import rrn
from stdnum.us import rtn
from stdnum import iban as std_iban

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.normpath(os.path.join(HERE, "..", "..", ".."))
OUT = os.path.join(ROOT, "crates", "checkdigit", "tests", "data")

DIG = "0123456789"
LET = "ABCDEFGHIJKLMNOPQRSTUVWXYZ"
ALN = DIG + LET
CROCK = "0123456789ABCDEFGHJKMNPQRSTVWXYZ"
VINC = "0123456789ABCDEFGHJKLMNPRSTUVWXYZ"

# ---------------------------------------------------------------- validators (black boxes)

def gf32_mul(a, b):
    r = 0
    for _ in range(5):
        if b & 1:
            r ^= a
        b >>= 1
        a <<= 1
        if a & 32:
            a ^= 0b100101
    return r


def cd32_valid(s):
    # sum_j alpha^j * v(x_{n-1-j}) == 0 in GF(32), alpha = x, explicit powers
    acc, w = 0, 1
    for ch in reversed(s):
        acc ^= gf32_mul(w, CROCK.index(ch))
        w = gf32_mul(w, 2)
    return acc == 0


def f4_mul(a, b):  # GF(4) = F2[w]/(w^2+w+1), bits (a0, a1)
    a0, a1, b0, b1 = a & 1, a >> 1, b & 1, b >> 1
    c0 = (a0 & b0) ^ (a1 & b1)
    c1 = (a0 & b1) ^ (a1 & b0) ^ (a1 & b1)
    return c0 | (c1 << 1)


def f9_mul(a, b):  # GF(9) = F3[i]/(i^2+1), a = a0 + 3 a1
    a0, a1, b0, b1 = a % 3, a // 3, b % 3, b // 3
    return (a0 * b0 - a1 * b1) % 3 + 3 * ((a0 * b1 + a1 * b0) % 3)


def cd36_valid(s):
    # weights (w^j, (1+i)^j) for j counted from the right; sum must be (0, 0)
    s4 = s9 = 0
    w4, w9 = 1, 1
    for ch in reversed(s):
        v = ALN.index(ch)
        s4 ^= f4_mul(w4, v // 9)
        t = f9_mul(w9, v % 9)
        s9 = (s9 % 3 + t % 3) % 3 + 3 * ((s9 // 3 + t // 3) % 3)
        w4 = f4_mul(w4, 2)
        w9 = f9_mul(w9, 1 + 3)
    return s4 == 0 and s9 == 0


def horner_valid(s, alphabet, r, m):
    return sum(alphabet.index(c) * pow(r, len(s) - 1 - i, m) for i, c in enumerate(s)) % m == 1


def brn_valid(s):
    w = [1, 3, 7, 1, 3, 7, 1, 3, 5]
    t = sum(int(s[i]) * w[i] for i in range(9)) + int(s[8]) * 5 // 10
    return (10 - t % 10) % 10 == int(s[9])


def crn_valid(s):
    t = sum(int(s[i]) * (1 if i % 2 == 0 else 2) for i in range(12))
    return (10 - t % 10) % 10 == int(s[12])


def frn_valid(s):
    w = [2, 3, 4, 5, 6, 7, 8, 9, 2, 3, 4, 5]
    t = sum(int(s[i]) * w[i] for i in range(12))
    return (13 - t % 11) % 10 == int(s[12])


VIN_T = dict(zip("ABCDEFGHJKLMNPRSTUVWXYZ", [1, 2, 3, 4, 5, 6, 7, 8, 1, 2, 3, 4, 5, 7, 9, 2, 3, 4, 5, 6, 7, 8, 9]))
VIN_W = [8, 7, 6, 5, 4, 3, 2, 10, 0, 9, 8, 7, 6, 5, 4, 3, 2]


def vin_valid(s):
    t = sum((int(c) if c.isdigit() else VIN_T[c]) * w for c, w in zip(s, VIN_W)) % 11
    return ("X" if t == 10 else str(t)) == s[8]


Q10 = {}
for line in open(os.path.join(HERE, "..", "codes", "q10_L3_all.txt")):
    if line.strip():
        a, b, c = map(int, line.split())
        Q10[(a, b)] = c


Q10L4 = {}
for line in open(os.path.join(HERE, "..", "codes", "q10_L4_TW_z9.txt")):
    if line.strip():
        a, b, c, d = map(int, line.split())
        Q10L4[(a, b, c)] = d


def iban_valid(s):
    t = s[4:] + s[:4]
    return mod_97_10.is_valid(''.join(str(ALN.index(c)) for c in t))


# scheme -> (validator, allowed(n, i) -> str, lengths, check positions(n))
def last(n):
    return range(n - 1, n)


SCHEMES = {
    "luhn": (luhn.is_valid, lambda n, i: DIG, range(2, 14), last),
    "verhoeff": (verhoeff.is_valid, lambda n, i: DIG, range(2, 14), last),
    "damm": (damm.is_valid, lambda n, i: DIG, range(2, 14), last),
    "gs1": (lambda s: ean.calc_check_digit(s[:-1]) == s[-1], lambda n, i: DIG, range(2, 14), last),
    "isbn10": (isbn.is_valid, lambda n, i: DIG + "X" if i == n - 1 else DIG, [10], last),
    "isbn13": (isbn.is_valid, lambda n, i: ["9", "7", "89"][i] if i < 3 else DIG, [13], last),
    "issn": (issn.is_valid, lambda n, i: DIG + "X" if i == n - 1 else DIG, [8], last),
    "mod11-2": (mod_11_2.is_valid, lambda n, i: DIG + "X" if i == n - 1 else DIG, range(2, 14), last),
    "mod11-10": (mod_11_10.is_valid, lambda n, i: DIG, range(2, 14), last),
    "mod27-26": (lambda s: mod_37_36.is_valid(s, alphabet=LET), lambda n, i: LET, range(2, 9), last),
    "mod37-2": (mod_37_2.is_valid, lambda n, i: ALN + "*" if i == n - 1 else ALN, range(2, 9), last),
    "mod37-36": (mod_37_36.is_valid, lambda n, i: ALN, range(2, 9), last),
    "mod97-10": (mod_97_10.is_valid, lambda n, i: DIG, range(3, 14), lambda n: range(n - 2, n)),
    "mod661-26": (lambda s: horner_valid(s, LET, 26, 661), lambda n, i: LET, range(3, 9), lambda n: range(n - 2, n)),
    "mod1271-36": (lambda s: horner_valid(s, ALN, 36, 1271), lambda n, i: ALN, range(3, 9), lambda n: range(n - 2, n)),
    "kr-brn": (brn_valid, lambda n, i: DIG, [10], last),
    "kr-crn": (crn_valid, lambda n, i: DIG, [13], last),
    "kr-rrn": (lambda s: rrn.calc_check_digit(s[:-1]) == s[-1], lambda n, i: DIG, [13], last),
    "kr-frn": (frn_valid, lambda n, i: DIG, [13], last),
    "iso6346": (lambda s: iso6346.calc_check_digit(s[:-1]) == s[-1],
                lambda n, i: LET if i < 3 else ("JRUZ" if i == 3 else DIG), [11], last),
    "cas": (lambda s: casrn.calc_check_digit(s[:-1]) == s[-1], lambda n, i: DIG, range(5, 11), last),
    "aba": (rtn.is_valid, lambda n, i: DIG, [9], last),
    "vin": (vin_valid, lambda n, i: DIG + "X" if i == 8 else VINC, [17], lambda n: range(8, 9)),
    "cd32": (cd32_valid, lambda n, i: CROCK, range(2, 14), last),
    "cd36": (cd36_valid, lambda n, i: ALN, range(2, 14), last),
    "q10-l3": (lambda s: Q10[(int(s[0]), int(s[1]))] == int(s[2]), lambda n, i: DIG, [3], last),
    "q10-l4": (lambda s: Q10L4[(int(s[0]), int(s[1]), int(s[2]))] == int(s[3]), lambda n, i: DIG, [4], last),
    "iban": (iban_valid, lambda n, i: LET if i < 2 else (DIG if i < 4 else ALN), range(5, 35),
             lambda n: range(2, 4)),
}

# ---------------------------------------------------------------- deterministic randomness

class Rng:
    def __init__(self, seed):
        self.x = seed & ((1 << 64) - 1) or 1

    def next(self):
        x = self.x
        x ^= (x << 13) & ((1 << 64) - 1)
        x ^= x >> 7
        x ^= (x << 17) & ((1 << 64) - 1)
        self.x = x
        return x

    def pick(self, s):
        return s[self.next() % len(s)]


def complete(name, payload):
    """Fill the check positions by trying every allowed character (validator as a black box)."""
    valid, allowed, _, cpos = SCHEMES[name]
    k = 2 if name in ("mod97-10", "mod661-26", "mod1271-36", "iban") else 1
    n = len(payload) + k
    cp = list(cpos(n))
    found = []
    for combo in itertools.product(*[allowed(n, p) for p in cp]):
        chars, it, ci = [], iter(payload), iter(combo)
        for i in range(n):
            chars.append(next(ci) if i in cp else next(it))
        s = "".join(chars)
        if valid(s):
            found.append((s, "".join(combo)))
    return found


def oracle_rows():
    rows = []
    for name, (valid, allowed, lengths, cpos) in SCHEMES.items():
        rng = Rng(hash_name(name))
        lens = list(lengths)
        sample = lens if len(lens) <= 6 else lens[:3] + lens[len(lens) // 2:len(lens) // 2 + 1] + lens[-2:]
        if name == "iban":
            sample = [15, 18, 22, 27, 34]
        for n in sample:
            k = len(list(cpos(n)))
            cp = list(cpos(n))
            for _ in range(12):
                full = "".join(rng.pick(allowed(n, i)) for i in range(n))
                payload = "".join(c for i, c in enumerate(full) if i not in cp)
                sols = complete(name, payload)
                if len(sols) > 1:
                    # two check characters encode more values than the modulus
                    if name == "mod97-10":
                        sols = [x for x in sols if x[1] == mod_97_10.calc_check_digits(payload)]
                    elif name == "iban":
                        sols = [x for x in sols if x[1] == std_iban.calc_check_digits(payload[:2] + "00" + payload[2:])]
                    else:
                        r, m = (26, 661) if name == "mod661-26" else (36, 1271)
                        al = allowed(n, n - 1)
                        sols = [x for x in sols if al.index(x[1][0]) * r + al.index(x[1][1]) < m]
                assert len(sols) == 1, (name, payload, sols)
                good, check = sols[0]
                rows.append((name, good, 1, payload, check))
                # random well-formed string, and every single substitution of the valid one at 3 places
                rows.append((name, full, int(valid(full)), "-", "-"))
                for _ in range(3):
                    p = rng.next() % n
                    c = rng.pick(allowed(n, p))
                    mut = good[:p] + c + good[p + 1:]
                    rows.append((name, mut, int(valid(mut)), "-", "-"))
    return rows


def hash_name(s):
    h = 1469598103934665603
    for ch in s.encode():
        h = ((h ^ ch) * 1099511628211) & ((1 << 64) - 1)
    return h

# ---------------------------------------------------------------- error classes

CLASSES = ["single", "transposition", "twin", "jump-transposition", "jump-twin", "phonetic"]
WIDTH = {"single": 1, "transposition": 2, "twin": 2, "jump-transposition": 3, "jump-twin": 3, "phonetic": 2}


def variants(cls, x, alpha):
    """Corrupted windows for the original window x (alpha = alphabet of the first position)."""
    if cls == "single":
        return [b for b in alpha if b != x]
    if cls == "transposition":
        return [x[1] + x[0]] if x[0] != x[1] else []
    if cls == "twin":
        return [b + b for b in alpha if b != x[0]] if x[0] == x[1] else []
    if cls == "jump-transposition":
        return [x[2] + x[1] + x[0]] if x[0] != x[2] else []
    if cls == "jump-twin":
        return [b + x[1] + b for b in alpha if b != x[0]] if x[0] == x[2] else []
    out = []
    if x[0] == "1" and x[1] in "23456789":
        out.append(x[1] + "0")
    if x[1] == "0" and x[0] in "23456789":
        out.append("1" + x[0])
    return out


def well_formed(allowed, n, i, y):
    return all(c in allowed(n, i + j) for j, c in enumerate(y))


def brute(name, n):
    valid, allowed, _, _ = SCHEMES[name]
    tot = {c: [0, 0] for c in CLASSES}
    words = 0
    for t in itertools.product(*[allowed(n, i) for i in range(n)]):
        s = "".join(t)
        if not valid(s):
            continue
        words += 1
        for c in CLASSES:
            w = WIDTH[c]
            for i in range(n - w + 1):
                for y in variants(c, s[i:i + w], allowed(n, i)):
                    if not well_formed(allowed, n, i, y):
                        continue
                    tot[c][0] += 1
                    if valid(s[:i] + y + s[i + w:]):
                        tot[c][1] += 1
    return words, tot

# ---------------------------------------------------------------- automata for the DP (decimal schemes)
# step(n, i, s, ch) -> s', start, accept(s)

D5 = verhoeff._multiplication_table
VP = verhoeff._permutation_table
DT = damm._operation_table


def luhn_step(n, i, s, c):
    d = int(c)
    if (n - 1 - i) % 2:
        d = sum(divmod(2 * d, 10))
    return (s + d) % 10


def weighted(weights, m):
    return lambda n, i, s, c: (s + weights(n, i) * (10 if c == "X" else int(c))) % m


def rrn_like(base):
    w = [2, 3, 4, 5, 6, 7, 8, 9, 2, 3, 4, 5]

    def step(n, i, s, c):
        if i < 12:
            return (s + w[i] * int(c)) % 11
        return 0 if (base - s) % 10 == int(c) else 1
    return step


def brn_step(n, i, s, c):
    d = int(c)
    w = [1, 3, 7, 1, 3, 7, 1, 3]
    if i < 8:
        return (s + w[i] * d) % 10
    if i == 8:
        return (s + 5 * d + (5 * d) // 10) % 10
    return (s + d) % 10


def hybrid_step(m):
    def step(n, i, s, c):
        p = ((s or m) * 2) % (m + 1)
        return (p + int(c)) % m
    return step


def q10_step(n, i, s, c):
    d = int(c)
    return d if i == 0 else (Q10[(s, d)] if i == 1 else (0 if s == d else 1))


def q10l4_step(n, i, s, c):
    d = int(c)
    if i == 0:
        return d
    if i == 1:
        return 10 * s + d
    if i == 2:
        return Q10L4[(s // 10, s % 10, d)]
    return 0 if s == d else 1


AUTOMATA = {
    # name: (states, start, step, accept)
    "luhn": (10, 0, luhn_step, lambda s: s == 0),
    "verhoeff": (10, 0, lambda n, i, s, c: D5[VP[(n - 1 - i) % 8][int(c)]][s], lambda s: s == 0),
    "damm": (10, 0, lambda n, i, s, c: DT[s][int(c)], lambda s: s == 0),
    "gs1": (10, 0, weighted(lambda n, i: 3 if (n - 1 - i) % 2 else 1, 10), lambda s: s == 0),
    "isbn13": (10, 0, weighted(lambda n, i: 3 if (n - 1 - i) % 2 else 1, 10), lambda s: s == 0),
    "isbn10": (11, 0, weighted(lambda n, i: n - i, 11), lambda s: s == 0),
    "issn": (11, 0, weighted(lambda n, i: n - i, 11), lambda s: s == 0),
    "mod11-2": (11, 0, lambda n, i, s, c: (2 * s + (10 if c == "X" else int(c))) % 11, lambda s: s == 1),
    "mod11-10": (10, 5, hybrid_step(10), lambda s: s == 1),
    "kr-brn": (10, 0, brn_step, lambda s: s == 0),
    "kr-crn": (10, 0, weighted(lambda n, i: 2 if (i % 2 and i < 12) else 1, 10), lambda s: s == 0),
    "kr-rrn": (11, 0, rrn_like(11), lambda s: s == 0),
    "kr-frn": (11, 0, rrn_like(13), lambda s: s == 0),
    "cas": (10, 0, lambda n, i, s, c: (s + (n - 1 - i) * int(c) - (int(c) if i == n - 1 else 0)) % 10,
            lambda s: s == 0),
    "aba": (10, 0, weighted(lambda n, i: [3, 7, 1][i % 3], 10), lambda s: s == 0),
    "q10-l3": (10, 0, q10_step, lambda s: s == 0),
    "q10-l4": (100, 0, q10l4_step, lambda s: s == 0),
}


def run_auto(name, n, s):
    _, start, step, acc = AUTOMATA[name]
    st = start
    for i, c in enumerate(s):
        st = step(n, i, st, c)
    return acc(st)


def check_automaton(name):
    valid, allowed, lengths, _ = SCHEMES[name]
    rng = Rng(hash_name(name) ^ 0xABCDEF)
    checked = 0
    for n in lengths:
        if len(DIG) ** n <= 10 ** 5:
            for t in itertools.product(*[allowed(n, i) for i in range(n)]):
                s = "".join(t)
                assert run_auto(name, n, s) == valid(s), (name, s)
                checked += 1
        for _ in range(3000):
            s = "".join(rng.pick(allowed(n, i)) for i in range(n))
            assert run_auto(name, n, s) == valid(s), (name, s)
            checked += 1
        # valid strings are rare among random ones: also complete random payloads
        for _ in range(300):
            payload = "".join(rng.pick(allowed(n, i)) for i in range(n - 1))
            for c in allowed(n, n - 1):
                s = payload + c
                assert run_auto(name, n, s) == valid(s), (name, s)
                checked += 1
    return checked


def dp(name, n):
    """Forward pair-state program: for each class and window, carry the distribution of
    (state of original, state of corrupted) from the window to the end."""
    ns, start, step, acc = AUTOMATA[name]
    _, allowed, _, _ = SCHEMES[name]
    trans = [{c: [step(n, i, s, c) for s in range(ns)] for c in allowed(n, i)} for i in range(n)]
    pre = [{start: 1}]
    for i in range(n):
        d = {}
        for s, v in pre[-1].items():
            for c in allowed(n, i):
                t = trans[i][c][s]
                d[t] = d.get(t, 0) + v
        pre.append(d)
    words = sum(v for s, v in pre[n].items() if acc(s))
    res = {}
    for cls in CLASSES:
        w = WIDTH[cls]
        tot = und = 0
        for i in range(n - w + 1):
            pairs = {}
            for s, v in pre[i].items():
                for x in itertools.product(*[allowed(n, i + j) for j in range(w)]):
                    x = "".join(x)
                    for y in variants(cls, x, allowed(n, i)):
                        if not well_formed(allowed, n, i, y):
                            continue
                        a = b = s
                        for j in range(w):
                            a = trans[i + j][x[j]][a]
                            b = trans[i + j][y[j]][b]
                        pairs[(a, b)] = pairs.get((a, b), 0) + v
            for j in range(i + w, n):
                nxt = {}
                for (a, b), v in pairs.items():
                    for c in allowed(n, j):
                        k = (trans[j][c][a], trans[j][c][b])
                        nxt[k] = nxt.get(k, 0) + v
                pairs = nxt
            for (a, b), v in pairs.items():
                if acc(a):
                    tot += v
                    if acc(b):
                        und += v
        res[cls] = [tot, und]
    return words, res


def main():
    os.makedirs(OUT, exist_ok=True)
    rows = oracle_rows()
    with open(os.path.join(OUT, "oracle.tsv"), "w") as f:
        f.write("# scheme\tstring\tvalid\tpayload\tcheck  (python-stdnum 2.2 + research/checkdigit/oracle/gen.py)\n")
        for r in rows:
            f.write("\t".join(map(str, r)) + "\n")
    print(f"oracle: {len(rows)} rows, {len(SCHEMES)} schemes", file=sys.stderr)

    prof = []
    # brute force at small lengths: black-box validators
    small = {"luhn": [2, 3, 4, 5], "verhoeff": [2, 3, 4, 5], "damm": [2, 3, 4, 5], "gs1": [2, 3, 4, 5],
             "mod11-2": [2, 3, 4, 5], "mod11-10": [2, 3, 4, 5], "mod97-10": [3, 4, 5],
             "mod27-26": [2, 3], "mod37-2": [2, 3], "mod37-36": [2, 3], "mod661-26": [3], "mod1271-36": [3],
             "cd32": [2, 3], "cd36": [2, 3], "cas": [5], "q10-l3": [3], "q10-l4": [4]}
    for name, lens in small.items():
        for n in lens:
            words, t = brute(name, n)
            for c in CLASSES:
                prof.append((name, n, words, c, t[c][0], t[c][1], "brute"))
    # pair-state DP at the lengths of the table
    for name in AUTOMATA:
        chk = check_automaton(name)
        print(f"automaton {name}: agrees with the validator on {chk} strings", file=sys.stderr)
        lens = [n for n in SCHEMES[name][2] if 4 <= n <= 13] or list(SCHEMES[name][2])
        for n in lens:
            words, t = dp(name, n)
            for c in CLASSES:
                prof.append((name, n, words, c, t[c][0], t[c][1], "dp"))
            # where both exist, brute and dp must agree
    seen = {}
    for r in prof:
        key = (r[0], r[1], r[3])
        if key in seen:
            assert seen[key][2] == r[2] and seen[key][4:6] == r[4:6], (r, seen[key])
        seen[key] = r
    with open(os.path.join(OUT, "profiles.tsv"), "w") as f:
        f.write("# scheme\tlength\twords\tclass\ttotal\tundetected\tmethod  (research/checkdigit/oracle/gen.py)\n")
        for r in prof:
            f.write("\t".join(map(str, r)) + "\n")
    print(f"profiles: {len(prof)} rows", file=sys.stderr)


if __name__ == "__main__":
    main()
