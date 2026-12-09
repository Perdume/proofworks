#!/usr/bin/env python3
"""docxwrite oracle: random document models -> docxwrite -> independent readers.

For each model (generated here, independently of the Rust tests):
  * the .docx opens with Python's zipfile (CRC check) and every part parses with
    lxml; python-docx opens it and sees the same paragraph and table counts;
  * LibreOffice headless converts it to HTML and to text, and the HTML's
    structure equals the structure computed here from the model:
      - heading levels (h1..h6) and their text, with the heading number when the
        preset numbers headings (1. 가. 1) ...);
      - list depth (nesting of ol/ul), numbered or bulleted, and the start number;
      - tables: row count, column count, header row (thead), every cell's text;
      - every other paragraph's text, in order; page breaks (page-break-before);
    and the text export, all whitespace removed, equals the model's text with
    every list number and bullet as Word and LibreOffice draw them;
  * with --xsd, document, styles, numbering and settings validate against the
    ECMA-376 transitional WordprocessingML schema (wml.xsd) and app.xml against
    the extended-properties schema (schemas fetched once, pinned by SHA-256 in
    xsd.sha256).

usage: oracle.py BIN WORKDIR [--n N] [--seed S] [--fixtures DIR] [--xsd DIR] [--no-office]
  BIN       the docxwrite binary
  WORKDIR   scratch directory (emptied)
  --n       random documents (default 100), split over the three presets
  --fixtures check DIR/demo.json in four looks instead of random documents
  --xsd     schema directory (filled from the pinned sources when empty)
  --no-office  skip LibreOffice (zip, lxml, python-docx and schema checks only)
Exit 0 when every document agrees; 1 with the first differences otherwise;
77 when LibreOffice or python-docx is missing (the caller decides to skip).
"""

import html.parser
import json
import os
import random
import re
import shutil
import subprocess
import sys
import zipfile

try:
    import docx  # python-docx
    from lxml import etree
except ImportError:  # pragma: no cover
    print("docxwrite oracle: python-docx and lxml are needed (pip install python-docx lxml)")
    sys.exit(77)

SOFFICE = shutil.which("soffice") or shutil.which("libreoffice")
OFFICE = True

# ---------------------------------------------------------------- random models

WORDS = ["가", "나다", "보고서", "학교", "공문", "운동장", "체육대회", "안전", "확인", "결과",
         "a", "b", "lorem", "ipsum", "x=1", "&amp;", "<w:t>", "]]>", "1.", "가.", "**", "#", "%41", "100%"]
CHARS = ["<", ">", "&", '"', "'", "\t", " ", "😀", "漢", "ㄱ", "①", "·", "–", "\\", "|", "#", "%", "{"]


def text(r, n):
    out = []
    for _ in range(r.randint(0, n)):
        out.append(r.choice(CHARS) if r.random() < 0.25 else r.choice(WORDS))
        if r.random() < 0.6:
            out.append(" ")
    return "".join(out)


def url(r):
    base = r.choice(["https://example.com/", "HTTP://www.a.kr/", "http://예시.한국/경로", "mailto:a@b.kr", "#책갈피", "#",
                     "https://x.y/?a=1&b=2;c#d", "", "https://example.com/a b"])
    return base + (text(r, 2) if r.random() < 0.4 else "")


def inlines(r):
    out = []
    for _ in range(r.randint(0, 5)):
        if r.random() < 0.08:
            out.append({"type": "break"})
            continue
        t = {"text": text(r, 6)}
        for k, p in (("bold", .25), ("italic", .2), ("underline", .1), ("strike", .1), ("code", .1),
                     ("sup", .05), ("sub", .05)):
            if r.random() < p:
                t[k] = True
        if r.random() < 0.12:
            t["link"] = url(r)
            if r.random() < 0.3:
                # text naming the link's own address, scheme or slash dropped
                t["text"] = r.choice(["", " "]) + web_address(t["link"]) + r.choice(["", "/"])
        out.append(t)
    return out


def table(r):
    cols = r.randint(0, 4)

    def row():
        return [inlines(r) for _ in range(r.randint(0, cols + 1))]
    t = {"type": "table", "align": [r.choice([None, "left", "center", "right"]) for _ in range(r.randint(0, cols))],
         "rows": [row() for _ in range(r.randint(0, 3))]}
    if r.random() < 0.6:
        t["header"] = row()
    return t


def blocks(r, depth, n):
    return [block(r, depth) for _ in range(r.randint(0, n))]


def block(r, depth):
    k = r.choice([0, 1, 3, 4, 5, 9]) if depth >= 4 else r.randint(0, 10)
    if k in (0, 1):
        return {"type": "paragraph", "content": inlines(r)}
    if k == 2:
        return {"type": "heading", "level": r.randint(0, 7), "content": inlines(r)}
    if k == 3:
        return {"type": "code", "lang": "", "text": text(r, 12).replace("\t", "    ") + r.choice(["", "\n", "\n\n"])}
    if k == 4:
        return {"type": r.choice(["rule", "pagebreak"])}
    if k in (5, 6):
        return {"type": "list", "ordered": r.random() < 0.5, "start": r.choice([0, 1, 1, 1, 3, 10, 99, 40000]),
                "items": [{"checked": r.choice([None, None, True, False]),
                           "blocks": blocks(r, depth + 1, 2 if depth >= 4 else 3)} for _ in range(r.randint(0, 3))]}
    if k == 7:
        return {"type": "quote", "blocks": blocks(r, depth + 1, 3)}
    if k == 8:
        return table(r)
    return {"type": "paragraph", "content": []}


def deep(r, levels):
    first = [{"type": "paragraph", "content": inlines(r)}]
    if levels > 1:
        first.append(deep(r, levels - 1))
    return {"type": "list", "ordered": r.random() < 0.5, "start": 1,
            "items": [{"blocks": first}, {"blocks": blocks(r, 5, 2)}]}


def model(seed):
    r = random.Random(seed)
    bs = blocks(r, 0, 12)
    if seed % 10 == 7:
        bs.append(deep(r, 11))
    if seed % 10 == 3:
        bs += [{"type": "pagebreak"}, table(r), table(r)]
    return {"title": text(r, 3), "blocks": bs}

# ---------------------------------------------------------------- expected structure

GANADA = "가나다라마바사아자차카타파하"
CHOSUNG = "ㄱㄴㄷㄹㅁㅂㅅㅇㅈㅊㅋㅌㅍㅎ"
KOREAN = [("decimal", "{}."), ("ganada", "{}."), ("decimal", "{})"), ("ganada", "{})"), ("decimal", "({})"),
          ("ganada", "({})"), ("circle", "{}"), ("chosung", "{}."), ("decimal", "{}.")]
BULLETS = ["•", "◦", "▪"]


def number(fmt, n):
    """A list number as LibreOffice draws it; None when not pinned down here."""
    if fmt == "decimal":
        return str(n)
    if fmt in ("ganada", "chosung"):
        if n == 0:
            return "0"
        return (GANADA if fmt == "ganada" else CHOSUNG)[(n - 1) % 14]
    if fmt == "circle":
        if 1 <= n <= 20:
            return chr(0x2460 + n - 1)
        if 21 <= n <= 35:
            return chr(0x3251 + n - 21)
        if 36 <= n <= 50:
            return chr(0x32B1 + n - 36)
    return None


def label(korean, depth, n):
    fmt, pat = KOREAN[depth] if korean else ("decimal", "{}.")
    s = number(fmt, n)
    return None if s is None else pat.format(s)


def xml_ok(c):
    o = ord(c)
    return c in "\t\n" or (o >= 0x20 and o not in (0xFFFE, 0xFFFF))


def clean_url(u):
    return "".join(c for c in u if xml_ok(c) and c not in "\t\n")


def external(u):
    u = clean_url(u)
    return u != "" and not u.startswith("#")


def web_address(s):
    """s without http:// or https:// (any case) and one trailing slash."""
    if s[:7].lower() == "http://":
        s = s[7:]
    elif s[:8].lower() == "https://":
        s = s[8:]
    return s[:-1] if s.endswith("/") else s


def inline_text(content, link_urls):
    if isinstance(content, str):
        content = [content]
    out = []
    i = 0
    items = [({"text": c} if isinstance(c, str) else c) for c in content]
    while i < len(items):
        link = items[i].get("link") if items[i].get("type") != "break" else None
        j = i + 1
        while j < len(items):
            lj = link if items[j].get("type") == "break" else items[j].get("link")
            if lj != link:
                break
            j += 1
        group = "".join("\n" if x.get("type") == "break" else x.get("text", "") for x in items[i:j])
        out.append(group)
        if link is not None and link_urls and external(link):
            u = clean_url(link)
            bare = u[7:] if u[:7].lower() == "mailto:" else u
            g = group.strip()
            if g not in (u, bare) and not (web_address(g) and web_address(g) == web_address(u)):
                out.append(" (" + bare + ")")
        i = j
    return "".join(c for c in "".join(out) if xml_ok(c))


class Expect:
    """The structure a model must show: a list of entries
    ('h', level, text, label) / ('p', text) / ('li', depth, ordered, start, label, text)
    / ('table', rows, cols, header, cells), each with a page-break flag."""

    def __init__(self, opts):
        self.o = opts
        self.out = []
        self.pb = False
        self.last_table = False
        self.heads = [0] * 6
        self.open_heads = []

    def push(self, e):
        self.out.append((e, self.pb))
        self.pb = False
        self.last_table = e[0] == "table"

    def blocks(self, bs, depth):
        for b in bs:
            self.block(b, depth)

    def block(self, b, depth):
        t = b["type"]
        if t == "heading":
            lv = min(max(int(b.get("level", 1)), 1), 6)
            lab = ""
            if self.o["heading_numbers"]:
                # numbered headings follow the outline: pop open levels >= this
                # one, push it, written level = number of open headings
                while self.open_heads and self.open_heads[-1] >= lv:
                    self.open_heads.pop()
                self.open_heads.append(lv)
                lv = len(self.open_heads)
                self.heads[lv - 1] += 1
                for k in range(lv, 6):
                    self.heads[k] = 0
                lab = label(True, lv - 1, self.heads[lv - 1])
            self.push(("h", lv, inline_text(b.get("content", []), self.o["link_urls"]), lab))
        elif t == "paragraph":
            self.push(("p", inline_text(b.get("content", []), self.o["link_urls"])))
        elif t == "list":
            items = b.get("items") or []
            if not items:
                return
            d = min(depth, 8)
            start = min(int(b.get("start", 1)), 32767)
            for n, it in enumerate(items):
                bl = it.get("blocks") or []
                first, rest = (bl[0], bl[1:]) if bl and bl[0]["type"] == "paragraph" else (None, bl)
                txt = inline_text(first.get("content", []), self.o["link_urls"]) if first else ""
                if it.get("checked") is not None:
                    txt = ("☑ " if it["checked"] else "☐ ") + txt
                if b.get("ordered"):
                    lab = label(self.o["korean"], d, start + n)
                else:
                    lab = BULLETS[d % 3]
                self.push(("li", d, bool(b.get("ordered")), start, lab, txt))
                self.blocks(rest, depth + 1)
        elif t == "quote":
            self.blocks(b.get("blocks") or [], depth)
        elif t == "code":
            lines = "".join(c for c in b.get("text", "") if xml_ok(c)).split("\n")
            if len(lines) > 1 and lines[-1] == "":
                lines.pop()
            for line in lines:
                self.push(("p", line))
        elif t == "rule":
            self.push(("p", ""))
        elif t == "pagebreak":
            self.pb = True
        elif t == "table":
            header = b.get("header")
            rows = ([header] if header is not None else []) + (b.get("rows") or [])
            cols = max([len(b.get("align") or [])] + [len(r) for r in rows])
            if cols == 0 or not rows:
                return
            if self.last_table:
                self.push(("p", ""))
            cells = [[inline_text(r[c], self.o["link_urls"]) if c < len(r) else "" for c in range(cols)] for r in rows]
            self.push(("table", len(rows), cols, header is not None, cells))

    def finish(self, m):
        self.blocks(m["blocks"], 0)
        if not self.out or self.pb or self.last_table:
            self.push(("p", ""))
        return self.out

# ---------------------------------------------------------------- LibreOffice HTML


class Html(html.parser.HTMLParser):
    def __init__(self):
        super().__init__(convert_charrefs=True)
        self.out = []
        self.lists = []
        self.buf = None
        self.kind = None
        self.pb = False
        self.table = None
        self.cell = None
        self.in_thead = False
        self.ol_start = []

    @staticmethod
    def breaks(attrs):
        return "page-break-before: always" in (dict(attrs).get("style") or "")

    def handle_starttag(self, tag, attrs):
        a = dict(attrs)
        if tag in ("ol", "ul"):
            self.lists.append(tag)
            self.ol_start.append(int(a.get("start", "1")) if tag == "ol" else None)
        elif tag == "table":
            self.table = {"rows": [], "header": False, "pb": self.breaks(attrs)}
        elif tag == "thead":
            self.in_thead = True
            if self.table is not None:
                self.table["header"] = True
        elif tag == "tr" and self.table is not None:
            self.table["rows"].append([])
        elif tag in ("td", "th") and self.table is not None:
            self.cell = []
            self.table["rows"][-1].append(self.cell)
        elif re.fullmatch(r"h[1-6]|p", tag):
            self.buf = []
            self.kind = tag
            self.pb = self.breaks(attrs)
        elif tag == "br" and self.buf is not None:
            self.buf.append("\n")

    def handle_endtag(self, tag):
        if tag in ("ol", "ul"):
            self.lists.pop()
            self.ol_start.pop()
        elif tag == "thead":
            self.in_thead = False
        elif tag == "table":
            t = self.table
            cols = max([len(r) for r in t["rows"]] + [0])
            cells = [["".join(c) for c in r] for r in t["rows"]]
            self.out.append((("table", len(t["rows"]), cols, t["header"], cells), t["pb"]))
            self.table = None
        elif tag in ("td", "th"):
            self.cell = None
        elif self.buf is not None and tag == self.kind:
            s = "".join(self.buf)
            if self.cell is not None:
                self.cell.append(s)
            elif self.kind == "p" and self.lists:
                start = self.ol_start[-1]
                self.out.append((("li", len(self.lists) - 1, self.lists[-1] == "ol", start, s), self.pb))
            elif self.kind == "p":
                self.out.append((("p", s), self.pb))
            else:
                self.out.append((("h", int(self.kind[1]), s), self.pb))
            self.buf = None

    def handle_data(self, data):
        if self.buf is not None:
            self.buf.append(data)


def squash(s):
    return re.sub(r"\s+", "", s)


def compare_html(exp, got):
    """First difference between expected entries and LibreOffice's HTML, or None."""
    def norm_e(e, pb):
        k = e[0]
        if k == "h":
            return ("h", e[1], squash((e[3] or "") + e[2]) if e[3] is not None else None, pb)
        if k == "p":
            return ("p", squash(e[1]), pb)
        if k == "li":
            # LibreOffice writes start= on the list that opens; only the first
            # item of a list (or the first after a nested list) carries it
            return ("li", e[1], e[2], squash(e[5]), pb)
        return ("table", e[1], e[2], e[3], [[squash(c) for c in r] for r in e[4]], pb)

    def norm_g(e, pb):
        k = e[0]
        if k == "h":
            return ("h", e[1], squash(e[2]), pb)
        if k == "p":
            return ("p", squash(e[1]), pb)
        if k == "li":
            return ("li", e[1], e[2], squash(e[4]), pb)
        return ("table", e[1], e[2], e[3], [[squash(c) for c in r] for r in e[4]], pb)
    E = [norm_e(*x) for x in exp]
    G = [norm_g(*x) for x in got]
    for i in range(max(len(E), len(G))):
        a = E[i] if i < len(E) else None
        b = G[i] if i < len(G) else None
        if a is not None and b is not None and a[0] == "h" and a[2] is None:
            a = a[:2] + (b[2],) + a[3:]  # heading number not pinned down (past 14 for 가나다)
        if a != b:
            return f"entry {i}: want {a!r}, LibreOffice {b!r}"
    return None


def compare_txt(exp, txt):
    """LibreOffice's text export without whitespace equals the model's text with
    list numbers and bullets; numbers not pinned down match one short token."""
    pat = []
    for e, _ in exp:
        k = e[0]
        if k == "h":
            if e[3] is None:
                pat.append(r"\S{1,8}?")
            else:
                pat.append(re.escape(squash(e[3])))
            pat.append(re.escape(squash(e[2])))
        elif k == "p":
            pat.append(re.escape(squash(e[1])))
        elif k == "li":
            pat.append(r"\S{1,8}?" if e[4] is None else re.escape(squash(e[4])))
            pat.append(re.escape(squash(e[5])))
        else:
            for r in e[4]:
                for c in r:
                    pat.append(re.escape(squash(c)))
    got = squash(txt.lstrip("﻿"))
    if re.fullmatch("".join(pat), got, flags=re.S):
        return None
    # find where it stops matching
    for n in range(len(pat), 0, -1):
        if re.match("".join(pat[:n]), got, flags=re.S):
            m = re.match("".join(pat[:n]), got, flags=re.S)
            return f"text export differs after {m.end()} characters: want {pat[n] if n < len(pat) else 'end'!r}, got {got[m.end():m.end() + 40]!r}"
    return f"text export differs from the start: {got[:60]!r}"

# ---------------------------------------------------------------- schemas

XSD_URL = "https://raw.githubusercontent.com/python-openxml/python-docx/master/ref/xsd/"
XML_XSD = """<?xml version="1.0"?>
<xs:schema xmlns:xs="http://www.w3.org/2001/XMLSchema" targetNamespace="http://www.w3.org/XML/1998/namespace">
  <xs:attribute name="space"><xs:simpleType><xs:restriction base="xs:NCName">
    <xs:enumeration value="default"/><xs:enumeration value="preserve"/></xs:restriction></xs:simpleType></xs:attribute>
  <xs:attribute name="lang" type="xs:language"/>
</xs:schema>
"""


def schemas(d):
    """(wml, extended-properties) validators; schemas fetched into d when missing."""
    import hashlib
    import urllib.request
    os.makedirs(d, exist_ok=True)
    here = os.path.dirname(os.path.abspath(__file__))
    with open(os.path.join(here, "xsd.sha256"), encoding="utf-8") as f:
        pins = [line.split() for line in f if line.strip()]
    for name, digest in pins:
        path = os.path.join(d, name)
        if not os.path.exists(path):
            with urllib.request.urlopen(XSD_URL + name, timeout=60) as r:
                data = r.read()
            with open(path, "wb") as f:
                f.write(data)
        with open(path, "rb") as f:
            got = hashlib.sha256(f.read()).hexdigest()
        if got != digest:
            raise SystemExit(f"docxwrite oracle: {name} has SHA-256 {got}, pinned {digest}")
    with open(os.path.join(d, "xml.xsd"), "w", encoding="utf-8") as f:
        f.write(XML_XSD)
    with open(os.path.join(d, "wml.xsd"), encoding="utf-8") as f:
        wml = f.read()
    imp = '<xsd:import namespace="http://www.w3.org/XML/1998/namespace" schemaLocation="xml.xsd"/>'
    with open(os.path.join(d, "wml-with-xml.xsd"), "w", encoding="utf-8") as f:
        f.write(re.sub(r"(<xsd:schema[^>]*>)", lambda m: m.group(1) + imp, wml, count=1))
    return (etree.XMLSchema(etree.parse(os.path.join(d, "wml-with-xml.xsd"))),
            etree.XMLSchema(etree.parse(os.path.join(d, "shared-documentPropertiesExtended.xsd"))))


SCHEMAS = None


def check_schema(path):
    if SCHEMAS is None:
        return None
    wml, ext = SCHEMAS
    with zipfile.ZipFile(path) as z:
        for n, sch in (("word/document.xml", wml), ("word/styles.xml", wml), ("word/numbering.xml", wml),
                       ("word/settings.xml", wml), ("docProps/app.xml", ext)):
            if not sch.validate(etree.fromstring(z.read(n))):
                return f"{n}: schema: {sch.error_log.last_error}"
    return None

# ---------------------------------------------------------------- driver


PRESETS = {
    "basic": {"heading_numbers": False, "korean": True, "link_urls": True, "args": ["--preset", "basic"]},
    "report": {"heading_numbers": True, "korean": True, "link_urls": True, "args": ["--preset", "report"]},
    "gongmun": {"heading_numbers": True, "korean": True, "link_urls": True, "args": ["--preset", "gongmun"]},
    "arabic": {"heading_numbers": False, "korean": False, "link_urls": False,
               "args": ["--preset", "basic", "--arabic", "--no-link-urls"]},
}


def count_docx(path, exp):
    d = docx.Document(path)
    paras = sum(1 for e, _ in exp if e[0] != "table")
    tables = sum(1 for e, _ in exp if e[0] == "table")
    if len(d.paragraphs) != paras or len(d.tables) != tables:
        return f"python-docx sees {len(d.paragraphs)} paragraphs and {len(d.tables)} tables, want {paras} and {tables}"
    return None


def check_zip(path):
    with zipfile.ZipFile(path) as z:
        bad = z.testzip()
        if bad:
            return f"CRC error in {bad}"
        for n in z.namelist():
            try:
                etree.fromstring(z.read(n))
            except etree.XMLSyntaxError as e:
                return f"{n}: lxml: {e}"
    return None


def convert(files, outdir, fmt):
    os.makedirs(outdir, exist_ok=True)
    # one LibreOffice process per chunk keeps memory flat
    for i in range(0, len(files), 200):
        subprocess.run([SOFFICE, "--headless", "--norestore", "--convert-to", fmt, "--outdir", outdir] + files[i:i + 200],
                       check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=1200)


def run(bin_, work, models):
    """models: list of (name, preset, model dict). Returns failures."""
    fails = []
    by_preset = {}
    for name, preset, m in models:
        d = os.path.join(work, preset)
        os.makedirs(d, exist_ok=True)
        with open(os.path.join(d, name + ".json"), "w", encoding="utf-8") as f:
            json.dump(m, f, ensure_ascii=False)
        by_preset.setdefault(preset, []).append((name, m))
    stats = {"docs": 0, "h": 0, "p": 0, "li": 0, "table": 0, "cells": 0, "pb": 0, "deep": 0}
    for preset, items in by_preset.items():
        d = os.path.join(work, preset)
        subprocess.run([bin_, "batch"] + PRESETS[preset]["args"] + [d], check=True, stderr=subprocess.DEVNULL)
        files = [os.path.join(d, n + ".docx") for n, _ in items]
        if OFFICE:
            convert(files, os.path.join(d, "html"), "html")
            convert(files, os.path.join(d, "txt"), "txt:Text (encoded):UTF8")
        for name, m in items:
            path = os.path.join(d, name + ".docx")
            exp = Expect(PRESETS[preset]).finish(m)
            stats["docs"] += 1
            for e, pb in exp:
                stats[e[0]] += 1
                stats["pb"] += pb
                if e[0] == "table":
                    stats["cells"] += e[1] * e[2]
                if e[0] == "li" and e[1] == 8:
                    stats["deep"] += 1
            err = check_zip(path) or check_schema(path) or count_docx(path, exp)
            if not err and OFFICE:
                p = Html()
                with open(os.path.join(d, "html", name + ".html"), encoding="utf-8") as f:
                    p.feed(f.read())
                err = compare_html(exp, p.out)
            if not err and OFFICE:
                with open(os.path.join(d, "txt", name + ".txt"), encoding="utf-8") as f:
                    err = compare_txt(exp, f.read())
            if err:
                fails.append(f"{preset}/{name}: {err}")
    return fails, stats


def main():
    global OFFICE, SCHEMAS
    a = sys.argv[1:]
    if len(a) < 2:
        print(__doc__)
        return 2
    bin_, work = os.path.abspath(a[0]), a[1]
    n, seed, fixtures = 100, random.randrange(1 << 30), None
    i = 2
    while i < len(a):
        if a[i] == "--n":
            n = int(a[i + 1]); i += 2
        elif a[i] == "--seed":
            seed = int(a[i + 1]); i += 2
        elif a[i] == "--fixtures":
            fixtures = a[i + 1]; i += 2
        elif a[i] == "--no-office":
            OFFICE = False; i += 1
        elif a[i] == "--xsd":
            SCHEMAS = schemas(a[i + 1]); i += 2
        else:
            print(f"unknown argument {a[i]}"); return 2
    if OFFICE and not SOFFICE:
        print("docxwrite oracle: LibreOffice (soffice) not found")
        return 77
    shutil.rmtree(work, ignore_errors=True)
    os.makedirs(work)
    if fixtures:
        with open(os.path.join(fixtures, "demo.json"), encoding="utf-8") as f:
            m = json.load(f)
        models = [("demo", p, m) for p in PRESETS]
        what = "demo model in 4 looks"
    else:
        presets = list(PRESETS)
        models = [(f"m{seed}-{k:05d}", presets[k % len(presets)], model(seed * 100003 + k)) for k in range(n)]
        what = f"{n} random documents (seed {seed})"
    fails, st = run(bin_, work, models)
    if fails:
        print(f"docxwrite oracle: {len(fails)} of {st['docs']} documents differ ({what}):")
        for f in fails[:10]:
            print("  " + f)
        return 1
    counts = (f"{st['h']} headings, {st['li']} list items, {st['deep']} at level 9, {st['table']} tables / "
              f"{st['cells']} cells, {st['p']} other paragraphs, {st['pb']} page breaks")
    schema = " + ECMA-376 schema" if SCHEMAS else ""
    if OFFICE:
        print(f"docxwrite oracle: {what}: zip CRC + lxml{schema} + python-docx open, LibreOffice HTML structure "
              f"({counts}) and text export with numbers all equal the model")
    else:
        print(f"docxwrite oracle: {what}: zip CRC + lxml{schema} + python-docx open with the paragraph and "
              f"table counts of the model ({counts}); LibreOffice not run")
    return 0


if __name__ == "__main__":
    sys.exit(main())
