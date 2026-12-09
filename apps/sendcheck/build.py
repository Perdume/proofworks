#!/usr/bin/env python3
"""Build the sendcheck page: one HTML file with the engine (WebAssembly, base64),
the example workbook, the style and the script inside.

  dist/sendcheck.html           standalone: strict CSP, no address outside the file,
                                works from file:// without a network
  dist/sendcheck.artifact.html  the same page without the CSP meta, for the
                                artifact viewer (downloads go through its API)

usage:
  build.py [--wasm FILE] [--out DIR]   build (compiles the engine unless --wasm)
  build.py --check                     the committed dist was built from the
                                       current src (the engine is taken from it)
  build.py --extract-wasm HTML OUT     write the engine of a built page to OUT
"""
import argparse
import base64
import hashlib
import os
import re
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
SRC = os.path.join(HERE, "src")
DIST = os.path.join(HERE, "dist")
SAMPLE = os.path.join(ROOT, "research/sendcheck/cases/demo-mixed.xlsx")
BUDGET = 1_500_000
CSP = (
    '<meta http-equiv="Content-Security-Policy" content="default-src \'none\'; '
    "script-src 'unsafe-inline' 'wasm-unsafe-eval'; style-src 'unsafe-inline'; "
    'img-src data: blob:; worker-src blob:">'
)
# Size-first release build of the engine (the workspace profile is speed-first).
WASM_ENV = {
    "CARGO_PROFILE_RELEASE_OPT_LEVEL": "z",
    "CARGO_PROFILE_RELEASE_LTO": "fat",
    "CARGO_PROFILE_RELEASE_PANIC": "abort",
    "CARGO_PROFILE_RELEASE_STRIP": "true",
    "CARGO_PROFILE_RELEASE_CODEGEN_UNITS": "1",
}
TARGET_DIR = os.path.join(ROOT, "target/sendcheck-wasm")
WASM_OUT = os.path.join(TARGET_DIR, "wasm32-unknown-unknown/release/sendcheck.wasm")


def version():
    with open(os.path.join(ROOT, "crates/sendcheck/Cargo.toml")) as f:
        return re.search(r'^version = "([^"]+)"', f.read(), re.M).group(1)


def build_wasm():
    env = dict(os.environ, **WASM_ENV)
    subprocess.run(
        ["cargo", "build", "-q", "-p", "sendcheck", "--lib", "--release", "--target", "wasm32-unknown-unknown", "--target-dir", TARGET_DIR],
        cwd=ROOT, env=env, check=True,
    )
    with open(WASM_OUT, "rb") as f:
        return f.read()


def read(name):
    with open(os.path.join(SRC, name), encoding="utf-8") as f:
        return f.read()


def page(wasm, sample, standalone):
    html = read("index.html")
    script = read("app.js")
    style = read("style.css")
    if "</script" in script.lower() or "</style" in style.lower():
        raise SystemExit("build: app.js or style.css would close its own tag")
    tag = f"v{version()} · 엔진 {hashlib.sha256(wasm).hexdigest()[:12]}"
    parts = {
        "<!--CSP-->": CSP if standalone else "",
        "/*STYLE*/": style,
        "/*SCRIPT*/": script,
        "/*WASM*/": base64.b64encode(wasm).decode(),
        "/*SAMPLE*/": base64.b64encode(sample).decode(),
        "<!--VERSION-->": tag,
    }
    for k, v in parts.items():
        if html.count(k) != 1:
            raise SystemExit(f"build: placeholder {k} must appear once in index.html")
        html = html.replace(k, v)
    return html.encode("utf-8")


def extract_wasm(html_bytes):
    m = re.search(rb'<script type="application/octet-stream" id="engine">([A-Za-z0-9+/=\s]+)</script>', html_bytes)
    if not m:
        raise SystemExit("build: no engine in page")
    return base64.b64decode(m.group(1))


def write_all(wasm, out):
    with open(SAMPLE, "rb") as f:
        sample = f.read()
    os.makedirs(out, exist_ok=True)
    sizes = []
    for name, standalone in (("sendcheck.html", True), ("sendcheck.artifact.html", False)):
        body = page(wasm, sample, standalone)
        if len(body) > BUDGET:
            raise SystemExit(f"build: {name} is {len(body):,} bytes, over the {BUDGET:,} byte budget")
        with open(os.path.join(out, name), "wb") as f:
            f.write(body)
        sizes.append(f"{name} {len(body):,} bytes")
    print(f"build: engine {len(wasm):,} bytes (sha256 {hashlib.sha256(wasm).hexdigest()[:12]}), " + ", ".join(sizes) + f" -> {os.path.relpath(out, ROOT)}")


def check():
    """The committed pages equal a fresh build from src with their own engine."""
    with open(SAMPLE, "rb") as f:
        sample = f.read()
    bad = []
    for name, standalone in (("sendcheck.html", True), ("sendcheck.artifact.html", False)):
        path = os.path.join(DIST, name)
        with open(path, "rb") as f:
            committed = f.read()
        if page(extract_wasm(committed), sample, standalone) != committed:
            bad.append(name)
    if bad:
        raise SystemExit(f"build --check: {', '.join(bad)} not built from the current src (run apps/sendcheck/build.py)")
    print("build --check: dist pages match src (style, script, example, version)")


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--wasm")
    ap.add_argument("--out", default=DIST)
    ap.add_argument("--check", action="store_true")
    ap.add_argument("--extract-wasm", nargs=2, metavar=("HTML", "OUT"))
    a = ap.parse_args()
    if a.check:
        check()
    elif a.extract_wasm:
        with open(a.extract_wasm[0], "rb") as f:
            w = extract_wasm(f.read())
        with open(a.extract_wasm[1], "wb") as f:
            f.write(w)
    else:
        if a.wasm:
            with open(a.wasm, "rb") as f:
                wasm = f.read()
        else:
            wasm = build_wasm()
        write_all(wasm, a.out)


if __name__ == "__main__":
    main()
