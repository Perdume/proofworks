#!/usr/bin/env python3
"""Build the doccompare app: one HTML file with the CSS, the JS, the WASM engine (base64)
and the two example documents inside, in two editions.

  dist/doccompare.html           stand-alone: a Content-Security-Policy that forbids every
                                 network request; works from file://
  dist/doccompare.artifact.html  the same page without the CSP meta (the artifact viewer sets
                                 its own); saves through its downloads capability

  build.py            build the WASM (cargo, release, symbols stripped) and both pages
  build.py --check    rebuild both pages from src/ around the WASM already in dist/ and fail if
                      they differ (dist must be committed fresh)
"""
import base64, os, re, subprocess, sys

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.normpath(os.path.join(HERE, '..', '..'))
SRC, DIST = os.path.join(HERE, 'src'), os.path.join(HERE, 'dist')
DATA = os.path.join(ROOT, 'crates', 'doccompare', 'tests', 'data')
CSP = ('<meta http-equiv="Content-Security-Policy" content="default-src \'none\'; script-src \'unsafe-inline\' '
       '\'wasm-unsafe-eval\'; style-src \'unsafe-inline\'; img-src data: blob:; worker-src blob:">')
BUDGET = 1_500_000
# The example: a service contract as Word (articles numbered automatically) and its revision
# as a Hangul .hwp file.
EXAMPLES = (('contract-v1-numbered.docx', '용역계약서(1차안).docx'), ('contract-v2.hwp', '용역계약서(수정안).hwp'))


def read(name):
    return open(os.path.join(SRC, name), encoding='utf-8').read()


def wasm_from_cargo():
    # opt-level z with one codegen unit: 9% smaller than s since the PDF readers came in
    env = dict(os.environ, CARGO_PROFILE_RELEASE_STRIP='symbols', CARGO_PROFILE_RELEASE_LTO='fat',
               CARGO_PROFILE_RELEASE_OPT_LEVEL='z', CARGO_PROFILE_RELEASE_CODEGEN_UNITS='1',
               CARGO_PROFILE_RELEASE_PANIC='abort')
    subprocess.run(['cargo', 'build', '-q', '--release', '-p', 'doccompare', '--lib', '--target', 'wasm32-unknown-unknown'],
                   cwd=ROOT, env=env, check=True)
    return open(os.path.join(ROOT, 'target', 'wasm32-unknown-unknown', 'release', 'doccompare.wasm'), 'rb').read()


def wasm_from_dist():
    html = open(os.path.join(DIST, 'doccompare.html'), encoding='utf-8').read()
    return base64.b64decode(re.search(r"const WASM_B64 = '([A-Za-z0-9+/=]+)'", html).group(1))


def pages(wasm):
    js = read('app.js').replace('__WASM_B64__', base64.b64encode(wasm).decode())
    for side, (src, shown) in zip('AB', EXAMPLES):
        data = open(os.path.join(DATA, src), 'rb').read()
        js = js.replace(f'__EXAMPLE_{side}_NAME__', shown).replace(f'__EXAMPLE_{side}_B64__', base64.b64encode(data).decode())
    js = read('glue.js') + '\n' + js
    page = read('index.html').replace('/*STYLE*/', read('style.css')).replace('/*SCRIPT*/', js)
    return page.replace('<!--CSP-->', CSP), page.replace('<!--CSP-->\n', '')


def main():
    check = '--check' in sys.argv
    wasm = wasm_from_dist() if check else wasm_from_cargo()
    alone, artifact = pages(wasm)
    out = {'doccompare.html': alone, 'doccompare.artifact.html': artifact}
    for name, text in out.items():
        path = os.path.join(DIST, name)
        size = len(text.encode())
        if size > BUDGET:
            sys.exit(f'doccompare app: {name} is {size} bytes, over the {BUDGET} byte budget')
        if check:
            if open(path, encoding='utf-8').read() != text:
                sys.exit(f'doccompare app: dist/{name} is stale; run apps/doccompare/build.py and commit dist/')
        else:
            os.makedirs(DIST, exist_ok=True)
            open(path, 'w', encoding='utf-8').write(text)
    if re.search(r'(src|href)\s*=\s*["\']?(https?:)?//', alone) or re.search(r'https?://', alone.replace('http-equiv', '')):
        sys.exit('doccompare app: the stand-alone page names an external address')
    print(f"doccompare app: {'dist is fresh' if check else 'built'}: doccompare.html {len(alone.encode()):,} B, "
          f"doccompare.artifact.html {len(artifact.encode()):,} B (WASM {len(wasm):,} B, budget {BUDGET:,} B)")


main()
