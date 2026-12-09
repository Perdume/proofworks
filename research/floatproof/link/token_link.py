#!/usr/bin/env python3
"""Token-level link between zmij 1.0.23's to_decimal and floatproof's model.

Reads align.txt (the alignment and its allowlist of differences), the pinned
zmij source (via mkprobe.fetch: cargo cache or static.crates.io, SHA-256
checked) and crates/floatproof/src/zmij.rs, and checks:

  1. coverage: the zmij snippets of align.txt, in order, tokenise to exactly
     the tokens of to_decimal and the helpers it calls (comments and
     attributes dropped), so no zmij token is unaccounted for;
  2. every model snippet occurs token for token in zmij.rs (tests excluded);
  3. `same` entries: each let/const right-hand side, after the renames, occurs
     token for token in zmij.rs.

usage: token_link.py [MODEL_RS]
"""
import importlib.util, io, os, re, sys, tarfile

HERE = os.path.dirname(os.path.abspath(__file__))
FUNCS = [
    "fn to_decimal<Float, UInt>(",
    "const fn umul128(",
    "const fn umul128_hi64(",
    "fn umul128_add_hi64(",
    "fn umul192_hi128(",
    "const fn compute_dec_exp(",
    "const fn compute_exp_shift(",
]
TOK = re.compile(r"""
  (?P<ws>\s+) | (?P<lc>//[^\n]*) | (?P<bc>/\*.*?\*/) |
  (?P<str>b?"(?:\\.|[^"\\])*") | (?P<chr>b?'(?:\\.|[^'\\])') | (?P<life>'[A-Za-z_]\w*) |
  (?P<num>0x[0-9a-fA-F_]+(?:u\d+|i\d+|usize)?|\d[\d_]*(?:u\d+|i\d+|usize)?) |
  (?P<id>[A-Za-z_]\w*!?) |
  (?P<op><<=|>>=|::|->|=>|==|!=|<=|>=|&&|\|\||\+=|-=|\*=|/=|%=|\^=|&=|\|=|<<|>>|\.\.=|\.\.|[-+*/%^!&|=<>.,;:#?@()\[\]{}$~])
""", re.S | re.X)


def tokens(src):
    out, i = [], 0
    while i < len(src):
        m = TOK.match(src, i)
        if not m:
            raise ValueError(f"cannot tokenise {src[i:i + 40]!r}")
        i = m.end()
        if m.lastgroup in ("ws", "lc", "bc"):
            continue
        t = m.group()
        out.append(t.replace("_", "") if m.lastgroup == "num" else t)
    # drop attributes #[...] and #![...]
    res, i = [], 0
    while i < len(out):
        if out[i] == "#" and i + 1 < len(out) and out[i + 1] in ("[", "!"):
            j, depth = i + (1 if out[i + 1] == "[" else 2), 0
            while True:
                depth += out[j] == "["
                depth -= out[j] == "]"
                if depth == 0:
                    break
                j += 1
            i = j + 1
            continue
        res.append(out[i])
        i += 1
    return res


def function(src, sig):
    i = src.index(sig)
    j, depth = src.index("{", i), 0
    for k in range(j, len(src)):
        depth += src[k] == "{"
        depth -= src[k] == "}"
        if depth == 0:
            return src[i:k + 1]
    raise ValueError(sig)


def occurs(needle, hay):
    n = len(needle)
    return n > 0 and any(hay[i:i + n] == needle for i in range(len(hay) - n + 1))


def parse(path):
    entries, cur, part = [], None, None
    for line in open(path):
        line = line.rstrip("\n")
        if line.startswith("#") and cur is None:
            continue
        if line.startswith("@@ "):
            head = line[3:].split(" renames: ")
            cur = {"kind": head[0].strip(), "renames": [], "zmij": [], "model": [[]], "why": ""}
            if len(head) > 1:
                for r in head[1].split(";"):
                    old, new = r.split("->")
                    cur["renames"].append((tokens(old), tokens(new)))
            entries.append(cur)
            part = None
        elif cur is None:
            continue
        elif line in ("zmij:", "model:"):
            part = line[:-1]
        elif line.startswith("why: "):
            cur["why"] = line[5:]
            part = None
        elif part == "zmij":
            cur["zmij"].append(line)
        elif part == "model":
            if line == "...":
                cur["model"].append([])
            else:
                cur["model"][-1].append(line)
    return entries


def rename(toks, renames):
    for old, new in renames:
        out, i = [], 0
        while i < len(toks):
            if toks[i:i + len(old)] == old:
                out += new
                i += len(old)
            else:
                out.append(toks[i])
                i += 1
        toks = out
    return toks


def same_expressions(toks, renames):
    """Right-hand sides of the let statements of a snippet, after renames."""
    renamed_names = {tuple(o)[0] for o, _ in renames if len(o) == 1}
    exprs, stmt = [], []
    for t in toks + [";"]:
        if t != ";":
            stmt.append(t)
            continue
        while stmt and stmt[-1] == "}":
            stmt.pop()  # closes a block opened by an earlier entry
        if not stmt:
            continue
        if stmt[0] == "const" and stmt[1] in renamed_names:
            stmt = []
            continue
        if stmt[0] == "let":
            k = stmt.index("=")
            exprs.append(rename(stmt[k + 1:], renames))
        else:
            exprs.append(rename(stmt, renames))
        stmt = []
    return exprs


def main():
    model_path = sys.argv[1] if len(sys.argv) > 1 else os.path.join(HERE, "..", "..", "..", "crates", "floatproof", "src", "zmij.rs")
    spec = importlib.util.spec_from_file_location("mkprobe", os.path.join(HERE, "mkprobe.py"))
    mk = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mk)
    data, _ = mk.fetch()
    import hashlib
    if hashlib.sha256(data).hexdigest() != mk.PIN_SHA256:
        sys.exit("DRIFT: zmij tarball hash")
    with tarfile.open(fileobj=io.BytesIO(data), mode="r:gz") as tar:
        lib = tar.extractfile(f"{mk.NAME}-{mk.VERSION}/src/lib.rs").read().decode()
    ztoks = []
    for sig in FUNCS:
        if lib.count(sig) != 1:
            sys.exit(f"DRIFT: {sig} occurs {lib.count(sig)} times in zmij")
        ztoks += tokens(function(lib, sig))
    model_src = open(model_path).read()
    mtoks = tokens(model_src[: model_src.index("#[cfg(test)]")])
    entries = parse(os.path.join(HERE, "align.txt"))
    fails, pos = [], 0
    kinds = {}
    for n, e in enumerate(entries, 1):
        kinds[e["kind"]] = kinds.get(e["kind"], 0) + 1
        zt = tokens("\n".join(e["zmij"]))
        if ztoks[pos:pos + len(zt)] != zt:
            want = " ".join(ztoks[pos:pos + len(zt) + 3])
            fails.append(f"entry {n} ({e['kind']}): zmij text does not continue the function here; zmij has: {want}")
            break
        pos += len(zt)
        for m in e["model"]:
            mt = tokens("\n".join(m))
            if mt and not occurs(mt, mtoks):
                fails.append(f"entry {n}: model text not found in zmij.rs: {' '.join(mt)}")
        if e["kind"] == "same":
            for ex in same_expressions(zt, e["renames"]):
                if not occurs(ex, mtoks):
                    fails.append(f"entry {n}: after renames, {' '.join(ex)!r} does not occur in the model")
        if not e["why"]:
            fails.append(f"entry {n}: no reason given")
    if not fails and pos != len(ztoks):
        fails.append(f"zmij tokens left unaccounted for after the last entry: {' '.join(ztoks[pos:pos + 20])}")
    for f in fails:
        print("  FAIL", f)
    summary = ", ".join(f"{v} {k}" for k, v in sorted(kinds.items()))
    print(f"token link: zmij {mk.VERSION} to_decimal + 6 helpers = {len(ztoks)} tokens, {pos} accounted for by "
          f"{len(entries)} entries ({summary}); {len(fails)} failures")
    sys.exit(1 if fails else 0)


if __name__ == "__main__":
    main()
