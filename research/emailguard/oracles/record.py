"""Digests of what the real parsers made of the corpus, and model diffs.

    python3 -I record.py digest OUTDIR CORPUS [ORACLES] > crates/emailguard/tests/data/oracle-record.tsv
    python3 -I record.py diff OUTDIR/<model>.jsonl MODELDUMP/<model>.jsonl CORPUS [N]
    python3 -I record.py spec VERDICTS > crates/emailguard/tests/data/spec-record.tsv

spec digests the output of research/emailguard/spec/check.py the same way, one
block series per judgment, with "1" / "0" as the case encoding.

The digest of one result is FNV-1a 64 over "A" + address bytes for {"a": hex}
and "R" for a rejection. A block digest is FNV-1a 64 over the little-endian case
digests of 4096 consecutive corpus lines. Lines a model does not cover
(email-validator: non-ASCII input or "xn--", see in_scope) are left out of that
model's blocks, on both sides. tests/models.rs computes the same from the models.
"""
import json
import struct
import sys
from pathlib import Path

BLOCK = 4096
MODELS = ["python", "python-legacy", "email-validator", "django", "go", "validator-js", "php", "php-unicode",
          "jakarta", "jakarta-validate", "ruby", "chromium"]


def fnv(data, h=0xCBF29CE484222325):
    for b in data:
        h = ((h ^ b) * 0x100000001B3) & 0xFFFFFFFFFFFFFFFF
    return h


def encode(r):
    if "a" in r:
        return b"A" + bytes.fromhex(r["a"])
    if "u" in r:
        return b"U"
    return b"R"


def in_scope(model, s):
    if model == "email-validator":
        return s.isascii() and b"xn--" not in s.lower()
    return True


JUDGMENTS = ["rfc5322-addr-spec", "rfc5322-addr-spec-obs", "rfc5322-mailbox", "rfc5322-mailbox-obs",
             "rfc5322-addr-spec-utf8", "rfc5322-addr-spec-obs-utf8", "rfc5322-mailbox-utf8",
             "rfc5322-mailbox-obs-utf8", "rfc5321-mailbox", "rfc5321-mailbox-smtputf8",
             "rfc5321-mailbox-any-tag-no-limits", "html-valid-email"]


def spec(verdicts):
    lines = open(verdicts).read().split("\n")[:-1]
    print(f"# Digests of research/emailguard/spec/check.py on tests/common/corpus.rs standard() ({len(lines)} strings):")
    print("# the RFC ABNF (research/emailguard/spec/grammar.abnf) read literally, with set semantics.")
    print("# judgment\tblock\tcases\tfnv64")
    for j, name in enumerate(JUDGMENTS):
        for b in range(0, len(lines), BLOCK):
            h = 0xCBF29CE484222325
            n = 0
            for i in range(b, min(b + BLOCK, len(lines))):
                assert len(lines[i]) == len(JUDGMENTS)
                h = fnv(struct.pack("<Q", fnv(lines[i][j].encode())), h)
                n += 1
            print(f"{name}\t{b // BLOCK}\t{n}\t{h:016x}")


def digest(outdir, corpus, oracles="/tmp/emailguard-oracles"):
    versions = Path(oracles) / "VERSIONS"
    c = [bytes.fromhex(l) for l in open(corpus).read().split("\n")[:-1]]
    print(f"# Digests of the real parsers' results on tests/common/corpus.rs standard() ({len(c)} strings; "
          "see research/emailguard/oracles).")
    if versions.exists():
        for l in versions.read_text().splitlines():
            print(f"# {l}")
    print("# model\tblock\tcases\tfnv64")
    for m in MODELS:
        rows = [json.loads(l) for l in open(Path(outdir) / f"{m}.jsonl")]
        assert len(rows) == len(c), m
        for b in range(0, len(rows), BLOCK):
            h = 0xCBF29CE484222325
            n = 0
            for i in range(b, min(b + BLOCK, len(rows))):
                if not in_scope(m, c[i]):
                    continue
                h = fnv(struct.pack("<Q", fnv(encode(rows[i]))), h)
                n += 1
            print(f"{m}\t{b // BLOCK}\t{n}\t{h:016x}")


def show(r):
    if "a" in r:
        return repr(bytes.fromhex(r["a"]).decode("utf-8", "replace"))
    if "u" in r:
        return "not modeled"
    return "REJECT " + r.get("e", "")


def diff(oracle, model, corpus, limit=20):
    name = Path(oracle).stem
    o = [json.loads(l) for l in open(oracle)]
    m = [json.loads(l) for l in open(model)]
    c = [bytes.fromhex(l) for l in open(corpus).read().split("\n")[:-1]]
    bad = [i for i in range(len(o)) if in_scope(name, c[i]) and encode(o[i]) != encode(m[i])]
    print(f"{len(bad)} of {len(o)} differ")
    for i in bad[:limit]:
        print(f"#{i} {c[i].decode('utf-8')!r}\n   real  {show(o[i])}\n   model {show(m[i])}")
    return 1 if bad else 0


if __name__ == "__main__":
    if sys.argv[1] == "digest":
        digest(*sys.argv[2:5])
    elif sys.argv[1] == "spec":
        spec(sys.argv[2])
    else:
        sys.exit(diff(sys.argv[2], sys.argv[3], sys.argv[4], int(sys.argv[5]) if len(sys.argv) > 5 else 20))
