#!/usr/bin/env python3
"""Check csvguard's portable profile against the real readers (not the models).

    cargo run -q --release -p csvguard --example portable_docs -- /tmp/portable.jsonl
    python3 research/csvguard/portable.py /tmp/portable.jsonl

Every document that passes the default (or strict) profile must be read by all eight real
readers as its RFC 4180 table, under the profile's allowances (Ruby nil for "",
papaparse's extra [""] row after a final line break and its UndetectableDelimiter; none
under strict). Every rule example must be read differently by exactly the readers the rule
names. Exit status 1 on any failure.
"""
import json, sys, time
from collections import Counter
import run


def differs(reader, r, table, brk, strict):
    err = r["err"]
    if err is not None and not (not strict and reader == "papaparse" and err == "UndetectableDelimiter"):
        return f"error {err}"
    rows = r["rows"]
    if not strict and reader == "papaparse" and brk and len(rows) == len(table) + 1 and rows[-1] == [""]:
        rows = rows[:-1]
    if len(rows) != len(table):
        return f"{len(rows)} rows, RFC {len(table)}"
    for i, (got, want) in enumerate(zip(rows, table)):
        if len(got) != len(want):
            return f"row {i}: {len(got)} fields, RFC {len(want)}"
        for j, (g, w) in enumerate(zip(got, want)):
            ok = (g == w) if g is not None else (not strict and reader == "ruby" and w == "")
            if not ok:
                return f"row {i} field {j}: {g!r}, RFC {w!r}"
    return None


def main():
    t0 = time.time()
    items = [json.loads(l) for l in open(sys.argv[1], encoding="utf-8")]
    docs = [it["doc"].encode("utf-8") for it in items]
    res = run.run_all(docs)
    bad, checked = [], Counter()
    rules = {}  # rule -> (readers it names, readers that read one of its examples differently)
    for k, it in enumerate(items):
        if it["rule"] is not None:
            strict = it["rule"] in ("Z01", "T01", "P02")
            off = {o for o in run.ORACLES if differs(o, res[o][k], it["table"], it["brk"], strict)}
            if not off:
                bad.append(f"{it['rule']} {it['doc'][:60]!r}: every real reader reads it as RFC 4180")
            named, seen = rules.setdefault(it["rule"], (set(it["readers"]), set()))
            seen |= off
            continue
        for strict in (False, True):
            if not it["strict" if strict else "default"]:
                continue
            checked[(it["set"], "strict" if strict else "default")] += 1
            for o in run.ORACLES:
                why = differs(o, res[o][k], it["table"], it["brk"], strict)
                if why:
                    bad.append(f"{it['set']} {it['doc'][:300]!r} ({'strict' if strict else 'default'}): {o} {why[:300]}")
    for (s, p), n in sorted(checked.items()):
        print(f"{s:10} {p:7} {n:7} portable documents x 8 real readers")
    for rule, (named, seen) in sorted(rules.items()):
        if named != seen:
            bad.append(f"{rule}: real readers that read its examples differently {sorted(seen)}, the rule names {sorted(named)}")
    print(f"{len(rules)} rules: their examples are read differently by exactly the real readers each rule names")
    print(f"{len(docs)} documents in {time.time() - t0:.0f} s; {len(bad)} failures")
    for b in bad[:30]:
        print("  " + b)
    sys.exit(1 if bad else 0)


if __name__ == "__main__":
    main()
