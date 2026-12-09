#!/usr/bin/env python3
"""doctext oracle: random documents -> LibreOffice DOCX and ODT -> doctext, against the source.

    oracle.py BIN WORK [--n 500] [--seed S] [--keep K] [--fixtures DIR]

For each random document model this script

  1. writes it as flat ODF (.fodt), the one source both files come from;
  2. has LibreOffice headless save it as .docx and .odt, and as text (.txt)
     from each of those two files;
  3. unpacks both packages and runs `BIN --json` on them in three readings of
     tracked changes (accept, reject, show);
  4. compares
     - doctext's blocks with what the model says a reader sees (headings and
       their outline numbers, list labels and depth, table grid with merged
       cells, note labels and text, hidden and tracked-change marks, headers and
       footers): this is the ground truth, computed here without doctext;
     - doctext's text with LibreOffice's own text export of the same file
       (lines compared after trimming, notes and headers left out as LibreOffice
       does, both sides of tracked changes kept as LibreOffice does).

--uno N also opens the first N files of each kind in LibreOffice through UNO,
runs Accept All and Reject All there (lo_revisions.py), and compares every body
paragraph's text and outline level with doctext's accepted and rejected readings:
LibreOffice's own reading of the changes, not the model's.

--fixtures DIR copies the first K (--keep) documents, unpacked, with the
expected JSON of each reading, as test fixtures (tests/data/lo-*).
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
from xml.sax.saxutils import escape

WORDS = ("계약 기간 금액 지급 조건 甲 乙 상대방 통지 해지 위약금 손해 배상 비밀 유지 관할 법원 "
         "the agreement shall party notice term payment within days 30일 60일 9,400,000원 "
         "(부가세 별도) 2026.12.9. 제3조 ① ② 「계약서」 ‘인용’ “따옴표” A&B <꺾쇠> 'x' \"y\" 100% 3.5 😀").split()

ROMAN = [(1000, "m"), (900, "cm"), (500, "d"), (400, "cd"), (100, "c"), (90, "xc"), (50, "l"), (40, "xl"),
         (10, "x"), (9, "ix"), (5, "v"), (4, "iv"), (1, "i")]
GANADA = "가나다라마바사아자차카타파하"


def roman(n):
    s = ""
    for v, r in ROMAN:
        while n >= v:
            s += r
            n -= v
    return s


def fmt(kind, n):
    if kind == "1":
        return str(n)
    if kind == "a":
        return chr(ord("a") + n - 1)
    if kind == "A":
        return chr(ord("A") + n - 1)
    if kind == "i":
        return roman(n)
    if kind == "I":
        return roman(n).upper()
    if kind == "가":
        return GANADA[n - 1]
    if kind == "①":
        return chr(0x2460 + n - 1)
    raise ValueError(kind)


ODF_FORMAT = {"1": "1", "a": "a", "A": "A", "i": "i", "I": "I", "가": "가, 나, 다, ...", "①": "①, ②, ③, ..."}


# --------------------------------------------------------------------------- model
#
# A paragraph's content is a list of segments:
#   ("t", text) ("s", n) ("tab",) ("br",) ("fn", text) ("en", text) ("hid", text) ("ins", text) ("del", text)

def words(rng, lo=1, hi=8):
    return " ".join(rng.choice(WORDS) for _ in range(rng.randint(lo, hi)))


def segments(rng, allow_notes=True, allow_changes=True):
    segs = [("t", words(rng))]
    for _ in range(rng.randint(0, 4)):
        r = rng.random()
        if r < 0.15:
            segs.append(("s", rng.randint(2, 4)))
        elif r < 0.25:
            segs.append(("tab",))
        elif r < 0.32:
            segs.append(("br",))
        elif r < 0.42 and allow_notes:
            segs.append(("fn", words(rng)))
        elif r < 0.47 and allow_notes:
            segs.append(("en", words(rng)))
        elif r < 0.57:
            segs.append(("hid", words(rng, 1, 3)))
        elif r < 0.67 and allow_changes:
            segs.append(("ins", words(rng, 1, 3)))
        elif r < 0.77 and allow_changes:
            segs.append(("del", words(rng, 1, 3)))
        segs.append(("t", " " + words(rng)))
    return segs


def gen_list_style(rng, name):
    levels = []
    for lv in range(3):
        if rng.random() < 0.3:
            levels.append({"bullet": rng.choice(["•", "–", "■"])})
        else:
            levels.append({"fmt": rng.choice(list(ODF_FORMAT)), "prefix": rng.choice(["", "", "("]),
                           "suffix": rng.choice([".", ")", ""])})
            if levels[-1]["prefix"] == "(":
                levels[-1]["suffix"] = ")"
    return {"name": name, "levels": levels}


def gen_list(rng, depth=0):
    items = []
    for _ in range(rng.randint(1, 4)):
        sub = gen_list(rng, depth + 1) if depth < 2 and rng.random() < 0.3 else None
        items.append((segments(rng, allow_changes=False), sub))
    return items


def gen_para_change(rng):
    """Tracked changes across a paragraph boundary, before a paragraph or heading:
    ("insp", prefix, inserted, next): a paragraph whose end (and `inserted`) was inserted;
    ("delp", text, next): a deleted whole paragraph; ("joinp", a, b): a deleted paragraph mark."""
    nxt = ("h", rng.randint(1, 3), [("t", words(rng, 1, 5))]) if rng.random() < 0.4 else ("p", [("t", words(rng))])
    kind = rng.random()
    if kind < 0.4:
        return ("insp", words(rng, 1, 3) + " " if rng.random() < 0.3 else "", words(rng, 1, 6), nxt)
    if kind < 0.75:
        return ("delp", words(rng, 1, 6), nxt)
    return ("joinp", words(rng, 1, 5) + " ", words(rng, 1, 5))


def gen_doc(rng):
    doc = {"outline": rng.random() < 0.6, "lists": [], "blocks": [],
           "header": words(rng) if rng.random() < 0.5 else None,
           "footer": words(rng) if rng.random() < 0.4 else None}
    for _ in range(rng.randint(3, 14)):
        if rng.random() < 0.15:
            doc["blocks"].append(gen_para_change(rng))
            continue
        r = rng.random()
        if r < 0.15:
            doc["blocks"].append(("h", rng.randint(1, 3), [("t", words(rng, 1, 5))]))
        elif r < 0.55:
            doc["blocks"].append(("p", segments(rng)))
        elif r < 0.62:
            doc["blocks"].append(("p", []))
        elif r < 0.82:
            name = "L%d" % len(doc["lists"])
            doc["lists"].append(gen_list_style(rng, name))
            doc["blocks"].append(("list", name, gen_list(rng)))
        else:
            nr, nc = rng.randint(1, 4), rng.randint(1, 4)
            rows = []
            for r in range(nr):
                row, c = [], 0
                while c < nc:
                    # the first row keeps every column (LibreOffice drops a column every row spans)
                    span = rng.randint(2, nc - c) if r > 0 and nc - c >= 2 and rng.random() < 0.2 else 1
                    paras = [segments(rng, allow_changes=False) if rng.random() < 0.9 else []
                             for _ in range(rng.randint(1, 2))]
                    row.append({"paras": paras, "span": span})
                    c += span
                rows.append(row)
            doc["blocks"].append(("table", rows))
    return doc


# --------------------------------------------------------------------------- FODT

NS = ('xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" '
      'xmlns:style="urn:oasis:names:tc:opendocument:xmlns:style:1.0" '
      'xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0" '
      'xmlns:table="urn:oasis:names:tc:opendocument:xmlns:table:1.0" '
      'xmlns:fo="urn:oasis:names:tc:opendocument:xmlns:xsl-fo-compatible:1.0" '
      'xmlns:dc="http://purl.org/dc/elements/1.1/"')


class Fodt:
    def __init__(self, doc):
        self.doc = doc
        self.changes = []
        self.notes = 0

    def seg_xml(self, segs):
        out = []
        for s in segs:
            k = s[0]
            if k == "t":
                # leading spaces of a text chunk after a word stay single; keep them literal
                out.append(escape(s[1]))
            elif k == "s":
                out.append('<text:s text:c="%d"/>' % s[1])
            elif k == "tab":
                out.append("<text:tab/>")
            elif k == "br":
                out.append("<text:line-break/>")
            elif k in ("fn", "en"):
                self.notes += 1
                cls = "footnote" if k == "fn" else "endnote"
                out.append('<text:note text:id="n%d" text:note-class="%s"><text:note-citation>x</text:note-citation>'
                           '<text:note-body><text:p>%s</text:p></text:note-body></text:note>' % (self.notes, cls, escape(s[1])))
            elif k == "hid":
                out.append('<text:span text:style-name="Hid">%s</text:span>' % escape(s[1]))
            elif k == "ins":
                cid = "ct%d" % len(self.changes)
                self.changes.append((cid, "insertion", None))
                out.append('<text:change-start text:change-id="%s"/>%s<text:change-end text:change-id="%s"/>'
                           % (cid, escape(s[1]), cid))
            elif k == "del":
                cid = "ct%d" % len(self.changes)
                self.changes.append((cid, "deletion", "<text:p>%s</text:p>" % escape(s[1])))
                out.append('<text:change text:change-id="%s"/>' % cid)
        return "".join(out)

    def list_xml(self, items, style=None):
        attr = ' text:style-name="%s"' % style if style else ""
        out = ["<text:list%s>" % attr]
        for segs, sub in items:
            out.append("<text:list-item><text:p>%s</text:p>" % self.seg_xml(segs))
            if sub:
                out.append(self.list_xml(sub))
            out.append("</text:list-item>")
        out.append("</text:list>")
        return "".join(out)

    def table_xml(self, rows, ti):
        nc = sum(c["span"] for c in rows[0])
        out = ['<table:table table:name="T%d"><table:table-column table:number-columns-repeated="%d"/>' % (ti, nc)]
        for row in rows:
            out.append("<table:table-row>")
            for cell in row:
                span = ' table:number-columns-spanned="%d"' % cell["span"] if cell["span"] > 1 else ""
                out.append('<table:table-cell office:value-type="string"%s>' % span)
                for p in cell["paras"]:
                    out.append("<text:p>%s</text:p>" % self.seg_xml(p))
                out.append("</table:table-cell>")
                out.extend(["<table:covered-table-cell/>"] * (cell["span"] - 1))
            out.append("</table:table-row>")
        out.append("</table:table>")
        return "".join(out)

    def para_xml(self, b, lead=""):
        """A paragraph or heading block, `lead` (change marks) first in it."""
        if b[0] == "h":
            return ('<text:h text:style-name="Heading_20_%d" text:outline-level="%d">%s%s</text:h>'
                    % (b[1], b[1], lead, self.seg_xml(b[2])))
        return "<text:p>%s%s</text:p>" % (lead, self.seg_xml(b[1]))

    def change_id(self, kind, inner=""):
        cid = "ct%d" % len(self.changes)
        self.changes.append((cid, kind, inner))
        return cid

    def render(self):
        d = self.doc
        body = []
        ti = 0
        for b in d["blocks"]:
            if b[0] in ("h", "p"):
                body.append(self.para_xml(b))
            elif b[0] == "insp":
                cid = self.change_id("insertion")
                body.append('<text:p>%s<text:change-start text:change-id="%s"/>%s</text:p>' % (escape(b[1]), cid, escape(b[2])))
                body.append(self.para_xml(b[3], '<text:change-end text:change-id="%s"/>' % cid))
            elif b[0] == "delp":
                last = '<text:h text:outline-level="%d"/>' % b[2][1] if b[2][0] == "h" else "<text:p/>"
                cid = self.change_id("deletion", "<text:p>%s</text:p>%s" % (escape(b[1]), last))
                body.append(self.para_xml(b[2], '<text:change text:change-id="%s"/>' % cid))
            elif b[0] == "joinp":
                cid = self.change_id("deletion", "<text:p/><text:p/>")
                body.append('<text:p>%s<text:change text:change-id="%s"/>%s</text:p>' % (escape(b[1]), cid, escape(b[2])))
            elif b[0] == "list":
                body.append(self.list_xml(b[2], b[1]))
            elif b[0] == "table":
                ti += 1
                body.append(self.table_xml(b[1], ti))
        lists = []
        for ls in d["lists"]:
            x = ['<text:list-style style:name="%s">' % ls["name"]]
            for i, lv in enumerate(ls["levels"]):
                if "bullet" in lv:
                    x.append('<text:list-level-style-bullet text:level="%d" text:bullet-char="%s"/>' % (i + 1, lv["bullet"]))
                else:
                    x.append('<text:list-level-style-number text:level="%d" style:num-format="%s" style:num-prefix="%s" '
                             'style:num-suffix="%s"/>' % (i + 1, ODF_FORMAT[lv["fmt"]], lv["prefix"], escape(lv["suffix"])))
            x.append("</text:list-style>")
            lists.append("".join(x))
        if d["outline"]:
            outline = ('<text:outline-style style:name="Outline">'
                       '<text:outline-level-style text:level="1" style:num-format="1" style:num-suffix="."/>'
                       '<text:outline-level-style text:level="2" style:num-format="1" style:num-suffix="." text:display-levels="2"/>'
                       '<text:outline-level-style text:level="3" style:num-format="가, 나, 다, ..." style:num-suffix=")"/>'
                       '</text:outline-style>')
        else:
            outline = ""
        heads = "".join('<style:style style:name="Heading_20_%d" style:display-name="Heading %d" style:family="paragraph" '
                        'style:default-outline-level="%d"/>' % (i, i, i) for i in (1, 2, 3))
        hf = ""
        if d["header"]:
            hf += "<style:header><text:p>%s</text:p></style:header>" % escape(d["header"])
        if d["footer"]:
            hf += "<style:footer><text:p>%s</text:p></style:footer>" % escape(d["footer"])
        tracked = ""
        if self.changes:
            regions = []
            for cid, kind, text in self.changes:
                info = "<office:change-info><dc:creator>oracle</dc:creator><dc:date>2026-01-01T00:00:00</dc:date></office:change-info>"
                inner = text if kind == "deletion" else ""
                regions.append('<text:changed-region text:id="%s"><text:%s>%s%s</text:%s></text:changed-region>'
                               % (cid, kind, info, inner, kind))
            tracked = "<text:tracked-changes>%s</text:tracked-changes>" % "".join(regions)
        return ('<?xml version="1.0" encoding="UTF-8"?>\n<office:document %s office:version="1.3" '
                'office:mimetype="application/vnd.oasis.opendocument.text"><office:styles>%s%s%s</office:styles>'
                '<office:automatic-styles><style:style style:name="Hid" style:family="text">'
                '<style:text-properties text:display="none"/></style:style></office:automatic-styles>'
                '<office:master-styles><style:master-page style:name="Standard">%s</style:master-page></office:master-styles>'
                '<office:body><office:text>%s%s</office:text></office:body></office:document>'
                % (NS, heads, outline, "".join(lists), hf, tracked, "".join(body)))


# --------------------------------------------------------------------------- expected

def u16(s):
    return len(s.encode("utf-16-le")) // 2


class Expect:
    """What a reader sees, in doctext's JSON shape, for one reading of tracked changes."""

    def __init__(self, doc, view):
        self.doc, self.view = doc, view
        self.fn = 0
        self.en = 0
        self.has_rev = False
        self.has_hid = False

    def para_text(self, segs, pending):
        text, marks = "", []
        def add(s, kind=None):
            nonlocal text
            start = u16(text)
            text += s
            if kind:
                if kind != "note-ref" and marks and marks[-1]["kind"] == kind and marks[-1]["end"] == start:
                    marks[-1]["end"] = u16(text)
                else:
                    marks.append({"kind": kind, "start": start, "end": u16(text)})
        for s in segs:
            k = s[0]
            if k == "t":
                add(s[1])
            elif k == "s":
                add(" " * s[1])
            elif k == "tab":
                add("\t")
            elif k == "br":
                add("\n")
            elif k == "fn":
                self.fn += 1
                add(str(self.fn), "note-ref")
                pending.append(self.note("footnote", str(self.fn), s[1]))
            elif k == "en":
                self.en += 1
                add(roman(self.en), "note-ref")
                pending.append(self.note("endnote", roman(self.en), s[1]))
            elif k == "hid":
                self.has_hid = True
                add(s[1], "hidden")
            elif k == "ins":
                self.has_rev = True
                if self.view == "accept":
                    add(s[1])
                elif self.view == "show":
                    add(s[1], "inserted")
            elif k == "del":
                self.has_rev = True
                if self.view == "reject":
                    add(s[1])
                elif self.view == "show":
                    add(s[1], "deleted")
        marks.sort(key=lambda m: (m["start"], ["inserted", "deleted", "hidden", "note-ref"].index(m["kind"])))
        return text, marks

    @staticmethod
    def note(kind, label, text):
        return {"type": "note", "kind": kind, "label": label,
                "blocks": [{"type": "para", "style_level": 0, "list_level": 0, "list_label": "", "text": text, "marks": []}]}

    @staticmethod
    def para(text, marks=(), style_level=0, list_level=0, label=""):
        return {"type": "para", "style_level": style_level, "list_level": list_level, "list_label": label,
                "text": text, "marks": list(marks)}

    def list_items(self, out, style, items, level, counters):
        counters[level] = 0
        for segs, sub in items:
            lv = style["levels"][level]
            counters[level] += 1
            for deeper in range(level + 1, 3):
                counters[deeper] = 0
            if "bullet" in lv:
                label = lv["bullet"]
            else:
                label = (lv["prefix"] + fmt(lv["fmt"], counters[level]) + lv["suffix"]).strip()
            pending = []
            text, marks = self.para_text(segs, pending)
            out.append(self.para(text, marks, 0, level + 1, label))
            out.extend(pending)
            if sub:
                self.list_items(out, style, sub, level + 1, counters)

    def blocks(self):
        d = self.doc
        out = []
        if d["header"]:
            out.append({"type": "note", "kind": "header", "label": "", "blocks": [self.para(d["header"])]})
        if d["footer"]:
            out.append({"type": "note", "kind": "footer", "label": "", "blocks": [self.para(d["footer"])]})
        outline = [0, 0, 0]

        def simple(b, prefix=""):
            """A paragraph or heading, `prefix` (text joined from before) first."""
            pending = []
            if b[0] == "h":
                lvl = b[1]
                for j in range(lvl - 1):
                    outline[j] = outline[j] or 1  # an unused parent level counts as its start
                outline[lvl - 1] += 1
                for j in range(lvl, 3):
                    outline[j] = 0
                label = ""
                if d["outline"]:
                    shown = [outline[j] if outline[j] else 1 for j in range(3)]
                    label = {1: "%d." % shown[0], 2: "%d.%d." % (shown[0], shown[1]), 3: GANADA[shown[2] - 1] + ")"}[lvl]
                text, marks = self.para_text(b[2], pending)
                lvl_label = (lvl, label)
            else:
                text, marks = self.para_text(b[1], pending)
                lvl_label = (0, "")
            shift = u16(prefix)
            marks = [dict(m, start=m["start"] + shift, end=m["end"] + shift) for m in marks]
            out.append(self.para(prefix + text, marks, lvl_label[0], 0, lvl_label[1]))
            out.extend(pending)
            return out[-1 - len(pending)]

        for b in d["blocks"]:
            if b[0] in ("h", "p"):
                simple(b)
            elif b[0] == "insp":
                self.has_rev = True
                _, prefix, ins, nxt = b
                if self.view == "reject":
                    # the rest of the paragraph joins the next one; as in Writer, the
                    # joined paragraph keeps the first one's look when text of it stays
                    simple(nxt if not prefix else ("p", nxt[2] if nxt[0] == "h" else nxt[1]), prefix)
                else:
                    marks = [{"kind": "inserted", "start": u16(prefix), "end": u16(prefix + ins)}] if self.view == "show" else []
                    out.append(self.para(prefix + ins, marks))
                    simple(nxt)
            elif b[0] == "delp":
                self.has_rev = True
                _, text, nxt = b
                if self.view != "accept":
                    # LibreOffice restores a paragraph deleted before a heading with the
                    # heading's look: it loads the source that way and saves it so
                    restored = simple(("h", nxt[1], [("t", text)]) if nxt[0] == "h" else ("p", [("t", text)]))
                    if self.view == "show":
                        restored["marks"] = [{"kind": "deleted", "start": 0, "end": u16(text)}]
                simple(nxt)
            elif b[0] == "joinp":
                self.has_rev = True
                if self.view == "accept":
                    out.append(self.para(b[1] + b[2]))
                else:
                    out.append(self.para(b[1]))
                    out.append(self.para(b[2]))
            elif b[0] == "list":
                style = next(s for s in d["lists"] if s["name"] == b[1])
                self.list_items(out, style, b[2], 0, [0, 0, 0])
            elif b[0] == "table":
                pending = []
                rows = []
                for row in b[1]:
                    r = []
                    for cell in row:
                        texts = [self.para_text(p, pending)[0] for p in cell["paras"]]
                        r.append("\n".join(texts))
                        r.extend([""] * (cell["span"] - 1))
                    rows.append(r)
                out.append({"type": "table", "rows": rows})
                out.extend(pending)
        if d["blocks"] and d["blocks"][-1][0] == "table":
            # Writer always ends a document with a paragraph
            out.append(self.para(""))
        return out

    def json(self):
        blocks = self.blocks()
        return {"has_revisions": self.has_rev, "has_hidden": self.has_hid, "blocks": blocks}


# --------------------------------------------------------------------------- LibreOffice text

def lo_lines(blocks):
    """doctext blocks rendered the way LibreOffice's text export writes them."""
    out = []
    for b in blocks:
        if b["type"] == "para":
            lab = b["list_label"]
            out.extend(((lab + " ") if lab else "") .__add__(b["text"]).split("\n"))
        elif b["type"] == "table":
            for row in b["rows"]:
                for c in row:
                    out.extend(c.split("\n"))
    return out


BULLETS = set("\u2022\u25e6\u25aa\u25a0\u25a1\u25cf\u25cb\u2013\u2212\u2023\u2043\u27a2\u2713\u25c6\u2756")


def norm_lines(lines):
    """Lines trimmed, empty ones dropped (LibreOffice writes no line for a covered
    cell), and a leading bullet made one character (its text export draws its own)."""
    out = []
    for line in lines:
        line = line.strip(" \t\u00a0")
        if line[:1] in BULLETS and line[1:2] == " ":
            line = "\u2022" + line[1:]
        if line:
            out.append(line)
    return out


def norm_bullets(blocks):
    """Bullet labels compared as 'a bullet': LibreOffice saves some bullet characters
    to .docx as Symbol-font code points that draw another character (an en dash
    becomes a minus sign)."""
    for b in blocks:
        if b["type"] == "para" and b["list_label"] in BULLETS:
            b["list_label"] = "\u2022"
        elif b["type"] == "note":
            norm_bullets(b["blocks"])
    return blocks


def docx_bullets(blocks):
    """Bullets as Word draws them from LibreOffice's .docx: LibreOffice saves an en
    dash bullet as Symbol-font code point F02D, which Symbol draws as a minus sign."""
    for b in blocks:
        if b["type"] == "para" and b["list_label"] == "\u2013":
            b["list_label"] = "\u2212"
        elif b["type"] == "note":
            docx_bullets(b["blocks"])
    return blocks


# --------------------------------------------------------------------------- run

def soffice(fmt, outdir, files):
    for i in range(0, len(files), 200):
        subprocess.run(["soffice", "--headless", "--convert-to", fmt, "--outdir", outdir] + files[i:i + 200],
                       check=True, capture_output=True, timeout=3600)


def unpack(path, dest):
    shutil.rmtree(dest, ignore_errors=True)
    with zipfile.ZipFile(path) as z:
        z.extractall(dest)


def run_bin(binary, dirs, view):
    res = subprocess.run([binary, "--json", "--revisions", view] + dirs, capture_output=True, timeout=600)
    lines = res.stdout.decode().splitlines()
    out = {}
    for line in lines:
        o = json.loads(line)
        out[o["input"]] = o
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
    ap.add_argument("--n", type=int, default=500)
    ap.add_argument("--seed", type=int, default=None)
    ap.add_argument("--fixtures")
    ap.add_argument("--keep", type=int, default=6)
    ap.add_argument("--uno", type=int, default=0)
    a = ap.parse_args()
    seed = a.seed if a.seed is not None else random.randrange(1 << 30)
    print("doctext oracle: %d documents, seed %d" % (a.n, seed))
    work = os.path.abspath(a.work)
    shutil.rmtree(work, ignore_errors=True)
    for d in ("src", "pkg", "txt", "x"):
        os.makedirs(os.path.join(work, d))
    docs = []
    for i in range(a.n):
        rng = random.Random(seed * 100003 + i)
        doc = gen_doc(rng)
        docs.append(doc)
        with open(os.path.join(work, "src", "d%04d.fodt" % i), "w", encoding="utf-8") as f:
            f.write(Fodt(doc).render())
    srcs = sorted(os.path.join(work, "src", f) for f in os.listdir(os.path.join(work, "src")))
    soffice("docx", os.path.join(work, "pkg"), srcs)
    soffice("odt", os.path.join(work, "pkg"), srcs)
    # text export from each package (different names so the outputs do not collide)
    for i in range(a.n):
        for ext in ("docx", "odt"):
            src = os.path.join(work, "pkg", "d%04d.%s" % (i, ext))
            shutil.copy(src, os.path.join(work, "x", "d%04d-%s.%s" % (i, ext, ext)))
    soffice("txt:Text (encoded):UTF8", os.path.join(work, "txt"),
            sorted(os.path.join(work, "x", f) for f in os.listdir(os.path.join(work, "x"))))
    dirs = []
    for i in range(a.n):
        for ext in ("docx", "odt"):
            d = os.path.join(work, "unpacked", "d%04d.%s" % (i, ext))
            unpack(os.path.join(work, "pkg", "d%04d.%s" % (i, ext)), d)
            dirs.append(d)
    fails = 0
    checked = 0
    lo_checked = 0
    results = {}
    for view in ("accept", "reject", "show"):
        results[view] = run_bin(a.bin, dirs, view)
    for i, doc in enumerate(docs):
        for ext in ("docx", "odt"):
            d = os.path.join(work, "unpacked", "d%04d.%s" % (i, ext))
            for view in ("accept", "reject", "show"):
                got = results[view].get(d)
                want = Expect(doc, view).json()
                checked += 1
                if not got or not got.get("ok"):
                    fails += 1
                    print("FAIL d%04d.%s %s: %s" % (i, ext, view, got and got.get("error")))
                    continue
                g = {k: got[k] for k in ("has_revisions", "has_hidden", "blocks")}
                norm_bullets(g["blocks"])
                norm_bullets(want["blocks"])
                if g != want:
                    fails += 1
                    if fails <= 12:
                        print("FAIL d%04d.%s %s: %s" % (i, ext, view, first_diff(g, want)))
            # LibreOffice's own text of the same file
            txt = os.path.join(work, "txt", "d%04d-%s.txt" % (i, ext))
            with open(txt, encoding="utf-8-sig") as f:
                lo = f.read().split("\n")
            if lo and lo[-1] == "":
                lo.pop()
            got = results["show"].get(d)
            mine = lo_lines(got["blocks"]) if got and got.get("ok") else []
            lo_checked += 1
            if norm_lines(lo) != norm_lines(mine):
                fails += 1
                if fails <= 12:
                    print("FAIL d%04d.%s LibreOffice text: %s" % (i, ext, first_diff(norm_lines(mine), norm_lines(lo))))
    uno_checked = 0
    if a.uno:
        files = [os.path.join(work, "pkg", "d%04d.%s" % (i, ext)) for i in range(min(a.uno, a.n)) for ext in ("docx", "odt")]
        jl = os.path.join(work, "uno.jsonl")
        subprocess.run([sys.executable, os.path.join(os.path.dirname(os.path.abspath(__file__)), "lo_revisions.py"), jl]
                       + files, check=True, timeout=7200)
        with open(jl, encoding="utf-8") as f:
            for line in f:
                lo = json.loads(line)
                name = os.path.basename(lo["file"])
                got = results[lo["reading"]].get(os.path.join(work, "unpacked", name))
                mine = [[b["style_level"], b["text"]] for b in (got or {}).get("blocks", []) if b["type"] == "para"]
                theirs = [[b[1], b[3]] for b in lo["blocks"] if b[0] == "p"]
                uno_checked += 1
                if mine != theirs:
                    fails += 1
                    if fails <= 12:
                        print("FAIL %s %s against LibreOffice's own reading: %s" % (name, lo["reading"], first_diff(mine, theirs)))
    if a.fixtures:
        for i in range(min(a.keep, a.n)):
            for ext in ("docx", "odt"):
                dest = os.path.join(a.fixtures, "lo-%02d.%s" % (i, ext))
                shutil.rmtree(dest, ignore_errors=True)
                src = os.path.join(work, "unpacked", "d%04d.%s" % (i, ext))
                for root, _, files in os.walk(src):
                    for f in files:
                        if not f.endswith((".xml", ".rels")) or "theme" in root or f in ("fontTable.xml", "manifest.rdf"):
                            continue
                        rel = os.path.relpath(os.path.join(root, f), src)
                        os.makedirs(os.path.dirname(os.path.join(dest, rel)), exist_ok=True)
                        shutil.copy(os.path.join(root, f), os.path.join(dest, rel))
                for view in ("accept", "reject", "show"):
                    want = Expect(docs[i], view).json()
                    if ext == "docx":
                        docx_bullets(want["blocks"])
                    with open(os.path.join(a.fixtures, "lo-%02d.%s.%s.json" % (i, ext, view)), "w", encoding="utf-8") as f:
                        json.dump(want, f, ensure_ascii=False, sort_keys=True)
                        f.write("\n")
    uno = ", %d against LibreOffice's accept/reject" % uno_checked if a.uno else ""
    print("doctext oracle: %d extractions against the source model, %d against LibreOffice text%s, %d failed (seed %d)"
          % (checked, lo_checked, uno, fails, seed))
    sys.exit(1 if fails else 0)


if __name__ == "__main__":
    main()
