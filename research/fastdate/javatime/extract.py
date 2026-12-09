#!/usr/bin/env python3
"""Cut java.time's epoch-day code out of pinned OpenJDK releases and pin its constants.

Like ../gotime/extract.py, for the Java part of OP-10 (`fastdate check-javatime`,
crates/fastdate/proofs/javatime.cert): downloads LocalDate.java, ChronoField.java,
IsoChronology.java and Year.java of each pinned release (SHA-256 checked), writes the
license headers and the members the conversions use, byte for byte, to
upstream/<release>/excerpt.java, reads the arithmetic constants with one regular
expression each into upstream/constants.txt (every release must agree), and records
which leap-year rule each release uses.

    python3 extract.py                 # (re)write upstream/
    python3 extract.py --check         # fresh extraction must equal upstream/
    python3 extract.py --check --offline   # committed excerpts vs constants.txt and SHA256SUMS
"""
import hashlib
import os
import re
import sys
import urllib.request

HERE = os.path.dirname(os.path.abspath(__file__))
UP = os.path.join(HERE, "upstream")
CACHE = "/tmp/fastdate-javatime-src"
BASE = "https://raw.githubusercontent.com/openjdk/{repo}/{tag}/src/java.base/share/classes/java/time/{path}"

# release -> (repository, tag, {file: sha256}). jdk-21.0.13 is the JDK installed in the
# container (the harness runs it); 25.0.5 is the newest 25 LTS update and 27.0.1 the
# newest feature release on 2026-12-09.
RELEASES = {
    "jdk-21.0.13": ("jdk21u", "jdk-21.0.13-ga", {
        "LocalDate.java": "af2ff647d3a2e8523a3e2474509a0b7ff7d9a2f0a799e7fd72a40c31fab76296",
        "temporal/ChronoField.java": "f7ef4a7a500ca9a189372ba34b93963a83cec104aac5f2f304ec82f1c8faa338",
        "chrono/IsoChronology.java": "6a0bf8c0a5f9e0dc12c74a2807410e901d7f0dea45bbfae1f46c93264ae857b8",
        "Year.java": "ab6821edd35832bf682ad8d8b1ccee672261290557cba266f00d292268580453",
    }),
    "jdk-25.0.5": ("jdk25u", "jdk-25.0.5-ga", {
        "LocalDate.java": "463d5a7ffdff064e507aed7b2fa9db92308b09a92ac86a0b60303a91323e0a7a",
        "temporal/ChronoField.java": "2d0896234032dac10b9304b51734688b1a6febdc4f328d35bb5697b07fa20c68",
        "chrono/IsoChronology.java": "126013a75288e3bf45033b9653351356726b98c07ad44448bab06813f923a9ef",
        "Year.java": "01e6e1c45f3e5e82623ee3a39fc5f2fa6ab58483bfb3c4ec6448eacdc1ab360a",
    }),
    "jdk-27.0.1": ("jdk27u", "jdk-27.0.1-ga", {
        "LocalDate.java": "2afbc7980b5db54a12bba11e6d63849c938b8ba95455ccb1c0fda3a89351d9f4",
        "temporal/ChronoField.java": "80e9c9ded3e3df2753af6ae6e09577e8d21bc29ac7095c955a398b15af0fb75e",
        "chrono/IsoChronology.java": "126013a75288e3bf45033b9653351356726b98c07ad44448bab06813f923a9ef",
        "Year.java": "01e6e1c45f3e5e82623ee3a39fc5f2fa6ab58483bfb3c4ec6448eacdc1ab360a",
    }),
}
LICENSE_URL = "https://raw.githubusercontent.com/openjdk/jdk27u/jdk-27.0.1-ga/LICENSE"
LICENSE_SHA = "4b9abebc4338048a7c2dc184e9f800deb349366bdf28eb23c2677a77b4c87726"

# file -> list of (kind, regex): "line" = that line, "method" = to the first "    }" after it
ITEMS = {
    "LocalDate.java": [
        ("line", r"^    public static final LocalDate MIN = "),
        ("line", r"^    public static final LocalDate MAX = "),
        ("line", r"^    private static final int DAYS_PER_CYCLE = "),
        ("line", r"^    static final long DAYS_0000_TO_1970 = "),
        ("method", r"^    public static LocalDate of\(int year, int month, int dayOfMonth\) \{"),
        ("method", r"^    private static LocalDate create\(int year, int month, int dayOfMonth\) \{"),
        ("method", r"^    public static LocalDate ofEpochDay\(long epochDay\) \{"),
        ("method", r"^    public boolean isLeapYear\(\) \{"),
        ("method", r"^    public long toEpochDay\(\) \{"),
    ],
    "temporal/ChronoField.java": [
        ("line", r'^    DAY_OF_MONTH\("DayOfMonth"'),
        ("line", r'^    EPOCH_DAY\("EpochDay"'),
        ("line", r'^    MONTH_OF_YEAR\("MonthOfYear"'),
        ("line", r'^    YEAR\("Year"'),
    ],
    "chrono/IsoChronology.java": [
        ("method", r"^    public boolean isLeapYear\(long prolepticYear\) \{"),
    ],
    "Year.java": [
        ("line", r"^    public static final int MIN_VALUE = "),
        ("line", r"^    public static final int MAX_VALUE = "),
        ("method", r"^    public static boolean isLeap\(long year\) \{"),
    ],
}

CONSTS = [
    ("days_per_cycle", r"DAYS_PER_CYCLE = (\d+);", lambda m: int(m[0])),
    ("days_0000_to_1970", r"DAYS_0000_TO_1970 = \(DAYS_PER_CYCLE \* (\d+)L\) - \((\d+)L \* 365L \+ (\d+)L\);",
     None),  # needs days_per_cycle, computed below
    ("march_shift", r"\n        zeroDay -= (\d+);", lambda m: int(m[0])),
    ("year_est_mul", r"long yearEst = \((\d+) \* zeroDay \+ \d+\) / DAYS_PER_CYCLE;", lambda m: int(m[0])),
    ("year_est_add", r"long yearEst = \(\d+ \* zeroDay \+ (\d+)\) / DAYS_PER_CYCLE;", lambda m: int(m[0])),
    ("month_mul", r"int marchMonth0 = \(marchDoy0 \* (\d+) \+ \d+\) / \d+;", lambda m: int(m[0])),
    ("month_add", r"int marchMonth0 = \(marchDoy0 \* \d+ \+ (\d+)\) / \d+;", lambda m: int(m[0])),
    ("month_div", r"int marchMonth0 = \(marchDoy0 \* \d+ \+ \d+\) / (\d+);", lambda m: int(m[0])),
    ("dom_mul", r"int dom = marchDoy0 - \(marchMonth0 \* (\d+) \+ \d+\) / \d+ \+ 1;", lambda m: int(m[0])),
    ("dom_add", r"int dom = marchDoy0 - \(marchMonth0 \* \d+ \+ (\d+)\) / \d+ \+ 1;", lambda m: int(m[0])),
    ("dom_div", r"int dom = marchDoy0 - \(marchMonth0 \* \d+ \+ \d+\) / (\d+) \+ 1;", lambda m: int(m[0])),
    ("jan_doy", r"if \(marchDoy0 >= (\d+)\)", lambda m: int(m[0])),
    ("to_month_mul", r"total \+= \(\((\d+) \* m - \d+\) / \d+\);", lambda m: int(m[0])),
    ("to_month_sub", r"total \+= \(\(\d+ \* m - (\d+)\) / \d+\);", lambda m: int(m[0])),
    ("to_month_div", r"total \+= \(\(\d+ \* m - \d+\) / (\d+)\);", lambda m: int(m[0])),
    ("epoch_day_min", r'EPOCH_DAY\("EpochDay", DAYS, FOREVER, ValueRange\.of\((-?\d+)L, -?\d+L\)\)', lambda m: int(m[0])),
    ("epoch_day_max", r'EPOCH_DAY\("EpochDay", DAYS, FOREVER, ValueRange\.of\(-?\d+L, (-?\d+)L\)\)', lambda m: int(m[0])),
    ("year_min", r"public static final int MIN_VALUE = (-?[\d_]+);", lambda m: int(m[0].replace("_", ""))),
    ("year_max", r"public static final int MAX_VALUE = ([\d_]+);", lambda m: int(m[0].replace("_", ""))),
]
LEAP_RULES = {
    "textbook": "return ((prolepticYear & 3) == 0) && ((prolepticYear % 100) != 0 || (prolepticYear % 400) == 0);",
    "mask16": "return (year & 15) == 0 ? (year & 3) == 0 : (year & 3) == 0 && year % 100 != 0;",
}


def fetch(rel, repo, tag, path, sha):
    os.makedirs(CACHE, exist_ok=True)
    local = os.path.join(CACHE, f"{rel}-{path.replace('/', '_')}")
    if not os.path.exists(local):
        with urllib.request.urlopen(BASE.format(repo=repo, tag=tag, path=path), timeout=60) as r:
            data = r.read()
        with open(local + ".tmp", "wb") as f:
            f.write(data)
        os.replace(local + ".tmp", local)
    data = open(local, "rb").read()
    got = hashlib.sha256(data).hexdigest()
    if got != sha:
        sys.exit(f"extract: {rel} {path}: sha256 {got}, pinned {sha}")
    return data.decode()


def cut(text, path, rel):
    lines = text.split("\n")
    pkg = next(i for i, l in enumerate(lines) if l.startswith("package "))
    out = [f"// ===== {path} ({rel}): license header, lines 1-{pkg}", *lines[:pkg]]
    for kind, rx in ITEMS[path]:
        r = re.compile(rx)
        idx = [i for i, l in enumerate(lines) if r.search(l)]
        if len(idx) != 1:
            sys.exit(f"extract: {rel} {path}: {rx!r} matches {len(idx)} lines")
        i = j = idx[0]
        if kind == "method":
            while lines[j] != "    }":
                j += 1
        out.append(f"// ----- {path} lines {i + 1}-{j + 1}")
        out.extend(lines[i:j + 1])
    return "\n".join(out) + "\n"


def constants(ex, rel):
    vals = []
    for name, rx, conv in CONSTS:
        m = re.findall(rx, ex)
        if len(m) != 1:
            sys.exit(f"extract: {rel}: constant {name}: {len(m)} matches")
        if name == "days_0000_to_1970":
            cycles, years, leaps = (int(x) for x in m[0])
            vals.append((name, vals[0][1] * cycles - (years * 365 + leaps)))
        else:
            vals.append((name, conv(m)))
    return vals


def leap_rule(ex, rel):
    rules = [k for k, v in LEAP_RULES.items() if v in ex]
    # IsoChronology either has the textbook body or delegates to Year.isLeap
    if "return Year.isLeap(prolepticYear);" in ex:
        rules = [k for k in rules if k == "mask16"]
    else:
        rules = [k for k in rules if k == "textbook"]
    if len(rules) != 1:
        sys.exit(f"extract: {rel}: cannot tell the leap-year rule ({rules})")
    return rules[0]


def build(offline):
    files = {}
    if offline:
        for rel in RELEASES:
            files[f"{rel}/excerpt.java"] = open(os.path.join(UP, rel, "excerpt.java")).read()
        files["LICENSE"] = open(os.path.join(UP, "LICENSE")).read()
    else:
        for rel, (repo, tag, shas) in RELEASES.items():
            files[f"{rel}/excerpt.java"] = "".join(cut(fetch(rel, repo, tag, p, s), p, rel) for p, s in shas.items())
        files["LICENSE"] = _license()
    consts = None
    rules = []
    for rel in RELEASES:
        ex = files[f"{rel}/excerpt.java"]
        c = constants(ex, rel)
        if consts is not None and c != consts:
            sys.exit(f"extract: {rel} has different constants")
        consts = c
        rules.append((f"leap_rule_{rel}", leap_rule(ex, rel)))
    files["constants.txt"] = "".join(f"{k} = {v}\n" for k, v in consts + rules)
    return files


def _license():
    os.makedirs(CACHE, exist_ok=True)
    local = os.path.join(CACHE, "LICENSE")
    if not os.path.exists(local):
        with urllib.request.urlopen(LICENSE_URL, timeout=60) as r:
            open(local, "wb").write(r.read())
    data = open(local, "rb").read()
    if hashlib.sha256(data).hexdigest() != LICENSE_SHA:
        sys.exit("extract: LICENSE sha256 differs")
    return data.decode()


def sums(files):
    return "".join(f"{hashlib.sha256(files[k].encode()).hexdigest()}  {k}\n" for k in sorted(files))


def main():
    check = "--check" in sys.argv
    files = build("--offline" in sys.argv)
    if check:
        bad = [k for k, v in files.items() if not os.path.exists(os.path.join(UP, k)) or open(os.path.join(UP, k)).read() != v]
        if open(os.path.join(UP, "SHA256SUMS")).read() != sums(files):
            bad.append("SHA256SUMS")
        if bad:
            sys.exit(f"extract: differs from a fresh extraction: {bad}")
        print(f"extract: {'committed excerpts' if '--offline' in sys.argv else 'fresh extraction'} match upstream/ "
              f"({len(files)} files, {len(CONSTS)} constants, leap rules per release)")
        return
    for k, v in files.items():
        p = os.path.join(UP, k)
        os.makedirs(os.path.dirname(p), exist_ok=True)
        open(p, "w").write(v)
    open(os.path.join(UP, "SHA256SUMS"), "w").write(sums(files))
    print(f"extract: wrote {len(files)} files and SHA256SUMS to {UP}")


if __name__ == "__main__":
    main()
