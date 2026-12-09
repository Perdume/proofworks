#!/usr/bin/env python3
"""Build the panelassign app: one HTML file with the CSS, the JS and the WASM engine (base64)
inside, in two editions.

  dist/panelassign.html           stand-alone: a Content-Security-Policy that forbids every
                               network request; works from file://
  dist/panelassign.artifact.html  the same page without the CSP meta (the artifact viewer sets
                               its own); saves through its downloads capability

  build.py            build the WASM (cargo, release, size profile) and both pages
  build.py --check    rebuild both pages from src/ around the WASM already in dist/ and fail
                      if they differ (dist must be committed fresh), if the engine sources
                      (crates/panelassign) changed since the WASM was built, or
                      if a page is over 1.5 MB
"""
import base64, hashlib, os, re, subprocess, sys

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.normpath(os.path.join(HERE, '..', '..'))
SRC, DIST = os.path.join(HERE, 'src'), os.path.join(HERE, 'dist')
CSP = ('<meta http-equiv="Content-Security-Policy" content="default-src \'none\'; script-src \'unsafe-inline\' '
       '\'wasm-unsafe-eval\'; style-src \'unsafe-inline\'; img-src data: blob:; worker-src blob:">')
BUDGET = 1_500_000
# the assignment code: a change here means the WASM must be rebuilt
ENGINE = ('crates/panelassign', 'crates/choicealloc', 'crates/xlsxread', 'crates/ooxml', 'crates/zipkit', 'crates/hanenc', 'crates/hwpxwrite')
STAMP = re.compile(r'<!-- panelassign engine sources sha256 ([0-9a-f]{64}) -->')


def read(name):
    return open(os.path.join(SRC, name), encoding='utf-8').read()


def digest():
    h = hashlib.sha256()
    for d in ENGINE:
        base = os.path.join(ROOT, d)
        files = [os.path.join(base, 'Cargo.toml')]
        for dirpath, _, names in os.walk(os.path.join(base, 'src')):
            files += [os.path.join(dirpath, n) for n in names]
        for p in sorted(files):
            data = open(p, 'rb').read().replace(b'\r\n', b'\n')
            rel = os.path.relpath(p, ROOT).replace(os.sep, '/')
            h.update(rel.encode() + b'\0' + str(len(data)).encode() + b'\0' + data)
    return h.hexdigest()


def wasm_from_cargo():
    env = dict(os.environ, CARGO_PROFILE_RELEASE_STRIP='symbols', CARGO_PROFILE_RELEASE_LTO='fat',
               CARGO_PROFILE_RELEASE_PANIC='abort', CARGO_TARGET_DIR=os.path.join(ROOT, 'target', 'panelassign-dist'))
    subprocess.run(['cargo', 'build', '-q', '--release', '-p', 'panelassign', '--lib', '--target', 'wasm32-unknown-unknown'],
                   cwd=ROOT, env=env, check=True)
    return open(os.path.join(ROOT, 'target', 'panelassign-dist', 'wasm32-unknown-unknown', 'release', 'panelassign.wasm'), 'rb').read()


def wasm_from_dist():
    html = open(os.path.join(DIST, 'panelassign.html'), encoding='utf-8').read()
    m = STAMP.search(html)
    return base64.b64decode(re.search(r"const WASM_B64 = '([A-Za-z0-9+/=]+)'", html).group(1)), (m.group(1) if m else '')


def pages(wasm, stamp):
    b64 = base64.b64encode(wasm).decode()
    js = read('glue.js') + '\n' + read('app.js').replace('__WASM_B64__', b64)
    for part in (js, read('style.css')):
        assert '</script' not in part.lower() and '</style' not in part.lower(), 'inline code closes its element'
    page = read('index.html').replace('/*CSS*/', read('style.css')).replace('/*JS*/', js)
    assert '�' not in page, 'U+FFFD in the page sources (the artifact server refuses it)'
    page = page.replace('<!DOCTYPE html>\n', f'<!DOCTYPE html>\n<!-- panelassign engine sources sha256 {stamp} -->\n', 1)
    return page.replace('<!--CSP-->', CSP), page.replace('<!--CSP-->\n', '')


def main():
    check = '--check' in sys.argv
    if check:
        wasm, stamp = wasm_from_dist()
        if stamp != digest():
            sys.exit('panelassign app: crates/panelassign changed since dist/ was built; run apps/panelassign/build.py')
    else:
        wasm, stamp = wasm_from_cargo(), digest()
    alone, artifact = pages(wasm, stamp)
    out = {'panelassign.html': alone, 'panelassign.artifact.html': artifact}
    for name, text in out.items():
        path = os.path.join(DIST, name)
        size = len(text.encode())
        if size > BUDGET:
            sys.exit(f'panelassign app: {name} is {size} bytes, over the {BUDGET} byte budget')
        if check:
            if open(path, encoding='utf-8').read() != text:
                sys.exit(f'panelassign app: dist/{name} is stale; run apps/panelassign/build.py and commit dist/')
        else:
            os.makedirs(DIST, exist_ok=True)
            open(path, 'w', encoding='utf-8', newline='\n').write(text)
    if re.search(r'(src|href)\s*=\s*["\']https?:', alone) or 'http://' in alone.replace('http-equiv', '') or 'https://' in alone:
        sys.exit('panelassign app: the stand-alone page names an external address')
    print(f"panelassign app: {'dist is fresh' if check else 'built'}: panelassign.html {len(alone.encode()):,} B, "
          f"panelassign.artifact.html {len(artifact.encode()):,} B (WASM {len(wasm):,} B, budget {BUDGET:,} B)")


main()
