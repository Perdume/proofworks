#!/usr/bin/env python3
"""Differential test of idnaguard against Python's two IDNA implementations.

  idnaguard idna2003         vs  Python's built-in codec   s.encode("idna")
  idnaguard idna2008         vs  idna.encode(s, uts46=True)   (the `idna` package)
  idnaguard idna2008-strict  vs  idna.encode(s)

Usage: oracle_python.py IDNAGUARD_BIN IDNATESTV2 [--quick] [--emit-sample TSV]

Corpus: every IdnaTestV2.txt source, every code point in a label (`a<c>z`,
and `<c>` alone for the BMP), and seeded random strings over characters that
exercise mapping, normalization, Bidi, CONTEXTJ/O and label splitting.
--quick skips the per-code-point part.

Every disagreement must fall in a documented class (see FINDINGS.md); the
script prints counts per class with examples and exits 1 on anything else.
"""
import random
import subprocess
import sys
import unicodedata

import idna

BIN, TESTFILE = sys.argv[1], sys.argv[2]
QUICK = "--quick" in sys.argv
SAMPLE = sys.argv[sys.argv.index("--emit-sample") + 1] if "--emit-sample" in sys.argv else None


def unesc(s):
    import re
    s = re.sub(r"\\u([0-9A-Fa-f]{4})", lambda m: chr(int(m.group(1), 16)), s)
    s = re.sub(r"\\x\{([0-9A-Fa-f]+)\}", lambda m: chr(int(m.group(1), 16)), s)
    return s


def corpus():
    seen = set()
    out = []

    def add(s):
        if s in seen or "\n" in s or "\r" in s or any(0xD800 <= ord(c) < 0xE000 for c in s):
            return
        seen.add(s)
        out.append(s)

    for line in open(TESTFILE, encoding="utf-8"):
        line = line.split("#", 1)[0]
        if not line.strip():
            continue
        src = line.split(";")[0].strip()
        add("" if src == '""' else unesc(src))
    if not QUICK:
        for cp in range(0x80, 0x110000):
            if 0xD800 <= cp < 0xE000:
                continue
            add("a" + chr(cp) + "z")
            if cp < 0x10000:
                add(chr(cp))
    pool = (
        list("abcxyz019-.") + list("ABCXYZ") + list("àéößÿÀÉÖẞ") + [chr(c) for c in range(0x300, 0x370, 7)]
        + list("αβγσςΣΌάΐ") + list("абвЁЙ") + list("אבגשת\u05f3\u05f4\u05b0")
        + list("ابتة\u064b\u0660\u0661\u06f0\u06f1\u200f") + list("कखग\u094d\u093c")
        + ["\u200c", "\u200d", "\u00ad", "\u200b", "\ufeff", "\u2024", "\u3002", "\uff0e", "\uff61"]
        + list("가각각") + list("例え日本テスト・ー\u30fb") + list("ＡＢｃ１－") + list("ﬁ㎏①ǅ℡")
        + list("\u00b7l\u0375") + list("☕😀") + ["\u0370", "\u0371", "\u2c72", "\u1e9e"]
    )
    rnd = random.Random(20261209)
    for _ in range(60000 if QUICK else 200000):
        n = rnd.randint(1, 10)
        add("".join(rnd.choice(pool) for _ in range(n)))
    return out


def run_bin(profile, inputs):
    data = ("\n".join(inputs) + "\n").encode("utf-8")
    r = subprocess.run([BIN, "batch", profile], input=data, capture_output=True, check=True)
    lines = r.stdout.decode("utf-8").split("\n")
    res = []
    for l in lines[: len(inputs)]:
        tag, _, val = l.partition("\t")
        res.append(val.lower() if tag == "OK" else None)
    assert len(res) == len(inputs)
    return res


def py_stdlib(s):
    try:
        return s.encode("idna").decode("ascii").lower()
    except Exception:
        return None


PY_ERR = {}


def py_idna(s, uts46):
    try:
        return idna.encode(s, uts46=uts46).decode("ascii").lower()
    except Exception as e:
        PY_ERR[(s, uts46)] = getattr(e, "code", None) or type(e).__name__
        return None


def newer_than_python(s):
    """Has a code point Python's own unicodedata does not know (assigned after
    Python's Unicode version); the `idna` package uses that database for NFC,
    combining marks, virama and Bidi."""
    return any(unicodedata.category(c) == "Cn" for c in s)


def current_ccc_suspects(s):
    """Code points unassigned in Unicode 3.2 that have a combining class today."""
    return [c for c in s if unicodedata.ucd_3_2_0.category(c) == "Cn" and unicodedata.combining(c) != 0]


COUNTERFACTUAL = {}


def prepare_counterfactuals(inputs, mine, theirs):
    """Python's unicodedata.ucd_3_2_0.normalize() looks up 3.2 decompositions
    but reorders and blocks with the *current* combining classes: a code point
    that Unicode 3.2 did not assign (class 0 there, so it never moves and it
    blocks composition) moves and stops blocking if it has a class today.
    For every difference whose input has such code points, re-run both sides
    with each of them replaced by "x" (an inert starter in every version); the
    difference is attributed to them only if the two sides then agree."""
    todo = []
    for s, m, p in zip(inputs, mine, theirs):
        if m != p and current_ccc_suspects(s):
            sus = set(current_ccc_suspects(s))
            t = "".join("x" if c in sus else c for c in s)
            todo.append((s, t))
    if not todo:
        return
    m2 = run_bin("idna2003", [t for _, t in todo])
    for (s, t), m in zip(todo, m2):
        COUNTERFACTUAL[s] = m == py_stdlib(t)


def classify_2003(s, mine, py):
    if s == "":
        return "python-empty-domain-ok"  # Python returns b'' for '', RFC 3490 needs 1..63
    if COUNTERFACTUAL.get(s):
        return "python-ucd_3_2_0-reorders-with-current-combining-classes"
    return None


def decoded(s):
    """The input with xn-- labels decoded (for classifying A-label inputs)."""
    out = []
    for lab in s.split("."):
        if lab.lower().startswith("xn--"):
            try:
                lab = lab[4:].encode("ascii").decode("punycode")
            except Exception:
                pass
        out.append(lab)
    return ".".join(out)


def classify_2008(s, mine, py, uts46):
    # Python rejects a name idnaguard accepts, because Python's unicodedata
    # does not know a code point the idna package's own 18.0 tables call valid.
    if mine is not None and py is None and (newer_than_python(s) or newer_than_python(decoded(s))):
        code = PY_ERR.get((s, uts46))
        if code in ("bidi_unknown_direction", "unknown_codepoint"):
            return f"python-unicode-older: idna package rejects ({code}) because Python's unicodedata predates its tables"
    return None


def report(name, inputs, mine, theirs, classify):
    agree = 0
    classes = {}
    bad = []
    for s, m, p in zip(inputs, mine, theirs):
        if m == p:
            agree += 1
            continue
        k = classify(s, m, p)
        if k is None:
            bad.append((s, m, p))
            k = "UNEXPLAINED"
        ent = classes.setdefault(k, [0, []])
        ent[0] += 1
        if len(ent[1]) < 3:
            ent[1].append((s, m, p))
    print(f"{name}: {len(inputs)} inputs, {agree} identical results, {len(inputs) - agree} differ")
    for k, (n, ex) in sorted(classes.items(), key=lambda x: -x[1][0]):
        print(f"  {n:7} {k}")
        for s, m, p in ex:
            print(f"          {s!r}: idnaguard={m!r} python={p!r}")
    return bad


def esc(s):
    return "".join("\\u{%X}" % ord(c) if (c in "\\\t" or ord(c) < 0x20 or 0x7F <= ord(c) < 0xA0) else c for c in s)


def emit_sample(path, inputs, p03, p08m, p08s, m03, m08m, m08s):
    """A fixed sample with Python's answers, for the offline `make verify` test."""
    rnd = random.Random(7)
    idx = sorted(rnd.sample(range(len(inputs)), min(4000, len(inputs))))
    rows = ["# input<TAB>python s.encode('idna')<TAB>idna.encode(uts46=True)<TAB>idna.encode()<TAB>class: "
            "results lowercased, !ERR = exception, class = documented reason idnaguard differs (- if none)"]
    for i in idx:
        s = inputs[i]
        cls = []
        if m03[i] != p03[i]:
            cls.append("2003:" + (classify_2003(s, m03[i], p03[i]) or "UNEXPLAINED"))
        if m08m[i] != p08m[i]:
            cls.append("2008m:" + (classify_2008(s, m08m[i], p08m[i], True) or "UNEXPLAINED").split(":")[0])
        if m08s[i] != p08s[i]:
            cls.append("2008s:" + (classify_2008(s, m08s[i], p08s[i], False) or "UNEXPLAINED").split(":")[0])
        f = lambda x: "!ERR" if x is None else x
        rows.append("\t".join([esc(s), f(p03[i]), f(p08m[i]), f(p08s[i]), ",".join(cls) or "-"]))
    open(path, "w", encoding="utf-8", newline="\n").write("\n".join(rows) + "\n")
    print(f"wrote {len(idx)} sample rows to {path}")


def main():
    inputs = corpus()
    print(f"corpus: {len(inputs)} distinct inputs ({'quick' if QUICK else 'full'})")
    bad = []
    m03 = run_bin("idna2003", inputs)
    p03 = [py_stdlib(s) for s in inputs]
    prepare_counterfactuals(inputs, m03, p03)
    bad += report("IDNA2003 vs s.encode('idna')", inputs, m03, p03, classify_2003)
    m08m = run_bin("idna2008", inputs)
    p08m = [py_idna(s, True) for s in inputs]
    bad += report("IDNA2008 mapped vs idna.encode(uts46=True)", inputs, m08m, p08m, lambda s, m, p: classify_2008(s, m, p, True))
    m08s = run_bin("idna2008-strict", inputs)
    p08s = [py_idna(s, False) for s in inputs]
    bad += report("IDNA2008 strict vs idna.encode()", inputs, m08s, p08s, lambda s, m, p: classify_2008(s, m, p, False))
    if SAMPLE:
        emit_sample(SAMPLE, inputs, p03, p08m, p08s, m03, m08m, m08s)
    print(f"python {sys.version.split()[0]}, unicodedata {unicodedata.unidata_version}, idna {idna.__version__}")
    if bad:
        print(f"FAIL: {len(bad)} unexplained differences")
        sys.exit(1)
    print("PASS: every difference is in a documented class")


if __name__ == "__main__":
    main()
