#!/usr/bin/env python3
"""Build the copycheck app: one HTML file with the CSS, the JS, the WASM engine (zlib-compressed,
base64) and an example class inside, in two editions.

  dist/copycheck.html           stand-alone: a Content-Security-Policy that forbids every
                                network request; works from file://
  dist/copycheck.artifact.html  the same page without the CSP meta (the artifact viewer sets
                                its own); saves through its downloads capability

  build.py            build the WASM (cargo, release, symbols stripped), compress it and build
                      both pages
  build.py --check    rebuild both pages from src/ around the compressed WASM already in dist/
                      (taken as it is, never compressed again) and fail if they differ (dist
                      must be committed fresh)

The engine is 1.06 MB, 1.42 MB as base64: over the 1.5 MB page budget with the page around it.
Compressed (zlib, level 9) it is 0.45 MB; the page inflates it with DecompressionStream, or with
the small inflater in glue.js where a browser has none.
"""
import base64, json, os, re, subprocess, sys, zlib

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.normpath(os.path.join(HERE, '..', '..'))
SRC, DIST = os.path.join(HERE, 'src'), os.path.join(HERE, 'dist')
DATA = os.path.join(ROOT, 'crates', 'copycheck', 'tests', 'data', 'class')
CSP = ('<meta http-equiv="Content-Security-Policy" content="default-src \'none\'; script-src \'unsafe-inline\' '
       '\'wasm-unsafe-eval\'; style-src \'unsafe-inline\'; img-src data: blob:; worker-src blob:">')
BUDGET = 1_500_000
# The example: eight essays on the climate crisis as a class hands them in (Hangul .hwp and
# .hwpx, Word, a PDF, ODT, a CP949 text file) and the assignment sheet as .hwpx. Six pairs.
EXAMPLES = (
    ('s01.hwp', '01번 기후 위기 글쓰기.hwp', 0),
    ('s02.hwpx', '02번 기후 위기 글쓰기.hwpx', 0),
    ('s03.docx', '03번 기후 위기 글쓰기.docx', 0),
    ('s04.pdf', '04번 기후 위기 글쓰기.pdf', 0),
    ('s05.odt', '05번 기후 위기 글쓰기.odt', 0),
    ('s06.cp949.txt', '06번 기후 위기 글쓰기.txt', 0),
    ('s07.hwp', '07번 기후 위기 글쓰기.hwp', 0),
    ('s08.docx', '08번 기후 위기 글쓰기.docx', 0),
    ('handout.hwpx', '과제 안내문 - 기후 위기 글쓰기.hwpx', 1),
)


def read(name):
    return open(os.path.join(SRC, name), encoding='utf-8').read()


def wasm_from_cargo():
    env = dict(os.environ, CARGO_PROFILE_RELEASE_STRIP='symbols', CARGO_PROFILE_RELEASE_LTO='fat',
               CARGO_PROFILE_RELEASE_OPT_LEVEL='z', CARGO_PROFILE_RELEASE_CODEGEN_UNITS='1',
               CARGO_PROFILE_RELEASE_PANIC='abort')
    subprocess.run(['cargo', 'build', '-q', '--release', '-p', 'copycheck', '--lib', '--target', 'wasm32-unknown-unknown'],
                   cwd=ROOT, env=env, check=True)
    wasm = open(os.path.join(ROOT, 'target', 'wasm32-unknown-unknown', 'release', 'copycheck.wasm'), 'rb').read()
    return wasm, base64.b64encode(zlib.compress(wasm, 9)).decode()


def wasm_from_dist():
    html = open(os.path.join(DIST, 'copycheck.html'), encoding='utf-8').read()
    z = re.search(r"const WASM_Z = '([A-Za-z0-9+/=]+)'", html).group(1)
    return zlib.decompress(base64.b64decode(z)), z


def pages(z):
    example = [{'name': shown, 'role': role, 'b64': base64.b64encode(open(os.path.join(DATA, src), 'rb').read()).decode()}
               for src, shown, role in EXAMPLES]
    js = read('app.js').replace('__WASM_Z_B64__', z).replace('__EXAMPLE__', json.dumps(example, ensure_ascii=False))
    js = read('glue.js') + '\n' + js
    page = read('index.html').replace('/*STYLE*/', read('style.css')).replace('/*SCRIPT*/', js)
    return page.replace('<!--CSP-->', CSP), page.replace('<!--CSP-->\n', '')


def main():
    check = '--check' in sys.argv
    wasm, z = wasm_from_dist() if check else wasm_from_cargo()
    alone, artifact = pages(z)
    out = {'copycheck.html': alone, 'copycheck.artifact.html': artifact}
    for name, text in out.items():
        path = os.path.join(DIST, name)
        size = len(text.encode())
        if size > BUDGET:
            sys.exit(f'copycheck app: {name} is {size} bytes, over the {BUDGET} byte budget')
        if check:
            if open(path, encoding='utf-8').read() != text:
                sys.exit(f'copycheck app: dist/{name} is stale; run apps/copycheck/build.py and commit dist/')
        else:
            os.makedirs(DIST, exist_ok=True)
            open(path, 'w', encoding='utf-8').write(text)
    if re.search(r'(src|href)\s*=\s*["\']?(https?:)?//', alone) or re.search(r'https?://', alone.replace('http-equiv', '')):
        sys.exit('copycheck app: the stand-alone page names an external address')
    print(f"copycheck app: {'dist is fresh' if check else 'built'}: copycheck.html {len(alone.encode()):,} B, "
          f"copycheck.artifact.html {len(artifact.encode()):,} B (WASM {len(wasm):,} B, {len(base64.b64decode(z)):,} B compressed; "
          f"budget {BUDGET:,} B)")


main()
