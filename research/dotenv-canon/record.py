#!/usr/bin/env python3
"""Record what the six real loaders make of the generated corpus.

    python3 record.py --corpus DIR [--write FILE] [--full FILE]

DIR holds the files `cargo run --example corpus -- DIR` writes (with DIR/INDEX). Every file
is run through the six oracles (oracles/build.sh) in a clean environment. --write stores, for
each family and each chunk of 256 files, one 64-bit digest per loader over its results for
those files (serialize()), under a header naming the pinned versions; tests/corpus.rs
recomputes the digests from the Rust models. --full writes every result in full as JSON lines
(for analysis and model debugging; compare.py reads it).
"""
import argparse, json, os, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import run

VERSIONS = ("python-dotenv 1.2.4 | npm dotenv 18.0.10 | Node.js v22.23.5 process.loadEnvFile | "
            "godotenv v1.5.1 | compose-go v2.17.0 | dotenvy 0.15.7")


CHUNK = 256


def serialize(r):
    """One result as bytes: b"O" (loaded) or b"E" (error; dotenvy's partial load follows),
    then key NUL value SOH for every variable in key order, then STX. Same as tests/corpus.rs."""
    if "ok" in r:
        tag, m = b"O", r["ok"]
    else:
        tag, m = b"E", r.get("partial", {})
    data = bytearray(tag)
    for k in sorted(m):
        data += k.encode("utf-8") + b"\x00" + m[k].encode("utf-8") + b"\x01"
    return bytes(data + b"\x02")


def fnv(chunks):
    h = 0xcbf29ce484222325
    for data in chunks:
        for b in data:
            h = ((h ^ b) * 0x100000001b3) & 0xFFFFFFFFFFFFFFFF
    return h


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--corpus", required=True)
    ap.add_argument("--write")
    ap.add_argument("--full")
    a = ap.parse_args()
    names = open(os.path.join(a.corpus, "INDEX")).read().split()
    paths = [os.path.join(a.corpus, n) for n in names]
    t = time.time()
    res = run.run_all(paths)
    dt = time.time() - t
    print(f"files={len(paths)} oracles={len(run.ORACLES)} seconds={dt:.1f}", file=sys.stderr)
    if a.full:
        with open(a.full, "w") as f:
            for i, n in enumerate(names):
                f.write(json.dumps({"case": n, **{o: res[o][i] for o in run.ORACLES}}, ensure_ascii=False) + "\n")
    if a.write:
        fams = []  # (family, first index, count) in INDEX order
        for i, n in enumerate(names):
            fam = n.rsplit("-", 1)[0]
            if not fams or fams[-1][0] != fam:
                fams.append([fam, i, 0])
            fams[-1][2] += 1
        with open(a.write, "w") as f:
            f.write(f"# dotenv-canon oracle record: {len(names)} files from tests/support/corpus.rs\n")
            f.write(f"# {VERSIONS}\n")
            f.write(f"# per family, per chunk of {CHUNK} files: FNV-1a 64 of each loader's results (record.py serialize())\n")
            f.write("# family\tfirst\tcount\t" + "\t".join(run.ORACLES) + "\n")
            for fam, first, count in fams:
                for c in range(0, count, CHUNK):
                    lo, hi = first + c, first + min(count, c + CHUNK)
                    digs = ["%016x" % fnv(serialize(res[o][i]) for i in range(lo, hi)) for o in run.ORACLES]
                    f.write(f"{fam}\t{c}\t{hi - lo}\t" + "\t".join(digs) + "\n")


if __name__ == "__main__":
    main()
