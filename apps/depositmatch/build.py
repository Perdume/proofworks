#!/usr/bin/env python3
"""Build the depositmatch app (입금 대조): one HTML file with the CSS, the JS and
the WASM engine (base64) inside, in two editions.

  dist/depositmatch.html           stand-alone: a Content-Security-Policy that forbids
                             every network request; works from file://
  dist/depositmatch.artifact.html  the same page without the CSP meta (the artifact
                             viewer sets its own); saves through its downloads
                             capability

  build.py            build the WASM (cargo, release, symbols stripped) and both pages
  build.py --check    rebuild both pages from src/ around the WASM already in
                      dist/ and fail if they differ (dist must be committed fresh)
"""
import base64, os, re, subprocess, sys

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.normpath(os.path.join(HERE, '..', '..'))
SRC, DIST = os.path.join(HERE, 'src'), os.path.join(HERE, 'dist')
CSP = ('<meta http-equiv="Content-Security-Policy" content="default-src \'none\'; script-src \'unsafe-inline\' '
       '\'wasm-unsafe-eval\'; style-src \'unsafe-inline\'; img-src data: blob:; worker-src blob:">')
BUDGET = 1_500_000

def read(name):
    return open(os.path.join(SRC, name), encoding='utf-8').read()

def wasm_from_cargo():
    env = dict(os.environ, CARGO_PROFILE_RELEASE_STRIP='symbols', CARGO_PROFILE_RELEASE_LTO='fat',
               CARGO_PROFILE_RELEASE_OPT_LEVEL='s', CARGO_PROFILE_RELEASE_PANIC='abort')
    subprocess.run(['cargo', 'build', '-q', '--release', '-p', 'depositmatch', '--lib', '--target', 'wasm32-unknown-unknown'],
                   cwd=ROOT, env=env, check=True)
    return open(os.path.join(ROOT, 'target', 'wasm32-unknown-unknown', 'release', 'depositmatch.wasm'), 'rb').read()

def wasm_from_dist():
    html = open(os.path.join(DIST, 'depositmatch.html'), encoding='utf-8').read()
    return base64.b64decode(re.search(r"const WASM_B64 = '([A-Za-z0-9+/=]+)'", html).group(1))

def pages(wasm):
    b64 = base64.b64encode(wasm).decode()
    js = read('glue.js') + '\n' + read('app.js').replace('__WASM_B64__', b64)
    page = read('index.html').replace('/*CSS*/', read('style.css')).replace('/*JS*/', js)
    return page.replace('<!--CSP-->', CSP), page.replace('<!--CSP-->\n', '')

def main():
    check = '--check' in sys.argv
    wasm = wasm_from_dist() if check else wasm_from_cargo()
    alone, artifact = pages(wasm)
    out = {'depositmatch.html': alone, 'depositmatch.artifact.html': artifact}
    for name, text in out.items():
        path = os.path.join(DIST, name)
        size = len(text.encode())
        if size > BUDGET:
            sys.exit(f'depositmatch app: {name} is {size} bytes, over the {BUDGET} byte budget')
        if check:
            if open(path, encoding='utf-8').read() != text:
                sys.exit(f'depositmatch app: dist/{name} is stale; run apps/depositmatch/build.py and commit dist/')
        else:
            os.makedirs(DIST, exist_ok=True)
            open(path, 'w', encoding='utf-8').write(text)
    if re.search(r'(src|href)\s*=\s*["\']https?:', alone) or 'http://' in alone.replace('http-equiv', ''):
        sys.exit('depositmatch app: the stand-alone page names an external address')
    print(f"depositmatch app: {'dist is fresh' if check else 'built'}: depositmatch.html {len(alone.encode()):,} B, "
          f"depositmatch.artifact.html {len(artifact.encode()):,} B (WASM {len(wasm):,} B, budget {BUDGET:,} B)")

main()
