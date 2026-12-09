#!/usr/bin/env python3
"""Build the secretmask web app into two single-file pages.

    python3 apps/secretmask/build.py            build dist/secretmask.html and dist/secretmask.artifact.html
    python3 apps/secretmask/build.py --check    check the committed dist against the sources

The pages inline everything: style.css, glue.js, app.js and the WebAssembly
engine (crates/secretmask built for wasm32-unknown-unknown, custom sections stripped)
as base64. dist/secretmask.html carries a Content-Security-Policy that forbids every
network request; dist/secretmask.artifact.html is the same page without it, for the
Claude artifact viewer.

--check does not rebuild the engine bytes, because rustc versions differ in
their output. It checks instead that
  * both committed pages are exactly what these sources produce around the
    engine they embed (so app.js, style.css, glue.js and index.html are current),
  * the source digest recorded in the page matches crates/secretmask today
    (so the module was rebuilt after its last change),
  * the pages fit the 1.5 MB budget,
  * and, when the recorded rustc is the one installed, the embedded engine is
    byte for byte the one this checkout builds.
A change in an engine crate it builds on (crates/secretscan for secrets,
crates/kpii for personal data) only warns and skips the byte comparison: the
page keeps working with the older copy until secretmask rebuilds it, so a
change there never turns another crate's verification red.
"""
import base64
import hashlib
import pathlib
import re
import subprocess
import sys

ROOT = pathlib.Path(__file__).resolve().parents[2]
APP = ROOT / "apps" / "secretmask"
SRC = APP / "src"
DIST = APP / "dist"
WASM = ROOT / "target" / "wasm32-unknown-unknown" / "release" / "secretmask.wasm"
BUDGET = 1_500_000

CSP = (
    '<meta http-equiv="Content-Security-Policy" content="default-src \'none\'; '
    "script-src 'unsafe-inline' 'wasm-unsafe-eval'; style-src 'unsafe-inline'; "
    'img-src data: blob:; worker-src blob:">'
)
ENGINE = ("crates/secretmask",)
SUPPORT = {"secretscan": ("crates/secretscan",), "kpii": ("crates/kpii",)}
STAMP = re.compile(
    r"<!-- secretmask build: engine (?P<engine>[0-9a-f]{64}) "
    r"secretscan (?P<secretscan>[0-9a-f]{64}) kpii (?P<kpii>[0-9a-f]{64}) "
    r"rustc (?P<rustc>[^ ]+) -->"
)
B64 = re.compile(r'const SECRETMASK_WASM_B64 = "([A-Za-z0-9+/=]*)";')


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
        ["cargo", "build", "-q", "--release", "--target", "wasm32-unknown-unknown", "-p", "secretmask", "--lib"],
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


def page(wasm_b64, stamp, standalone):
    html = (SRC / "index.html").read_text(encoding="utf-8")
    parts = {
        "<!--CSP-->": CSP if standalone else "",
        "/*STYLE*/": (SRC / "style.css").read_text(encoding="utf-8"),
        "/*GLUE*/": (SRC / "glue.js").read_text(encoding="utf-8"),
        "/*SCRIPT*/": f'const SECRETMASK_WASM_B64 = "{wasm_b64}";\n'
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
    support = " ".join(f"{name} {digest(dirs)}" for name, dirs in SUPPORT.items())
    return f"<!-- secretmask build: engine {digest(ENGINE)} {support} rustc {rustc} -->"


def outputs(wasm_b64, stamp):
    return {
        DIST / "secretmask.html": page(wasm_b64, stamp, True),
        DIST / "secretmask.artifact.html": page(wasm_b64, stamp, False),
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
    for name in ("secretmask.html", "secretmask.artifact.html"):
        p = DIST / name
        if not p.exists():
            sys.exit(f"missing {p.relative_to(ROOT)}: run python3 apps/secretmask/build.py")
        pages[name] = p.read_text(encoding="utf-8")
        if p.stat().st_size > BUDGET:
            bad.append(f"{name} is {p.stat().st_size:,} bytes, over the {BUDGET:,} byte budget")
    text = pages["secretmask.html"]
    m = STAMP.search(text)
    w = B64.search(text)
    if not m or not w:
        sys.exit("dist/secretmask.html has no build stamp or engine: run python3 apps/secretmask/build.py")
    b64 = w.group(1)
    want = outputs(b64, m.group(0))
    for path, html in want.items():
        if pages[path.name] != html:
            bad.append(f"{path.name} differs from what apps/secretmask/src builds")
    if m.group("engine") != digest(ENGINE):
        bad.append("crates/secretmask changed since the page was built")
    stale = [name for name, dirs in SUPPORT.items() if m.group(name) != digest(dirs)]
    for name in stale:
        print(f"warning: crates/{name} changed since the page was built (the page keeps the older copy)")
    local = rustc_version()
    if stale:
        print("note: engine bytes not compared (an engine crate changed since the build)")
    elif m.group("rustc") == local and not bad:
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
        sys.exit("rebuild with: python3 apps/secretmask/build.py")
    sizes = ", ".join(f"{k} {len(v.encode()):,} B" for k, v in pages.items())
    print(f"dist check ok ({sizes})")


if __name__ == "__main__":
    if sys.argv[1:] == ["--check"]:
        check()
    elif sys.argv[1:]:
        sys.exit(__doc__)
    else:
        build()
