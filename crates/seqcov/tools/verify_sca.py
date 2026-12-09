#!/usr/bin/env python3
"""Independent checker for sequence covering arrays (no shared code with the
Rust crate).

    tools/verify_sca.py [-t T] [--before A:B ...] FILE...

A FILE holds one row per line (events separated by commas, tabs or spaces;
'#' starts a comment). Events are named by the first row. A header
'# SCA(N; T, V)' sets T and is checked against the rows. Every row must be a
permutation that keeps each --before constraint; every ordered T-tuple that
some valid row could contain must be a subsequence of some row. A tuple is
infeasible when a constraint chain forces a later event of the tuple before
an earlier one. Exit 0 when every file passes.
"""
import itertools
import re
import sys

HEAD = re.compile(r"#\s*SCA\((\d+);\s*(\d+),\s*(\d+)\)")


def check(path, t, before):
    text = open(path).read()
    m = HEAD.search(text)
    rows = []
    for line in text.splitlines():
        line = line.split("#", 1)[0].strip()
        if line:
            rows.append(re.split(r"[,\s;]+", line))
    if not rows:
        return False, "no rows"
    if m:
        n_h, t_h, v_h = map(int, m.groups())
        t = t_h
        if n_h != len(rows) or v_h != len(rows[0]):
            return False, f"header SCA({n_h}; {t_h}, {v_h}) but {len(rows)} rows of {len(rows[0])} events"
    events = list(rows[0])
    if len(set(events)) != len(events):
        return False, "row 0 repeats an event"
    for i, r in enumerate(rows):
        if sorted(r) != sorted(events):
            return False, f"row {i} is not a permutation of row 0"
    # constraint closure by depth-first search
    succ = {e: set() for e in events}
    for a, b in before:
        if a not in succ or b not in succ:
            return False, f"--before {a}:{b} names an unknown event"
        succ[a].add(b)

    def reach(a):
        seen, stack = set(), [a]
        while stack:
            x = stack.pop()
            for y in succ[x]:
                if y not in seen:
                    seen.add(y)
                    stack.append(y)
        return seen

    after = {e: reach(e) for e in events}
    pos = [{e: k for k, e in enumerate(r)} for r in rows]
    for i, p in enumerate(pos):
        for a, b in before:
            if p[a] > p[b]:
                return False, f"row {i} puts {b} before {a}"
    required = missing = 0
    first = None
    for tup in itertools.permutations(events, t):
        if any(tup[i] in after[tup[j]] for j in range(t) for i in range(j)):
            continue
        required += 1
        if not any(all(p[tup[i]] < p[tup[i + 1]] for i in range(t - 1)) for p in pos):
            missing += 1
            first = first or tup
    if missing:
        return False, f"{missing} of {required} orders uncovered, e.g. {' '.join(first)}"
    return True, f"SCA({len(rows)}; {t}, {len(events)}): all {required} orders covered"


def main():
    args = sys.argv[1:]
    t, before, files = 3, [], []
    i = 0
    while i < len(args):
        if args[i] == "-t":
            t = int(args[i + 1]); i += 2
        elif args[i] == "--before":
            a, b = args[i + 1].split(":", 1); before.append((a, b)); i += 2
        else:
            files.append(args[i]); i += 1
    ok = True
    for f in files:
        good, msg = check(f, t, before)
        ok &= good
        print(("OK " if good else "FAIL ") + f + ": " + msg)
    sys.exit(0 if ok else 1)


if __name__ == "__main__":
    main()
