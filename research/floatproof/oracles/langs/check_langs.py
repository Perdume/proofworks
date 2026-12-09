#!/usr/bin/env python3
"""Classify other languages' shortest float printers on floatproof's
boundary-hard corpus (crates/floatproof/corpus).

usage: check_langs.py CORPUS_DIR OUT_DIR NAME...

OUT_DIR/<NAME>.out holds one printed value per corpus line (f64 lines first,
then f32 lines, in corpus order; "-" means the printer has no such width),
after a "# version" header line. Each output is parsed as an exact decimal and
compared with the corpus's expected shortest decimal:

  ok          the expected digits (shortest, closest, ties to even)
  tie-away    the ties-away-from-zero column instead (an exact tie broken up)
  fewest-chars a plain integer with as many characters as the shortest digits
              padded with zeros, equal to the exact value (C++ to_chars counts
              characters, not significant digits, then takes the closest)
  longer      reads back to the same bits but has more significant digits
  not-closest same length as the shortest but not the closest such decimal
  no-roundtrip reads back to a different float (exact rational rounding)

Shortest-and-closest means ok + tie-away. Nothing here shares code with the
crate: parsing and round-to-nearest-even are done with Python Fractions.
"""
import gzip, os, re, sys
from fractions import Fraction

NUM = re.compile(r"^(-?)(\d*)(?:\.(\d*))?(?:[eE]([+-]?\d+))?$")
WIDTH = {"f64": (53, -1074, 1024), "f32": (24, -149, 128)}  # precision, min exponent of ulp, max exponent


def load(corpus):
    rows = []
    with gzip.open(os.path.join(corpus, "f64_hard.tsv.gz"), "rt") as f:
        rows += [("f64",) + tuple(l.split("\t")[:3]) for l in f if not l.startswith("#")]
    with open(os.path.join(corpus, "f32_hard.tsv")) as f:
        rows += [("f32",) + tuple(l.split("\t")[:3]) for l in f if not l.startswith("#")]
    return rows


def parse(s):
    """'1.25e-3', '0.00125', '1.0E10', '125000' -> (digits without trailing zeros, exponent)."""
    m = NUM.match(s.strip())
    if not m or not (m.group(2) or m.group(3)):
        return None
    ip, fp, ex = m.group(2) or "", m.group(3) or "", int(m.group(4) or 0)
    d = (ip + fp).lstrip("0")
    e = ex - len(fp)
    if not d:
        return (0, 0)
    z = len(d) - len(d.rstrip("0"))
    return (int(d[: len(d) - z]), e + z)


def corpus_dec(s):
    d, e = s.split("e")
    return (int(d), int(e))


def to_bits(x, width):
    """Round the positive Fraction x to the nearest float of `width`, ties to even."""
    p, emin, emax = WIDTH[width]
    e = x.numerator.bit_length() - x.denominator.bit_length() - p
    while Fraction(2) ** (e + p) <= x:
        e += 1
    while Fraction(2) ** (e + p - 1) > x:
        e -= 1
    e = max(e, emin)
    q = x / Fraction(2) ** e
    m, r = divmod(q.numerator, q.denominator)
    if 2 * r > q.denominator or (2 * r == q.denominator and m % 2 == 1):
        m += 1
    if m == 1 << p:
        m, e = m >> 1, e + 1
    if e + p > emax:
        return None  # overflow to infinity
    nbits = p - 1
    if m < 1 << nbits:  # subnormal
        return m
    return ((e - emin + 1) << nbits) | (m - (1 << nbits))


def classify(width, bits, got, even, up, text=""):
    if got == even:
        return "ok"
    if got == up:
        return "tie-away"
    d, e = got
    t = text.lstrip("-")
    if t.isdigit() and e >= 0 and even[1] >= 0 and len(t) == len(str(even[0])) + even[1]:
        # A plain integer as long, in characters, as the shortest digits padded
        # with zeros: C++ [charconv.to.chars] minimises characters, then distance,
        # so it prints the exact integer value here. Must still read back.
        x = Fraction(d) * Fraction(10) ** e
        if to_bits(x, width) == bits:
            return "fewest-chars"
    
    x = Fraction(d) * Fraction(10) ** e
    if d == 0 or to_bits(x, width) != bits:
        return "no-roundtrip"
    n, ne = len(str(d)), len(str(even[0]))
    if n > ne:
        return "longer"
    if n == ne:
        return "not-closest"
    return "shorter-than-corpus"  # would mean the corpus is wrong


KINDS = ["ok", "tie-away", "fewest-chars", "longer", "not-closest", "no-roundtrip", "shorter-than-corpus", "unparsed"]


def main():
    corpus, out_dir, names = sys.argv[1], sys.argv[2], sys.argv[3:]
    rows = load(corpus)
    print("| printer | version | width | values | shortest & closest | ties away | exact integer (fewest chars) | longer | not closest | no round trip |")
    print("|---|---|---|---:|---:|---:|---:|---:|---:|---:|")
    bad_total = 0
    for name in names:
        path = os.path.join(out_dir, name + ".out")
        if not os.path.exists(path):
            print(f"| {name} | UNVERIFIED (not run) | | | | | | | | |")
            continue
        lines = open(path).read().split("\n")
        version = lines[0].lstrip("# ").strip()
        outs = lines[1 : 1 + len(rows)]
        if len(outs) != len(rows):
            print(f"| {name} | {version} | DRIFT: {len(outs)} lines for {len(rows)} values | | | | | | | |")
            bad_total += 1
            continue
        examples = []
        for width in ("f64", "f32"):
            counts = dict.fromkeys(KINDS, 0)
            n = 0
            for (w, hx, ev, up), s in zip(rows, outs):
                if w != width or s == "-":
                    continue
                n += 1
                got = parse(s)
                if got is None:
                    k = "unparsed"
                else:
                    k = classify(w, int(hx, 16), got, corpus_dec(ev), corpus_dec(up), s)
                counts[k] += 1
                if k not in ("ok", "tie-away", "fewest-chars") and len(examples) < 5:
                    examples.append(f"{w} {hx}: {s} (expected {ev})")
            if n == 0:
                continue
            good = counts["ok"] + counts["tie-away"]
            print(f"| {name} | {version} | {width} | {n} | {good} | {counts['tie-away']} | {counts['fewest-chars']} | {counts['longer']} | "
                  f"{counts['not-closest']} | {counts['no-roundtrip'] + counts['unparsed']} |")
            if counts["shorter-than-corpus"]:
                print(f"CORPUS ERROR: {counts['shorter-than-corpus']} outputs shorter than the corpus says is possible")
                bad_total += 1
        for x in examples:
            print(f"    {name}: {x}", file=sys.stderr)
    sys.exit(1 if bad_total else 0)


if __name__ == "__main__":
    main()
