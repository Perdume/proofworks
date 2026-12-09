#!/usr/bin/env python3
"""Independent re-derivation of proofs/zmij_render.cert from zmij's written
format rules (PROOF.md section 7), with no code shared with the crate.

The Rust derivation runs a writer on digit vectors and reads the template off
its output; this script builds each template directly from the rules:

  n significant digits d1..dn, scientific exponent E;
  E in the fixed range (f64 -5..=15, f32 -6..=12):
    n - 1 <= E:  d1..dn, E + 1 - n zeros, ".0"
    0 <= E:      d1..d(E+1), ".", the rest
    E < 0:       "0.", -E - 1 zeros, d1..dn
  otherwise:     d1, "." and d2..dn if n > 1, "e", "+" or "-", |E|

usage: check_render.py [PROOFS_DIR]
"""
import os, sys

LAYOUTS = [("f64", [15, 16], -324, 308, (-5, 15)), ("f32", [6, 7, 8], -45, 38, (-6, 12))]
HEADER = """\
# floatproof rendering certificate v1: zmij 1.0.23 write() after to_decimal (serde_json 1.0.157)
# crates.io zmij-1.0.23.crate sha256 29666d0abbfad1e3dc4dcf6144730dd3a3ab225bbbdac83319345b1b44ccfc1b
# One line per writer class: width, c (digits of sig), l (has_last_digit), m (digits of sig up
# to its last nonzero one), E (scientific exponent), and the text written for a positive value.
# A, B, C, ... are the significant digits d1 d2 d3 ... of the value; everything else is literal.
# A negative value is '-' followed by the same text. See PROOF.md section 7.
"""


def template(n, e, fixed):
    d = "ABCDEFGHIJKLMNOPQ"[:n]
    if fixed[0] <= e <= fixed[1]:
        if n - 1 <= e:
            return d + "0" * (e + 1 - n) + ".0"
        if e >= 0:
            return d[: e + 1] + "." + d[e + 1 :]
        return "0." + "0" * (-e - 1) + d
    return d[0] + ("." + d[1:] if n > 1 else "") + "e" + ("+" if e >= 0 else "-") + str(abs(e))


def certificate():
    out = [HEADER]
    for name, counts, emin, emax, fixed in LAYOUTS:
        lines = 0
        positional = 0
        for e in range(emin, emax + 1):
            for c in counts:
                shapes = [(0, m, m) for m in range(1, c + 1)] + [(1, c, c + 1)]
                for last, m, n in shapes:
                    out.append(f"{name} {c} {last} {m} {e} {template(n, e, fixed)}\n")
                    lines += 1
                    positional += fixed[0] <= e <= fixed[1]
        out.append(f"T {name}: {lines} classes (digit counts [{', '.join(map(str, counts))}], E {emin}..={emax}), "
                   f"{positional} positional, {lines - positional} scientific\n")
    return "".join(out)


def main():
    d = sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.dirname(__file__), "..", "proofs")
    text = certificate()
    stored = open(os.path.join(d, "zmij_render.cert")).read()
    n = sum(1 for l in text.splitlines() if not l.startswith(("#", "T")))
    same = text == stored
    print(f"check_render.py: {n} classes from the written rules; zmij_render.cert "
          f"{'matches byte for byte' if same else 'DIFFERS'}")
    sys.exit(0 if same else 1)


if __name__ == "__main__":
    main()
