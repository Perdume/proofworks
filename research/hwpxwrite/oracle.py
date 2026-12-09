#!/usr/bin/env python3
"""hwpxwrite oracle: random document models (JSON) -> `hwpxwrite batch` -> .hwpx
-> python-hwpx 7.3.1 opens, validates and reads them back -> compared with what
the model says, computed here independently of the Rust code.

    oracle.py BIN WORKDIR [--n 1000] [--seed 20261209]
    oracle.py BIN WORKDIR --fixtures DIR   # re-read the committed demo files and
                                           # compare with DIR/*.oracle.txt (drift)
    oracle.py BIN WORKDIR --record DIR     # write DIR/*.oracle.txt

Per document:
  * ZIP: `mimetype` is entry 0, stored, no extra field, `application/hwp+zip`;
    entry names in Hangul's order.
  * python-hwpx: validate_package (no issue, warnings included), the schema
    validator (reference schemas and the full OWPML schema, no issue),
    validate_editor_open_safety (ok, reopens), check_id_integrity (ok).
  * Read back with python-hwpx's document API: per body paragraph the style
    name, outline level, list numbering / bullet and level, page break, text,
    hyperlinks; tables (rows, columns, header row, every cell's text, header
    flag and alignment); and per character of body text the resolved look
    (bold, italic, underline, strike, super/subscript, font, size, colour)
    from python-hwpx's read_fidelity.resolve_run_spans.
"""

from __future__ import annotations

import argparse
import json
import os
import random
import subprocess
import sys
import time
import zipfile
from pathlib import Path

PRESETS = {
    "basic": dict(body="함초롬바탕", heading="함초롬돋움", code_hangul="함초롬돋움", size=1000,
                  hsizes=[1600, 1400, 1300, 1200, 1100, 1000], numbered=False),
    "report": dict(body="함초롬바탕", heading="함초롬돋움", code_hangul="함초롬돋움", size=1100,
                   hsizes=[1600, 1400, 1300, 1200, 1100, 1100], numbered=True),
    "gongmun": dict(body="휴먼명조", heading="HY헤드라인M", code_hangul="함초롬돋움", size=1500,
                    hsizes=[2000, 1800, 1600, 1500, 1500, 1500], numbered=True),
}
ORDER = ["mimetype", "version.xml", "Contents/header.xml", "Contents/section0.xml", "Preview/PrvText.txt",
         "settings.xml", "META-INF/container.rdf", "Contents/content.hpf", "META-INF/container.xml",
         "META-INF/manifest.xml"]
BULLETS = "●○■□◆◇"
LINK_BLUE = "#0563C1"
BLACK = "#000000"

# ------------------------------------------------------------------ generator

NASTY = list("<>&\"']\t\n\r\x00\x01\x08\x0b\x0c\x1f\x7f\x85\xa0 ퟿﻿�￾￿"
             "\U0010ffff😀🚀漢ㄱㅏ①㉮·–\\|:;?#% ") + ["\ud800", "\udfff"]
WORDS = ["가", "나다", "보고서", "학교", "공문", "운동장", "체육대회", "안전", "확인", "결과", "a", "b",
         "lorem", "ipsum", "x=1", "&amp;", "<b>", "]]>", "&#0;", "CDATA", "1.", "가.", "  ", "**", "#",
         "<?xml?>", "<!--", "-->", "\\u0000"]


def gtext(r: random.Random, maxw: int) -> str:
    s = []
    for _ in range(r.randint(0, maxw)):
        s.append(r.choice(NASTY) if r.random() < 0.25 else r.choice(WORDS))
        if r.random() < 0.6:
            s.append(" ")
    return "".join(s)


def gurl(r: random.Random) -> str:
    u = r.choice(["https://example.com/", "http://예시.한국/경로", "mailto:a@b.kr", "MAILTO:x@y", "#책갈피",
                  "https://x.y/?a=1&b=2;c#d", "", "https://a.b/back\\slash|pipe"])
    if r.random() < 0.4:
        u += gtext(r, 2)
    return u


def ginline(r: random.Random):
    if r.random() < 0.08:
        return {"type": "break"}
    if r.random() < 0.3:
        return gtext(r, 6)
    o = {"text": gtext(r, 6)}
    for k, p in [("bold", .25), ("italic", .2), ("underline", .1), ("strike", .1), ("code", .1), ("sup", .05),
                 ("sub", .05)]:
        if r.random() < p:
            o[k] = True
    if r.random() < 0.12:
        o["link"] = gurl(r)
    return o


def gcontent(r: random.Random):
    if r.random() < 0.15:
        return gtext(r, 8)
    return [ginline(r) for _ in range(r.randint(0, 5))]


def gblocks(r: random.Random, depth: int, n: int):
    return [gblock(r, depth) for _ in range(r.randint(0, n))]


def gblock(r: random.Random, depth: int):
    k = r.randrange(5 if depth >= 4 else 10)
    if k in (0, 1):
        return {"type": "paragraph", "content": gcontent(r)}
    if k == 2:
        return {"type": "heading", "level": r.randint(0, 8), "content": gcontent(r)}
    if k == 3:
        return {"type": "code", "lang": gtext(r, 1), "text": gtext(r, 12)}
    if k == 4:
        return {"type": r.choice(["rule", "pagebreak"])}
    if k in (5, 6):
        items = []
        for _ in range(r.randint(0, 3)):
            it = {"blocks": gblocks(r, depth + 1, 3)}
            c = r.choice([None, None, True, False])
            if c is not None:
                it["checked"] = c
            items.append(it)
        return {"type": "list", "ordered": r.random() < 0.5, "start": r.choice([0, 1, 1, 1, 3, 10, 99]),
                "items": items}
    if k == 7:
        return {"type": "quote", "blocks": gblocks(r, depth + 1, 3)}
    cols = r.randint(0, 4)

    def row():
        return [gcontent(r) for _ in range(r.randint(0, cols + 1))]
    t = {"type": "table", "align": [r.choice([None, "left", "center", "right", "none"]) for _ in range(r.randint(0, cols))],
         "rows": [row() for _ in range(r.randint(0, 3))]}
    if r.random() < 0.6:
        t["header"] = row()
    return t


def gdoc(r: random.Random):
    return {"title": gtext(r, 3), "blocks": gblocks(r, 0, 12)}

# ------------------------------------------------------------------ expected


def keep(c: str) -> bool:
    return c in "\t\n" or (c >= " " and c not in "￾￿" and not "\ud800" <= c <= "\udfff")


def clean(s: str) -> str:
    # lone surrogates arrive in Rust as U+FFFD (JSON \\uD800 without a pair)
    s = "".join("�" if "\ud800" <= c <= "\udfff" else c for c in s)
    return "".join(c for c in s if keep(c))


def norm_inline(x):
    if isinstance(x, str):
        return {"text": x}
    return x


def content_list(c):
    if c is None:
        return []
    if isinstance(c, str):
        return [{"text": c}]
    return [norm_inline(x) for x in c]


def link_target(url: str) -> str:
    url = "".join("�" if "\ud800" <= c <= "\udfff" else c for c in url)
    return "".join({"\\": "%5C", "|": "%7C"}.get(c, c) for c in url if keep(c) and c not in "\n\t")


def strip_mailto(u: str):
    return u[7:] if u[:7].lower() == "mailto:" else None


def link_suffix(text: str, url: str):
    if not url or url.startswith("#"):
        return None
    bare = strip_mailto(url)
    bare = url if bare is None else bare
    t = text.strip()
    if t in (url, bare):
        return None
    return f" ({bare})"


class Expect:
    def __init__(self, preset: str, link_urls: bool):
        self.p = PRESETS[preset]
        self.preset = preset
        self.link_urls = link_urls
        self.lines = []      # (kind, page_break, text, links)
        self.chars = []      # (char, look) for body paragraphs
        self.pb = False
        self.lists = 0
        self.open_heads = []  # model levels of the open headings, for numbered headings

    def look(self, font, size, bold=False, italic=False, underline=False, strike=False, sup=False, sub=False,
             color=BLACK):
        return dict(font=font, size=size, bold=bold, italic=italic, underline=underline, strike=strike, sup=sup,
                    sub=sub, color=color)

    def runs(self, inl, font, size, bold):
        """(text, links, [(char, look)]) of inline content."""
        out, links, i = [], [], 0
        inl = content_list(inl)
        while i < len(inl):
            link = inl[i].get("link") if inl[i].get("type") != "break" else None
            j = i + 1
            while j < len(inl):
                lj = inl[j].get("link") if inl[j].get("type") != "break" else link
                if lj != link:
                    break
                j += 1
            group = inl[i:j]
            target = link_target(link) if link is not None else None
            gtext_ = []
            for x in group:
                if x.get("type") == "break":
                    t, lk = "\n", self.look(font, size, bold=bold)
                else:
                    t = clean(x.get("text", ""))
                    code = bool(x.get("code"))
                    f = self.p["code_hangul"] if code else font
                    lk = self.look(f, size, bold=bold or bool(x.get("bold")), italic=bool(x.get("italic")),
                                   underline=bool(x.get("underline")), strike=bool(x.get("strike")),
                                   sup=bool(x.get("sup")), sub=bool(x.get("sub")) and not x.get("sup"))
                if target is not None:
                    lk = dict(lk, color=LINK_BLUE, underline=True)
                for c in t:
                    out.append((c, lk))
                gtext_.append(t)
            if target is not None:
                gt = "".join(gtext_)
                links.append((target, gt))
                sfx = link_suffix(gt, target) if self.link_urls else None
                if sfx:
                    lk = self.look(font, size, bold=bold)
                    out.extend((c, lk) for c in clean(sfx))
            i = j
        return "".join(c for c, _ in out), links, out

    def push(self, kind, text="", links=(), chars=(), body=True):
        pb = self.pb
        self.pb = False
        self.lines.append((kind, pb, text, list(links)))
        if body:
            self.chars.extend(chars)

    def blocks(self, bs, quote, depth):
        for b in bs:
            self.block(b, quote, depth)

    def block(self, b, quote, depth):
        t = b["type"]
        body, size = self.p["body"], self.p["size"]
        if t == "heading":
            lvl = min(max(int(b.get("level", 1)), 1), 6)
            if self.p["numbered"]:
                # numbered headings never sit under an invisible parent: level = depth
                while self.open_heads and self.open_heads[-1] >= lvl:
                    self.open_heads.pop()
                self.open_heads.append(lvl)
                lvl = len(self.open_heads)
            text, links, chars = self.runs(b.get("content"), self.p["heading"], self.p["hsizes"][lvl - 1], True)
            self.push(("H", lvl), text, links, chars)
        elif t == "paragraph":
            text, links, chars = self.runs(b.get("content"), body, size, False)
            self.push(("Q",) if quote else ("P",), text, links, chars)
        elif t == "list":
            items = b.get("items") or []
            if not items:
                return
            d = min(depth, 9)
            if b.get("ordered"):
                self.lists += 1
                lid = self.lists
            for it in items:
                if b.get("ordered"):
                    mark = ("num", lid, max(1, int(b.get("start", 1))))
                else:
                    ch = it.get("checked")
                    mark = ("bul", "☑" if ch is True else "☐" if ch is False else BULLETS[d % 6])
                bl = it.get("blocks") or []
                if bl and bl[0]["type"] == "paragraph":
                    text, links, chars = self.runs(bl[0].get("content"), body, size, False)
                    rest = bl[1:]
                else:
                    text, links, chars, rest = "", [], [], bl
                self.push(("L", d, mark), text, links, chars)
                self.blocks(rest, quote, d + 1)
        elif t == "table":
            hdr = b.get("header")
            rows = b.get("rows") or []
            align = b.get("align") or []
            cols = max([len(align)] + ([len(hdr)] if hdr is not None else []) + [len(r_) for r_ in rows])
            nrows = len(rows) + (1 if hdr is not None else 0)
            if cols == 0 or nrows == 0:
                return
            cells = []
            allrows = ([(True, hdr)] if hdr is not None else []) + [(False, r_) for r_ in rows]
            for ri, (head, row) in enumerate(allrows):
                for ci in range(cols):
                    a = align[ci] if ci < len(align) else None
                    a = {"center": "CENTER", "right": "RIGHT"}.get(a, "LEFT")
                    text = self.runs(row[ci], body, size, head)[0] if ci < len(row) else ""
                    cells.append((ri, ci, head, a, text))
            self.push(("T", nrows, cols, hdr is not None, tuple(cells)), "", [], [], body=False)
        elif t == "quote":
            self.blocks(b.get("blocks") or [], True, depth)
        elif t == "code":
            raw = clean(b.get("text", "").replace("\r", ""))
            lines = []
            for ln in raw.split("\n"):
                s, col = [], 0
                for c in ln:
                    if c == "\t":
                        n = 4 - col % 4
                        s.append(" " * n)
                        col += n
                    else:
                        s.append(c)
                        col += 1
                lines.append("".join(s))
            if len(lines) > 1 and lines[-1] == "":
                lines.pop()
            for ln in lines:
                lk = self.look(self.p["code_hangul"], size * 9 // 10)
                self.push(("C",), ln, [], [(c, lk) for c in ln])
        elif t == "rule":
            self.push(("R",))
        elif t == "pagebreak":
            self.pb = True

    def finish(self):
        if not self.lines or self.pb:
            self.push(("P",))
        return self.lines

# ------------------------------------------------------------------ actual


def read_actual(path: Path):
    from hwpx import HwpxDocument
    from hwpx.tools.read_fidelity import resolve_run_spans
    doc = HwpxDocument.open(str(path))
    st = doc.styles
    lines, list_ids = [], []
    for p in doc.paragraphs:
        tables = p.tables
        if tables:
            t = tables[0]
            cells = []
            for ri in range(t.row_count):
                for ci in range(t.column_count):
                    c = t.cell(ri, ci)
                    ps = c.paragraphs
                    al = st.paragraph_property(ps[0].para_pr_id_ref).alignment.horizontal
                    cells.append((ri, ci, bool(c.is_header), al, c.text))
            header = bool(t.repeat_header) and all(t.cell(0, ci).is_header for ci in range(t.column_count))
            lines.append((("T", t.row_count, t.column_count, header, tuple(cells)), bool(p.page_break), "", []))
            continue
        pp = st.paragraph_property(p.para_pr_id_ref)
        h = pp.heading
        name = p.style.name
        if name.startswith("개요 "):
            lvl = int(name.split()[1])
            assert h.type == "OUTLINE" and h.level == lvl - 1 and p.outline_level == lvl, (name, h)
            kind = ("H", lvl)
        elif h is not None and h.type == "NUMBER":
            nid = int(h.id_ref)
            if nid not in list_ids:
                list_ids.append(nid)
            info = st.numbering(nid)
            lv = [x for x in info.levels if x.level == h.level + 1][0]
            kind = ("L", h.level, ("num", list_ids.index(nid) + 1, lv.start))
        elif h is not None and h.type == "BULLET":
            kind = ("L", h.level, ("bul", st.bullet(int(h.id_ref)).char))
        elif name == "코드":
            kind = ("C",)
        elif name == "인용":
            kind = ("Q",)
        else:
            assert name == "본문", name
            bf = st.border_fill(pp.border.border_fill_id_ref)
            is_rule = p.text == "" and bf.bottom.type != "NONE" and all(
                s.type == "NONE" for s in (bf.left, bf.right, bf.top))
            kind = ("R",) if is_rule else ("P",)
        links = [(hl.url, hl.text) for hl in p.hyperlinks]
        lines.append((kind, bool(p.page_break), p.text, links))
    spans = resolve_run_spans(doc)
    chars = []
    for s in spans:
        lk = dict(font=s.font, size=round(s.size_pt * 100), bold=s.bold, italic=s.italic,
                  underline=s.underline is not None, strike=s.strikeout, sup=s.superscript, sub=s.subscript,
                  color=s.color)
        chars.extend((c, lk) for c in s.text)
    return lines, chars


def breaks_follow(chars):
    """A line break takes the look of the character before it (else after it)."""
    out = list(chars)
    for i, (c, lk) in enumerate(out):
        if c == "\n":
            if i > 0:
                out[i] = (c, out[i - 1][1])
            else:
                nxt = next((x for x in out if x[0] != "\n"), None)
                if nxt:
                    out[i] = (c, nxt[1])
    return out

# ------------------------------------------------------------------ checks


def package_checks(path: Path):
    from hwpx.tools import validator
    from hwpx.tools.package_validator import validate_editor_open_safety, validate_package
    from hwpx.tools.id_integrity import check_id_integrity
    from hwpx import HwpxDocument
    bad = []
    with zipfile.ZipFile(path) as z:
        infos = z.infolist()
        names = [i.filename for i in infos]
        if names != ORDER:
            bad.append(f"entry order {names}")
        m = infos[0]
        if m.filename != "mimetype" or m.compress_type != zipfile.ZIP_STORED or m.extra != b"" \
                or z.read("mimetype") != b"application/hwp+zip":
            bad.append("mimetype entry")
        if z.testzip() is not None:
            bad.append("CRC")
    rep = validate_package(str(path))
    if rep.issues:
        bad.append(f"validate_package: {[str(i) for i in rep.issues]}")
    vr = validator.validate_document(str(path)) if hasattr(validator, "validate_document") else None
    if vr is not None and getattr(vr, "issues", ()):
        bad.append(f"schema: {[str(i) for i in vr.issues]}")
    osr = validate_editor_open_safety(str(path))
    if not osr.reopen_ok or osr.blocking_package_errors or osr.validate_document.issues:
        bad.append(f"open safety: {osr}")
    ir = check_id_integrity(HwpxDocument.open(str(path)))
    if not ir.ok:
        bad.append(f"id integrity: {ir}")
    return bad


def compare(model, preset, link_urls, path):
    e = Expect(preset, link_urls)
    e.blocks(model["blocks"], False, 0)
    want = e.finish()
    got, gchars = read_actual(path)
    if got != want:
        for i, (a, b) in enumerate(zip(got, want)):
            if a != b:
                return f"line {i}: got {a!r}\n   want {b!r}"
        return f"got {len(got)} lines, want {len(want)}"
    wc, gc = breaks_follow(e.chars), breaks_follow(gchars)
    if wc != gc:
        for i, (a, b) in enumerate(zip(gc, wc)):
            if a != b:
                return f"char {i}: got {a!r}\n   want {b!r}"
        return f"got {len(gc)} body characters, want {len(wc)}"
    return None


def run_random(binp: str, work: Path, n: int, seed: int) -> int:
    import hwpx
    r = random.Random(seed)
    variants = [("basic", True, []), ("report", True, []), ("gongmun", True, []), ("basic", False, ["--no-link-urls"]),
                ("report", True, ["--arabic"])]
    dirs = {}
    models = {}
    for i in range(n):
        v = variants[i % len(variants)]
        d = work / f"{v[0]}-{'urls' if v[1] else 'nourls'}-{'arabic' if v[2] == ['--arabic'] else 'korean'}"
        d.mkdir(parents=True, exist_ok=True)
        dirs[d] = v
        m = gdoc(r)
        p = d / f"doc{i:05d}.json"
        p.write_text(json.dumps(m, ensure_ascii=True), encoding="utf-8")
        models[p] = (m, v)
    t0 = time.time()
    for d, v in dirs.items():
        subprocess.run([binp, "batch", "--preset", v[0], *v[2], str(d)], check=True, stderr=subprocess.DEVNULL)
    t_write = time.time() - t0
    fails, stats = [], dict(lines=0, chars=0, tables=0, items=0, links=0)
    t1 = time.time()
    for p, (m, v) in models.items():
        h = p.with_suffix(".hwpx")
        bad = package_checks(h)
        if not bad:
            try:
                msg = compare(m, v[0], v[1], h)
            except Exception as ex:  # a reader exception is a failure too
                msg = f"python-hwpx raised {type(ex).__name__}: {ex}"
            if msg:
                bad.append(msg)
        if bad:
            fails.append((p.name, bad))
        e = Expect(v[0], v[1])
        e.blocks(m["blocks"], False, 0)
        ls = e.finish()
        stats["lines"] += len(ls)
        stats["chars"] += len(e.chars)
        stats["tables"] += sum(1 for k in ls if k[0][0] == "T")
        stats["items"] += sum(1 for k in ls if k[0][0] == "L")
        stats["links"] += sum(len(k[3]) for k in ls)
    t_read = time.time() - t1
    for name, bad in fails[:5]:
        print(f"FAIL {name}:", *bad, sep="\n  ")
    print(f"oracle: python-hwpx {hwpx.__version__}: {n - len(fails)}/{n} random documents "
          f"({stats['lines']} paragraphs, {stats['tables']} tables, {stats['items']} list items, {stats['links']} links, "
          f"{stats['chars']} body characters) pass the package, schema, open-safety and id checks and read back equal "
          f"(write {t_write:.1f} s, python-hwpx {t_read:.1f} s)")
    return 1 if fails else 0


def fixture_dump(path: Path) -> str:
    """What python-hwpx reads from a committed fixture, as stable text."""
    lines, chars = read_actual(path)
    out = []
    for kind, pb, text, links in lines:
        out.append(json.dumps([list(kind) if kind[0] != "T" else [kind[0], kind[1], kind[2], kind[3],
                                                               [list(c) for c in kind[4]]],
                               pb, text, [list(x) for x in links]], ensure_ascii=False))
    looks = []
    for c, lk in breaks_follow(chars):
        key = json.dumps(lk, sort_keys=True, ensure_ascii=False)
        if looks and looks[-1][0] == key:
            looks[-1][1] += c
        else:
            looks.append([key, c])
    out += [json.dumps([json.loads(k), t], ensure_ascii=False) for k, t in looks]
    bad = package_checks(path)
    out.append(json.dumps({"package_checks": bad}, ensure_ascii=False))
    return "\n".join(out) + "\n"


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("bin")
    ap.add_argument("work")
    ap.add_argument("--n", type=int, default=1000)
    ap.add_argument("--seed", type=int, default=20261209)
    ap.add_argument("--fixtures")
    ap.add_argument("--record")
    a = ap.parse_args()
    try:
        import hwpx  # noqa: F401
    except ImportError:
        print("oracle: python-hwpx is not installed (pip install python-hwpx==7.3.1)")
        return 2
    work = Path(a.work)
    work.mkdir(parents=True, exist_ok=True)
    if a.fixtures or a.record:
        d = Path(a.fixtures or a.record)
        rc = 0
        for f in sorted(d.glob("demo-*.hwpx")):
            dump = fixture_dump(f)
            ref = f.with_suffix(".oracle.txt")
            if a.record:
                ref.write_text(dump, encoding="utf-8")
                print(f"recorded {ref.name}")
            elif not ref.exists() or ref.read_text(encoding="utf-8") != dump:
                print(f"DRIFT {f.name}: python-hwpx now reads it differently from {ref.name}")
                (work / ref.name).write_text(dump, encoding="utf-8")
                rc = 1
            else:
                print(f"oracle: {f.name} reads exactly as recorded in {ref.name}")
        return rc
    return run_random(a.bin, work, a.n, a.seed)


if __name__ == "__main__":
    sys.exit(main())
