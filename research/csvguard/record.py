#!/usr/bin/env python3
"""Record what the eight real CSV readers make of the generated corpus.

    python3 record.py --corpus FILE [--write RECORD] [--full JSONL] [--check RECORD]

FILE is what `cargo run --example corpus -- FILE` writes. Every document is run through
the eight oracles (oracles/build.sh). --write stores, for each family and each chunk of
1024 documents, one 64-bit digest per reader over its results (serialize()), under a
header naming the pinned versions; tests/corpus.rs recomputes the digests from the Rust
models. --check compares with an existing record instead (oracle drift). --full writes
every result in full as JSON lines (compare.py reads it). Documents are processed in
batches of whole chunks, so memory stays bounded even where a reader returns 262,145 rows.
"""
import argparse, hashlib, json, os, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import run

VERSIONS = ("Python 3.13.18 csv | pandas 3.1.2 | Go 1.24.7 encoding/csv | Rust csv 1.3.1 | "
            "papaparse 5.7.1 | csv-parse 6.1.0 | Ruby 3.3.6 csv 3.2.8 | PHP 8.3.6 fgetcsv")
CHUNK = 1024


def read_corpus(path):
    data = open(path, "rb").read()
    out, i = [], 0
    while i < len(data):
        j = data.index(b"\n", i)
        fam, idx, n = data[i:j].decode().split(" ")
        n = int(n)
        out.append((fam, int(idx), data[j + 1:j + 1 + n]))
        i = j + 1 + n
    return out


def serialize(r):
    """One result as bytes, the same as tests/support/mod.rs serialize():
    b"O" or b"E" + error + b"\\x00", then per row b"\\x1e" and per field b"\\x1f" + (b"-" for
    null, or b"=" + decimal byte length + b":" + bytes), then b"\\x03"."""
    out = bytearray(b"O" if r["err"] is None else b"E" + r["err"].encode() + b"\x00")
    for row in r["rows"]:
        out += b"\x1e"
        for f in row:
            if f is None:
                out += b"\x1f-"
            else:
                b = f.encode("utf-8")
                out += b"\x1f=%d:" % len(b) + b
    out += b"\x03"
    return bytes(out)


def digest(results):
    """The first 64 bits of SHA-256 over the serialized results, as 16 hex digits."""
    h = hashlib.sha256()
    for r in results:
        h.update(serialize(r))
    return h.hexdigest()[:16]


def chunks(corpus):
    """(family, offset in family, [document indices]) for every chunk, in order."""
    out, i = [], 0
    while i < len(corpus):
        fam, start = corpus[i][0], i
        while i < len(corpus) and corpus[i][0] == fam:
            i += 1
        for c in range(start, i, CHUNK):
            out.append((fam, c - start, list(range(c, min(i, c + CHUNK)))))
    return out


def record_lines(corpus, full=None, batch=24):
    lines = []
    todo = chunks(corpus)
    for b in range(0, len(todo), batch):
        part = todo[b:b + batch]
        idx = [i for _, _, ix in part for i in ix]
        res = run.run_all([corpus[i][2] for i in idx])
        pos = {i: k for k, i in enumerate(idx)}
        for fam, off, ix in part:
            digs = [digest(res[o][pos[i]] for i in ix) for o in run.ORACLES]
            lines.append(f"{fam}\t{off}\t{len(ix)}\t" + "\t".join(digs))
        if full:
            for i in idx:
                fam, n, d = corpus[i]
                full.write(json.dumps({"case": f"{fam}-{n}", "doc": d.decode("utf-8"),
                                       **{o: res[o][pos[i]] for o in run.ORACLES}}, ensure_ascii=False) + "\n")
        print(f"  {min(b + batch, len(todo))}/{len(todo)} chunks", file=sys.stderr, end="\r")
    return lines


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--corpus", required=True)
    ap.add_argument("--write")
    ap.add_argument("--check")
    ap.add_argument("--full")
    a = ap.parse_args()
    corpus = read_corpus(a.corpus)
    t = time.time()
    full = open(a.full, "w") if a.full else None
    lines = record_lines(corpus, full)
    if full:
        full.close()
    print(f"documents={len(corpus)} oracles={len(run.ORACLES)} seconds={time.time() - t:.1f}", file=sys.stderr)
    if a.write:
        with open(a.write, "w") as f:
            f.write(f"# csvguard oracle record: {len(corpus)} documents from tests/support/corpus.rs\n")
            f.write(f"# {VERSIONS}\n")
            f.write(f"# per family, per chunk of {CHUNK} documents: SHA-256 (first 64 bits) of each reader's results (record.py serialize())\n")
            f.write("# family\tfirst\tcount\t" + "\t".join(run.ORACLES) + "\n")
            for l in lines:
                f.write(l + "\n")
    if a.check:
        want = [l.rstrip("\n") for l in open(a.check) if not l.startswith("#")]
        bad = [(w, g) for w, g in zip(want, lines) if w != g]
        if len(want) != len(lines) or bad:
            for w, g in bad[:20]:
                cols = run.ORACLES
                ws, gs = w.split("\t"), g.split("\t")
                diff = [cols[k] for k in range(len(cols)) if ws[3 + k] != gs[3 + k]]
                print(f"drift: {ws[0]} {ws[1]}..: {', '.join(diff)}", file=sys.stderr)
            sys.exit(f"the real readers no longer match {a.check} ({len(bad)} chunks differ)")
        print(f"the real readers reproduce {a.check}: {len(corpus)} documents x {len(run.ORACLES)} readers")


if __name__ == "__main__":
    main()
