#!/usr/bin/env python3
"""GNU tar oracle (see ../README.md for the output format).

Runs `tar -xvvO` once per archive: extract semantics, file contents on stdout,
the long listing on stderr. Contents are split by the listed sizes of the
regular members, in order. A nonzero exit status is an error."""
import calendar, hashlib, json, os, subprocess, sys, time
from concurrent.futures import ThreadPoolExecutor

TAR = os.environ.get('GNU_TAR', 'tar')
EXTRA = os.environ.get('GNU_TAR_EXTRA', '').split()
KIND = {'-': 'F', 'd': 'D', 'l': 'S', 'h': 'H', 'c': 'C', 'b': 'B', 'p': 'P'}
ESC = {'a': 7, 'b': 8, 'f': 12, 'n': 10, 'r': 13, 't': 9, 'v': 11, '\\': 92, '"': 34, '?': 63}

def cstr(s, i):
    """Parse a C-quoted string starting at s[i] == '"'. Returns (bytes, next index)."""
    assert s[i] == '"'
    i += 1
    out = bytearray()
    while s[i] != '"':
        c = s[i]
        if c == '\\':
            d = s[i + 1]
            if d in ESC:
                out.append(ESC[d]); i += 2
            elif d in '01234567':
                j = i + 1
                while j < i + 4 and s[j] in '01234567':
                    j += 1
                out.append(int(s[i + 1:j], 8) & 0xff); i = j
            else:
                out.append(ord(d)); i += 2
        else:
            out += c.encode('latin-1'); i += 1
    return bytes(out), i + 1

def mode_bits(m):
    v = 0
    for i, (ch, bit) in enumerate(zip(m, [0o400, 0o200, 0o100, 0o40, 0o20, 0o10, 4, 2, 1])):
        if ch in 'rwx':
            v |= bit
        elif ch in 'sStT':
            if ch in 'st':
                v |= bit
            v |= {2: 0o4000, 5: 0o2000, 8: 0o1000}[i]
    return v

def listing(p):
    r = subprocess.run([TAR, *EXTRA, '-xvvO', '--numeric-owner', '--full-time', '--quoting-style=c', '-f', p],
                       capture_output=True, env={**os.environ, 'TZ': 'UTC', 'LC_ALL': 'C'})
    lines = r.stderr.decode('latin-1').splitlines()
    m, err, data, off = [], None, r.stdout, 0
    for ln in lines:
        if ln.startswith('tar: ') or ln.startswith(TAR + ': '):
            if r.returncode:
                err = err or ln
            continue
        q = ln.find(' "')
        if q < 0 or len(ln) < 10:
            err = err or 'unparsed: ' + ln
            continue
        tc, modes = ln[0], ln[1:10]
        toks = ln[10:q].split()
        size_tok = toks[1] if len(toks) > 1 else '0'
        name, j = cstr(ln, q + 1)
        rest = ln[j:]
        link = b''
        if rest.startswith(' -> "') or rest.startswith(' link to "'):
            link, _ = cstr(rest, rest.find('"'))
        k = KIND.get(tc, '?' + tc)
        size, sha = 0, ''
        if k == 'F':
            n = int(size_tok) if size_tok.isdigit() else 0
            chunk = data[off:off + n]; off += n
            size, sha = len(chunk), hashlib.sha256(chunk).hexdigest()[:16]
        own = toks[0].split('/') if toks else ['0', '0']
        mt = ' '.join(toks[2:4]).split('.')[0]
        try:
            mtime = int(calendar.timegm(time.strptime(mt, '%Y-%m-%d %H:%M:%S')))
        except ValueError:
            mtime = int(toks[2]) if len(toks) > 2 and toks[2].lstrip('-').isdigit() else -1
        dev = size_tok if k in ('C', 'B') else ''
        m.append([k, name.decode('latin-1').rstrip('/'), link.decode('latin-1'), size, mode_bits(modes), sha,
                  int(own[0]), int(own[1]), mtime, dev])
    if off != len(data):
        err = err or f'content split mismatch: {off} != {len(data)}'
    if r.returncode and not err:
        err = f'exit {r.returncode}'
    out = {'m': m}
    if err:
        out['err'] = err
    return out

if __name__ == '__main__':
    paths = [l.rstrip('\n') for l in sys.stdin if l.strip()]
    with ThreadPoolExecutor(int(os.environ.get('JOBS', os.cpu_count() or 4))) as ex:
        for res in ex.map(listing, paths):
            sys.stdout.write(json.dumps(res) + '\n')
