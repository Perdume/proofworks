"""Run the pinned parsers over the whole toml-test corpus and summarise.

usage: python3 survey.py [--check]   (from anywhere; needs oracles/install.sh)

Writes research/tomlguard/survey/results/{summary.txt,cases.tsv}. With
--check, compares with the checked-in files instead and fails on change.

For each parser and each toml-test list (1.0.0, 1.1.0): valid files it
accepts with the expected value, invalid files it rejects. Then the pairwise
agreement on accept/reject over every file, and the valid-file divergences
that tomlguard's lint does or does not flag.
"""
import json
import os
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(HERE, "..", "oracles"))
import run  # noqa: E402

SUITE = os.path.join(run.ROOT, "crates", "tomlguard", "suite", "toml-test")
OUT = os.path.join(HERE, "results")


def load_lists():
    lists = {}
    for v in ("1.0.0", "1.1.0"):
        lists[v] = [l.strip() for l in open(os.path.join(SUITE, "files-toml-" + v)) if l.strip().endswith(".toml")]
    return lists


def main():
    check = "--check" in sys.argv
    lists = load_lists()
    names = sorted(set(lists["1.0.0"]) | set(lists["1.1.0"]))
    docs = []
    skipped = []
    for n in names:
        b = open(os.path.join(SUITE, n), "rb").read()
        try:
            docs.append((n, b.decode("utf-8")))
        except UnicodeDecodeError:
            skipped.append(n)  # invalid UTF-8: every parser here takes text
    res = run.run_all(docs)
    # Expected values come from tomlguard's own run, which tests/suite.rs
    # checks against the .json files; the matching version is used per list.
    ref = {"1.0.0": res["tomlguard-1.0"], "1.1.0": res["tomlguard"]}
    pids = ["tomlguard"] + list(run.PARSERS)
    lines = []
    lines.append("toml-test corpus @ 96fd088 (%d files with UTF-8 text; %d invalid-UTF-8 files skipped)" % (len(docs), len(skipped)))
    lines.append("parsers run with default options; 'value' = accepted with a different value")
    lines.append("")
    lines.append("%-34s %-8s | %-27s | %-27s" % ("parser", "targets", "TOML 1.0.0 list", "TOML 1.1.0 list"))
    lines.append("%-34s %-8s | %-27s | %-27s" % ("", "", "valid ok  invalid rejected", "valid ok  invalid rejected"))
    cases = []
    for pid in pids:
        r = res["tomlguard" if pid == "tomlguard" else pid]
        cells = []
        for v in ("1.0.0", "1.1.0"):
            rr = res["tomlguard-1.0"] if (pid == "tomlguard" and v == "1.0.0") else r
            vo = vt = io = it = 0
            for n in lists[v]:
                if n in skipped:
                    continue
                x = rr[n]
                if n.startswith("valid/"):
                    vt += 1
                    good = x["ok"] and run.same(ref[v][n]["v"], x["v"])
                    vo += good
                    if not good:
                        cases.append((pid, v, n, "rejects" if not x["ok"] else "value"))
                else:
                    it += 1
                    io += not x["ok"]
                    if x["ok"]:
                        cases.append((pid, v, n, "accepts"))
            cells.append("%3d/%-3d   %3d/%-3d         " % (vo, vt, io, it))
        label = "tomlguard (pinned per list)" if pid == "tomlguard" else run.PARSERS[pid][0]
        target = "both" if pid == "tomlguard" else run.PARSERS[pid][2]
        lines.append("%-34s %-8s | %s| %s" % (label, target, cells[0], cells[1]))
    # Pairwise accept/reject agreement over all files (1.1 view for tomlguard).
    lines.append("")
    lines.append("files on which two parsers disagree about accept/reject (of %d):" % len(docs))
    ids = ["tomlguard"] + list(run.PARSERS)
    lines.append("%-11s " % "" + " ".join("%6s" % p[:6] for p in ids))
    for a in ids:
        row = []
        for b in ids:
            d = sum(res[a][n]["ok"] != res[b][n]["ok"] for n, _ in docs)
            row.append("%6d" % d)
        lines.append("%-11s " % a[:11] + " ".join(row))
    os.makedirs(OUT, exist_ok=True)
    summary = "\n".join(lines) + "\n"
    tsv = "".join("%s\t%s\t%s\t%s\n" % c for c in sorted(cases))
    if check:
        old_s = open(os.path.join(OUT, "summary.txt")).read()
        old_c = open(os.path.join(OUT, "cases.tsv")).read()
        if old_s != summary or old_c != tsv:
            sys.stdout.write(summary)
            raise SystemExit("survey: results differ from the checked-in research/tomlguard/survey/results/")
        print("survey: %d files x %d parsers unchanged" % (len(docs), len(ids)))
        return
    open(os.path.join(OUT, "summary.txt"), "w").write(summary)
    open(os.path.join(OUT, "cases.tsv"), "w").write(tsv)
    sys.stdout.write(summary)


main()
