#!/usr/bin/env python3
"""Cut Go's date conversion code out of pinned Go releases and pin its constants.

The proof in crates/fastdate (OP-10, `fastdate check-gotime`) is about a Rust
transcription of this code. This script ties the transcription to the Go source:

* it downloads src/time/time.go of each pinned release (SHA-256 checked) and
  writes every function and constant the date path uses, byte for byte and in
  the listed order, to upstream/<release>/excerpt.go, each piece headed by the
  line range it came from;
* it reads the arithmetic constants out of the excerpt with one regular
  expression each and writes them to upstream/constants.txt. Every pinned
  release must give the same constants;
* upstream/SHA256SUMS covers the excerpts and constants.txt.

    python3 extract.py                   # (re)write upstream/
    python3 extract.py --check           # re-extract in memory, compare with the committed files
    python3 extract.py --goroot DIR      # also check that DIR/src/time/time.go gives the same
                                         # excerpt as one of the pinned releases (e.g. `go env GOROOT`)

Downloads are cached in /tmp/fastdate-gotime-src; --check needs network only the
first time, and with --offline it checks the committed excerpts against
constants.txt and SHA256SUMS without downloading anything.
"""
import hashlib
import os
import re
import sys
import urllib.request

HERE = os.path.dirname(os.path.abspath(__file__))
UP = os.path.join(HERE, "upstream")
CACHE = "/tmp/fastdate-gotime-src"

# The date code first appeared in go1.24.0 (CL 586257); go1.23.x has none of it.
# go1.24.7 is the pinned oracle (scripts/oracle-pins.env), go1.27.5 the newest
# release on 2026-12-09.
RELEASES = {
    "go1.24.7": "6c158a68bc4ffa3f4777acfcef23fb7dedbadddbe2431a7df103ec18d9e558eb",
    "go1.27.5": "7d992810b162f65e02cea4d60fd0d90af59b3cafa2c8926ca08083d5c73451dc",
}
URL = "https://raw.githubusercontent.com/golang/go/{rel}/src/time/time.go"
LICENSE_URL = "https://raw.githubusercontent.com/golang/go/go1.27.5/LICENSE"
LICENSE_SHA = "911f8f5782931320f5b8d1160a76365b83aea6447ee6c04fa6d5591467db9dad"

# (kind, start regex). "const": from the line matching START to the next line that is ")".
# "func": from the line matching START to the first line that is "}" (or just that line
# for a one-line function).
ITEMS = [
    ("const", r"^\tsecondsPerMinute = 60$"),
    ("func", r"^func \(t \*Time\) sec\(\) int64 \{$"),
    ("func", r"^func \(t \*Time\) unixSec\(\) int64 \{"),
    ("func", r"^func dateToAbsDays\("),
    ("func", r"^func \(abs absSeconds\) days\(\)"),
    ("func", r"^func \(days absDays\) split\(\)"),
    ("func", r"^func \(ayday absYday\) split\(\)"),
    ("func", r"^func \(ayday absYday\) janFeb\(\)"),
    ("func", r"^func \(m absMonth\) month\("),
    ("func", r"^func \(century absCentury\) leap\("),
    ("func", r"^func \(century absCentury\) year\("),
    ("func", r"^func \(ayday absYday\) yday\("),
    ("func", r"^func \(days absDays\) date\(\)"),
    ("func", r"^func \(days absDays\) yearYday\(\)"),
    ("func", r"^func \(t Time\) absSec\(\)"),
    ("func", r"^func \(t Time\) Date\(\)"),
    ("func", r"^func \(t Time\) Year\(\)"),
    ("func", r"^func \(t Time\) Month\(\)"),
    ("func", r"^func \(t Time\) Day\(\)"),
    ("func", r"^func \(t Time\) Weekday\(\)"),
    ("func", r"^func \(days absDays\) weekday\(\)"),
    ("func", r"^func \(t Time\) ISOWeek\(\)"),
    ("func", r"^func \(t Time\) Clock\(\)"),
    ("func", r"^func \(abs absSeconds\) clock\(\)"),
    ("func", r"^func \(t Time\) YearDay\(\)"),
    ("func", r"^func \(t Time\) Unix\(\) int64"),
    ("func", r"^func unixTime\("),
    ("func", r"^func Unix\(sec int64, nsec int64\)"),
    ("func", r"^func norm\("),
    ("func", r"^func Date\(year int"),
]

# name -> (regex over the excerpt, how to turn the match into an integer)
CONSTS = [
    ("absolute_years", r"absoluteYears = (\d+)\n", int),
    ("march_thru_december", r"marchThruDecember = ([0-9 +]+)\n", lambda s: sum(int(x) for x in s.split("+"))),
    ("split_div", r"century = absCentury\(d / (\d+)\)", int),
    ("split_mod", r"cd := uint32\(d%(\d+)\) \| 3", int),
    ("cyear_mul", r"bits\.Mul32\((\d+), (?:uint32\()?cd\)?\)", int),
    ("ayday_div", r"ayday = absYday\(lo / (\d+) / 4\)", int),
    ("amonth_mul", r"d := (\d+)\*uint32\(ayday\) \+ \d+\n", int),
    ("amonth_add", r"d := \d+\*uint32\(ayday\) \+ (\d+)\n", int),
    ("amonth_shift", r"return absMonth\(d >> (\d+)\)", int),
    ("mday_div", r"1 \+ int\(\(d&0xFFFF\)/(\d+)\)", int),
    ("ayday_from_amonth_mul", r"\n\tayday := \((\d+)\*amonth - \d+\) >> \d+\n", int),
    ("ayday_from_amonth_sub", r"\n\tayday := \(\d+\*amonth - (\d+)\) >> \d+\n", int),
    ("ayday_from_amonth_shift", r"\n\tayday := \(\d+\*amonth - \d+\) >> (\d+)\n", int),
    ("cday_mul", r"cday := (\d+) \* cyear / 4", int),
    ("centurydays_mul", r"centurydays := (\d+) \* century / 4", int),
    ("yday_offset", r"int\(ayday\) \+ \(([0-9 +]+)\)", lambda s: sum(int(x) for x in s.split("+"))),
    ("weekday_mod", r"uint64\(Wednesday\)\) % (\d+)\)", int),
    ("unix_to_internal_years", r"unixToInternal int64 = \((\d+)\*365", int),
]


def fetch(url, sha, name):
    os.makedirs(CACHE, exist_ok=True)
    path = os.path.join(CACHE, name)
    if not os.path.exists(path):
        with urllib.request.urlopen(url, timeout=60) as r:
            data = r.read()
        with open(path + ".tmp", "wb") as f:
            f.write(data)
        os.replace(path + ".tmp", path)
    data = open(path, "rb").read()
    got = hashlib.sha256(data).hexdigest()
    if got != sha:
        sys.exit(f"extract: {name}: sha256 {got}, pinned {sha}")
    return data.decode()


def excerpt(text, rel):
    lines = text.split("\n")
    out = [f"// Cut from {rel} src/time/time.go by research/fastdate/gotime/extract.py.",
           "// Copyright 2009 The Go Authors. BSD-3-Clause, see ../LICENSE.", ""]
    for kind, start in ITEMS:
        rx = re.compile(start)
        idx = [i for i, l in enumerate(lines) if rx.search(l)]
        if len(idx) != 1:
            sys.exit(f"extract: {rel}: {start!r} matches {len(idx)} lines")
        i = idx[0]
        end_line = ")" if kind == "const" else "}"
        j = i
        while lines[j] != end_line and not (kind == "func" and j == i and lines[j].endswith("}")):
            j += 1
        if kind == "const":
            j -= 1  # the block's own lines, without the closing paren
        out.append(f"// time.go lines {i + 1}-{j + 1}")
        out.extend(lines[i:j + 1])
        out.append("")
    return "\n".join(out)


def constants(ex, rel):
    vals = []
    for name, rx, conv in CONSTS:
        m = re.findall(rx, ex)
        if len(m) != 1:
            sys.exit(f"extract: {rel}: constant {name}: {len(m)} matches for {rx!r}")
        vals.append((name, conv(m[0])))
    return vals


def render_consts(vals):
    return "".join(f"{k} = {v}\n" for k, v in vals)


def sums(files):
    return "".join(f"{hashlib.sha256(files[k].encode()).hexdigest()}  {k}\n" for k in sorted(files))


def build(offline=False):
    files = {}
    consts = None
    if offline:
        for rel in RELEASES:
            files[f"{rel}/excerpt.go"] = open(os.path.join(UP, rel, "excerpt.go")).read()
        files["LICENSE"] = open(os.path.join(UP, "LICENSE")).read()
    else:
        for rel, sha in RELEASES.items():
            files[f"{rel}/excerpt.go"] = excerpt(fetch(URL.format(rel=rel), sha, f"{rel}-time.go"), rel)
        files["LICENSE"] = fetch(LICENSE_URL, LICENSE_SHA, "LICENSE")
    for rel in RELEASES:
        c = constants(files[f"{rel}/excerpt.go"], rel)
        if consts is not None and c != consts:
            sys.exit(f"extract: {rel} has different constants: {c} vs {consts}")
        consts = c
    files["constants.txt"] = render_consts(consts)
    return files


def main():
    args = sys.argv[1:]
    check = "--check" in args
    offline = "--offline" in args
    goroot = args[args.index("--goroot") + 1] if "--goroot" in args else None
    files = build(offline)
    files_sums = sums(files)
    if check:
        bad = 0
        for k, v in sorted(files.items()):
            p = os.path.join(UP, k)
            if not os.path.exists(p) or open(p).read() != v:
                print(f"extract: {k} differs from a fresh extraction")
                bad += 1
        if open(os.path.join(UP, "SHA256SUMS")).read() != files_sums:
            print("extract: SHA256SUMS differs")
            bad += 1
        if bad:
            sys.exit(1)
        how = "committed excerpts" if offline else "fresh extraction from the pinned releases"
        print(f"extract: {how} match upstream/ ({len(files)} files, {len(CONSTS)} constants)")
    else:
        for k, v in files.items():
            p = os.path.join(UP, k)
            os.makedirs(os.path.dirname(p), exist_ok=True)
            with open(p, "w") as f:
                f.write(v)
        with open(os.path.join(UP, "SHA256SUMS"), "w") as f:
            f.write(files_sums)
        print(f"extract: wrote {len(files)} files and SHA256SUMS to {UP}")
    if goroot:
        text = open(os.path.join(goroot, "src", "time", "time.go")).read()
        ex = excerpt(text, "local")
        body = lambda e: e.split("\n", 3)[3]  # without the header naming the release
        same = [rel for rel in RELEASES if body(files[f"{rel}/excerpt.go"]) == body(ex)]
        c = constants(ex, "local")
        if render_consts(c) != files["constants.txt"]:
            sys.exit(f"extract: {goroot} has different date constants")
        print(f"extract: {goroot}/src/time/time.go: date constants match; excerpt identical to {same or 'no pinned release (constants still match)'}")


if __name__ == "__main__":
    main()
