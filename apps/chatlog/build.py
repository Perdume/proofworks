#!/usr/bin/env python3
"""Build the chatlog web app into two single-file pages.

    python3 apps/chatlog/build.py            build dist/chatlog.html and dist/chatlog.artifact.html
    python3 apps/chatlog/build.py --check    check the committed dist against the sources

The pages inline everything: style.css, glue.js, app.js, the sample chat
(tests/fixtures/pc-ko.txt, synthetic) and the WebAssembly engine
(crates/chatlog built for wasm32-unknown-unknown, custom sections stripped) as
base64. dist/chatlog.html carries a Content-Security-Policy that
forbids every network request; dist/chatlog.artifact.html is the same page
without it, for the Claude artifact viewer.

--check does not rebuild the engine bytes, because rustc versions differ in
their output. It checks instead that
  * both committed pages are exactly what these sources produce around the
    engine they embed (so app.js, style.css, glue.js and index.html are current),
  * the engine source digest recorded in the page matches crates/chatlog
    today (so the engine was rebuilt after its last change),
  * the pages fit the 1.5 MB budget,
  * and, when the recorded rustc is the one installed, the embedded engine is
    byte for byte the one this checkout builds.
A change in the engines it bundles (ooxml, zipkit, hanenc, kpii) only warns:
the page keeps working with the older copy, and the Node test still holds it to
golden.json.
"""
import base64
import json
import hashlib
import pathlib
import re
import subprocess
import sys

ROOT = pathlib.Path(__file__).resolve().parents[2]
APP = ROOT / "apps" / "chatlog"
SRC = APP / "src"
DIST = APP / "dist"
WASM = ROOT / "target" / "wasm32-unknown-unknown" / "release" / "chatlog.wasm"
BUDGET = 1_500_000

CSP = (
    '<meta http-equiv="Content-Security-Policy" content="default-src \'none\'; '
    "script-src 'unsafe-inline' 'wasm-unsafe-eval'; style-src 'unsafe-inline'; "
    'img-src data: blob:; worker-src blob:">'
)
ENGINE = ("crates/chatlog",)
SUPPORT = ("crates/kakaolog", "crates/ooxml", "crates/zipkit", "crates/hanenc", "crates/kpii")
STAMP = re.compile(
    r"<!-- chatlog build: engine (?P<engine>[0-9a-f]{64}) deps (?P<deps>[0-9a-f]{64}) "
    r"rustc (?P<rustc>[^ ]+) -->"
)
B64 = re.compile(r'const CHATLOG_WASM_B64 = "([A-Za-z0-9+/=]*)";')


def digest(dirs):
    """sha256 over the Cargo.toml and src/ files of the crates, path-sorted."""
    h = hashlib.sha256()
    for d in dirs:
        base = ROOT / d
        files = [base / "Cargo.toml"] + sorted(p for p in (base / "src").rglob("*") if p.is_file())
        for p in files:
            rel = p.relative_to(ROOT).as_posix()
            data = p.read_bytes().replace(b"\r\n", b"\n")
            h.update(rel.encode() + b"\0" + str(len(data)).encode() + b"\0" + data)
    return h.hexdigest()


def rustc_version():
    out = subprocess.run(["rustc", "--version"], capture_output=True, text=True, check=True).stdout
    return out.split()[1]


def build_wasm():
    subprocess.run(
        ["cargo", "build", "-q", "--release", "--target", "wasm32-unknown-unknown", "-p", "chatlog", "--lib"],
        cwd=ROOT,
        check=True,
    )
    return strip(WASM.read_bytes())


def leb(b, i):
    r = s = 0
    while True:
        x = b[i]
        i += 1
        r |= (x & 0x7F) << s
        s += 7
        if x < 0x80:
            return r, i


def strip(wasm):
    """Drop custom sections (names, producers, target features)."""
    assert wasm[:8] == b"\0asm\1\0\0\0", "not a wasm module"
    out = bytearray(wasm[:8])
    i = 8
    while i < len(wasm):
        start = i
        sid = wasm[i]
        n, j = leb(wasm, i + 1)
        i = j + n
        if sid != 0:
            out += wasm[start:i]
    return bytes(out)


def sample():
    """The synthetic sample chat as a JS string literal."""
    text = (APP / "tests" / "fixtures" / "pc-ko.txt").read_text(encoding="utf-8").lstrip("\ufeff")
    return json.dumps(text, ensure_ascii=False).replace("</", "<\\/")


def page(wasm_b64, stamp, standalone):
    html = (SRC / "index.html").read_text(encoding="utf-8")
    parts = {
        "<!--CSP-->": CSP if standalone else "",
        "/*STYLE*/": (SRC / "style.css").read_text(encoding="utf-8"),
        "/*GLUE*/": (SRC / "glue.js").read_text(encoding="utf-8"),
        "/*SCRIPT*/": f'const CHATLOG_WASM_B64 = "{wasm_b64}";\n'
        + f"const CHATLOG_SAMPLE = {sample()};\n"
        + (SRC / "app.js").read_text(encoding="utf-8"),
    }
    for key, value in parts.items():
        assert html.count(key) == 1, f"index.html must contain {key} once"
        # inline code must not close its own element early
        assert "</script" not in value.lower() and "</style" not in value.lower(), key
        html = html.replace(key, value)
    # the artifact server refuses a literal U+FFFD; write "\\uFFFD" in JS instead
    assert "\ufffd" not in html, "U+FFFD in the page sources"
    assert html.startswith("<!DOCTYPE html>\n")
    html = html.replace("<!DOCTYPE html>\n", "<!DOCTYPE html>\n" + stamp + "\n", 1)
    return html.replace("\r\n", "\n")


def stamp_for(rustc):
    return f"<!-- chatlog build: engine {digest(ENGINE)} deps {digest(SUPPORT)} rustc {rustc} -->"


def outputs(wasm_b64, stamp):
    return {
        DIST / "chatlog.html": page(wasm_b64, stamp, True),
        DIST / "chatlog.artifact.html": page(wasm_b64, stamp, False),
    }


def build():
    wasm = build_wasm()
    b64 = base64.b64encode(wasm).decode()
    DIST.mkdir(exist_ok=True)
    for path, html in outputs(b64, stamp_for(rustc_version())).items():
        path.write_text(html, encoding="utf-8", newline="\n")
        size = path.stat().st_size
        print(f"{path.relative_to(ROOT)}: {size:,} bytes (engine {len(wasm):,} bytes)")
        if size > BUDGET:
            sys.exit(f"{path.name} is over the {BUDGET:,} byte budget")


def check():
    bad = []
    pages = {}
    for name in ("chatlog.html", "chatlog.artifact.html"):
        p = DIST / name
        if not p.exists():
            sys.exit(f"missing {p.relative_to(ROOT)}: run python3 apps/chatlog/build.py")
        pages[name] = p.read_text(encoding="utf-8")
        if p.stat().st_size > BUDGET:
            bad.append(f"{name} is {p.stat().st_size:,} bytes, over the {BUDGET:,} byte budget")
    text = pages["chatlog.html"]
    m = STAMP.search(text)
    w = B64.search(text)
    if not m or not w:
        sys.exit("dist/chatlog.html has no build stamp or engine: run python3 apps/chatlog/build.py")
    b64 = w.group(1)
    want = outputs(b64, m.group(0))
    for path, html in want.items():
        if pages[path.name] != html:
            bad.append(f"{path.name} differs from what apps/chatlog/src builds")
    if m.group("engine") != digest(ENGINE):
        bad.append("crates/chatlog changed since the page was built")
    if m.group("deps") != digest(SUPPORT):
        print("warning: ooxml, zipkit, hanenc or kpii changed since the page was built (the page keeps the older copy)")
    local = rustc_version()
    if m.group("rustc") == local and not bad:
        fresh = base64.b64encode(build_wasm()).decode()
        if fresh != b64:
            bad.append(f"the embedded engine is not what rustc {local} builds from these sources")
        else:
            print(f"embedded engine matches a fresh rustc {local} build byte for byte")
    elif m.group("rustc") != local:
        print(f"note: page built with rustc {m.group('rustc')}, this is {local}: engine bytes not compared")
    if bad:
        for b in bad:
            print("FAIL " + b)
        sys.exit("rebuild with: python3 apps/chatlog/build.py")
    sizes = ", ".join(f"{k} {len(v.encode()):,} B" for k, v in pages.items())
    print(f"dist check ok ({sizes})")


if __name__ == "__main__":
    if sys.argv[1:] == ["--check"]:
        check()
    elif sys.argv[1:]:
        sys.exit(__doc__)
    else:
        build()
