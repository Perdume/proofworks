#!/usr/bin/env python3
# Build an oracle corpus for the editorconfig resolver using the OFFICIAL Python
# core (editorconfig v0.17.1) as the runnable reference. Emits a self-contained
# Rust test file (no JSON dep): crates/ecfg/tests/corpus.rs.
import os, tempfile, shutil, editorconfig

CASES = []  # each: (label, {relpath: text}, target_rel)

def C(label, files, target):
    CASES.append((label, files, target))

ROOT = "root=true\n"
# ---- glob: * ----
C("star_basic", {".editorconfig": ROOT+"[a*e.c]\nk=v\n[*]\nc=1\n"}, "ace.c")
C("star_zero", {".editorconfig": ROOT+"[a*e.c]\nk=v\n"}, "ae.c")
C("star_over_slash", {".editorconfig": ROOT+"[a*e.c]\nk=v\n[*]\nc=1\n"}, "a/e.c")
C("star_bar", {".editorconfig": ROOT+"[Bar/*]\nb=1\n[*]\nc=1\n"}, "Bar/x")
C("star_bar_deep", {".editorconfig": ROOT+"[Bar/*]\nb=1\n"}, "Bar/x/y")
# ---- ** ----
C("sstar_slash", {".editorconfig": ROOT+"[a/**/z]\nk=v\n"}, "a/b/c/z")
C("sstar_direct", {".editorconfig": ROOT+"[a/**/z]\nk=v\n"}, "a/z")
C("sstar_any", {".editorconfig": ROOT+"[**.c]\nk=v\n"}, "a/b/c.c")
# ---- ? ----
C("question", {".editorconfig": ROOT+"[a?c]\nk=v\n"}, "abc")
C("question_slash", {".editorconfig": ROOT+"[a?c]\nk=v\n[*]\nc=1\n"}, "a/c")
# ---- brackets ----
C("bracket_set", {".editorconfig": ROOT+"[[abc].c]\nk=v\n[*]\nc=1\n"}, "b.c")
C("bracket_neg", {".editorconfig": ROOT+"[[!abc].c]\nk=v\n[*]\nc=1\n"}, "d.c")
C("bracket_neg_hit", {".editorconfig": ROOT+"[[!abc].c]\nk=v\n[*]\nc=1\n"}, "a.c")
C("bracket_range", {".editorconfig": ROOT+"[[a-c].c]\nk=v\n[*]\nc=1\n"}, "b.c")
C("bracket_slash_literal", {".editorconfig": ROOT+"[[a/b].c]\nk=v\n[*]\nc=1\n"}, "x.c")
# ---- braces ----
C("brace_alt1", {".editorconfig": ROOT+"[*.{js,py}]\nk=v\n[*]\nc=1\n"}, "a.js")
C("brace_alt2", {".editorconfig": ROOT+"[*.{js,py}]\nk=v\n[*]\nc=1\n"}, "a.py")
C("brace_alt_miss", {".editorconfig": ROOT+"[*.{js,py}]\nk=v\n[*]\nc=1\n"}, "a.rb")
C("brace_literal_single", {".editorconfig": ROOT+"[{single}.c]\nk=v\n[*]\nc=1\n"}, "{single}.c")
C("brace_literal_single_miss", {".editorconfig": ROOT+"[{single}.c]\nk=v\n[*]\nc=1\n"}, "single.c")
C("brace_empty", {".editorconfig": ROOT+"[{}.c]\nk=v\n[*]\nc=1\n"}, "{}.c")
C("brace_three", {".editorconfig": ROOT+"[a{b,c,d}e]\nk=v\n"}, "ace")
# ---- numeric range ----
C("num_in", {".editorconfig": ROOT+"[f{1..10}.c]\nk=v\n[*]\nc=1\n"}, "f5.c")
C("num_edge", {".editorconfig": ROOT+"[f{1..10}.c]\nk=v\n[*]\nc=1\n"}, "f10.c")
C("num_over", {".editorconfig": ROOT+"[f{1..10}.c]\nk=v\n[*]\nc=1\n"}, "f11.c")
C("num_leading_zero", {".editorconfig": ROOT+"[f{1..10}.c]\nk=v\n[*]\nc=1\n"}, "f05.c")
C("num_neg", {".editorconfig": ROOT+"[f{-2..2}.c]\nk=v\n[*]\nc=1\n"}, "f-1.c")
C("num_reverse", {".editorconfig": ROOT+"[f{3..1}.c]\nk=v\n[*]\nc=1\n"}, "f2.c")
C("num_big", {".editorconfig": ROOT+"[f{1..100}.c]\nk=v\n[*]\nc=1\n"}, "f99.c")
# ---- escaping ----
C("escape_star", {".editorconfig": ROOT+"[a\\*b]\nk=v\n[*]\nc=1\n"}, "a*b")
C("escape_star_miss", {".editorconfig": ROOT+"[a\\*b]\nk=v\n[*]\nc=1\n"}, "axb")
C("escape_close_brace", {".editorconfig": ROOT+"[a\\}b]\nk=v\n[*]\nc=1\n"}, "a}b")
C("escape_plain", {".editorconfig": ROOT+"[a\\xb]\nk=v\n[*]\nc=1\n"}, "axb")
# ---- anchoring with / ----
C("anchor_mid", {".editorconfig": ROOT+"[lib/*.js]\nk=v\n[*]\nc=1\n"}, "lib/a.js")
C("anchor_mid_deep", {".editorconfig": ROOT+"[lib/*.js]\nk=v\n[*]\nc=1\n"}, "lib/sub/a.js")
C("anchor_lead", {".editorconfig": ROOT+"[/root.js]\nk=v\n[*]\nc=1\n"}, "root.js")
C("anchor_lead_miss", {".editorconfig": ROOT+"[/root.js]\nk=v\n[*]\nc=1\n"}, "sub/root.js")
C("noslash_anydir", {".editorconfig": ROOT+"[*.js]\nk=v\n"}, "deep/sub/a.js")
# ---- properties ----
C("name_lower", {".editorconfig": ROOT+"[*]\nIndent_Style=Space\n"}, "a")
C("val_lower_known", {".editorconfig": ROOT+"[*]\nend_of_line=CRLF\n"}, "a")
C("val_keep_unknown", {".editorconfig": ROOT+"[*]\nfoo=BarBaz\n"}, "a")
C("indent_tab", {".editorconfig": ROOT+"[*]\nindent_style=tab\n"}, "a")
C("tabwidth_from_indent", {".editorconfig": ROOT+"[*]\nindent_size=4\n"}, "a")
C("indent_tab_width", {".editorconfig": ROOT+"[*]\nindent_size=tab\ntab_width=8\n"}, "a")
C("empty_value", {".editorconfig": ROOT+'[*]\nkey=""\n'}, "a")
C("comment_strip", {".editorconfig": ROOT+"[*]\nkey=value # comment\n"}, "a")
C("comment_semicolon", {".editorconfig": ROOT+"[*]\nkey=value ; c\n"}, "a")
C("hash_nospace_keep", {".editorconfig": ROOT+"[*]\nkey=val#ue\n"}, "a")
C("dup_last_wins", {".editorconfig": ROOT+"[*]\nk=1\nk=2\n"}, "a")
C("two_sections", {".editorconfig": ROOT+"[*]\nk=1\n[*.c]\nk=2\n"}, "a.c")
C("two_sections_order", {".editorconfig": ROOT+"[*.c]\nk=2\n[*]\nk=1\n"}, "a.c")
C("colon_sep", {".editorconfig": ROOT+"[*]\nindent_style:space\n"}, "a")
# ---- root / filetree ----
C("nested_override", {".editorconfig": ROOT+"[*]\nk=top\nindent_size=2\n",
                      "sub/.editorconfig": "[*]\nk=sub\n"}, "sub/a")
C("root_stops", {".editorconfig": "[*]\nk=top\n",
                 "sub/.editorconfig": ROOT+"[*]\nk=sub\n"}, "sub/a")
C("no_root_walks", {".editorconfig": "[*]\ntop=1\n",
                    "sub/.editorconfig": "[*]\nbot=1\n"}, "sub/a")
C("root_only_before_section", {".editorconfig": "[*]\nroot=true\nk=1\n"}, "sub/a")
C("deep_walk", {".editorconfig": ROOT+"[*]\na=1\n",
                "x/.editorconfig": "[*]\nb=2\n",
                "x/y/.editorconfig": "[*]\nc=3\n"}, "x/y/f")
C("bom_header", {".editorconfig": "\ufeff"+ROOT+"[*]\nk=1\n"}, "a")
C("utf8_section", {".editorconfig": ROOT+"[中文.txt]\nk=v\n[*]\nc=1\n"}, "中文.txt")
C("case_sensitive_name", {".editorconfig": ROOT+"[Makefile]\nk=v\n[*]\nc=1\n"}, "Makefile")
C("case_sensitive_miss", {".editorconfig": ROOT+"[Makefile]\nk=v\n[*]\nc=1\n"}, "makefile")

import re, random

HERE = os.path.dirname(os.path.abspath(__file__))
REPO = os.path.normpath(os.path.join(HERE, "..", "..", ".."))
# Official editorconfig-core-test fixtures at the commit pinned in
# scripts/oracle-pins.env (SUITE_EC_CORE); fetch.sh checks them out here.
SUITE = os.path.join(HERE, "core-test")

def load_suite():
    """Fold in the official editorconfig-core-test fixtures (glob + properties)."""
    import glob as _g
    for sub in ("glob", "properties"):
        cm = os.path.join(SUITE, sub, "CMakeLists.txt")
        if not os.path.exists(cm):
            raise SystemExit("missing %s: run research/round24/ec/fetch.sh first" % cm)
        txt = open(cm, encoding="utf-8").read()
        # join continuation lines, then match new_ec_test / _multiline (skip _version)
        for m in re.finditer(r'new_ec_test(_multiline)?\(\s*(\S+)\s+(\S+)\s+(\S+)\s+"', txt, re.S):
            ecfile, qpath = m.group(3), m.group(4)
            if qpath.startswith('/') or '..' in qpath:
                continue
            inp = os.path.join(SUITE, sub, ecfile)
            if not os.path.exists(inp):
                continue
            text = open(inp, encoding="utf-8").read()
            CASES.append(("suite_%s_%s" % (sub, m.group(2)), {".editorconfig": text}, qpath))

def fuzz(n=350, seed=1234):
    rng = random.Random(seed)
    segs = ["a","b","c","x","y","foo","bar","1","2","9","test","main"]
    exts = ["c","js","py","txt","rs","md"]
    def pattern():
        parts = []
        k = rng.randint(1, 4)
        for _ in range(k):
            r = rng.random()
            if r < 0.22: parts.append("*")
            elif r < 0.34: parts.append("**")
            elif r < 0.44: parts.append("?")
            elif r < 0.56: parts.append("[" + "".join(rng.sample("abcxyz0129", rng.randint(1,3))) + "]")
            elif r < 0.64: parts.append("[!" + "".join(rng.sample("abcxyz", rng.randint(1,2))) + "]")
            elif r < 0.72: parts.append("[a-z]")
            elif r < 0.82: parts.append("{" + ",".join(rng.sample(exts, rng.randint(2,3))) + "}")
            elif r < 0.90: parts.append("{%d..%d}" % (rng.randint(0,5), rng.randint(5,20)))
            else: parts.append(rng.choice(segs))
        pat = "".join(parts)
        if rng.random() < 0.35:  # add a path component
            pat = rng.choice(segs) + "/" + pat
        if rng.random() < 0.3:
            pat = pat + "." + rng.choice(exts)
        return pat
    def qpath():
        depth = rng.randint(0, 3)
        comps = [rng.choice(segs) for _ in range(depth)]
        leaf = rng.choice(segs)
        if rng.random() < 0.6:
            leaf += "." + rng.choice(exts)
        if rng.random() < 0.15:
            leaf = str(rng.randint(0, 25))
        comps.append(leaf)
        return "/".join(comps)
    props = ["indent_style=space","indent_size=4","indent_size=tab","tab_width=8",
             "end_of_line=LF","charset=utf-8","trim_trailing_whitespace=true","custom=Yes"]
    for i in range(n):
        body = ["root=true"]
        for _ in range(rng.randint(1,4)):
            body.append("[%s]" % pattern())
            for _ in range(rng.randint(1,2)):
                body.append(rng.choice(props))
        CASES.append(("fuzz_%d" % i, {".editorconfig": "\n".join(body)+"\n"}, qpath()))

def run():
    # Fixed, deterministic base so the recorded absolute paths are stable across
    # runs AND identical to what the Python core actually matched against.
    out_rows = []
    skipped = 0
    base = "/tmp/ecbase"
    shutil.rmtree(base, ignore_errors=True)
    os.makedirs(base, exist_ok=True)
    for i,(label, files, target) in enumerate(CASES):
        d = os.path.join(base, "c%d" % i)
        try:
            for rel, text in files.items():
                p = os.path.join(d, rel)
                os.makedirs(os.path.dirname(p), exist_ok=True)
                with open(p, "w", encoding="utf-8") as f:
                    f.write(text)
            tp = os.path.join(d, target)
            if os.path.dirname(target):
                os.makedirs(os.path.dirname(tp), exist_ok=True)
            props = editorconfig.get_properties(tp)
        except Exception:
            skipped += 1
            continue
        # Record the REAL absolute paths Python resolved against.
        conf = [(os.path.join(d, rel), text) for rel, text in files.items()]
        out_rows.append((label, conf, tp, list(props.items())))
    print("generated", len(out_rows), "cases;", skipped, "skipped (python raised)")
    return out_rows

def rs(s):
    return '"' + s.replace("\\","\\\\").replace('"','\\"').replace("\n","\\n") + '"'

load_suite()
fuzz(650, seed=1234)
fuzz(250, seed=99)
rows = run()
lines = []
lines.append("// AUTO-GENERATED by research/round24/ec/gen.py from the official")
lines.append("// editorconfig Python core v0.17.1. Do not edit by hand.")
lines.append("pub struct Case {")
lines.append("    pub label: &'static str,")
lines.append("    pub configs: &'static [(&'static str, &'static str)],")
lines.append("    pub target: &'static str,")
lines.append("    pub expected: &'static [(&'static str, &'static str)],")
lines.append("}")
lines.append("pub const CORPUS: &[Case] = &[")
for label, conf, target, props in rows:
    cfg = ", ".join("(%s, %s)" % (rs(p), rs(t)) for p,t in conf)
    exp = ", ".join("(%s, %s)" % (rs(k), rs(v)) for k,v in props)
    lines.append("    Case { label: %s, configs: &[%s], target: %s, expected: &[%s] }," % (rs(label), cfg, rs(target), exp))
lines.append("];")
OUT = os.path.join(REPO, "crates", "ecfg", "tests", "corpus.rs")
os.makedirs(os.path.dirname(OUT), exist_ok=True)
with open(OUT,"w",encoding="utf-8") as f:
    f.write("\n".join(lines)+"\n")
print("wrote", len(rows), "cases to crates/ecfg/tests/corpus.rs")
# show a few expected outputs for sanity
for label, conf, target, props in rows[:6]:
    print(" ", label, target, "->", props)
