#!/usr/bin/env python3
"""Turn solver logs (JSON lines from solve.py) into the results table and archive the prefixes.

    python3 research/sortnet/table.py [--jsonl MERGED.jsonl] LOG.jsonl... > research/sortnet/results/RUNS.md

Every prefix file named in the logs is copied to research/sortnet/results/prefixes/ (content
hash in the name) so each row can be re-run with
`python3 research/sortnet/solve.py <prefix> <suffix depth> [--enc-flags=...]`. With --jsonl, every
log row (duplicates removed) is also written to one merged file with an "archived" field naming
the archived prefix.
"""
import hashlib, json, os, re, shutil, sys

HERE = os.path.dirname(os.path.abspath(__file__))
ARCH = os.path.join(HERE, "results", "prefixes")


def archive(path):
    os.makedirs(ARCH, exist_ok=True)
    try:
        data = open(path, "rb").read()
    except OSError:
        return "(missing)"
    h = hashlib.sha256(data).hexdigest()[:10]
    name = f"{h}_{os.path.basename(path)}"
    dst = os.path.join(ARCH, name)
    if not os.path.exists(dst):
        shutil.copyfile(path, dst)
    return name


def main():
    args = sys.argv[1:]
    merged = None
    if args[:1] == ["--jsonl"]:
        merged, args = args[1], args[2:]
    rows = []
    for log in args:
        for line in open(log):
            line = line.strip()
            if line:
                rows.append(json.loads(line))
    seen = set()
    out = []
    kept = []
    for r in rows:
        enc = r.get("encode", "")
        g = lambda k: (re.search(k + r"=(\S+)", enc) or [None, "?"])[1]
        n, pd, sd = g("n"), g("prefix_depth"), g("suffix_depth")
        if r.get("archived") and not os.path.exists(r["prefix"]):
            name = r["archived"]  # a merged log from an earlier run of this script
        else:
            name = archive(r["prefix"])
        solver = r.get("solver", "")
        cfg = solver[solver.index("["):] if "[" in solver else ""  # CaDiCaL options, if any
        key = (name, r["depth"], r["flags"].strip(), cfg, r["status"])
        if key in seen:
            continue
        seen.add(key)
        r["archived"] = name
        kept.append(r)
        flags = r["flags"].strip() or "symmetric (reflection)"
        if cfg:
            flags += f" {cfg}"
        verified = ""
        if r["status"] == "SAT":
            d = r.get("decode", "")
            m = re.search(r"depth=(\d+) size=(\d+)", d)
            verified = f"verified 2^{n}: depth {m.group(1)}, size {m.group(2)}" if m and r.get("verified") else "decode failed"
        elif r.get("note"):
            verified = r["note"]
        total = int(pd) + int(sd) if pd.isdigit() and sd.isdigit() else "?"
        if "--merge-last" in flags and total != "?":
            total -= 1  # the first suffix layer completes the prefix's partial last layer
        out.append((int(n) if n.isdigit() else 0, total, r["status"], g("outputs"), g("vectors"), r["clauses"], flags,
                    r["solve_s"], name, verified, r.get("time", "")))
    if merged:
        kept.sort(key=lambda r: r.get("time", ""))
        with open(merged, "w") as f:
            for r in kept:
                f.write(json.dumps(r) + "\n")
    out.sort(key=lambda x: (x[0], x[1], x[10]))
    print("| n | total depth | result | prefix outputs | vectors encoded | clauses | suffix encoding | solve s | prefix file | note |")
    print("|---|---|---|---|---|---|---|---|---|---|")
    for n, total, st, outs, vecs, cl, flags, t, name, ver, _ in out:
        t = "-" if t is None else t
        print(f"| {n} | {total} | {st} | {outs} | {vecs} | {cl:,} | {flags} | {t} | `{name}` | {ver} |")


if __name__ == "__main__":
    main()
