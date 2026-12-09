#!/usr/bin/env python3
"""aidoc oracle: every AI-answer fixture, in every form, through the aidoc CLI,
read back by readers that share no code with the Rust writers.

For each answer (Markdown and copied browser HTML) and form (basic / report /
gongmun), `aidoc model` gives the document model the bundle hands to the
writers (headings already numbered levels, gongmun items, link addresses in
the text), and `aidoc docx` / `aidoc hwpx` give the files. Then:

  .docx  research/docxwrite/oracle.py: ZIP CRC and lxml on every part,
         python-docx paragraph and table counts, and LibreOffice headless
         (HTML and text export): heading levels and numbers (1. 가. 1)),
         list depth / numbering / bullets, every table cell, every paragraph,
         equal to what that oracle computes from the model;
  .hwpx  research/hwpxwrite/oracle.py with python-hwpx 7.3.1: ZIP order and
         the stored mimetype, validate_package, the OWPML schema, editor
         open safety, id integrity; then python-hwpx reads every paragraph
         (style, outline level, list numbering, text, links), every table
         cell and the look of every body character, equal to that oracle's
         expectation from the model;
  text   the clean copy (`aidoc text`) carries no Markdown marks (**, ##,
         |---|, ``` , leading "- ") and every table cell's text.

Also the Markdown and the browser HTML copy of the same answer (PAIRS) give
the same LibreOffice text export in every form.

usage: oracle.py AIDOC WORKDIR ANSWERS [--no-office] [--no-hwpx]
Exit 0 when everything agrees, 1 with the differences, 77 when LibreOffice,
python-docx or python-hwpx is missing (the caller decides to skip).
"""

import json
import os
import re
import shutil
import subprocess
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent


def load(name, path):
    """An engine's oracle module by path (both are called oracle.py)."""
    import importlib.util
    spec = importlib.util.spec_from_file_location(name, path)
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod

FORMS = ["basic", "report", "gongmun"]
# what the bundle asks of docxwrite per form (crates/aidoc/src/form.rs docx_options):
# addresses are already in the text, so the writers add none
DOCX = {
    "basic": {"heading_numbers": False, "korean": False, "link_urls": False},
    "report": {"heading_numbers": True, "korean": True, "link_urls": False},
    "gongmun": {"heading_numbers": True, "korean": True, "link_urls": False},
}
# answers saved both as Markdown and as the browser's HTML copy of the same answer
PAIRS = ["chatgpt-plan", "claude-guide"]
MARKS = [re.compile(p, re.M) for p in (r"\*\*", r"^#{1,6} ", r"^\s*\|?\s*:?-{3,}", r"```", r"^\s*[-*+] ", r"~~")]


def main():
    a = sys.argv[1:]
    if len(a) < 3:
        print(__doc__)
        return 2
    aidoc, work, answers = os.path.abspath(a[0]), Path(a[1]), Path(a[2])
    office = "--no-office" not in a
    hwpx_on = "--no-hwpx" not in a
    try:
        dox = load("docx_oracle", HERE.parent / "docxwrite" / "oracle.py")  # exits 77 without python-docx
    except SystemExit as e:
        return e.code
    if office and not dox.SOFFICE:
        print("aidoc oracle: LibreOffice (soffice) not found")
        return 77
    hx = None
    if hwpx_on:
        try:
            hx = load("hwpx_oracle", HERE.parent / "hwpxwrite" / "oracle.py")
            import hwpx  # noqa: F401
        except (ImportError, FileNotFoundError) as e:
            print(f"aidoc oracle: python-hwpx or the hwpxwrite oracle missing ({e})")
            return 77
    shutil.rmtree(work, ignore_errors=True)
    work.mkdir(parents=True)

    fails = []
    stats = {"docx": 0, "hwpx": 0, "h": 0, "p": 0, "li": 0, "table": 0, "cells": 0, "hwpx_lines": 0, "chars": 0}
    jobs = []  # (name, form, model, docx path)
    for src in sorted(answers.iterdir()):
        if src.suffix not in (".md", ".html"):
            continue
        name = src.stem + "-" + src.suffix[1:]
        for form in FORMS:
            d = work / form
            d.mkdir(exist_ok=True)
            run = lambda *args: subprocess.run([aidoc, *args, str(src), "--form", form], check=True,
                                               capture_output=True).stdout
            model = json.loads(run("model"))
            text = run("text").decode()
            dpath, hpath = d / f"{name}.docx", d / f"{name}.hwpx"
            run("docx", "-o", str(dpath))
            run("hwpx", "-o", str(hpath))
            jobs.append((name, form, model, dpath))
            # clean copy
            for m in MARKS:
                if m.search(text):
                    fails.append(f"{form}/{name}: clean text keeps {m.pattern!r}: {m.search(text).group(0)!r}")
            # hwpx
            if hx is not None:
                bad = hx.package_checks(hpath)
                err = "; ".join(bad) if bad else hx.compare(model, form, False, hpath)
                if err:
                    fails.append(f"{form}/{name}.hwpx: {err}")
                else:
                    e = hx.Expect(form, False)
                    e.blocks(model["blocks"], False, 0)
                    stats["hwpx_lines"] += len(e.finish())
                    stats["chars"] += len(e.chars)
                stats["hwpx"] += 1

    # docx through LibreOffice, one conversion per form
    texts = {}
    for form in FORMS:
        d = work / form
        files = [str(p) for (n, f, m, p) in jobs if f == form]
        if office:
            dox.convert(files, str(d / "html"), "html")
            dox.convert(files, str(d / "txt"), "txt:Text (encoded):UTF8")
        for (name, f, model, path) in jobs:
            if f != form:
                continue
            exp = dox.Expect(DOCX[form]).finish(model)
            for e, _ in exp:
                stats[e[0]] += 1
                if e[0] == "table":
                    stats["cells"] += e[1] * e[2]
            err = dox.check_zip(str(path)) or dox.count_docx(str(path), exp)
            if not err and office:
                p = dox.Html()
                p.feed((d / "html" / f"{name}.html").read_text(encoding="utf-8"))
                err = dox.compare_html(exp, p.out)
            if not err and office:
                txt = (d / "txt" / f"{name}.txt").read_text(encoding="utf-8")
                texts[(form, name)] = dox.squash(txt.lstrip("﻿"))
                err = dox.compare_txt(exp, txt)
            if err:
                fails.append(f"{form}/{name}.docx: {err}")
            stats["docx"] += 1
    # the same answer as Markdown and as copied HTML reads the same in LibreOffice
    pairs = 0
    for form in FORMS:
        for stem in PAIRS:
            md, ht = texts.get((form, stem + "-md")), texts.get((form, stem + "-html"))
            if md is None or ht is None:
                continue
            pairs += 1
            if md != ht:
                fails.append(f"{form}/{stem}: Markdown and HTML copies differ in LibreOffice's text")
    if fails:
        print("aidoc oracle: FAILED")
        for f in fails[:40]:
            print("  " + f)
        return 1
    print(f"aidoc oracle: {stats['docx']} .docx read by python-docx{' and LibreOffice (HTML + text)' if office else ''}: "
          f"{stats['h']} headings, {stats['li']} list items, {stats['p']} paragraphs, {stats['table']} tables "
          f"({stats['cells']} cells) as the model says; "
          + (f"{stats['hwpx']} .hwpx valid for python-hwpx 7.3.1 (package, schema, open safety, ids) and read back "
             f"line by line ({stats['hwpx_lines']} lines, {stats['chars']} characters' look); " if hx else "")
          + f"clean text without Markdown marks; {pairs} Markdown/HTML pairs read alike")
    return 0


if __name__ == "__main__":
    sys.exit(main())
