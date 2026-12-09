"""Run every pinned TOML parser (and tomlguard) over a set of documents.

Library module used by record.py, survey.py and findings.py; also a CLI:
  python3 run.py FILE.toml...     print each parser's verdict and value

Every parser is driven with its default options. Results use the tagged form
in research/tomlguard/README.md, canonicalised by canon() so values from
different languages compare: date-times become their UTC instant (offset
date-times) or fields (local types) with 9 fractional digits; JavaScript
numbers stay IEEE bit patterns and compare equal to an integer only when the
integer is exactly that double.
"""
import json
import os
import re
import subprocess
import sys
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.abspath(os.path.join(HERE, "..", "..", ".."))
TOMLGUARD = os.path.join(ROOT, "target", "release", "tomlguard")

# id -> (label, command prefix, TOML version it implements)
PARSERS = {
    "tomllib": ("python tomllib (3.13 stdlib)", [sys.executable, os.path.join(HERE, "py", "driver.py"), "tomllib"], "1.0"),
    "tomli": ("python tomli 2.5.0", [sys.executable, os.path.join(HERE, "py", "driver.py"), "tomli"], "1.1"),
    "tomlkit": ("python tomlkit 0.15.3", [sys.executable, os.path.join(HERE, "py", "driver.py"), "tomlkit"], "1.1"),
    "pytoml": ("python toml 0.10.2 (uiri)", [sys.executable, os.path.join(HERE, "py", "driver.py"), "toml"], "0.5"),
    "burntsushi": ("go BurntSushi/toml v1.6.0", [os.path.join(HERE, "go", "driver"), "burntsushi"], "1.1"),
    "gotoml": ("go pelletier/go-toml/v2 v2.4.3", [os.path.join(HERE, "go", "driver"), "gotoml"], "1.1"),
    "toml08": ("rust toml 0.8.23", [os.path.join(HERE, "rust", "target", "release", "tomlguard-oracle-rust"), "toml08"], "1.0"),
    "toml12": ("rust toml 1.2.3+spec-1.1.0", [os.path.join(HERE, "rust", "target", "release", "tomlguard-oracle-rust"), "toml12"], "1.1"),
    "iarna": ("js @iarna/toml 2.2.5", ["node", os.path.join(HERE, "node", "driver.js"), "iarna"], "0.5"),
    "smol": ("js smol-toml 1.9.1", ["node", os.path.join(HERE, "node", "driver.js"), "smol"], "1.1"),
    "jstoml": ("js js-toml 2.0.2", ["node", os.path.join(HERE, "node", "driver.js"), "jstoml"], "1.1"),
    "jtoml": ("js @ltd/j-toml 1.38.0", ["node", os.path.join(HERE, "node", "driver.js"), "jtoml"], "1.0"),
    "npmtoml": ("js toml 5.0.1", ["node", os.path.join(HERE, "node", "driver.js"), "toml"], "1.1"),
}


def run_parser(pid, docs):
    """docs: [(name, text)] -> {name: {"ok", "v"|"e"}}"""
    with tempfile.NamedTemporaryFile("w", suffix=".json", delete=False, encoding="utf-8") as f:
        json.dump(docs, f, ensure_ascii=False)
        path = f.name
    try:
        out = subprocess.run(PARSERS[pid][1] + [path], capture_output=True, check=True, timeout=600)
        return json.loads(out.stdout)
    finally:
        os.unlink(path)


def tagged_to_tag(j):
    """toml-test tagged JSON (tomlguard decode) -> driver tag form."""
    if isinstance(j, list):
        return ["a", [tagged_to_tag(x) for x in j]]
    if set(j.keys()) == {"type", "value"} and isinstance(j["value"], str):
        t, v = j["type"], j["value"]
        if t == "string":
            return ["s", v]
        if t == "integer":
            return ["i", v]
        if t == "bool":
            return ["b", v == "true"]
        if t == "float":
            import struct
            f = float(v)
            return ["f", "nan" if f != f else struct.pack(">d", f).hex()]
        return ["dt", v]
    return ["t", {k: tagged_to_tag(x) for k, x in j.items()}]


def run_tomlguard(docs, version="1.1"):
    out = {}
    for name, text in docs:
        p = subprocess.run([TOMLGUARD, "decode", "--toml", version], input=text.encode("utf-8"), capture_output=True)
        if p.returncode == 0:
            out[name] = {"ok": True, "v": tagged_to_tag(json.loads(p.stdout))}
        else:
            out[name] = {"ok": False, "e": p.stderr.decode("utf-8", "replace").strip().splitlines()[0][:200]}
    return out


# ---- canonical values -------------------------------------------------------

DT = re.compile(
    r"^(?:(\d{4})-(\d{2})-(\d{2}))?(?:[Tt ]?(\d{2}):(\d{2})(?::(\d{2})(?:\.(\d+))?)?)?([Zz]|[+-]\d{2}:\d{2})?$"
)


def days_from_civil(y, m, d):
    y -= m <= 2
    era = y // 400  # floor division (the C original adjusts truncating division)
    yoe = y - era * 400
    doy = (153 * (m + (-3 if m > 2 else 9)) + 2) // 5 + d - 1
    doe = yoe * 365 + yoe // 4 - yoe // 100 + doy
    return era * 146097 + doe - 719468


def civil_from_days(z):
    z += 719468
    era = z // 146097
    doe = z - era * 146097
    yoe = (doe - doe // 1460 + doe // 36524 - doe // 146096) // 365
    y = yoe + era * 400
    doy = doe - (365 * yoe + yoe // 4 - yoe // 100)
    mp = (5 * doy + 2) // 153
    d = doy - (153 * mp + 2) // 5 + 1
    m = mp + (3 if mp < 10 else -9)
    return y + (m <= 2), m, d


def canon_dt(text):
    m = DT.match(text)
    if not m or (m.group(1) is None and m.group(4) is None):
        return None
    y, mo, d, h, mi, s, frac, off = m.groups()
    ns = (frac or "")[:9].ljust(9, "0")
    if h is not None:
        s = s or "00"
    if y is None:
        return ["lt", f"{h}:{mi}:{s}.{ns}"]
    if h is None:
        return ["ld", f"{y}-{mo}-{d}"]
    if off is None:
        return ["ldt", f"{y}-{mo}-{d}T{h}:{mi}:{s}.{ns}"]
    shift = 0 if off in "Zz" else (1 if off[0] == "+" else -1) * (int(off[1:3]) * 60 + int(off[4:6]))
    sec = int(s)
    total = days_from_civil(int(y), int(mo), int(d)) * 1440 + int(h) * 60 + int(mi) - shift
    days, mins = divmod(total, 1440)
    yy, mm, dd = civil_from_days(days)
    return ["odt", f"{yy:04d}-{mm:02d}-{dd:02d}T{mins // 60:02d}:{mins % 60:02d}:{sec:02d}.{ns}Z"]


def canon(v):
    t = v[0]
    if t == "t":
        return ["t", {k: canon(x) for k, x in sorted(v[1].items())}]
    if t == "a":
        return ["a", [canon(x) for x in v[1]]]
    if t == "dt":
        c = canon_dt(v[1])
        return c if c else ["dt?", v[1]]
    return v


def same(ref, other):
    """Does `other` (any parser, canonical) mean `ref` (tomlguard, canonical)?"""
    import struct
    rt, ot = ref[0], other[0]
    if rt == "t" and ot == "t":
        return ref[1].keys() == other[1].keys() and all(same(ref[1][k], other[1][k]) for k in ref[1])
    if rt == "a" and ot == "a":
        return len(ref[1]) == len(other[1]) and all(same(x, y) for x, y in zip(ref[1], other[1]))
    if ot == "n":  # JavaScript number
        if other[1] == "nan":
            return rt == "f" and ref[1] == "nan"
        d = struct.unpack(">d", bytes.fromhex(other[1]))[0]
        if rt == "i":
            i = int(ref[1])
            return float(i) == d and int(float(i)) == i
        if rt == "f":
            return ref[1] == other[1]
        return False
    if ot == "s" and rt in ("odt", "ldt", "ld", "lt"):
        return canon_dt(other[1]) == ref  # a date/time handed back as its text
    return ref == other


def run_all(docs, parsers=None):
    """-> {parser: {name: {"ok", "v"(canonical)|"e"}}}, tomlguard (1.1 and 1.0) included."""
    res = {"tomlguard": run_tomlguard(docs, "1.1"), "tomlguard-1.0": run_tomlguard(docs, "1.0")}
    for pid in parsers or PARSERS:
        res[pid] = run_parser(pid, docs)
    for pid, r in res.items():
        for name, x in r.items():
            if x["ok"]:
                x["v"] = canon(x["v"])
    return res


if __name__ == "__main__":
    docs = [(p, open(p, encoding="utf-8").read()) for p in sys.argv[1:]]
    res = run_all(docs)
    for name, _ in docs:
        ref = res["tomlguard"][name]
        print(f"== {name}")
        for pid in res:
            x = res[pid][name]
            if not x["ok"]:
                verdict = "rejects: " + x["e"]
            elif ref["ok"] and same(ref["v"], x["v"]):
                verdict = "same"
            else:
                verdict = "value: " + json.dumps(x["v"], ensure_ascii=False)[:160]
            print(f"  {pid:14} {verdict}")
