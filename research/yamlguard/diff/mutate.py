"""Deterministic mutants of the yaml-test-suite inputs.

Each mutant applies 1-3 edits to one suite input: replace or insert a
character or token from YAML's indicator alphabet, delete a short span, splice
in a line of another case, shift one line's indentation, or duplicate a line.
Same seed and suite give the same mutants (Python's random.Random is stable
across versions for the methods used here).
"""
import os
import random

ALPHABET = list(" \t\n-:?[]{},#&*!|>'\"%@`a0.\\") + [
    "  ", "- ", ": ", "? ", "---\n", "...\n", "\n  ", "\n- ", "#c", "&a ", "*a", "!t ", "!!str ", "|\n", ">-\n", "\r\n",
]


def suite_inputs(suite_dir):
    corpus = []
    for root, _, files in sorted(os.walk(suite_dir)):
        if "in.yaml" in files:
            with open(os.path.join(root, "in.yaml"), encoding="utf-8", newline="") as f:
                corpus.append(f.read())
    return sorted(corpus)


def mutate(rng, text, corpus):
    t = text
    for _ in range(rng.randint(1, 3)):
        op = rng.randrange(6)
        if op == 0 and t:
            i = rng.randrange(len(t))
            t = t[:i] + rng.choice(ALPHABET) + t[i + 1:]
        elif op == 1:
            i = rng.randrange(len(t) + 1)
            t = t[:i] + rng.choice(ALPHABET) + t[i:]
        elif op == 2 and t:
            i = rng.randrange(len(t))
            t = t[:i] + t[i + rng.randint(1, 3):]
        elif op == 3:
            other = rng.choice(corpus).split("\n")
            lines = t.split("\n")
            lines.insert(rng.randrange(len(lines) + 1), rng.choice(other))
            t = "\n".join(lines)
        elif op == 4:
            lines = t.split("\n")
            k = rng.randrange(len(lines))
            if rng.random() < 0.5:
                lines[k] = " " + lines[k]
            elif lines[k].startswith(" "):
                lines[k] = lines[k][1:]
            t = "\n".join(lines)
        else:
            lines = t.split("\n")
            k = rng.randrange(len(lines))
            lines.insert(k, lines[k])
            t = "\n".join(lines)
    return t


def mutants(suite_dir, seed, count, max_len=2000):
    """`count` distinct mutants that differ from every suite input."""
    corpus = suite_inputs(suite_dir)
    seen = set(corpus)
    rng = random.Random(seed)
    out = []
    while len(out) < count:
        m = mutate(rng, rng.choice(corpus), corpus)
        if m in seen or len(m) > max_len:
            continue
        seen.add(m)
        out.append(m)
    return out
