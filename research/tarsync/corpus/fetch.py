#!/usr/bin/env python3
"""Build the real-archive corpus for tarsync's false-positive gate.

usage: fetch.py SOURCE N WORKDIR      SOURCE: crates npm pypi debian docker gnu local

Downloads up to N archives of SOURCE into WORKDIR/dl, decompresses them,
runs tarsync on each (strict and ambiguity-only), keeps a zeroed-data
header-only skeleton (`examples/corpus.rs`) of every archive the ambiguity
rules accept,
and appends one TSV line per archive to WORKDIR/<SOURCE>.tsv:

  name  url  sha256(download)  raw_size  strict_verdict  ambiguity_verdict  members

Downloads use a generic User-Agent and no credentials."""
import bz2, gzip, hashlib, io, json, lzma, os, random, re, subprocess, sys, time, urllib.request

UA = {'User-Agent': 'tarsync-corpus/0.1 (+differential tar test corpus)'}
HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.abspath(os.path.join(HERE, '..', '..', '..'))
CORPUS = os.path.join(ROOT, 'target', 'release', 'examples', 'corpus')
MAX_DL = 80 << 20
MAX_RAW = 400 << 20

def get(url, headers=None, limit=MAX_DL):
    req = urllib.request.Request(url, headers={**UA, **(headers or {})})
    for attempt in range(4):
        try:
            with urllib.request.urlopen(req, timeout=60) as r:
                data = r.read(limit + 1)
                if len(data) > limit:
                    raise ValueError('too large')
                return data
        except ValueError:
            raise
        except Exception:
            if attempt == 3:
                raise
            time.sleep(2 ** attempt)

def getjson(url, headers=None):
    return json.loads(get(url, headers, 50 << 20))

def decompress(b):
    if b[:2] == b'\x1f\x8b':
        out = gzip.GzipFile(fileobj=io.BytesIO(b)).read(MAX_RAW + 1)
    elif b[:6] == b'\xfd7zXZ\x00':
        out = lzma.LZMADecompressor().decompress(b, MAX_RAW + 1)
    elif b[:3] == b'BZh':
        out = bz2.BZ2Decompressor().decompress(b)
    else:
        out = b
    if len(out) > MAX_RAW:
        raise ValueError('raw too large')
    return out

# ---------------------------------------------------------------- sources

def crates(n):
    seen, page = 0, 1
    while seen < n:
        for c in getjson(f'https://crates.io/api/v1/crates?sort=downloads&per_page=100&page={page}')['crates']:
            vers = getjson(f"https://crates.io/api/v1/crates/{c['id']}/versions")['versions']
            vers = [v for v in vers if not v['yanked']]
            picks = [vers[0]] + ([vers[-1]] if len(vers) > 1 else [])  # newest and oldest
            for v in picks:
                url = f"https://static.crates.io/crates/{c['id']}/{c['id']}-{v['num']}.crate"
                yield f"{c['id']}-{v['num']}.crate", url, None
                seen += 1
            time.sleep(0.5)
            if seen >= n:
                return
        page += 1

def npm(n):
    names = []
    for kw in ['react', 'cli', 'typescript', 'eslint', 'webpack', 'test', 'util', 'node', 'babel', 'aws', 'vue', 'http']:
        for o in getjson(f'https://registry.npmjs.org/-/v1/search?text={kw}&popularity=1.0&size=60')['objects']:
            if o['package']['name'] not in names:
                names.append(o['package']['name'])
    random.Random(1).shuffle(names)
    k = 0
    for name in names:
        try:
            doc = getjson(f"https://registry.npmjs.org/{name.replace('/', '%2F')}")
        except Exception:
            continue
        vs = list(doc.get('versions', {}).values())
        if not vs:
            continue
        for v in [vs[-1]] + ([vs[0]] if len(vs) > 1 else []):
            yield f"{name.replace('/', '__')}-{v['version']}.tgz", v['dist']['tarball'], None
            k += 1
        if k >= n:
            return

def pypi(n):
    top = getjson('https://hugovk.github.io/top-pypi-packages/top-pypi-packages.min.json')
    rows = top.get('rows', [])
    k = 0
    for row in rows:
        name = row['project']
        try:
            doc = getjson(f'https://pypi.org/pypi/{name}/json')
        except Exception:
            continue
        rels = [(ver, files) for ver, files in doc.get('releases', {}).items() if files]
        picks = []
        for ver, files in [rels[-1]] + ([rels[0]] if len(rels) > 1 else []) if rels else []:
            for f in files:
                if f['packagetype'] == 'sdist' and re.search(r'\.tar\.(gz|bz2|xz)$|\.tgz$', f['filename']):
                    picks.append((f['filename'], f['url'], f['digests']['sha256']))
                    break
        for p in picks:
            yield p
            k += 1
        if k >= n:
            return

def debian(n):
    src = decompress(get('http://deb.debian.org/debian/dists/stable/main/source/Sources.xz'))
    files = []
    for block in src.decode('utf-8', 'replace').split('\n\n'):
        d = re.search(r'^Directory: (.*)$', block, re.M)
        if not d:
            continue
        for m in re.finditer(r'^ ([0-9a-f]{64}) (\d+) (\S+\.orig\.tar\.(?:gz|xz|bz2))$', block, re.M):
            if int(m.group(2)) < 6 << 20:
                files.append((m.group(3), f'http://deb.debian.org/debian/{d.group(1)}/{m.group(3)}', m.group(1)))
    random.Random(2).shuffle(files)
    yield from files[:n]

def gnu(n):
    idx = get('https://ftp.gnu.org/gnu/').decode('latin-1')
    pkgs = sorted(set(re.findall(r'href="([a-z0-9][a-z0-9+-]*)/"', idx)))
    random.Random(3).shuffle(pkgs)
    k = 0
    for p in pkgs:
        try:
            page = get(f'https://ftp.gnu.org/gnu/{p}/').decode('latin-1')
        except Exception:
            continue
        tars = re.findall(r'href="([^"/]+\.tar\.(?:gz|xz|bz2))"', page)
        if not tars:
            continue
        for t in sorted(set([tars[0], tars[-1]])):
            yield t, f'https://ftp.gnu.org/gnu/{p}/{t}', None
            k += 1
        if k >= n:
            return

def docker(n):
    imgs = ['alpine', 'busybox', 'debian', 'ubuntu', 'python', 'node', 'golang', 'nginx', 'redis', 'httpd',
            'memcached', 'hello-world', 'haproxy', 'traefik', 'rust', 'ruby', 'php', 'mariadb', 'eclipse-temurin',
            'fedora', 'amazonlinux', 'rockylinux', 'archlinux', 'caddy', 'registry']
    k = 0
    acc = 'application/vnd.oci.image.index.v1+json, application/vnd.docker.distribution.manifest.list.v2+json, ' \
          'application/vnd.oci.image.manifest.v1+json, application/vnd.docker.distribution.manifest.v2+json'
    for img in imgs:
        tok = getjson(f'https://auth.docker.io/token?service=registry.docker.io&scope=repository:library/{img}:pull')['token']
        h = {'Authorization': 'Bearer ' + tok, 'Accept': acc}
        man = getjson(f'https://registry-1.docker.io/v2/library/{img}/manifests/latest', h)
        if 'manifests' in man:
            d = [m for m in man['manifests'] if m.get('platform', {}).get('architecture') == 'amd64'
                 and m.get('platform', {}).get('os') == 'linux'][0]['digest']
            man = getjson(f'https://registry-1.docker.io/v2/library/{img}/manifests/{d}', h)
        for i, layer in enumerate(man.get('layers', [])):
            if layer['size'] > MAX_DL or 'gzip' not in layer['mediaType']:
                continue
            yield f'{img}-layer{i}.tar.gz', (f"https://registry-1.docker.io/v2/library/{img}/blobs/{layer['digest']}", h), \
                layer['digest'].split(':')[1]
            k += 1
            if k >= n:
                return

def local(n):
    """Writers we can run here: GNU tar (gnu, posix, ustar, v7, oldgnu), Python tarfile (gnu, pax, ustar),
    Go archive/tar, git archive, busybox-style. Archives the repository's own sources."""
    src = os.path.join(ROOT, 'crates')
    work = '/tmp/tarsync-local'
    os.makedirs(work, exist_ok=True)
    for fmt in ['gnu', 'posix', 'ustar', 'oldgnu', 'v7']:
        p = f'{work}/gnutar-{fmt}.tar'
        subprocess.run(['tar', f'--format={fmt}', '--exclude=target', '--exclude=node_modules', '--exclude=bin',
                        '-cf', p, '-C', ROOT, 'crates', 'research'], stderr=subprocess.DEVNULL)
        yield os.path.basename(p), 'file://' + p, None
    import tarfile
    for fmt, name in [(tarfile.GNU_FORMAT, 'gnu'), (tarfile.PAX_FORMAT, 'pax'), (tarfile.USTAR_FORMAT, 'ustar')]:
        p = f'{work}/python-{name}.tar'
        with tarfile.open(p, 'w', format=fmt) as t:
            t.add(src, arcname='crates', filter=lambda ti: None if '/target' in ti.name else ti)
        yield os.path.basename(p), 'file://' + p, None
    p = f'{work}/git-archive.tar'
    subprocess.run(['git', '-C', ROOT, 'archive', '--format=tar', '-o', p, 'HEAD'], check=True)
    yield os.path.basename(p), 'file://' + p, None

SOURCES = {'crates': crates, 'npm': npm, 'pypi': pypi, 'debian': debian, 'gnu': gnu, 'docker': docker, 'local': local}

def main():
    source, n, work = sys.argv[1], int(sys.argv[2]), sys.argv[3]
    dl = os.path.join(work, 'dl', source)
    skel = os.path.join(work, 'skel', source)
    os.makedirs(dl, exist_ok=True)
    os.makedirs(skel, exist_ok=True)
    tsv = open(os.path.join(work, f'{source}.tsv'), 'a')
    done = {l.split('\t')[0] for l in open(os.path.join(work, f'{source}.tsv'))} if os.path.getsize(tsv.name) else set()
    k = 0
    for name, url, want in SOURCES[source](n):
        if name in done:
            continue
        hdrs = None
        if isinstance(url, tuple):
            url, hdrs = url
        try:
            if url.startswith('file://'):
                b = open(url[7:], 'rb').read()
            else:
                b = get(url, hdrs)
            sha = hashlib.sha256(b).hexdigest()
            if want and want != sha:
                print('sha mismatch', name, file=sys.stderr)
                continue
            raw = decompress(b)
        except Exception as e:
            print('skip', name, e, file=sys.stderr)
            continue
        rawp = os.path.join(dl, name + '.raw')
        open(rawp, 'wb').write(raw)
        sk = os.path.join(skel, name + '.skel')
        r = json.loads(subprocess.run([CORPUS, rawp, sk], capture_output=True, text=True, check=True).stdout)
        if r['ambiguity']['ok'] and b[:2] == b'\x1f\x8b':
            # also exercise tarsync's own gzip decoder on the real download
            gzp = os.path.join(dl, name + '.gz')
            open(gzp, 'wb').write(b)
            g = subprocess.run([os.path.join(ROOT, 'target', 'release', 'tarsync'), 'verify', '--json',
                                '--policy', 'ambiguity', gzp], capture_output=True, text=True)
            gj = json.loads(g.stdout)
            if not gj.get('ok'):
                print('GZ-DECODER-DISAGREES', name, gj, file=sys.stderr)
            os.remove(gzp)
        if r['ambiguity']['ok']:
            os.remove(rawp)  # keep only rejected raws for analysis
        st = r['strict']
        am = r['ambiguity']
        fmt = lambda v: 'OK' if v['ok'] else f"{v['code']}@{v['offset']}:{v['field']}"
        tsv.write(f"{name}\t{url}\t{sha}\t{r['size']}\t{fmt(st)}\t{fmt(am)}\t{am.get('members', '')}\n")
        tsv.flush()
        k += 1
        print(f'{source} {k} {name} strict={fmt(st)} amb={fmt(am)}', flush=True)
        if k >= n:
            break

if __name__ == '__main__':
    main()
