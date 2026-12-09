"""Reproduce every case in crates/tomlguard/FINDINGS.md.

usage: python3 findings.py   (needs research/tomlguard/oracles/install.sh)

Each case runs one document through the named pinned parser and checks the
behaviour FINDINGS.md reports (the value it returns, or that it accepts or
rejects), then runs tomlguard and checks the reference answer.
"""
import json
import os
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(HERE, "..", "oracles"))
import run  # noqa: E402

# (finding, parser, document, what the parser does, what tomlguard does)
# "what": ("value", canonical JSON) | ("accepts",) | ("rejects",)
CASES = [
    ("F1", "iarna", "x = 9223372036854775808\n", ("value", '["t",{"x":["i","-9223372036854775808"]}]'), ("rejects",)),
    ("F1", "iarna", "x = -9223372036854775809\n", ("value", '["t",{"x":["i","9223372036854775807"]}]'), ("rejects",)),
    ("F1", "iarna", "x = 0x8000000000000000\n", ("value", '["t",{"x":["i","-9223372036854775808"]}]'), ("rejects",)),
    ("F1", "iarna", "x = 18446744073709551617\n", ("value", '["t",{"x":["i","1"]}]'), ("rejects",)),
    ("F2", "tomlkit", "x = 1_0٠\n", ("value", '["t",{"x":["i","100"]}]'), ("rejects",)),
    ("F2", "tomlkit", "x = 0x١٢\n", ("value", '["t",{"x":["i","18"]}]'), ("rejects",)),
    ("F2", "tomlkit", "x = 1.5e١\n", ("value", '["t",{"x":["f","402e000000000000"]}]'), ("rejects",)),
    ("F2", "tomlkit", "x = 1.٠\n", ("value", '["t",{"x":["f","3ff0000000000000"]}]'), ("rejects",)),
    ("F2", "tomlkit", "port = 8080 \n", ("value", '["t",{"port":["i","8080"]}]'), ("rejects",)),
    ("F2", "tomlkit", "port = 8080\u000b\n", ("value", '["t",{"port":["i","8080"]}]'), ("rejects",)),
    ("F3", "burntsushi", 'x = [[{"" = 1}]]\n', ("value", '["t",{"x":["a",[["t",{"":["i","1"]}]]]}]'),
     ("value", '["t",{"x":["a",[["a",[["t",{"":["i","1"]}]]]]]}]')),
    ("F3", "burntsushi", 'y = [[{"" = 1}], [{"" = 2}]]\n', ("value", '["t",{"y":["a",[["t",{"":["i","1"]}],["t",{"":["i","2"]}]]]}]'),
     ("value", '["t",{"y":["a",[["a",[["t",{"":["i","1"]}]]],["a",[["t",{"":["i","2"]}]]]]]}]')),
    ("F4", "burntsushi", "a.b.c = 1\na.b = 2\n", ("value", '["t",{"a":["t",{"b":["t",{"c":["i","1"]}]}]}]'), ("rejects",)),
    ("F4", "burntsushi", '[fruit]\napple.color = "red"\n\n[fruit.apple]\n', ("accepts",), ("rejects",)),
    ("F4", "burntsushi", "a = {}\n[a.b]\n", ("accepts",), ("rejects",)),
    ("F5", "jtoml", "t = 1990-12-31T23:59:60Z\n", ("value", '["t",{"t":["odt","1990-12-31T23:59:59.000000000Z"]}]'),
     ("value", '["t",{"t":["odt","1990-12-31T23:59:60.000000000Z"]}]')),
    ("F5", "jtoml", "t = {x = 3 y = 4}\n", ("value", '["t",{"t":["t",{"x":["i","3"],"y":["i","4"]}]}]'), ("rejects",)),
    ("F5", "jtoml", "a = 1 # \u007f\n", ("accepts",), ("rejects",)),
    ("F5", "jtoml", "a = 1 # \u0000\n", ("accepts",), ("rejects",)),
    ("F6", "smol", "d = 2100-02-29\n", ("value", '["t",{"d":["ld","2100-03-01"]}]'), ("rejects",)),
    ("F6", "smol", "d = 2023-02-30T12:00:00Z\n", ("value", '["t",{"d":["odt","2023-03-02T12:00:00.000000000Z"]}]'), ("rejects",)),
    ("F6", "smol", "d = 2023-04-31\n", ("value", '["t",{"d":["ld","2023-05-01"]}]'), ("rejects",)),
    ("F7", "smol", "id = 9007199254740993\n", ("rejects",), ("value", '["t",{"id":["i","9007199254740993"]}]')),
    ("F7", "npmtoml", "id = 9007199254740993\n", ("rejects",), ("value", '["t",{"id":["i","9007199254740993"]}]')),
    ("F7", "smol", "max = 9223372036854775807\n", ("rejects",), ("value", '["t",{"max":["i","9223372036854775807"]}]')),
]


def dumps(v):
    return json.dumps(v, ensure_ascii=False, sort_keys=True, separators=(",", ":"))


def verdict(x):
    return ("rejects",) if not x["ok"] else ("value", dumps(x["v"]))


def matches(got, want):
    if want[0] == "accepts":
        return got[0] == "value"
    return got == want


def main():
    by_parser = {}
    for i, (fid, pid, doc, _, _) in enumerate(CASES):
        by_parser.setdefault(pid, []).append(("case%d" % i, doc))
    got = {}
    for pid, docs in by_parser.items():
        r = run.run_parser(pid, docs)
        for name, x in r.items():
            if x["ok"]:
                x["v"] = run.canon(x["v"])
            got[(pid, name)] = verdict(x)
    tg = run.run_tomlguard([("case%d" % i, c[2]) for i, c in enumerate(CASES)])
    failed = 0
    for i, (fid, pid, doc, want_p, want_t) in enumerate(CASES):
        gp = got[(pid, "case%d" % i)]
        x = tg["case%d" % i]
        if x["ok"]:
            x["v"] = run.canon(x["v"])
        gt = verdict(x)
        ok = matches(gp, want_p) and matches(gt, want_t)
        failed += not ok
        print("%s %-4s %-10s %-34s %s | tomlguard %s" % ("ok  " if ok else "FAIL", fid, pid, json.dumps(doc)[:34],
                                                          gp[0] if gp[0] != "value" else gp[1][:60], gt[0]))
    print("findings: %d cases, %d reproduce" % (len(CASES), len(CASES) - failed))
    if failed:
        raise SystemExit(1)


main()
