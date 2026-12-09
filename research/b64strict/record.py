"""Run the real base64 decoders over the corpus and record their results.

  record.py run CORPUS OUTDIR         run every oracle; OUTDIR/<model>.txt, one line per string
  record.py digest OUTDIR TSV         per-block FNV-1a digests of OUTDIR (the record format)
  record.py diff ORACLEDIR MODELDIR [MODEL...]
                                      first differing strings between two result sets

The record (crates/b64strict/tests/data/oracle-record.tsv) holds, for every model, one FNV-1a
64 digest per block of 4,096 corpus strings over the result lines ("hex\n" or "E\n").
tests/models.rs recomputes the digests from the Rust models; `make verify-full` recomputes
them from the real runtimes and requires the same file.
"""
import os
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
ORACLES = os.path.join(HERE, "oracles")
BLOCK = 4096
MODELS = [
    "python", "python-validate", "python-urlsafe",
    "go-std", "go-std-strict", "go-rawstd", "go-rawstd-strict",
    "go-url", "go-url-strict", "go-rawurl", "go-rawurl-strict",
    "node", "node-base64url", "node-atob", "whatwg",
    "java", "java-url", "java-mime",
    "ruby", "ruby-strict", "ruby-urlsafe",
    "php", "php-strict",
    "perl", "perl-url",
]
# The WHATWG model is checked against Node's atob, which implements the standard.
SAME_AS = {"whatwg": "node-atob"}


def run(corpus, outdir):
    os.makedirs(outdir, exist_ok=True)
    corpus, outdir = os.path.abspath(corpus), os.path.abspath(outdir)
    env = dict(os.environ, GOFLAGS="-mod=mod")
    cmds = [
        [sys.executable, "-I", os.path.join(ORACLES, "python_oracle.py"), corpus, outdir],
        ["go", "run", ".", corpus, outdir],
        ["node", os.path.join(ORACLES, "node_oracle.js"), corpus, outdir],
        ["java", os.path.join(ORACLES, "JavaOracle.java"), corpus, outdir],
        ["ruby", os.path.join(ORACLES, "ruby_oracle.rb"), corpus, outdir],
        ["php", "-d", "memory_limit=4G", os.path.join(ORACLES, "php_oracle.php"), corpus, outdir],
        ["perl", os.path.join(ORACLES, "perl_oracle.pl"), corpus, outdir],
    ]
    for c in cmds:
        cwd = os.path.join(ORACLES, "go") if c[0] == "go" else ORACLES
        p = subprocess.run(c, cwd=cwd, env=env, stderr=subprocess.PIPE, text=True)
        err = "\n".join(l for l in p.stderr.splitlines() if not l.startswith("Picked up"))
        if p.returncode != 0:
            sys.exit(f"oracle failed: {' '.join(c)}\n{err}")
        print(f"  {err.strip()}")
    for m, src in SAME_AS.items():
        with open(os.path.join(outdir, src + ".txt"), "rb") as f, open(os.path.join(outdir, m + ".txt"), "wb") as g:
            g.write(f.read())


def fnv(h, data):
    for b in data:
        h ^= b
        h = (h * 0x100000001B3) & 0xFFFFFFFFFFFFFFFF
    return h


def digests(outdir):
    cols = {}
    n = None
    for m in MODELS:
        with open(os.path.join(outdir, m + ".txt"), "rb") as f:
            lines = f.read().split(b"\n")
        if lines and lines[-1] == b"":
            lines.pop()
        if n is None:
            n = len(lines)
        assert len(lines) == n, (m, len(lines), n)
        ds = []
        for i in range(0, n, BLOCK):
            h = 0xCBF29CE484222325
            for l in lines[i:i + BLOCK]:
                h = fnv(h, l + b"\n")
            ds.append(h)
        cols[m] = ds
    return n, cols


def write_tsv(outdir, path):
    n, cols = digests(outdir)
    with open(path, "w") as w:
        w.write(f"# b64strict oracle record: {n} corpus strings, FNV-1a 64 per block of {BLOCK} result lines\n")
        w.write("block\t" + "\t".join(MODELS) + "\n")
        for b in range(len(cols[MODELS[0]])):
            w.write(str(b) + "\t" + "\t".join(f"{cols[m][b]:016x}" for m in MODELS) + "\n")


def diff(a, b, only):
    shown = 0
    for m in only or MODELS:
        pa, pb = os.path.join(a, m + ".txt"), os.path.join(b, m + ".txt")
        if not (os.path.exists(pa) and os.path.exists(pb)):
            continue
        la = open(pa).read().split("\n")
        lb = open(pb).read().split("\n")
        bad = [i for i in range(min(len(la), len(lb))) if la[i] != lb[i]]
        print(f"{m}: {len(bad)} mismatches")
        for i in bad[:8]:
            print(f"    #{i}: oracle {la[i][:60]!r} model {lb[i][:60]!r}")
            shown += 1
    return shown


if __name__ == "__main__":
    cmd = sys.argv[1]
    if cmd == "run":
        run(sys.argv[2], sys.argv[3])
    elif cmd == "digest":
        write_tsv(sys.argv[2], sys.argv[3])
    elif cmd == "diff":
        diff(sys.argv[2], sys.argv[3], sys.argv[4:])
    else:
        sys.exit(__doc__)
