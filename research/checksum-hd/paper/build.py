"""Build the OP-20 paper: paper.md + the tables of table.py -> paper.html -> paper.pdf.

    python3 -I research/checksum-hd/paper/build.py [--date YYYY-MM-DD] [--no-pdf]

paper.md holds the text; {{...}} markers are filled from the same functions that
write RESULTS.md (table.py), so the numbers in the paper are the numbers in the
witness files and logs. Needs pandoc (HTML with MathML); the PDF is printed by
headless Chromium through Node's playwright.
"""
import datetime
import math
import os
import re
import subprocess
import sys

PAPER = os.path.dirname(os.path.abspath(__file__))
HD = os.path.dirname(PAPER)
sys.path.insert(0, HD)
import table  # noqa: E402
from table import INF, POLYS  # noqa: E402

SHORT = {"ecma": "ECMA-182", "jones": "Jones", "nvme": "NVMe", "iso": "ISO"}


def unlink(md):
    """Markdown links to repository files make no sense in a PDF: keep the text."""
    return re.sub(r"\[([^\]]+)\]\([^)]+\)", r"\1", md)


BIG = {f"{2**64 - 65:,}": "$2^{64} - 65$", f"{2**64 - 1:,}": "$2^{64} - 1$"}


def big(s):
    """2^64 - 65 and 2^64 - 1 as formulas: 26-digit numbers do not fit beside each other."""
    for k, v in BIG.items():
        s = s.replace(k, v)
    return s


def searched(src):
    """The evidence column, compact: how far the exhaustive search went."""
    m = re.search(r"below ([\d,]+)", src)
    if m:
        return m.group(1)
    if src.startswith("order of x"):
        return "order of $x$"
    if src.startswith("odd weight"):
        return "$x + 1 \\mid g$"
    return "—"


def tables():
    out = []
    kp = table.koopman()
    for name, title, poly, top in POLYS:
        L = table.lengths(name, poly)
        out.append(f"### {SHORT[name]}: `0x{poly:016x}`\n")
        out.append("::: {.pair}")
        out.append("::: {.col}")
        out.append("| HD | longest data word (bits) | | Koopman 2019 |")
        out.append("|---:|---:|---|---:|")
        for h, cell, kind in table.cells(L, top):
            k = kp.get(poly, {}).get(h)
            if k is None:
                kc = "not listed"
            else:
                entry, status = k
                kc = {"exact": entry, "exact-bold": entry, "bound>=": f"≥ {entry}",
                      "open": "?", "open>=": f"? (≥ {entry})"}[status]
                if entry and entry.isdigit():
                    kc = kc.replace(entry, f"{int(entry):,}")
            cell = cell.replace(">=", "≥").replace("<=", "≤")
            out.append(f"| {h} | {big(cell)} | {kind} | {big(kc)} |")
        out.append("")
        out.append(f": {SHORT[name]}, the entries. *exact*: a witness and an exhaustive search below it meet.\n")
        out.append(":::")
        out.append("::: {.col}")
        out.append("| w | $L_w$ | none below |")
        out.append("|---:|---:|---:|")
        for w in range(2, top):
            a, b, src = L[w]
            v = table.fmt(a) if a == b else (f"≥ {table.fmt(a)}" if b == INF else f"{table.fmt(a)} .. {table.fmt(b)}")
            out.append(f"| {w} | {big(v.replace('inf', '∞'))} | {searched(src)} |")
        out.append("")
        out.append(f": {SHORT[name]}, the minimal multiples behind them. *none below*: the exhaustive search.\n")
        out.append(":::")
        out.append(":::")
        out.append("")
    return "\n".join(out)


def probes(n, w):
    """hdfast's work for weight w below degree n: about C(n, b), b = w - 1 - (w-1)//2."""
    b = w - 1 - (w - 1) // 2
    return math.comb(n, b)


def open_cells():
    rows = ["| generator | HD | known range | what settles it |", "|---|---:|---|---|"]
    for name, title, poly, top in POLYS:
        L = table.lengths(name, poly)
        for h, cell, kind in table.cells(L, top):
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
                    m, e = f"{probes(target, w):.1e}".split("e+")
                    cost = f"at most ${m} \\cdot 10^{{{int(e)}}}$ probes"
                else:
                    cost = f"{target:,} evaluations"
                needs.append(f"w = {w} from {lo_w:,} to {target:,} ({cost})")
            rows.append(f"| {SHORT[name]} | {h} | {cell.replace('>=', '≥').replace('<=', '≤')} | {'; '.join(needs)} |")
    return "\n".join(rows) + "\n\n: Cells not yet exact. A search \"from a to b\" enumerates weight-$w$ multiples of degree in $[a, b)$; finding none settles the cell at its upper end, finding one moves the upper end down to it. Costs are worst cases (no multiple found before the upper end): `hdfast` probes, about $\\binom{b}{\\lceil (w-1)/2\\rceil}$, or `hdsearch tri` evaluations. A multiple found earlier ends the search sooner.\n"


def median_random(w, bits):
    """Median of L_w for a random generator: lambda(N) = C(N-1, w-1) / 2^bits = ln 2."""
    target = math.log(2) * 2 ** bits
    lo, hi = w - 1, 1 << 40
    while lo < hi:
        mid = (lo + hi) // 2
        if math.comb(mid - 1, w - 1) >= target:
            hi = mid
        else:
            lo = mid + 1
    return lo


def random_table():
    names = [(name, poly) for name, _, poly, _ in POLYS]
    head = "| w | random, median | " + " | ".join(SHORT[n] for n, _ in names) + " |"
    rows = [head, "|---:|---:|" + "---:|" * len(names)]
    Ls = {n: table.lengths(n, p) for n, p in names}
    for w in range(3, 16):
        cells = []
        for n, p in names:
            L = Ls[n]
            if w not in L or (n == "iso" and w > 4):
                cells.append("")
                continue
            a, b, _ = L[w]
            if a == INF:
                cells.append("none (odd)")
            elif a == b:
                cells.append(f"{a:,}")
            elif b == INF:
                cells.append(f"≥ {a:,}" if a > w - 1 else "")
            else:
                cells.append(f"{a:,} .. {b:,}")
        rows.append(f"| {w} | {median_random(w, 64):,} | " + " | ".join(cells) + " |")
    note = ("\n: Observed $L_w$ against a random generator. If the $\\binom{N-1}{w-1}$ candidate "
            "multiples of degree below $N$ were each divisible by $g$ with probability $2^{-64}$, "
            "$L_w$ would exceed $N$ with probability $\\exp(-\\binom{N-1}{w-1}/2^{64})$; the second column is "
            f"the median. For ECMA-182 an even-weight candidate is divisible with probability $2^{{-63}}$ "
            f"(it is always divisible by $x+1$), which moves the median down by about $2^{{1/(w-1)}}$ "
            f"(for $w = 16$: {median_random(16, 63):,}).\n")
    return "\n".join(rows) + note


def counts():
    kp = table.koopman()
    settled = 0
    nvme_exact = 0
    for name, title, poly, top in POLYS:
        L = table.lengths(name, poly)
        for h, cell, kind in table.cells(L, top):
            k = kp.get(poly, {}).get(h)
            if kind == "exact" and k is not None and k[1] in ("open", "open>=", "bound>="):
                settled += 1
            if name == "nvme" and kind == "exact":
                nvme_exact += 1
    return settled, nvme_exact


def runs():
    md = table.render_runlog().splitlines()
    n = sum(1 for line in md if line.startswith("| 20"))
    secs = sum(float(line.rstrip(" |").split("|")[-1].replace(",", "")) for line in md if line.startswith("| 20"))
    return n, secs / 3600


def main():
    date = datetime.date.today().isoformat()
    if "--date" in sys.argv:
        date = sys.argv[sys.argv.index("--date") + 1]
    src = open(os.path.join(PAPER, "paper.md")).read()
    settled, nvme_exact = counts()
    n, hours = runs()
    fills = {
        "date": date,
        "tables": tables(),
        "open": open_cells(),
        "random": random_table(),
        "nsettled": str(settled),
        "nvme_exact": str(nvme_exact),
        "nruns": str(n),
        "hours": f"{hours:.0f}",
    }
    for k, v in fills.items():
        src = src.replace("{{" + k + "}}", v)
    left = re.findall(r"\{\{[^}]+\}\}", src)
    if left:
        sys.exit(f"unfilled markers: {left}")
    md = os.path.join(PAPER, "paper.filled.md")
    open(md, "w").write(src)
    html = os.path.join(PAPER, "paper.html")
    subprocess.run(["pandoc", md, "-s", "--mathml", "--css", "style.css", "--embed-resources",
                    "--metadata", "lang=en", "-o", html], check=True, cwd=PAPER)
    os.remove(md)
    print(f"wrote {os.path.relpath(html)}")
    if "--no-pdf" in sys.argv:
        return
    pdf = os.path.join(PAPER, "paper.pdf")
    js = f"""
const {{ chromium }} = require('playwright');
(async () => {{
  const b = await chromium.launch();
  const pg = await b.newPage();
  await pg.goto('file://{html}');
  await pg.pdf({{ path: '{pdf}', format: 'A4', printBackground: true,
    margin: {{ top: '18mm', bottom: '18mm', left: '17mm', right: '17mm' }},
    displayHeaderFooter: true, headerTemplate: '<span></span>',
    footerTemplate: '<div style="font-size:8px;width:100%;text-align:center;color:#666"><span class="pageNumber"></span> / <span class="totalPages"></span></div>' }});
  await b.close();
}})();
"""
    subprocess.run(["node", "-e", js], check=True)
    print(f"wrote {os.path.relpath(pdf)}")


if __name__ == "__main__":
    main()
