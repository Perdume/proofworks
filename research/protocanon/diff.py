#!/usr/bin/env python3
"""protocanon differential: run every oracle parser over the same inputs and
compare what each one reads with what protocanon says.

    python3 diff.py --targeted                 # the grammar-based edge cases
    python3 diff.py --gen SEED COUNT ROUNDS    # generated inputs (examples/gen.rs)
    python3 diff.py ... --record FILE          # write the public oracle record (TSV)
    python3 diff.py ... --record-all FILE      # every input, splits included (private)
    python3 diff.py ... --show-splits          # print every input the oracles split on

Oracles (built by oracles/build.sh, in this order; one letter each in records):

    g  Go protobuf, generated code       G  Go protobuf, dynamicpb
    c  C++ protobuf, generated code      C  C++ protobuf, DynamicMessage
    j  Java protobuf, generated code     J  Java protobuf, DynamicMessage
    u  Python protobuf, upb backend      p  Python protobuf, pure-Python backend
    e  protobuf-es (@bufbuild/protobuf)  s  protobuf.js
    r  prost (Rust)

Every oracle prints the neutral dump of crates/protocanon/src/dump.rs. Before
comparing, dumps are normalized: unknown fields are compared separately from
declared fields, map entries sorted by key, and every NaN is "NaN" (payloads
are reported apart; JavaScript and the reflection APIs of Go and Python do
not keep float32 NaN payloads).

Soundness (exit 1 if violated): protocanon says canonical or non-canonical
only if every oracle accepts and reads the declared fields exactly as
protocanon does; invalid only if every oracle rejects.
"""
import argparse
import collections
import hashlib
import json
import os
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.abspath(os.path.join(HERE, "..", ".."))
BIN = os.path.join(HERE, "oracles", "bin")
SET = os.path.join(BIN, "torture.pb")
REF = os.path.join(ROOT, "target", "release", "protocanon")
GEN = os.path.join(ROOT, "target", "release", "examples", "gen")

ORACLES = [
    ("g", "go", [os.path.join(BIN, "oracle-go"), "gen"]),
    ("G", "go-dyn", [os.path.join(BIN, "oracle-go"), "dyn", SET]),
    ("c", "cpp", [os.path.join(BIN, "oracle-cpp"), "gen"]),
    ("C", "cpp-dyn", [os.path.join(BIN, "oracle-cpp"), "dyn", SET]),
    ("j", "java", [os.path.join(BIN, "oracle-java"), "gen"]),
    ("J", "java-dyn", [os.path.join(BIN, "oracle-java"), "dyn", SET]),
    ("u", "py-upb", [os.path.join(BIN, "oracle-py-upb")]),
    ("p", "py-pure", [os.path.join(BIN, "oracle-py-python")]),
    ("e", "protobuf-es", [os.path.join(BIN, "oracle-es")]),
    ("s", "protobuf.js", [os.path.join(BIN, "oracle-pbjs")]),
    ("r", "prost", [os.path.join(BIN, "oracle-prost")]),
]
LETTERS = "".join(o[0] for o in ORACLES)


def run_batch(cmd, lines):
    """Outputs for `lines`; an oracle that dies is retried line by line and
    the line that kills it is reported as CRASH."""
    if not lines:
        return []
    data = "".join(l + "\n" for l in lines)
    try:
        p = subprocess.run(cmd, input=data, capture_output=True, text=True, timeout=600,
                           errors="replace", env=dict(os.environ, GOMAXPROCS="2"))
        out = p.stdout.splitlines()
        ok = p.returncode == 0 and len(out) == len(lines)
    except subprocess.TimeoutExpired:
        out, ok = [], False
    if ok:
        return out
    if len(lines) == 1:
        return ["CRASH"]
    mid = len(lines) // 2
    return run_batch(cmd, lines[:mid]) + run_batch(cmd, lines[mid:])


def run_all(lines, chunk=4000):
    res = {}
    for letter, name, cmd in ORACLES:
        outs = []
        for i in range(0, len(lines), chunk):
            outs += run_batch(cmd, lines[i:i + chunk])
        res[letter] = outs
    return res, run_ref(lines, chunk)


def run_ref(lines, chunk=4000):
    ref = []
    for i in range(0, len(lines), chunk):
        ref += run_batch([REF, "batch", "--descriptor", SET], lines[i:i + chunk])
    return ref


def is_nan(tag, hx):
    if tag == "f":
        v = int(hx, 16)
        return (v >> 23) & 0xFF == 0xFF and v & 0x7FFFFF
    v = int(hx, 16)
    return (v >> 52) & 0x7FF == 0x7FF and v & ((1 << 52) - 1)


def key_order(k):
    tag, _, v = k.partition(":")
    if tag in ("i", "e"):
        return (0, int(v), b"")
    if tag == "b":
        return (0, int(v), b"")
    return (1, 0, bytes.fromhex(v))


def parse_unknown(hx):
    """Unknown-field bytes normalized: records sorted, varints minimal,
    groups normalized recursively (Java's UnknownFieldSet reorders records
    by field number, C++ re-encodes varints)."""
    b = bytes.fromhex(hx)
    try:
        norm, _ = _records(b, 0)
    except (IndexError, ValueError):
        return "unparsable:" + hx
    return norm.hex()


def _uvarint(v):
    out = bytearray()
    while v >= 0x80:
        out.append((v & 0x7F) | 0x80)
        v >>= 7
    out.append(v)
    return bytes(out)


def _varint(b, p):
    v, s = 0, 0
    while True:
        x = b[p]
        p += 1
        v |= (x & 0x7F) << s
        s += 7
        if x < 0x80:
            return v & ((1 << 64) - 1), p


def _records(b, p):
    """Normalized bytes of the records from p to the end (or to an end-group
    tag), and the position after."""
    out = []
    while p < len(b):
        t, p = _varint(b, p)
        n, wt = t >> 3, t & 7
        if wt == 4:
            break
        if wt == 0:
            v, p = _varint(b, p)
            body = _uvarint(v)
        elif wt == 1:
            body, p = b[p:p + 8], p + 8
        elif wt == 5:
            body, p = b[p:p + 4], p + 4
        elif wt == 2:
            ln, p = _varint(b, p)
            body, p = _uvarint(ln) + b[p:p + ln], p + ln
        elif wt == 3:
            sub, p = _records(b, p)
            body = sub + _uvarint(n << 3 | 4)
        else:
            raise ValueError("wire type")
        out.append(_uvarint(n << 3 | wt) + body)
    out.sort()
    return b"".join(out), p


def normalize(obj, keep_unknown, nan):
    """The dump with fields sorted, maps sorted by key, NaN collapsed, and
    unknown fields dropped (keep_unknown=False) or normalized."""
    if isinstance(obj, str):
        tag, _, v = obj.partition(":")
        if nan and tag in ("f", "d") and is_nan(tag, v):
            return tag + ":NaN"
        return obj
    if "r" in obj:
        return {"r": [normalize(x, keep_unknown, nan) for x in obj["r"]]}
    if "m" in obj:
        items = [[normalize(k, keep_unknown, nan), normalize(v, keep_unknown, nan)] for k, v in obj["m"]]
        items.sort(key=lambda kv: key_order(kv[0]))
        return {"m": items}
    out = {"f": sorted([[n, normalize(v, keep_unknown, nan)] for n, v in obj["f"]], key=lambda x: x[0])}
    if keep_unknown and obj.get("u"):
        out["u"] = parse_unknown(obj["u"])
    return out


def compact(o):
    return json.dumps(o, separators=(",", ":"))


def fnv64(s):
    h = 0xCBF29CE484222325
    for x in s.encode():
        h = ((h ^ x) * 0x100000001B3) & 0xFFFFFFFFFFFFFFFF
    return "%016x" % h


def outcome(line):
    """('A', K, U, NaN-exact K) for an accepting oracle, ('R',) / ('C',) / ('-',)."""
    if line == "CRASH":
        return ("C",)
    if line.startswith("ERR unsupported type"):
        return ("-",)
    if line.startswith("ERR"):
        return ("R",)
    d = json.loads(line[3:])
    return ("A", compact(normalize(d, False, True)), compact(normalize(d, True, True)), compact(normalize(d, False, False)))


def classify(lines, res, ref):
    rows = []
    for i, line in enumerate(lines):
        ty = line.split(" ", 1)[0]
        outs = {l: outcome(res[l][i]) for l in LETTERS}
        rv = ref[i].split(" ", 4)
        verdict, rule, all_rules = rv[0], rv[1], rv[3]
        ref_k = compact(normalize(json.loads(rv[4]), False, True)) if rv[4] != "-" else None
        ref_u = compact(normalize(json.loads(rv[4]), True, True)) if rv[4] != "-" else None
        present = {l: o for l, o in outs.items() if o[0] != "-"}
        acc = {l: o for l, o in present.items() if o[0] == "A"}
        values = []
        for l in LETTERS:
            o = present.get(l)
            if o and o[0] == "A" and o[1] not in values:
                values.append(o[1])
        if ref_k in values:
            values.remove(ref_k)
            values.insert(0, ref_k)
        code = ""
        for l in LETTERS:
            o = outs[l]
            if o[0] == "A":
                code += "Aabcdefghi"[values.index(o[1])] if values.index(o[1]) < 10 else "z"
            else:
                code += o[0]
        if len(acc) == len(present):
            cat = "agree" if len(values) == 1 else "split-value"
        elif not acc:
            cat = "reject"
        else:
            cat = "split-accept"
        unk = set(o[2] for l, o in acc.items() if l != "r")
        nan_exact = set(o[3] for o in acc.values())
        rows.append({
            "i": i, "type": ty, "hex": line.split(" ", 1)[1] if " " in line else "",
            "code": code, "cat": cat, "verdict": verdict, "rule": rule, "rules": all_rules,
            "ref_k": ref_k, "ref_u": ref_u, "values": values,
            "unknown_split": cat == "agree" and len(unk) > 1,
            "nan_split": cat == "agree" and len(nan_exact) > 1,
            "outs": outs,
        })
    return rows


def soundness(rows):
    bad = []
    for r in rows:
        v = r["verdict"]
        if v in ("canonical", "non-canonical"):
            if r["cat"] != "agree" or r["values"][0] != r["ref_k"]:
                bad.append(r)
        elif v == "invalid":
            if r["cat"] != "reject":
                bad.append(r)
    return bad


RECORD_HEAD = """\
# protocanon oracle record: what the eleven pinned parsers read, per input.
# Written by research/protocanon/diff.py --record; replayed without the
# parsers by crates/protocanon/tests/oracle_record.rs; reproduced byte for
# byte by `make -C crates/protocanon record` (oracle drift check).
# Public record: only inputs the parsers do not split on (all reject, or all
# accept and read the same declared fields).
# SOURCE  t: research/protocanon/targeted.py (HEX given)
#         g:SEED:COUNT:ROUNDS:I: line I of `examples/gen SEED COUNT ROUNDS`
# CODE    one letter per parser, in the order gGcCjJupesr: A..i accepts
#         (same letter, same declared fields), R rejects, C crashes,
#         - does not support the type
# VALUES  fnv64 of each distinct normalized declared-field dump, by letter
# SOURCE\tTYPE\tHEX\tCODE\tVALUES
"""


def oracle_code(r):
    """The oracle-only code: values lettered by first appearance."""
    vals = []
    code = ""
    for l in LETTERS:
        o = r["outs"][l]
        if o[0] == "A":
            if o[1] not in vals:
                vals.append(o[1])
            code += "Aabcdefghi"[vals.index(o[1])]
        else:
            code += o[0]
    return code, vals


def write_record(path, rows, origin, public):
    with open(path, "w") as f:
        f.write(RECORD_HEAD if public else RECORD_HEAD.replace("# Public record: only inputs the parsers do not split on (all reject, or all\n# accept and read the same declared fields).\n", "# Full record, splits included, with protocanon's verdict. PRIVATE.\n"))
        for r, src in zip(rows, origin):
            if public and r["cat"] in ("split-value", "split-accept"):
                continue
            code, vals = oracle_code(r)
            hx = r["hex"] if src == "t" else "-"
            cols = [src, r["type"], hx or "", code, ",".join(fnv64(v) for v in vals) or "-"]
            if not public:
                cols += [r["verdict"], r["rule"], r["rules"]]
            f.write("\t".join(cols) + "\n")


def targeted_lines():
    sys.path.insert(0, HERE)
    import targeted  # noqa: E402
    return targeted.cases()


def gen_lines(seed, count, rounds):
    p = subprocess.run([GEN, str(seed), str(count), str(rounds)], capture_output=True, text=True, check=True)
    return [l.rstrip() for l in p.stdout.splitlines()]


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--targeted", action="store_true")
    ap.add_argument("--gen", nargs=3, type=int, metavar=("SEED", "COUNT", "ROUNDS"), action="append")
    ap.add_argument("--record", metavar="FILE", help="public record: inputs the oracles do not split on")
    ap.add_argument("--record-all", metavar="FILE", help="full record, splits included (keep private)")
    ap.add_argument("--show-splits", action="store_true")
    ap.add_argument("--show-unsound", action="store_true")
    ap.add_argument("--cache", action="store_true", help="reuse oracle outputs for identical inputs (target/)")
    a = ap.parse_args()
    sources = []
    if a.targeted:
        tl = targeted_lines()
        sources.append(("t", None, tl))
    for seed, count, rounds in a.gen or []:
        sources.append(("g", (seed, count, rounds), gen_lines(seed, count, rounds)))
    lines = [l for _, _, ls in sources for l in ls]
    origin = []
    for kind, params, ls in sources:
        for j in range(len(ls)):
            origin.append("t" if kind == "t" else "g:%d:%d:%d:%d" % (params + (j,)))
    key = hashlib.sha256("\n".join(lines).encode()).hexdigest()[:16]
    cache = os.path.join(ROOT, "target", "protocanon-diff-%s.json" % key)
    if a.cache and os.path.exists(cache):
        with open(cache) as f:
            res = json.load(f)[0]
        ref = run_ref(lines)
    else:
        res, ref = run_all(lines)
        if a.cache:
            with open(cache, "w") as f:
                json.dump([res], f)
    rows = classify(lines, res, ref)
    cats = collections.Counter(r["cat"] for r in rows)
    verdicts = collections.Counter(r["verdict"] for r in rows)
    print("inputs %d" % len(rows))
    print("oracle categories: " + ", ".join("%s %d" % kv for kv in sorted(cats.items())))
    print("protocanon verdicts: " + ", ".join("%s %d" % kv for kv in sorted(verdicts.items())))
    print("unknown-field retention differs (declared fields agree): %d" % sum(r["unknown_split"] for r in rows))
    print("NaN payload differs (otherwise agree): %d" % sum(r["nan_split"] for r in rows))
    over = sum(1 for r in rows if r["verdict"] == "ambiguous" and r["cat"] in ("agree", "reject"))
    print("ambiguous verdicts where the oracles agreed (over-cautious): %d" % over)
    # Which rules split which oracles.
    pat = collections.Counter()
    for r in rows:
        if r["cat"] in ("split-value", "split-accept"):
            pat[(r["rule"], r["code"])] += 1
    print("split patterns (protocanon rule, oracle code %s): %d distinct" % (LETTERS, len(pat)))
    by_rule = collections.defaultdict(list)
    for (rule, code), n in pat.items():
        by_rule[rule].append((n, code))
    for rule in sorted(by_rule):
        codes = sorted(by_rule[rule], reverse=True)
        print("  %-22s %5d  %s" % (rule, sum(n for n, _ in codes), " ".join("%s:%d" % (c, n) for n, c in codes[:6])))
    if a.show_splits:
        for r in rows:
            if r["cat"] in ("split-value", "split-accept"):
                print("SPLIT %s %s %s %s %s" % (r["code"], r["verdict"], r["rule"], r["type"], r["hex"]))
                for j, v in enumerate(r["values"]):
                    who = "".join(l for l in LETTERS if r["outs"][l][0] == "A" and r["outs"][l][1] == v)
                    print("   %s %s" % (who, v[:300]))
    if a.record:
        write_record(a.record, rows, origin, public=True)
    if a.record_all:
        write_record(a.record_all, rows, origin, public=False)
    bad = soundness(rows)
    print("SOUNDNESS: %d violations" % len(bad))
    for r in bad[:40]:
        print("  UNSOUND %s %s %s %s %s ref=%s" % (r["code"], r["verdict"], r["rule"], r["type"], (r["hex"] if a.show_unsound else r["hex"][:200]), (r["ref_k"] or "-")[:200]))
        if a.show_unsound:
            for v in r["values"]:
                print("     %s" % v[:300])
    EXIT[0] = 1 if bad else 0


EXIT = [0]


if __name__ == "__main__":
    import threading
    sys.setrecursionlimit(1_000_000)
    threading.stack_size(1 << 29)
    t = threading.Thread(target=main)
    t.start()
    t.join()
    sys.exit(EXIT[0])
