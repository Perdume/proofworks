# Compare pdftext with pdftotext and with the sentences the fixtures were made from (P26's measures).
#
#   python3 -I research/pdftext/compare.py <pdftext binary> <dump dir> [truth.json] [--min-chars 99.9 --min-words 97]
#
# Files with a non-embedded CJK font on a predefined CMap are held to the truth only (pdftotext without
# poppler-data drops those glyphs).
# <dump dir> holds <name>.dump and <name>.pt.txt (pdftotext output; dump.py --dir writes both).
# chars=pt: characters in common (multiset, white space and NFKC folded) / the longer text.
# words=pt: words in common (multiset, NFKC) / the larger word count.
# truth: sentences (and non-empty table cells) of truth.json found in the text, white space ignored.
# Exit 1 when a file is under the limits given, or a truth sentence is missing.
import os, sys, json, re, subprocess, time, unicodedata
from collections import Counter


def norm(t): return re.sub(r"\s+", "", unicodedata.normalize("NFKC", t))


def main():
    a = sys.argv[1:]
    lim = {"--min-chars": None, "--min-words": None}
    for k in list(lim):
        if k in a:
            i = a.index(k); lim[k] = float(a[i + 1]); del a[i:i + 2]
    binary, d = a[0], a[1]
    truth = json.load(open(a[2], encoding="utf-8")) if len(a) > 2 else {}
    bad = 0; tg = tt = 0
    print(f"{'file':26} {'chars=pt':>9} {'words=pt':>9} {'truth':>10}")
    tot_found = tot_all = 0
    for f in sorted(os.listdir(d)):
        if not f.endswith(".dump"): continue
        name = f[:-5]
        t0 = time.perf_counter()
        ours = subprocess.run([binary, "text", os.path.join(d, f)], capture_output=True, check=True).stdout.decode("utf-8")
        tt += time.perf_counter() - t0
        ptf = os.path.join(d, name + ".pt.txt")
        pt = open(ptf, encoding="utf-8", errors="replace").read() if os.path.exists(ptf) else ""
        x, y = norm(ours), norm(pt)
        # pdftotext without poppler-data cannot read non-embedded CJK fonts on a predefined CMap
        blind = re.search(rb"/Encoding /(?!Identity)[A-Za-z0-9.-]+-[HV][\s/>]", open(os.path.join(d, f), "rb").read())
        ca, cb = Counter(x), Counter(y)
        chars = sum((ca & cb).values()) / max(len(x), len(y), 1) * 100
        wa, wb = Counter(unicodedata.normalize("NFKC", ours).split()), Counter(unicodedata.normalize("NFKC", pt).split())
        words = sum((wa & wb).values()) / max(sum(wa.values()), sum(wb.values()), 1) * 100
        tr = truth.get(name + ".pdf", {})
        sents = tr.get("text") or [v for r in tr.get("table", []) for v in r if v]
        found = sum(norm(s) in x for s in sents)
        tot_found += found; tot_all += len(sents)
        rec = f"{found}/{len(sents)}" if sents else "-"
        flag = ""
        if sents and found < len(sents): bad += 1; flag = " MISSING"
        if y and not blind and lim["--min-chars"] is not None and chars < lim["--min-chars"]: bad += 1; flag += " CHARS"
        if y and not blind and lim["--min-words"] is not None and words < lim["--min-words"]: bad += 1; flag += " WORDS"
        print(f"{name:26} {chars:8.2f}% {words:8.2f}% {rec:>10}{flag}" + ("" if y and not blind else "   (pdftotext reads nothing: truth only)" if not y else "   (CJK CMap pdftotext cannot read: truth only)"))
    if tot_all: print(f"truth sentences: {tot_found}/{tot_all}")
    print(f"compare: {'ok' if bad == 0 else '%d problems' % bad} ({tt:.2f}s in pdftext, process start included)")
    sys.exit(1 if bad else 0)


main()
