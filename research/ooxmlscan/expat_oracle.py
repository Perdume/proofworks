#!/usr/bin/env python3
"""Differential oracle for the ooxmlscan XML tokenizer: run the generated corpus
through expat (namespace processing on, as an XML 1.0 + Namespaces reference) and
record, per chunk of documents, a digest of the verdicts and canonical events.

  expat_oracle.py --docs D --record FILE           write the record
  expat_oracle.py --docs D --check FILE            compare with a record
  expat_oracle.py --docs D --diff CANON            per-document diff against
                                                   ooxmlscan's canonical output
Canonical form (same as tests/support/xmlgen.rs): "ERR" for a refused document,
else lines S<ns>|<local> <ns>|<attr>=<value>..., E, T<text> (adjacent text merged,
\\ \\n \\r \\t escaped), namespace declarations not listed.
"""
import argparse
import sys
import xml.parsers.expat

CHUNK = 500


def read_records(path):
    data = open(path, "rb").read()
    out, i = [], 0
    while i < len(data):
        j = data.index(b"\n", i)
        n = int(data[i:j])
        out.append(data[j + 1 : j + 1 + n].decode("utf-8"))
        i = j + 1 + n
    return out


def esc(s):
    return s.replace("\\", "\\\\").replace("\n", "\\n").replace("\r", "\\r").replace("\t", "\\t")


def split(name):
    if "|" in name:
        ns, local = name.rsplit("|", 1)
        return ns, local
    return "", name


def canonical(doc):
    p = xml.parsers.expat.ParserCreate("UTF-8", "|")
    p.ordered_attributes = True
    out, text = [], []

    def flush():
        if text:
            out.append("T" + esc("".join(text)))
            text.clear()

    def start(name, attrs):
        flush()
        ns, local = split(name)
        pairs = []
        for k, v in zip(attrs[0::2], attrs[1::2]):
            ans, al = split(k)
            pairs.append((ans, al, v))
        pairs.sort()
        line = f"S{ns}|{local}" + "".join(f" {a}|{b}={esc(v)}" for a, b, v in pairs)
        out.append(line)

    def end(name):
        flush()
        out.append("E")

    p.StartElementHandler = start
    p.EndElementHandler = end
    p.CharacterDataHandler = lambda d: text.append(d)
    try:
        p.Parse(doc.encode("utf-8"), True)
    except xml.parsers.expat.ExpatError:
        return "ERR"
    flush()
    return "\n".join(out)


def fnv(b):
    h = 0xCBF29CE484222325
    for x in b:
        h ^= x
        h = (h * 0x100000001B3) & 0xFFFFFFFFFFFFFFFF
    return h


def record_lines(docs):
    lines = []
    for c in range(0, len(docs), CHUNK):
        part = docs[c : c + CHUNK]
        canon = [canonical(d) for d in part]
        h = fnv("\0".join(canon).encode("utf-8"))
        ok = sum(1 for x in canon if x != "ERR")
        lines.append(f"{c // CHUNK}\t{ok}\t{h:016x}")
    return lines


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--docs", required=True)
    ap.add_argument("--record")
    ap.add_argument("--check")
    ap.add_argument("--diff")
    a = ap.parse_args()
    docs = read_records(a.docs)
    if a.diff:
        mine = read_records(a.diff)
        bad = 0
        for i, (d, m) in enumerate(zip(docs, mine)):
            e = canonical(d)
            if e != m:
                bad += 1
                if bad <= 15:
                    print(f"--- doc {i}: {d!r}\n expat: {e[:300]!r}\n mine:  {m[:300]!r}")
        print(f"{len(docs)} documents, {bad} differ")
        sys.exit(1 if bad else 0)
    lines = record_lines(docs)
    oks = sum(int(l.split("\t")[1]) for l in lines)
    if a.record:
        with open(a.record, "w") as f:
            f.write(f"# expat {xml.parsers.expat.EXPAT_VERSION}, {len(docs)} documents, chunks of {CHUNK}: chunk, well-formed count, fnv64\n")
            f.write("\n".join(lines) + "\n")
        print(f"recorded {len(docs)} documents ({oks} well-formed) from {xml.parsers.expat.EXPAT_VERSION}")
    if a.check:
        want = [l for l in open(a.check).read().splitlines() if not l.startswith("#")]
        if want != lines:
            diff = [i for i, (x, y) in enumerate(zip(want, lines)) if x != y]
            print(f"expat record drift in chunks {diff[:10]}")
            sys.exit(1)
        print(f"expat still matches the record: {len(docs)} documents ({oks} well-formed)")


if __name__ == "__main__":
    main()
