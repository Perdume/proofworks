"""Digests of what the real parsers made of the corpus, and model diffs.

    python3 -I record.py digest OUTDIR > crates/cookieguard/tests/data/oracle-record.tsv
    python3 -I record.py diff OUTDIR/<model>.jsonl MODELDUMP.jsonl CORPUS [N]

The digest of one result is FNV-1a 64 over
  "E" + error            for {"err": error}
  "O" + per pair: "P" + u32le(len name) + name + ("N" | "V" + u32le(len value) + value)
and a block digest is FNV-1a 64 over the little-endian case digests of 4096
consecutive corpus lines. tests/models.rs computes the same from the models.
"""
import json
import struct
import sys
from pathlib import Path

BLOCK = 4096
MODELS = ["go", "python", "django", "werkzeug", "node-cookie-0.7", "node-cookie-2", "rack", "tomcat", "php",
          "rust-cookie"]


def fnv(data, h=0xCBF29CE484222325):
    for b in data:
        h = ((h ^ b) * 0x100000001B3) & 0xFFFFFFFFFFFFFFFF
    return h


def encode(r):
    if "err" in r:
        return b"E" + r["err"].encode()
    out = bytearray(b"O")
    for name, value in r["ok"]:
        n = bytes.fromhex(name)
        out += b"P" + struct.pack("<I", len(n)) + n
        if value is None:
            out += b"N"
        else:
            v = bytes.fromhex(value)
            out += b"V" + struct.pack("<I", len(v)) + v
    return bytes(out)


def digest(outdir):
    versions = Path("/tmp/cookieguard-oracles/VERSIONS")
    print("# Digests of the real parsers' results on tests/common/corpus.rs standard() (see research/cookieguard/oracles).")
    if versions.exists():
        for l in versions.read_text().splitlines():
            print(f"# {l}")
    print("# model\tblock\tfnv64")
    for m in MODELS:
        rows = [json.loads(l) for l in open(Path(outdir) / f"{m}.jsonl")]
        for b in range(0, len(rows), BLOCK):
            h = 0xCBF29CE484222325
            for r in rows[b:b + BLOCK]:
                h = fnv(struct.pack("<Q", fnv(encode(r))), h)
            print(f"{m}\t{b // BLOCK}\t{h:016x}")


def show(r):
    if "err" in r:
        return f"ERR {r['err']}"
    return "{" + ", ".join(
        f"{bytes.fromhex(n)!r}: {'None' if v is None else repr(bytes.fromhex(v))}" for n, v in r["ok"]) + "}"


def diff(oracle, model, corpus, limit=20):
    o = [json.loads(l) for l in open(oracle)]
    m = [json.loads(l) for l in open(model)]
    c = [bytes.fromhex(l) for l in open(corpus).read().split("\n")[:-1]]
    bad = [i for i in range(len(o)) if encode(o[i]) != encode(m[i])]
    print(f"{len(bad)} of {len(o)} differ")
    for i in bad[:limit]:
        print(f"#{i} {c[i]!r}\n   real  {show(o[i])}\n   model {show(m[i])}")
    return 1 if bad else 0


if __name__ == "__main__":
    if sys.argv[1] == "digest":
        digest(sys.argv[2])
    else:
        sys.exit(diff(sys.argv[2], sys.argv[3], sys.argv[4], int(sys.argv[5]) if len(sys.argv) > 5 else 20))
