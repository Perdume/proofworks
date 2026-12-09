import json, re, sys
sys.path.insert(0, "/tmp/r2/py/lib")


def unesc(s):
    s = re.sub(r'\\u([0-9A-Fa-f]{4})', lambda m: chr(int(m.group(1), 16)), s)
    s = re.sub(r'\\x\{([0-9A-Fa-f]+)\}', lambda m: chr(int(m.group(1), 16)), s)
    return s


cases = []
for line in open("/tmp/probe_r10/idna/IdnaTestV2.txt", encoding="utf-8"):
    line = line.split("#", 1)[0].rstrip("\n")
    if not line.strip():
        continue
    cols = [c.strip() for c in line.split(";")]
    if len(cols) < 7:
        continue
    src = unesc(cols[0])
    touni = unesc(cols[1]) if cols[1] else src
    asciiN = unesc(cols[3]) if cols[3] else touni
    statusN = cols[4]
    # expected: if status has error codes [..], it's a failure; else asciiN
    fail = bool(re.search(r'\[[A-Z]', statusN))
    cases.append({"src": src, "asciiN": asciiN, "fail": fail})

# dedupe
seen = set()
uniq = []
for c in cases:
    if c["src"] in seen:
        continue
    seen.add(c["src"])
    uniq.append(c)
cases = uniq

import idna as idna_lib  # the `idna` library (IDNA2008 / UTS-46)

std_div = lib_div = 0
std_danger = []  # stdlib produces a DIFFERENT non-error ascii than UTS-46
lib_danger = []
for c in cases:
    # Python stdlib codec (IDNA2003)
    try:
        s = c["src"].encode("idna").decode("ascii")
    except Exception:
        s = "ERR"
    # idna library, UTS-46 nontransitional
    try:
        l = idna_lib.encode(c["src"], uts46=True, transitional=False).decode("ascii")
    except Exception:
        l = "ERR"
    exp = "ERR" if c["fail"] else c["asciiN"]
    # normalize trailing dot / case
    def n(x):
        return x.lower() if isinstance(x, str) else x
    if n(s) != n(exp):
        std_div += 1
        if s != "ERR" and exp != "ERR" and n(s) != n(exp):
            std_danger.append((c["src"], exp, s))
    if n(l) != n(exp):
        lib_div += 1
        if l != "ERR" and exp != "ERR" and n(l) != n(exp):
            lib_danger.append((c["src"], exp, l))

print(f"{len(cases)} unique IDNA cases (UTS-46 nontransitional oracle)")
print(f"Python stdlib codec (.encode('idna'), IDNA2003): {std_div} diverge from UTS-46")
print(f"  of which BOTH produce a (different) non-error ASCII domain: {len(std_danger)}")
print(f"idna library (uts46, nontransitional): {lib_div} diverge from UTS-46")
print(f"  of which both non-error but different: {len(lib_danger)}")
print("--- stdlib: same input, DIFFERENT resolved domain than browser (homoglyph/allowlist risk) ---")
for src, exp, s in std_danger[:20]:
    print(f"  {src!r:<22} browser(UTS46)={exp!r:<22} python_stdlib={s!r}")
json.dump({"std_danger": std_danger, "lib_danger": lib_danger,
           "std_div": std_div, "lib_div": lib_div, "n": len(cases)},
          open("/tmp/probe_r10/idna/out.json", "w"))
