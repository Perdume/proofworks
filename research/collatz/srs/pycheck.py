#!/usr/bin/env python3
"""Independent Python re-check of srscert certificates (the Rust checker is crates/srscert).

    python3 pycheck.py certs/*.cert

Uses the exact-integer checks of mi.py and the rule generator of systems.py; shares no code
with the Rust checker, so the two act as a differential pair.
"""
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import systems as S
from mi import NEG, check_step_arc, check_step_nat, orient


def val(t):
    return NEG if t == "-" else int(t)


def parse(text):
    lines = [l.strip() for l in text.splitlines()]
    lines = [l for l in lines if l and not l.startswith("#")]
    assert lines[0] == "srscert 1", "header"
    cert = {"claim": None, "rules": [], "steps": []}
    cur = None
    for l in lines[1:]:
        kw, _, rest = l.partition(" ")
        if cur is not None:
            if kw == "remove":
                cur["remove"] = [tuple(x.split(">")) for x in rest.split()]
            elif kw == "sym":
                ch, role, body = rest.split(" ", 2)
                if role in ("row", "vec"):
                    cur["syms"][ch] = (role, [val(x) for x in body.split()])
                else:
                    m, v = body.split(";")
                    M = [[val(x) for x in row.split()] for row in m.split("/")]
                    cur["syms"][ch] = (role, (M, [val(x) for x in v.split()]))
            elif kw == "endstep":
                cert["steps"].append(cur)
                cur = None
            else:
                raise ValueError("bad line in step: " + l)
            continue
        if kw == "claim":
            cert["claim"] = rest
        elif kw == "startsym":
            cert["starts"] = set(rest)
        elif kw == "endsym":
            cert["ends"] = set(rest)
        elif kw == "rule":
            l_, r_ = rest.split()
            cert["rules"].append((l_, r_))
        elif kw == "step":
            kind, d, dr = rest.split()
            cur = {"kind": kind, "d": int(d), "dir": dr, "remove": [], "syms": {}}
        elif kw == "qed":
            pass
        else:
            raise ValueError("bad line: " + l)
    return cert


def check_claim(cert):
    claim = cert["claim"].split()
    what = claim[0]
    rules = set(cert["rules"])
    if what in ("T-minus", "S-minus"):
        d, x = S.system_T() if what == "T-minus" else S.system_S()
        left = tuple(claim[1].split(">"))
        full = d + x
        assert left in full, "left-out rule not in system"
        assert rules == set(full) - {left} and len(cert["rules"]) == len(full) - 1, "rule set differs"
        for r in x:
            S.check_aux(r)
        return "SN(%s \\ {%s})" % (what[0], claim[1])
    if what == "avoid":
        k, kind, classes = int(claim[1]), claim[2], [int(c) for c in claim[3].split(",")]
        dyn, aux, kind2 = S.avoid_system(k, classes, kind)
        assert rules == set(dyn + aux) and len(cert["rules"]) == len(dyn + aux), "rule set differs"
        for r in aux:
            S.check_aux(r)
        return "nonconvergent trajectories meet {%s} mod %d" % (claim[3], 2 ** k)
    raise ValueError("unknown claim")


def check(text):
    cert = parse(text)
    remaining = list(cert["rules"])
    for n, st in enumerate(cert["steps"]):
        d, dr = st["d"], st["dir"]
        starts, ends = (cert["starts"], cert["ends"]) if dr == "L" else (cert["ends"], cert["starts"])
        interp = {}
        for ch, (role, v) in st["syms"].items():
            interp[ch] = v
        o_rules = orient(remaining, dr)
        chk = check_step_nat if st["kind"] == "natural" else check_step_arc
        # only the symbols that occur in the remaining rules matter
        used = {ch for l, r in o_rules for ch in l + r}
        interp = {ch: v for ch, v in interp.items() if ch in used}
        strict = orient(chk(o_rules, interp, starts, ends, d), dr)
        for r in st["remove"]:
            assert r in remaining, "step %d removes a rule that is gone" % (n + 1)
            assert r in strict, "step %d: %s>%s not strict" % (n + 1, r[0], r[1])
        assert st["remove"], "empty step"
        remaining = [r for r in remaining if r not in st["remove"]]
    assert not remaining, "incomplete: %s" % remaining
    return check_claim(cert) if cert["claim"] else "SN"


def main():
    bad = 0
    for p in sys.argv[1:]:
        try:
            print("OK  ", os.path.basename(p), "|", check(open(p).read()))
        except Exception as e:
            bad += 1
            print("FAIL", os.path.basename(p), "|", repr(e))
    print("pycheck: %d checked, %d failed" % (len(sys.argv) - 1, bad))
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
