#!/usr/bin/env python3
"""Differential fuzzing of the two certificate checkers (Rust crates/srscert vs pycheck.py).

    python3 fuzz_diff.py N [SEED]

Each mutant changes one thing in a committed certificate: a coefficient (+1, -1, 0, -inf),
a removed rule, a rule's right side, or drops/duplicates a line. Both checkers must agree
on accept/reject for every mutant; the script prints the agreement table and exits 1 on any
disagreement.
"""
import glob
import os
import random
import subprocess
import sys
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import pycheck

BIN = os.path.join(HERE, "..", "..", "..", "target", "release", "srscert")


def mutate(text, rng):
    lines = text.splitlines()
    kind = rng.choice(["coef", "coef", "coef", "remove", "rule", "drop", "dup"])
    if kind == "coef":
        idx = [i for i, l in enumerate(lines) if l.startswith("sym ")]
        i = rng.choice(idx)
        toks = lines[i].split(" ")
        num = [j for j, t in enumerate(toks) if j >= 3 and (t.isdigit() or t == "-")]
        j = rng.choice(num)
        t = toks[j]
        op = rng.choice(["inc", "dec", "zero", "neg"])
        if op == "inc":
            toks[j] = "0" if t == "-" else str(int(t) + 1)
        elif op == "dec":
            toks[j] = "-" if t in ("-", "0") else str(int(t) - 1)
        elif op == "zero":
            toks[j] = "0"
        else:
            toks[j] = "-"
        lines[i] = " ".join(toks)
    elif kind == "remove":
        idx = [i for i, l in enumerate(lines) if l.startswith("remove ")]
        i = rng.choice(idx)
        rules = [l.split(" ", 2)[1] + ">" + l.split(" ", 2)[2] for l in lines if l.startswith("rule ")]
        lines[i] = lines[i] + " " + rng.choice(rules)
    elif kind == "rule":
        idx = [i for i, l in enumerate(lines) if l.startswith("rule ")]
        i = rng.choice(idx)
        _, l, r = lines[i].split(" ")
        pos = rng.randrange(len(r))
        if r[pos] in "ft012":
            r = r[:pos] + rng.choice([c for c in "ft012" if c != r[pos]]) + r[pos + 1:]
        lines[i] = "rule %s %s" % (l, r)
    elif kind == "drop":
        idx = [i for i, l in enumerate(lines) if l.startswith(("sym ", "rule ", "remove "))]
        del lines[rng.choice(idx)]
    else:
        idx = [i for i, l in enumerate(lines) if l.startswith("rule ")]
        i = rng.choice(idx)
        lines.insert(i, lines[i])
    return kind, "\n".join(lines) + "\n"


def rust_ok(text):
    with tempfile.NamedTemporaryFile("w", suffix=".cert", delete=False) as f:
        f.write(text)
        p = f.name
    try:
        r = subprocess.run([BIN, "check", p], capture_output=True, text=True)
        return r.returncode == 0
    finally:
        os.unlink(p)


def py_ok(text):
    try:
        pycheck.check(text)
        return True
    except Exception:
        return False


def main():
    n = int(sys.argv[1]) if len(sys.argv) > 1 else 300
    rng = random.Random(int(sys.argv[2]) if len(sys.argv) > 2 else 1)
    certs = sorted(glob.glob(os.path.join(HERE, "certs", "*.cert")))
    table = {}
    disagree = 0
    for _ in range(n):
        path = rng.choice(certs)
        kind, text = mutate(open(path).read(), rng)
        a, b = rust_ok(text), py_ok(text)
        key = (kind, a, b)
        table[key] = table.get(key, 0) + 1
        if a != b:
            disagree += 1
            print("DISAGREE", os.path.basename(path), kind, "rust", a, "py", b)
    for (kind, a, b), c in sorted(table.items()):
        print("%-7s rust=%-5s py=%-5s %d" % (kind, a, b, c))
    print("fuzz_diff: %d mutants, %d disagreements" % (n, disagree))
    return 1 if disagree else 0


if __name__ == "__main__":
    sys.exit(main())
