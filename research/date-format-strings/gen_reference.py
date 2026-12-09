#!/usr/bin/env python3
"""Write the recorded tables of skills/date-format-strings/reference/other-dialects.md
from cases.tsv and recorded.tsv (the region between the `recorded:begin` and
`recorded:end` comments; the rest of the file is hand-written).

    python3 research/date-format-strings/gen_reference.py           # rewrite
    python3 research/date-format-strings/gen_reference.py --check   # exit 1 if stale

Standard library only.
"""
import os
import re
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
TARGET = os.path.join(ROOT, "skills", "date-format-strings", "reference", "other-dialects.md")
BEGIN, END = "<!-- recorded:begin -->", "<!-- recorded:end -->"

TITLES = {
    "moment": "moment {moment} `format()`",
    "dayjs": "Day.js {dayjs} `format()`, no plugins",
    "dayjs+plugins": "Day.js {dayjs} with the advancedFormat, isoWeek, weekOfYear and weekYear plugins",
    "luxon": "Luxon {luxon} `toFormat()`, locale en-US",
    "go": "Go {go} `time.Format` layouts",
    "php": "PHP {php} `date()` / `DateTimeInterface::format()`",
    "pg": "PostgreSQL {pg} `to_char(timestamptz, text)`",
}


def read_rows(name):
    with open(os.path.join(HERE, name), encoding="utf-8") as f:
        return [l.rstrip("\n").split("\t") for l in f if l.strip() and not l.startswith("#")]


def versions():
    with open(os.path.join(HERE, "recorded.tsv"), encoding="utf-8") as f:
        head = [l for l in f if l.startswith("# node ")][0]
    v = {}
    for key, pat in [("node", r"node v([\d.]+)"), ("moment", r"moment ([\d.]+)"),
                     ("dayjs", r"dayjs ([\d.]+)"), ("luxon", r"luxon ([\d.]+)"),
                     ("go", r"go(\d+\.\d+\.\d+)"), ("php", r"PHP ([\d.]+)"),
                     ("pg", r"PostgreSQL\) ([\d.]+)")]:
        v[key] = re.search(pat, head).group(1)
    return v


def cell(s):
    s = s.replace("|", "\\|")
    return "`" + s + "`" if s.strip() else "(empty)"


def render():
    v = versions()
    instants = [r[0] for r in read_rows("instants.txt")]
    shown = instants[:3]
    seoul = instants[1]
    out = {}
    for d, z, t, p, o in read_rows("recorded.tsv"):
        out[(d, z, t, p)] = o
    lines = [BEGIN, ""]
    current = None
    for row in read_rows("cases.tsv"):
        d, p, note = row[0], row[1], row[2] if len(row) > 2 else ""
        if d != current:
            if current is not None:
                lines.append("")
            current = d
            lines.append("### " + TITLES[d].format(**v))
            lines.append("")
            lines.append("| pattern | 2025-12-28 12:00Z | 2025-12-29 13:05:09.123Z | 2027-01-01 00:00Z "
                         "| 2025-12-29 13:05:09.123Z in Asia/Seoul | what it shows |")
            lines.append("|---|---|---|---|---|---|")
        cells = [cell(out[(d, "UTC", t, p)]) for t in shown] + [cell(out[(d, "Asia/Seoul", seoul, p)])]
        lines.append("| " + " | ".join([cell(p)] + cells + [note]) + " |")
    lines += ["", END]
    return "\n".join(lines)


def main():
    check = sys.argv[1:] == ["--check"]
    with open(TARGET, encoding="utf-8") as f:
        text = f.read()
    a, b = text.index(BEGIN), text.index(END) + len(END)
    new = text[:a] + render() + text[b:]
    if check:
        if new != text:
            print(f"{os.path.relpath(TARGET, ROOT)}: recorded tables are stale; run {os.path.relpath(__file__, ROOT)}")
            return 1
        print("recorded tables match recorded.tsv")
        return 0
    with open(TARGET, "w", encoding="utf-8") as f:
        f.write(new)
    return 0


if __name__ == "__main__":
    sys.exit(main())
