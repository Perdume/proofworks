#!/usr/bin/env python3
"""Re-download real archives of the false-positive corpus and check them
against what the crate stores (crates/tarsync/corpus/real).

usage: refetch.py [--per-source K] [--source NAME]...

For each picked archive: download its URL, check sha256 against the
manifest, decompress, run tarsync (examples/corpus.rs) on the real bytes,
and require the same strict and ambiguity verdicts, the same member count,
and the same header-only skeleton as the committed pack. K archives per
source are picked evenly through the sorted manifest (default 10; 0 = all,
about 1.5 GB of downloads). `local` archives were built from this checkout
and are skipped. Needs network; part of no gate by default."""
import argparse, gzip, hashlib, json, os, struct, subprocess, sys, tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.abspath(os.path.join(HERE, '..', '..', '..'))
REAL = os.path.join(ROOT, 'crates', 'tarsync', 'corpus', 'real')
sys.path.insert(0, HERE)
import fetch  # noqa: E402

def skeletons(src):
    data = gzip.decompress(open(os.path.join(REAL, src + '.skel.gz'), 'rb').read())
    assert data[:4] == b'TSK1'
    i, out = 4, {}
    while i < len(data):
        (n,) = struct.unpack_from('<H', data, i); i += 2
        name = data[i:i + n].decode(); i += n
        (b,) = struct.unpack_from('<I', data, i); i += 4
        out[name] = data[i:i + 512 * b]; i += 512 * b
    return out

def headers_for(url):
    if 'registry-1.docker.io' in url:
        repo = url.split('/v2/')[1].split('/blobs/')[0]
        tok = fetch.getjson(f'https://auth.docker.io/token?service=registry.docker.io&scope=repository:{repo}:pull')['token']
        return {'Authorization': 'Bearer ' + tok}
    return None

def main():
    ap = argparse.ArgumentParser()
    ap.add_argument('--per-source', type=int, default=10)
    ap.add_argument('--source', action='append')
    a = ap.parse_args()
    subprocess.run(['cargo', 'build', '-q', '--release', '-p', 'tarsync', '--examples'], cwd=ROOT, check=True)
    exe = os.path.join(ROOT, 'target', 'release', 'examples', 'corpus')
    fmt = lambda v: 'OK' if v['ok'] else f"{v['code']}@{v['offset']}:{v['field']}"
    srcs = a.source or sorted(f[:-4] for f in os.listdir(REAL) if f.endswith('.tsv'))
    checked, bad = 0, 0
    with tempfile.TemporaryDirectory() as tmp:
        for src in srcs:
            if src == 'local':
                continue
            rows = [l.rstrip('\n').split('\t') for l in open(os.path.join(REAL, src + '.tsv'))
                    if l.strip() and not l.startswith('#')]
            k = a.per_source or len(rows)
            picks = [rows[i * len(rows) // k] for i in range(min(k, len(rows)))]
            skel = skeletons(src)
            for name, url, sha, raw_size, strict, amb, members in picks:
                try:
                    b = fetch.get(url, headers_for(url))
                except Exception as e:  # network trouble is reported, not hidden
                    print(f'UNREACHABLE {src}/{name}: {e}')
                    bad += 1
                    continue
                errs = []
                if hashlib.sha256(b).hexdigest() != sha:
                    errs.append('sha256 differs')
                raw = fetch.decompress(b)
                rawp, skp = os.path.join(tmp, 'a.tar'), os.path.join(tmp, 'a.skel')
                open(rawp, 'wb').write(raw)
                r = json.loads(subprocess.run([exe, rawp, skp], capture_output=True, text=True, check=True).stdout)
                got = (str(len(raw)), fmt(r['strict']), fmt(r['ambiguity']), str(r['ambiguity'].get('members', '')))
                if got != (raw_size, strict, amb, members):
                    errs.append(f'verdict {got} != manifest {(raw_size, strict, amb, members)}')
                if amb == 'OK' and open(skp, 'rb').read() != skel.get(name):
                    errs.append('skeleton differs from the committed pack')
                checked += 1
                bad += bool(errs)
                print(f"{'FAIL' if errs else 'ok  '} {src}/{name} {'; '.join(errs)}", flush=True)
    print(f'refetch: {checked} archives checked, {bad} problems')
    sys.exit(1 if bad else 0)

if __name__ == '__main__':
    main()
