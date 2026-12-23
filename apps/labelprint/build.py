#!/usr/bin/env python3
"""Build the labelprint app: one HTML file with the CSS, the JS and the WASM engine (base64)
inside, in two editions.

  dist/labelprint.html           stand-alone: a Content-Security-Policy that forbids every
                                 network request; works from file://; prints from the page
  dist/labelprint.artifact.html  the same page without the CSP meta (the artifact viewer sets
                                 its own and does not print); saves the printout through its
                                 downloads capability

  build.py            build the WASM (cargo, release, size profile) and both pages
  build.py --check    rebuild both pages from src/ around the WASM already in dist/ and fail
                      if they differ (dist must be committed fresh), if the engine sources
                      (crates/labelprint and the readers in ENGINE) changed since the WASM
                      was built, or if a page is over 1.5 MB
"""
import base64, hashlib, os, re, subprocess, sys

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.normpath(os.path.join(HERE, '..', '..'))
SRC, DIST = os.path.join(HERE, 'src'), os.path.join(HERE, 'dist')
CSP = ('<meta http-equiv="Content-Security-Policy" content="default-src \'none\'; script-src \'unsafe-inline\' '
       '\'wasm-unsafe-eval\'; style-src \'unsafe-inline\'; img-src data: blob:; worker-src blob:">')
BUDGET = 1_500_000
# the engine and the readers it uses: a change here means the WASM must be rebuilt
ENGINE = ('crates/labelprint', 'crates/xlsxread', 'crates/xlslegacy', 'crates/zipkit', 'crates/hanenc', 'crates/csvguard',
          'crates/jsonguard')
STAMP = re.compile(r'<!-- labelprint engine sources sha256 ([0-9a-f]{64}) -->')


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
               CARGO_PROFILE_RELEASE_PANIC='abort', CARGO_TARGET_DIR=os.path.join(ROOT, 'target', 'labelprint-dist'))
    subprocess.run(['cargo', 'build', '-q', '--release', '-p', 'labelprint', '--lib', '--target', 'wasm32-unknown-unknown'],
                   cwd=ROOT, env=env, check=True)
    return open(os.path.join(ROOT, 'target', 'labelprint-dist', 'wasm32-unknown-unknown', 'release', 'labelprint.wasm'), 'rb').read()


def wasm_from_dist():
    html = open(os.path.join(DIST, 'labelprint.html'), encoding='utf-8').read()
    m = STAMP.search(html)
    return base64.b64decode(re.search(r"const WASM_B64 = '([A-Za-z0-9+/=]+)'", html).group(1)), (m.group(1) if m else '')


def pages(wasm, stamp):
    b64 = base64.b64encode(wasm).decode()
    js = read('glue.js') + '\n' + read('app.js').replace('__WASM_B64__', b64)
    for part in (js, read('style.css')):
        assert '</script' not in part.lower() and '</style' not in part.lower(), 'inline code closes its element'
    page = read('index.html').replace('/*CSS*/', read('style.css')).replace('/*JS*/', js)
    assert '�' not in page, 'U+FFFD in the page sources (the artifact server refuses it)'
    page = page.replace('<!DOCTYPE html>\n', f'<!DOCTYPE html>\n<!-- labelprint engine sources sha256 {stamp} -->\n', 1)
    return page.replace('<!--CSP-->', CSP), page.replace('<!--CSP-->\n', '')


def main():
    check = '--check' in sys.argv
    if check:
        wasm, stamp = wasm_from_dist()
        if stamp != digest():
            sys.exit('labelprint app: the engine sources (crates/labelprint or a reader it uses) changed since dist/ was built; run apps/labelprint/build.py')
    else:
        wasm, stamp = wasm_from_cargo(), digest()
    alone, artifact = pages(wasm, stamp)
    out = {'labelprint.html': alone, 'labelprint.artifact.html': artifact}
    for name, text in out.items():
        path = os.path.join(DIST, name)
        size = len(text.encode())
        if size > BUDGET:
            sys.exit(f'labelprint app: {name} is {size} bytes, over the {BUDGET} byte budget')
        if check:
            if open(path, encoding='utf-8').read() != text:
                sys.exit(f'labelprint app: dist/{name} is stale; run apps/labelprint/build.py and commit dist/')
        else:
            os.makedirs(DIST, exist_ok=True)
            open(path, 'w', encoding='utf-8', newline='\n').write(text)
    if re.search(r'(src|href)\s*=\s*["\']https?:', alone) or 'http://' in alone.replace('http-equiv', '') or 'https://' in alone:
        sys.exit('labelprint app: the stand-alone page names an external address')
    print(f"labelprint app: {'dist is fresh' if check else 'built'}: labelprint.html {len(alone.encode()):,} B, "
          f"labelprint.artifact.html {len(artifact.encode()):,} B (WASM {len(wasm):,} B, budget {BUDGET:,} B)")


main()
