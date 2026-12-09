"""Scale-up check: large generated documents read identically by tomlguard
and the reference-grade parsers.

usage: python3 scale.py   (needs oracles/install.sh; SCALE_N sets the size)

Generates lock.toml (Cargo.lock-shaped) and mixed.toml (every value type,
date-times of all kinds with 0-9 fractional digits, multi-line strings,
arrays of tables, dotted keys, all integer bases) with gen.py, then compares
tomlguard's value with python tomllib and tomli (fractions truncated to the
microseconds Python keeps), go BurntSushi/toml and go-toml, and rust toml
1.2.3 (nanoseconds). Prints the parse throughput of tomlguard and toml 1.2.3.
"""
import os
import re
import subprocess
import sys
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(HERE, "..", "oracles"))
import run  # noqa: E402

US = re.compile(r"(\.\d{6})\d{3}")


def to_micro(v):
    t = v[0]
    if t == "t":
        return ["t", {k: to_micro(x) for k, x in v[1].items()}]
    if t == "a":
        return ["a", [to_micro(x) for x in v[1]]]
    if t in ("odt", "ldt", "lt"):
        return [t, US.sub(lambda m: m.group(1) + "000", v[1])]
    return v


def main():
    d = tempfile.mkdtemp(prefix="tomlguard-scale-")
    subprocess.run([sys.executable, os.path.join(HERE, "gen.py"), d], check=True)
    docs = [(n, open(os.path.join(d, n), encoding="utf-8").read()) for n in ("lock.toml", "mixed.toml")]
    ref = run.run_tomlguard(docs, "1.0")
    failed = 0
    for name, text in docs:
        assert ref[name]["ok"], ref[name]
        ref[name]["v"] = run.canon(ref[name]["v"])
    for pid in ("tomllib", "tomli", "burntsushi", "gotoml", "toml12"):
        r = run.run_parser(pid, docs)
        for name, text in docs:
            x = r[name]
            want = ref[name]["v"] if pid not in ("tomllib", "tomli") else to_micro(ref[name]["v"])
            ok = x["ok"] and run.same(want, run.canon(x["v"]))
            failed += not ok
            print("scale: %-10s %-10s %.1f MB %s" % (pid, name, len(text) / 1e6, "same" if ok else "DIFFERS"))
    bench = subprocess.run(["cargo", "run", "-q", "--release", "-p", "tomlguard", "--example", "bench", "--"] + [os.path.join(d, n) for n, _ in docs],
                           cwd=run.ROOT, capture_output=True, text=True, check=True).stdout
    bench += subprocess.run([os.path.join(HERE, "..", "oracles", "rust", "target", "release", "tomlguard-oracle-rust"), "bench"]
                            + [os.path.join(d, n) for n, _ in docs], capture_output=True, text=True, check=True).stdout
    sys.stdout.write(bench.replace(d + "/", ""))
    if failed:
        raise SystemExit("scale: %d mismatches" % failed)
    print("scale: 2 documents x 5 parsers, 0 mismatches")


main()
