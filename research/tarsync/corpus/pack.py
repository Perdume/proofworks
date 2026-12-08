#!/usr/bin/env python3
"""Pack header-only skeletons into the crate's real-archive corpus.
usage: pack.py WORKDIR OUTDIR
OUTDIR/<source>.skel.gz : gzip of `TSK1` frames (u16 name len, name, u32 blocks, blocks)
OUTDIR/<source>.tsv     : manifest (name url sha256 raw_size strict ambiguity members)"""
import gzip, os, struct, sys
work, out = sys.argv[1], sys.argv[2]
os.makedirs(out, exist_ok=True)
for tsv in sorted(f for f in os.listdir(work) if f.endswith('.tsv')):
    src = tsv[:-4]
    rows = [l.rstrip('\n').split('\t') for l in open(os.path.join(work, tsv)) if l.strip()]
    rows.sort(key=lambda r: r[0])
    frames = [b'TSK1']
    for r in rows:
        if r[5] != 'OK':
            continue
        sk = open(os.path.join(work, 'skel', src, r[0] + '.skel'), 'rb').read()
        name = r[0].encode()
        frames.append(struct.pack('<H', len(name)) + name + struct.pack('<I', len(sk) // 512) + sk)
    data = b''.join(frames)
    with open(os.path.join(out, src + '.skel.gz'), 'wb') as f:
        f.write(gzip.compress(data, 9, mtime=0))
    with open(os.path.join(out, src + '.tsv'), 'w') as f:
        f.write('# name\turl\tsha256(download)\traw_size\tstrict\tambiguity\tmembers\n')
        f.write('\n'.join('\t'.join(r) for r in rows) + '\n')
    print(src, len(rows), 'archives', len(data) >> 10, 'KiB raw', os.path.getsize(os.path.join(out, src + '.skel.gz')) >> 10, 'KiB gz')
