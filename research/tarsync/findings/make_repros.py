#!/usr/bin/env python3
"""Build the minimal reproducers for FINDINGS.md, byte for byte.

usage: make_repros.py OUTDIR
Every file is deterministic (fixed mtimes, owners and contents), so the
committed copies in crates/tarsync/corpus/findings/ can be rebuilt and
compared."""
import os, sys

MTIME = 1700000000
MAGIC = {'posix': b'ustar\x0000', 'gnu': b'ustar  \x00', 'v7': b'\x00' * 8, 'old': b'ustar\x00\x00\x00'}

def octal(n, width):
    return (b'%0*o' % (width - 1, n)) + b'\x00'

def header(name, typeflag=b'0', size=0, magic='posix', mode=0o644, uid=1000, gid=1000, mtime=MTIME,
           linkname=b'', devmajor=0, devminor=0, prefix=b'', checksum_delta=0):
    h = bytearray(512)
    h[0:len(name)] = name
    h[100:108] = octal(mode, 8)
    h[108:116] = octal(uid, 8)
    h[116:124] = octal(gid, 8)
    h[124:136] = octal(size, 12)
    h[136:148] = octal(mtime, 12)
    h[148:156] = b' ' * 8
    h[156:157] = typeflag
    h[157:157 + len(linkname)] = linkname
    h[257:265] = MAGIC[magic]
    if magic != 'v7':
        h[265:269] = b'user'
        h[297:302] = b'group'
        h[329:337] = octal(devmajor, 8)
        h[337:345] = octal(devminor, 8)
    h[345:345 + len(prefix)] = prefix
    h[148:156] = b'%06o\x00 ' % (sum(h) + checksum_delta)
    return bytes(h)

def pad(data):
    return data + bytes(-len(data) % 512)

def member(name, data=b'', **kw):
    return header(name, size=len(data), **kw) + pad(data)

def pax(records, magic='posix', name=b'PaxHeaders/x'):
    body = b''
    for k, v in records:
        rec = b' ' + k + b'=' + v + b'\n'
        n = len(rec) + 1
        while len(str(n)) + len(rec) != n:
            n += 1
        body += str(n).encode() + rec
    return header(name, typeflag=b'x', size=len(body), magic=magic) + pad(body)

END = bytes(1024)
SMUGGLED = member(b'smuggled.sh', b'evil\n')
POST = member(b'post.txt', b'post\n')

REPROS = {
    # F1: newline inside a pax value; tar-rs then ignores the size record
    'F1-tarrs-pax-newline.tar':
        pax([(b'comment', b'x\ny'), (b'size', b'1024')]) + header(b'readme.txt', size=0) + SMUGGLED + POST + END,
    # F2: pax header carrying v7 (no) magic; tar-rs returns it as an entry and ignores it
    'F2-tarrs-v7-pax.tar':
        pax([(b'size', b'1024')], magic='v7') + header(b'readme.txt', size=0) + SMUGGLED + POST + END,
    # F3: pax mtime overrides the header mtime; tar-rs keeps the header value
    'F3-tarrs-pax-mtime.tar':
        pax([(b'mtime', b'1234567890')]) + member(b'readme.txt', b'hello\n') + END,
    # F4: GNU long name, then a regular file with a linkname that node-tar 7 drops,
    # carrying the long name over to the next member
    'F4-node7-longname-carryover.tar':
        member(b'pre.txt', b'pre\n')
        + member(b'././@LongLink', b'long-name-for-the-first-file\x00', typeflag=b'L', magic='gnu', mode=0o644)
        + member(b'first', b'first\n', magic='gnu', linkname=b'x')
        + member(b'second', b'second\n')
        + END,
    # F5: a header with a bad checksum whose data block is a valid header
    'F5-node-badsum-resync.tar':
        member(b'hello.txt', b'hello\n')
        + header(b'readme.txt', size=512, checksum_delta=1) + SMUGGLED + POST + END,
    # F6: character device numbers in a GNU header
    'F6-node-gnu-devnums.tar':
        header(b'null', typeflag=b'3', magic='gnu', mode=0o666, devmajor=1, devminor=3) + END,
    # F7: star atime/ctime layout in the POSIX prefix with a non-octal digit
    'F7-gnu-star-times.tar':
        header(b'readme.txt', size=6, prefix=bytes(131) + b'1x345670123 ' + b'15536600000 ')[:512]
        + pad(b'hello\n') + END,
    # F8: a symlink with a non-zero size whose "data" is a valid header
    'F8-tarrs-symlink-size.tar':
        header(b'link', typeflag=b'2', size=1024, linkname=b'readme.txt') + SMUGGLED + POST + END,
}

def main():
    out = sys.argv[1]
    os.makedirs(out, exist_ok=True)
    for name, data in REPROS.items():
        assert len(data) % 512 == 0, name
        with open(os.path.join(out, name), 'wb') as f:
            f.write(data)
        print(name, len(data))

if __name__ == '__main__':
    main()
