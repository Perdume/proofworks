#!/usr/bin/env python3
"""Cargo's reading of a Cargo.lock: the oracle for lockdiff's Cargo parser.

  python3 -I inventory.py OUT_DIR < list    (each line: "<ident>\t<Cargo.lock>\t<project dir>")

For each lockfile, the project (its Cargo.toml files and empty sources) is
copied into a scratch directory with that Cargo.lock, and
`cargo metadata --locked --format-version 1` reads it. `--locked` makes cargo
refuse to change the file, so what it prints is the lockfile as cargo reads
it; reading it also checks every checksum against the crates.io index
("unable to verify that `x` is the same as when the lockfile was generated").

Writes OUT_DIR/<ident>.tsv, one sorted line per package (the columns every
non-npm oracle here writes; crates/lockdiff/tests/common/inventory.rs):
  name  version  source  hosts  hashes  flags
source is registry, git or local (no `source`: a workspace member or path
dependency); hosts is the host of cargo's source id (`crates.io` for both
spellings of the crates.io index); hashes is `sha256:<checksum>` as written
in the lockfile (cargo has just verified it; `cargo metadata` does not print
it); flags is empty (Cargo.lock does not record dev or optional
dependencies). Then one `!direct  name  version` line
per dependency of a local package. A lockfile cargo refuses is the single line
`!error`.
"""
import json
import os
import shutil
import subprocess
import sys
import tempfile
import tomllib
from urllib.parse import urlsplit

CRATES_IO = ("registry+https://github.com/rust-lang/crates.io-index",
             "sparse+https://index.crates.io/")


def host(source):
    if source in CRATES_IO:
        return "crates.io"
    return urlsplit(source.split("+", 1)[1]).hostname or ""


def checksums(lock):
    """name, version, source -> checksum, from either encoding."""
    out = {}
    for p in lock.get("package", []):
        if "checksum" in p:
            out[(p["name"], p["version"], p.get("source"))] = p["checksum"]
    for k, v in lock.get("metadata", {}).items():
        if k.startswith("checksum ") and v != "<none>":
            name, version, source = k[len("checksum "):].split(" ", 2)
            out[(name, version, source.strip("()"))] = v
    return out


def inventory(lockfile, project, scratch):
    work = os.path.join(scratch, "p")
    shutil.rmtree(work, ignore_errors=True)
    shutil.copytree(project, work, ignore=shutil.ignore_patterns("Cargo.lock", "target"))
    shutil.copyfile(lockfile, os.path.join(work, "Cargo.lock"))
    r = subprocess.run(
        ["cargo", "metadata", "--locked", "--format-version", "1"],
        cwd=work, capture_output=True, check=False,
        env=dict(os.environ, CARGO_TARGET_DIR=os.path.join(scratch, "target")),
    )
    if r.returncode != 0:
        return "!error\n"
    meta = json.loads(r.stdout)
    with open(lockfile, "rb") as f:
        sums = checksums(tomllib.load(f))
    by_id = {p["id"]: p for p in meta["packages"]}
    rows = []
    for p in meta["packages"]:
        src = p["source"] or ""
        kind = "local" if not src else "git" if src.startswith("git+") else "registry"
        c = sums.get((p["name"], p["version"], p["source"]))
        rows.append("\t".join([p["name"], p["version"], kind, host(src) if src else "",
                               f"sha256:{c}" if c else "", ""]))
    direct = set()
    for node in meta["resolve"]["nodes"]:
        if by_id[node["id"]]["source"] is not None:
            continue
        for d in node["deps"]:
            q = by_id[d["pkg"]]
            direct.add(f"!direct\t{q['name']}\t{q['version']}")
    rows.sort()
    rows.extend(sorted(direct))
    return "".join(r + "\n" for r in rows)


def main():
    out = sys.argv[1]
    os.makedirs(out, exist_ok=True)
    with tempfile.TemporaryDirectory() as scratch:
        for line in sys.stdin.read().splitlines():
            if not line:
                continue
            ident, lockfile, project = line.split("\t")
            with open(os.path.join(out, ident + ".tsv"), "w", newline="\n") as f:
                f.write(inventory(lockfile, project, scratch))


main()
