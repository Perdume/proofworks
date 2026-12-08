#!/usr/bin/env python3
"""CPython tarfile oracle (see ../README.md for the output format)."""
import hashlib, json, sys, tarfile

KIND = {tarfile.DIRTYPE: 'D', tarfile.SYMTYPE: 'S', tarfile.LNKTYPE: 'H', tarfile.CHRTYPE: 'C',
        tarfile.BLKTYPE: 'B', tarfile.FIFOTYPE: 'P'}

def l1(s):
    return s.encode('utf-8', 'surrogateescape').decode('latin-1')

def listing(p):
    m = []
    try:
        with tarfile.open(p, 'r:') as t:
            for x in t:
                if x.isreg():
                    k = 'F'
                else:
                    k = KIND.get(x.type, '?' + x.type.decode('latin-1'))
                size, sha = 0, ''
                if k == 'F':
                    data = t.extractfile(x).read()
                    size, sha = len(data), hashlib.sha256(data).hexdigest()[:16]
                dev = f'{x.devmajor},{x.devminor}' if k in ('C', 'B') else ''
                m.append([k, l1(x.name).rstrip('/'), l1(x.linkname), size, x.mode & 0o7777, sha,
                          x.uid, x.gid, int(x.mtime // 1), dev])
    except Exception as e:
        return {'m': m, 'err': type(e).__name__ + ': ' + str(e)}
    return {'m': m}

if __name__ == '__main__':
    out = sys.stdout
    for line in sys.stdin:
        out.write(json.dumps(listing(line.rstrip('\n'))) + '\n')
