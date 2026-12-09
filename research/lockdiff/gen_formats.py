#!/usr/bin/env python3
"""Regenerate the committed oracle data of lockdiff's Cargo, Python and Go
parsers from the tools themselves.

  python3 -I gen_formats.py

Needs, on PATH: cargo (any recent stable: the lockfile reader is the same
since 1.78), the venv of python/requirements.txt (uv, Poetry, PDM, pip,
packaging, poetry-core), and Go 1.24 with golang.org/x/mod pinned in
go/go.mod. Network: crates.io and github.com (cargo metadata downloads the
fixture crates and clones the git dependency), proxy.golang.org (x/mod).

Writes, under crates/lockdiff/tests/data/:
  cargo/cargo-old-v{1,2}.lock, cargo-new-v3.lock   older encodings (cargo/encodings.py)
  tampered/*, edge/*                               derived test files (tamper.py)
  oracle/cargo/*.tsv     cargo metadata --locked on cargo/*.lock and the Cargo edge cases
  oracle/python/*.tsv    uv / Poetry / PDM / pip on python/* (python/inventory.py)
  oracle/go/*.tsv        go mod edit -json and readGoSum on go/* (go/inventory.go)
  oracle/go/*.graph      the main module's edges in `go mod graph` of each go.mod
                         fixture (its go.mod and go.sum in the fixture module)
  oracle/edge/*.tsv      the same readers on edge/*
  oracle/tampered/*.tsv  the same readers on tampered/* (not Cargo: cargo
                         refuses a lockfile whose checksums or sources differ
                         from the index, so there is nothing to compare)
  pep440.tsv             packaging and poetry-core on python/pep440-versions.txt
  goversions.tsv         x/mod/semver and go/version on go/versions.txt
crates/lockdiff/tests/formats.rs compares lockdiff with all of it.
"""
import itertools
import os
import shutil
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.abspath(os.path.join(HERE, "..", ".."))
DATA = os.path.join(ROOT, "crates", "lockdiff", "tests", "data")


def run(args, cwd=HERE, stdin=None, stdout=None):
    r = subprocess.run(args, cwd=cwd, input=stdin.encode() if stdin is not None else None,
                       stdout=subprocess.PIPE if stdout else None, check=False)
    if r.returncode != 0:
        sys.exit(f"gen_formats.py: {' '.join(args)} failed")
    if stdout:
        with open(stdout, "wb") as f:
            f.write(r.stdout)


def tool(stem):
    for prefix, name in (("cargo-", "cargo"), ("uv-", "uv"), ("poetry-", "poetry"),
                         ("pdm-", "pdm"), ("pip-", "pip"), ("gomod-", "gomod"), ("gosum-", "gosum")):
        if stem.startswith(prefix):
            return name
    sys.exit(f"gen_formats.py: no tool for {stem}")


def project(stem):
    return "old" if "-old" in stem else "new"


def main():
    run([sys.executable, "-I", os.path.join(HERE, "cargo", "encodings.py"), os.path.join(DATA, "cargo")])
    run([sys.executable, "-I", os.path.join(HERE, "tamper.py"), DATA])

    lists = {"cargo": [], "python": [], "go": []}
    for d in ("cargo", "python", "go", "edge", "tampered"):
        out = os.path.join(DATA, "oracle", d)
        shutil.rmtree(out, ignore_errors=True)
        os.makedirs(out)
        for f in sorted(os.listdir(os.path.join(DATA, d))):
            if f == "cases.tsv":
                continue
            path = os.path.join(DATA, d, f)
            stem = f.rsplit(".", 1)[0]
            t = tool(stem)
            ident = f"{d}/{stem}"
            if t == "cargo":
                if d == "tampered":
                    continue
                lists["cargo"].append(f"{ident}\t{path}\t{os.path.join(HERE, 'cargo', project(stem))}")
            elif t in ("gomod", "gosum"):
                lists["go"].append(f"{ident}\t{t}\t{path}")
            else:
                lists["python"].append(
                    f"{ident}\t{t}\t{path}\t{os.path.join(HERE, 'python', project(stem))}")
    oracle = os.path.join(DATA, "oracle")
    run([sys.executable, "-I", "inventory.py", oracle], cwd=os.path.join(HERE, "cargo"),
        stdin="\n".join(lists["cargo"]) + "\n")
    run([sys.executable, "-I", "inventory.py", oracle], cwd=os.path.join(HERE, "python"),
        stdin="\n".join(lists["python"]) + "\n")
    run(["go", "run", ".", "inventory", oracle], cwd=os.path.join(HERE, "go"),
        stdin="\n".join(lists["go"]) + "\n")

    # go mod graph: what the go command builds with, from each go.mod fixture
    import tempfile
    for v in ("old", "new"):
        with tempfile.TemporaryDirectory() as tmp:
            work = os.path.join(tmp, "m")
            shutil.copytree(os.path.join(HERE, "go", "fixtures", v), work)
            shutil.copyfile(os.path.join(DATA, "go", f"gomod-{v}.mod"), os.path.join(work, "go.mod"))
            shutil.copyfile(os.path.join(DATA, "go", f"gosum-{v}.sum"), os.path.join(work, "go.sum"))
            r = subprocess.run(["go", "mod", "graph"], cwd=work, capture_output=True, check=False,
                               env=dict(os.environ, GOFLAGS="-mod=readonly"))
            if r.returncode != 0:
                sys.exit(f"gen_formats.py: go mod graph failed for {v}: {r.stderr.decode()}")
            root = None
            edges = set()
            for line in r.stdout.decode().splitlines():
                a, b = line.split(" ")
                root = root or a
                if a == root:
                    edges.add(b)
            with open(os.path.join(oracle, "go", f"gomod-{v}.graph"), "w", newline="\n") as f:
                f.write("".join(e + "\n" for e in sorted(edges)))

    with open(os.path.join(HERE, "python", "pep440-versions.txt")) as f:
        run([sys.executable, "-I", "pep440.py"], cwd=os.path.join(HERE, "python"), stdin=f.read(),
            stdout=os.path.join(DATA, "pep440.tsv"))
    with open(os.path.join(HERE, "go", "versions.txt")) as f:
        vs = [line.rstrip("\n") for line in f if line.rstrip("\n")]
    pairs = "".join(f"{a}\t{b}\n" for a, b in itertools.product(vs, repeat=2))
    run(["go", "run", ".", "versions"], cwd=os.path.join(HERE, "go"), stdin=pairs,
        stdout=os.path.join(DATA, "goversions.tsv"))


main()
