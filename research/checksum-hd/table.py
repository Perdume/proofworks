"""Build the HD tables of RESULTS.md from the witness files and search logs.

    python3 -I table.py            # print the markdown tables
    python3 -I table.py --write    # put them in RESULTS.md and crates/checksum/README.md
    python3 -I table.py --check    # exit 1 if those files do not contain them

For each generator, L_w (smallest degree of a weight-w multiple with lowest
term x^0) is known as an interval [lo, hi]:
  w = 2        the order of x (orders.py), exact;
  witness      witnesses/<name>_w<w>.txt: hi = its degree, and lo = hi because
               the search that found it enumerated every degree below its bound
               (or the logged runs together cover every degree below it);
  log only     logs/<name>_w<w>.log: lo = the largest N such that the logged
               runs together enumerated every degree below N (logcov.py; a run
               reports "none of degree < N" or, continuing an earlier one,
               "none of degree in [LO, N)"), hi = inf;
  odd w        impossible when (x+1) divides g: lo = hi = inf;
  proof        PROVEN below (ECMA weights 4 and 6, proved without a search in
               RESULTS.md and in Lean, Checksum.Bch; their witnesses meet it);
  nothing      lo = w - 1 (a weight-w polynomial has degree >= w - 1).
Koopman's entry for HD = h is min(L_2..L_{h-1}) - 64, so it is exact when the
lower and upper ends agree, and an interval (witness above, search below)
otherwise.
"""
import math
import os
import re
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import gf2  # noqa: E402
from logcov import coverage  # noqa: E402

HERE = os.path.dirname(os.path.abspath(__file__))
INF = float("inf")
POLYS = [  # name, title, normal form, highest HD tabulated
    ("ecma", "ECMA-182 (CRC-64/XZ, Go `crc64.ECMA`)", 0x42F0E1EBA9EA3693, 18),  # Koopman: HD=19 on exact
    ("jones", "Jones (CRC-64/REDIS)", 0xAD93D23594C935A9, 16),  # Koopman: HD=17 on exact
    ("nvme", "Rocksoft (CRC-64/NVME)", 0xAD93D23594C93659, 16),
    ("iso", "ISO 3309 (CRC-64/GO-ISO)", 0x1B, 5),  # Koopman's row stops at HD=5 too
]
SHORT = {"ecma": "XZ / ECMA-182", "jones": "Redis / Jones", "nvme": "NVMe", "iso": "Go ISO"}
PROVEN = {("ecma", 4): 126765, ("ecma", 6): 65534}
MAXW = max(top for _, _, _, top in POLYS) - 1  # the heaviest weight a table cell uses


def koopman():
    rows = {}
    for line in open(os.path.join(HERE, "koopman64.tsv")):
        if line.startswith("#") or not line.strip():
            continue
        k, normal, name, cls, hd, entry, status = line.rstrip("\n").split("\t")
        if k == "koopman":
            continue
        rows.setdefault(int(normal, 16), {})[int(hd)] = (entry, status)
    return rows


def witness(name, w):
    """(degree, exhaustive bound) of witnesses/<name>_w<w>.txt, or None."""
    p = os.path.join(HERE, "witnesses", f"{name}_w{w}.txt")
    if not os.path.exists(p):
        return None
    for line in open(p):
        if line.startswith("poly="):
            kv = dict(x.split("=", 1) for x in line.split())
            return int(kv["degree"]), int(kv["bound"])
    return None


def logbound(name, w):
    """Every degree below this was enumerated by the logged runs (None: no log)."""
    p = os.path.join(HERE, "logs", f"{name}_w{w}.log")
    if not os.path.exists(p):
        return None
    lo, _ = coverage(p, w)
    return lo if lo > w - 1 else None


def lengths(name, poly):
    g = gf2.full(poly)
    even = bin(g).count("1") % 2 == 0
    out = {2: (gf2.order(g), gf2.order(g), "order of x")}
    for w in range(3, MAXW + 1):
        if even and w % 2:
            out[w] = (INF, INF, "odd weight: x+1 divides g")
            continue
        wb = witness(name, w)
        lb = logbound(name, w)
        if wb is not None and (wb[1] > wb[0] or (lb or 0) >= wb[0]):
            out[w] = (wb[0], wb[0], f"[witness](witnesses/{name}_w{w}.txt), exhaustive below {max(wb[1], lb or 0):,}")
            if PROVEN.get((name, w)) == wb[0]:
                out[w] = (wb[0], wb[0], out[w][2] + "; also proved (no search)")
        elif wb is not None:  # a witness, but the search has not reached its degree
            b = lb or (w - 1)
            out[w] = (b, wb[0], f"[witness](witnesses/{name}_w{w}.txt); [search](logs/{name}_w{w}.log) none below {b:,}")
        elif (name, w) in PROVEN:
            out[w] = (PROVEN[(name, w)], INF, "proof")
        else:
            b = lb
            if b is not None:
                out[w] = (b, INF, f"[search](logs/{name}_w{w}.log), none below {b:,}")
            else:
                out[w] = (w - 1, INF, "not searched")
    return out


def fmt(x):
    return "inf" if x == INF else f"{x:,}"


def cells(L, top):
    """[(hd, cell text, kind)] for HD = 3 .. top."""
    out = []
    lo, hi = INF, INF
    for h in range(3, top + 1):
        lo = min(lo, L[h - 1][0])
        hi = min(hi, L[h - 1][1])
        if lo == hi:
            cell, kind = fmt(lo - 64), "exact"
        elif hi == INF:
            cell, kind = f">= {fmt(lo - 64)}", "lower bound"
        elif lo - 64 < 1:
            cell, kind = f"<= {fmt(hi - 64)}", "upper bound"
        else:
            cell, kind = f"{fmt(lo - 64)} .. {fmt(hi - 64)}", "interval"
        out.append((h, cell, kind))
    return out


def render_readme():
    cols = [(SHORT[name], cells(lengths(name, poly), top)) for name, title, poly, top in POLYS]
    md = ["| HD | " + " | ".join(c for c, _ in cols) + " |", "|---:|" + "---:|" * len(cols)]
    for i in range(MAXW - 1):
        md.append(f"| {i + 3} | " + " | ".join(cs[i][1] if i < len(cs) else "" for _, cs in cols) + " |")
    return "\n".join(md)


def render():
    kp = koopman()
    md = []
    for name, title, poly, top in POLYS:
        L = lengths(name, poly)
        md.append(f"### {title}: `0x{poly:016x}`\n")
        md.append("| HD | longest data word (bits) | | Koopman 2019 |")
        md.append("|---:|---:|---|---:|")
        for h, cell, kind in cells(L, top):
            k = kp.get(poly, {}).get(h)
            if k is None:
                kc = "not listed"
            else:
                entry, status = k
                kc = {"exact": entry, "exact-bold": f"**{entry}**", "bound>=": f">= {entry}",
                      "open": "?", "open>=": f"? (>= {entry})"}[status]
                if entry and entry.isdigit():
                    kc = kc.replace(entry, f"{int(entry):,}")
            md.append(f"| {h} | {cell} | {kind} | {kc} |")
        md.append("")
        md.append("| w | L_w (min. degree) | evidence |")
        md.append("|---:|---:|---|")
        for w in range(2, top):
            a, b, src = L[w]
            v = fmt(a) if a == b else (f">= {fmt(a)}" if b == INF else f"{fmt(a)} .. {fmt(b)}")
            md.append(f"| {w} | {v} | {src} |")
        md.append("")
    return "\n".join(md)


def render_runlog():
    """Every search run, from logs/*.log, in start order."""
    runs = []
    for name, _, _, _ in POLYS:
        for w in range(3, MAXW + 1):
            p = os.path.join(HERE, "logs", f"{name}_w{w}.log")
            if not os.path.exists(p):
                continue
            for block in open(p).read().split("### ")[1:]:
                head = block.splitlines()[0]
                start, cmd = head.split(" $ ", 1)
                res = [l for l in block.splitlines() if l.startswith("RESULT")]
                if not res:
                    continue
                r = res[-1]
                n = int(r.split(" N=")[1].split()[0])
                secs = float(r.split("secs=")[1].split()[0])
                rng = re.search(r"of degree in \[(\d+), (\d+)\)", r)
                if "L_w=" in r:
                    out = f"**L = {int(r.split('L_w=')[1].split()[0]):,}**"
                elif rng:
                    out = f"none in [{int(rng.group(1)):,}, {n:,})"
                else:
                    out = f"none below {n:,}"
                runs.append((start, name, w, cmd.split()[0], n, out, secs))
    runs.sort()
    md = ["| started (UTC) | generator | w | program | N | result | seconds |", "|---|---|---:|---|---:|---|---:|"]
    total = 0.0
    for start, name, w, prog, n, out, secs in runs:
        total += secs
        md.append(f"| {start[:16].replace('T', ' ')} | {name} | {w} | {prog} | {n:,} | {out} | {secs:,.0f} |")
    md.append("")
    md.append(f"{len(runs)} runs; their wall times add up to {total / 3600:.1f} hours on 4 cores. The runs of 2026-12-09 overlapped (and some were paused while another ran), so those took about 7 hours of elapsed time; the later ones ran one at a time on each machine. From 2026-12-18 06:00 UTC the searches were split over up to nine 4-core machines: the NVMe weight-14 and the Jones weight-14 and -15 searches range by range, and the ECMA-182 weight-16 search one degree per run (`run_range.py`), each machine taking every fifth degree from 124 (degree 129, which holds the minimum, finished on 2026-12-19). The last three runs (2026-12-19 and 20, one after another on one machine) settled the last cells: Jones and NVMe weight 15 below degree 167, each one run from degree 0 in which both halves of the meet-in-the-middle share one table of 988 million entries (13.8 GB, `--b2 5 --a2 5`), and NVMe weight 14 in [183, 199). The logs of all machines are merged, and a lower bound counts only degrees some logged run enumerated.")
    return "\n".join(md)


def probes(n, w):
    """hdfast's work for weight w below degree n: about C(n, b), b = w - 1 - (w-1)//2."""
    return math.comb(n, w - 1 - (w - 1) // 2)


def render_open():
    """The cells that are not exact yet, and the searches that would settle them."""
    md = ["| generator | HD | known range (bits) | what settles it |", "|---|---:|---|---|"]
    for name, title, poly, top in POLYS:
        L = lengths(name, poly)
        for h, cell, kind in cells(L, top):
            if kind == "exact":
                continue
            hi = min(L[w][1] for w in range(2, h))
            needs = []
            for w in range(3, h):
                lo_w, hi_w, _ = L[w]
                if lo_w == hi_w or lo_w >= hi:
                    continue  # exact, or already above the witness
                target = min(hi, hi_w)
                if w > 3:
                    cost = f"at most {probes(target, w):.1e} `hdfast` probes".replace("e+", "e")
                else:
                    cost = "one `hdsearch tri` run"
                needs.append(f"weight {w} from {lo_w:,} to {target:,} ({cost})")
            md.append(f"| {SHORT[name]} | {h} | {cell} | {'; '.join(needs)} |")
    if len(md) == 2:
        return "None: every cell of the four tables above is exact."
    md.append("")
    md.append("A search \"from a to b\" enumerates the weight-w multiples of degree in [a, b): "
              "finding none settles the cell at its upper end, finding one lowers the upper end to "
              "it (and usually ends the search early). Probe counts are worst cases, about "
              "C(b, ceil((w-1)/2)); `hdfast` handles about 4 * 10^7 to 1.5 * 10^9 values (inserts plus probes) a second on 4 cores.")
    return "\n".join(md)


TARGETS = [  # file, marker, renderer
    (os.path.join(HERE, "RESULTS.md"), "table.py", render),
    (os.path.join(HERE, "RESULTS.md"), "runlog", render_runlog),
    (os.path.join(HERE, "RESULTS.md"), "open", render_open),
    (os.path.join(HERE, "..", "..", "crates", "checksum", "README.md"), "table.py", render_readme),
]


def main():
    stale = []
    for path, marker, fn in TARGETS:
        BEGIN, END = f"<!-- {marker} begin -->", f"<!-- {marker} end -->"
        text = fn().strip()
        cur = open(path).read()
        head, rest = cur.split(BEGIN, 1)
        got, tail = rest.split(END, 1)
        if "--write" in sys.argv:
            open(path, "w").write(head + BEGIN + "\n\n" + text + "\n\n" + END + tail)
            print(f"wrote the table in {os.path.relpath(path, HERE)}")
        elif "--check" in sys.argv:
            if got.strip() != text:
                stale.append(os.path.relpath(path, HERE))
        else:
            print(text + "\n")
    if stale:
        print("stale tables in " + ", ".join(stale) + ": run python3 -I research/checksum-hd/table.py --write")
        sys.exit(1)
    if "--check" in sys.argv:
        print("the HD tables in RESULTS.md and crates/checksum/README.md match the witness files and logs")


if __name__ == "__main__":
    main()
