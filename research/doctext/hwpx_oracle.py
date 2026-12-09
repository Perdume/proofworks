#!/usr/bin/env python3
"""doctext HWPX oracle: random documents written with python-hwpx -> doctext, against the source.

    hwpx_oracle.py BIN WORK [--n 300] [--seed S] [--fixtures DIR --keep K]

Each random model (outline headings 1..3, paragraphs with tabs and line breaks,
tables with merged cells and cell line breaks, footnotes, endnotes, a header and
a footer, tracked insertions and deletions) is written as .hwpx by python-hwpx
(PyPI `python-hwpx`), unpacked, and read by `BIN --json` in the three readings
of tracked changes. The blocks must equal what the model says a reader of the
file sees (Hangul's default outline numbers 1. 가. 1) and note marks 1)),
computed here without doctext; the accepted reading must also equal
python-hwpx's own `text.plain(list_labels=True)` (table cells compared without
the covered cells python-hwpx leaves out).

Exit 0 when every document matches.
"""

import argparse
import json
import os
import random
import shutil
import subprocess
import sys
import zipfile

from hwpx.document import HwpxDocument

WORDS = ("계약 기간 금액 지급 조건 甲 乙 상대방 통지 해지 위약금 손해 배상 비밀 유지 관할 법원 "
         "the agreement shall party notice term 30일 60일 9,400,000원 (부가세 별도) 제3조 ① "
         "「계약서」 ‘인용’ “따옴표” A&B <꺾쇠> 'x' \"y\" 100% 3.5 😀").split()
GANADA = "가나다라마바사아자차카타파하"


def words(rng, lo=1, hi=7):
    return " ".join(rng.choice(WORDS) for _ in range(rng.randint(lo, hi)))


def text(rng):
    t = words(rng)
    for _ in range(rng.randint(0, 2)):
        t += rng.choice(["\t", "\n", " "]) + words(rng)
    return t


def gen(rng):
    m = {"header": words(rng) if rng.random() < 0.4 else None,
         "footer": words(rng) if rng.random() < 0.4 else None, "blocks": []}
    for _ in range(rng.randint(2, 10)):
        r = rng.random()
        if r < 0.2:
            m["blocks"].append({"t": "h", "level": rng.randint(1, 3), "text": words(rng, 1, 4)})
        elif r < 0.75:
            p = {"t": "p", "text": text(rng), "fn": [], "en": [], "ins": None, "del": None}
            if rng.random() < 0.25:
                p["fn"].append(words(rng))
            if rng.random() < 0.15:
                p["en"].append(words(rng))
            if rng.random() < 0.2:
                p["ins"] = " " + words(rng, 1, 3)
            if rng.random() < 0.2:
                ws = [w for w in p["text"].split(" ") if w and "\t" not in w and "\n" not in w]
                if ws:
                    cand = rng.choice(ws)
                    if p["text"].count(cand) == 1:
                        p["del"] = cand
            m["blocks"].append(p)
        else:
            nr, nc = rng.randint(1, 4), rng.randint(1, 4)
            cells = [[text(rng) if rng.random() < 0.8 else "" for _ in range(nc)] for _ in range(nr)]
            merge = None
            if nr * nc > 1 and rng.random() < 0.4:
                r1, c1 = rng.randrange(nr), rng.randrange(nc)
                r2, c2 = rng.randint(r1, nr - 1), rng.randint(c1, nc - 1)
                # keep every grid line: a merge across the whole table height (or width)
                # leaves a column (row) where no cell starts, and the writer drops it
                keeps = (c2 == c1 or r2 - r1 + 1 < nr) and (r2 == r1 or c2 - c1 + 1 < nc)
                if (r1, c1) != (r2, c2) and keeps:
                    merge = (r1, c1, r2, c2)
            m["blocks"].append({"t": "table", "cells": cells, "merge": merge})
    return m


def write(m, path):
    d = HwpxDocument.new()
    for b in m["blocks"]:
        if b["t"] == "h":
            d.add_heading(b["text"], level=b["level"])
        elif b["t"] == "p":
            p = d.add_paragraph(b["text"])
            for f in b["fn"]:
                d.notes.add_footnote(f, paragraph=p)
            for e in b["en"]:
                d.notes.add_endnote(e, paragraph=p)
            if b["ins"]:
                d.tracking.insert(p, b["ins"])
            if b["del"]:
                d.tracking.delete(p, match=b["del"])
        else:
            cells = b["cells"]
            t = d.add_table(len(cells), len(cells[0]))
            for r, row in enumerate(cells):
                for c, v in enumerate(row):
                    if v:
                        t.set_cell_text(r, c, v)
            if b["merge"]:
                t.merge_cells(*b["merge"])
    if m["header"]:
        d.page.set_header(text=m["header"])
    if m["footer"]:
        d.page.set_footer(text=m["footer"])
    d.save(path)


def u16(s):
    return len(s.encode("utf-16-le")) // 2


def para(text, marks=(), style_level=0, label=""):
    return {"type": "para", "style_level": style_level, "list_level": 0, "list_label": label, "text": text,
            "marks": list(marks)}


def expect(m, view):
    out = []
    has_rev = False
    if m["header"]:
        out.append({"type": "note", "kind": "header", "label": "", "blocks": [para(m["header"])]})
    if m["footer"]:
        out.append({"type": "note", "kind": "footer", "label": "", "blocks": [para(m["footer"])]})
    counters = [0, 0, 0]
    fn = en = 0
    if m["blocks"] and m["blocks"][0]["t"] == "table":
        # python-hwpx's first paragraph (it holds the section properties) stays empty before a table
        out.append(para(""))
    for b in m["blocks"]:
        if b["t"] == "h":
            lv = b["level"]
            for j in range(lv - 1):
                counters[j] = counters[j] or 1
            counters[lv - 1] += 1
            for j in range(lv, 3):
                counters[j] = 0
            n = counters[lv - 1]
            label = {1: "%d." % n, 2: GANADA[(n - 1) % 14] * ((n - 1) // 14 + 1) + ".", 3: "%d)" % n}[lv]
            out.append(para(b["text"], (), lv, label))
        elif b["t"] == "p":
            t = b["text"]
            marks = []
            text_out = ""
            # deletion: the matched word inside the text
            if b["del"]:
                has_rev = True
                i = t.index(b["del"])
                before, mid, after = t[:i], b["del"], t[i + len(b["del"]):]
            else:
                before, mid, after = t, "", ""
            text_out = before
            if mid and view != "accept":
                if view == "show":
                    marks.append({"kind": "deleted", "start": u16(text_out), "end": u16(text_out + mid)})
                text_out += mid
            text_out += after
            if b["ins"]:
                has_rev = True
                if view != "reject":
                    if view == "show":
                        marks.append({"kind": "inserted", "start": u16(text_out), "end": u16(text_out + b["ins"])})
                    text_out += b["ins"]
            notes = []
            # python-hwpx appends each note control after the paragraph's last text
            for f in b["fn"]:
                fn += 1
                lab = "%d)" % fn
                marks.append({"kind": "note-ref", "start": u16(text_out), "end": u16(text_out + lab)})
                text_out += lab
                notes.append({"type": "note", "kind": "footnote", "label": lab, "blocks": [para(f)]})
            for e in b["en"]:
                en += 1
                lab = "%d)" % en
                marks.append({"kind": "note-ref", "start": u16(text_out), "end": u16(text_out + lab)})
                text_out += lab
                notes.append({"type": "note", "kind": "endnote", "label": lab, "blocks": [para(e)]})
            out.append(para(text_out, marks))
            out.extend(notes)
        else:
            rows = [list(r) for r in b["cells"]]
            if b["merge"]:
                r1, c1, r2, c2 = b["merge"]
                # merging moves the merged cells' paragraphs into the first one (as Hangul does)
                rows[r1][c1] = "\n".join(rows[r][c] for r in range(r1, r2 + 1) for c in range(c1, c2 + 1) if rows[r][c])
                for r in range(r1, r2 + 1):
                    for c in range(c1, c2 + 1):
                        if (r, c) != (r1, c1):
                            rows[r][c] = ""
            out.append({"type": "table", "rows": rows})
    return {"has_revisions": has_rev, "has_hidden": False, "blocks": out}


def plain_like_python_hwpx(blocks):
    lines = []
    for b in blocks:
        if b["type"] == "para":
            t = b["text"]
            for mk in sorted(b["marks"], key=lambda x: -x["start"]):
                if mk["kind"] == "note-ref":
                    s16 = t.encode("utf-16-le")
                    t = (s16[:mk["start"] * 2] + s16[mk["end"] * 2:]).decode("utf-16-le")
            lines.append((b["list_label"] + " " if b["list_label"] else "") + t)
        elif b["type"] == "table":
            for row in b["rows"]:
                lines.append("\t".join(row))
    return lines


def norm(text_lines):
    """Lines with table tabs collapsed (python-hwpx leaves covered cells out), trimmed, no empty ones."""
    out = []
    for l in "\n".join(text_lines).split("\n"):
        l = "\t".join(c for c in l.split("\t") if c.strip()).strip()
        if l:
            out.append(l)
    return out


def first_diff(a, b):
    """Where two JSON values differ (for the report)."""
    if type(a) is not type(b):
        return "%r != %r" % (a, b)
    if isinstance(a, dict):
        for k in sorted(set(a) | set(b)):
            if a.get(k) != b.get(k):
                return "%s: %s" % (k, first_diff(a.get(k), b.get(k)))
    if isinstance(a, list):
        for i, (x, y) in enumerate(zip(a, b)):
            if x != y:
                return "[%d] %s" % (i, first_diff(x, y))
        if len(a) != len(b):
            return "length %d != %d" % (len(a), len(b))
    return "%r != %r" % (a, b)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("bin")
    ap.add_argument("work")
    ap.add_argument("--n", type=int, default=300)
    ap.add_argument("--seed", type=int, default=None)
    ap.add_argument("--fixtures")
    ap.add_argument("--keep", type=int, default=4)
    a = ap.parse_args()
    seed = a.seed if a.seed is not None else random.randrange(1 << 30)
    print("doctext hwpx oracle: %d documents (python-hwpx), seed %d" % (a.n, seed))
    work = os.path.abspath(a.work)
    shutil.rmtree(work, ignore_errors=True)
    os.makedirs(work)
    models, dirs = [], []
    for i in range(a.n):
        m = gen(random.Random(seed * 100003 + i))
        models.append(m)
        f = os.path.join(work, "h%04d.hwpx" % i)
        write(m, f)
        d = os.path.join(work, "h%04d" % i)
        with zipfile.ZipFile(f) as z:
            z.extractall(d)
        dirs.append(d)
    res = {}
    for view in ("accept", "reject", "show"):
        r = subprocess.run([a.bin, "--json", "--revisions", view] + dirs, capture_output=True, timeout=600)
        res[view] = {json.loads(l)["input"]: json.loads(l) for l in r.stdout.decode().splitlines()}
    fails = checks = 0
    for i, m in enumerate(models):
        d = dirs[i]
        for view in ("accept", "reject", "show"):
            got = res[view].get(d)
            want = expect(m, view)
            checks += 1
            g = got and {k: got.get(k) for k in ("has_revisions", "has_hidden", "blocks")}
            if g != want:
                fails += 1
                if fails <= 10:
                    print("FAIL h%04d %s: %s" % (i, view, first_diff(g, want)))
        theirs = HwpxDocument.open(os.path.join(work, "h%04d.hwpx" % i)).text.plain(list_labels=True, tracked_deletions="drop")
        got = res["accept"].get(d)
        body = [b for b in got["blocks"] if b["type"] != "note"] if got else []
        checks += 1
        if norm(plain_like_python_hwpx(body)) != norm(theirs.split("\n")):
            fails += 1
            if fails <= 10:
                print("FAIL h%04d python-hwpx text:\n  got  %r\n  want %r" % (i, norm(plain_like_python_hwpx(body))[:8],
                                                                         norm(theirs.split("\n"))[:8]))
    if a.fixtures:
        for i in range(min(a.keep, a.n)):
            dest = os.path.join(a.fixtures, "hx-%02d.hwpx" % i)
            shutil.rmtree(dest, ignore_errors=True)
            for root, _, files in os.walk(dirs[i]):
                for f in files:
                    if f.endswith((".xml", ".hpf")):
                        rel = os.path.relpath(os.path.join(root, f), dirs[i])
                        os.makedirs(os.path.dirname(os.path.join(dest, rel)), exist_ok=True)
                        shutil.copy(os.path.join(root, f), os.path.join(dest, rel))
            for view in ("accept", "reject", "show"):
                with open(os.path.join(a.fixtures, "hx-%02d.hwpx.%s.json" % (i, view)), "w", encoding="utf-8") as f:
                    json.dump(expect(models[i], view), f, ensure_ascii=False, sort_keys=True)
                    f.write("\n")
    print("doctext hwpx oracle: %d checks (source model x 3 readings + python-hwpx text), %d failed (seed %d)"
          % (checks, fails, seed))
    sys.exit(1 if fails else 0)


if __name__ == "__main__":
    main()
