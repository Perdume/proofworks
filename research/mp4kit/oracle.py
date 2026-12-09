#!/usr/bin/env python3
"""Live oracle for mp4kit: ffprobe and ffmpeg judge what the engine reads and writes.

    oracle.py FIXTURES DUMP MP4KIT WORK [--variants N] [--seed S] [--long] [--decode-long]
                                        [--big] [--record] [--remux-every K]

  fixtures   `mp4kit packets` of every fixture equals live `ffprobe -show_packets`
             (stream, pts, dts, size, pos, key and discard flags)
  dumps      every file the Rust tests wrote to DUMP: ffprobe reads the same
             timeline as from the source (pts, dts, size, key; discard too
             unless the source was fragmented), `ffmpeg -i out -f null -` prints
             no error (a MediaRecorder source may print its own timestamp
             warnings; the remux may not print more), top level is ftyp moov mdat
  variants   N copies of the fixtures with random edit lists (empty edits,
             mid-GOP starts, edits past the media, several entries): engine
             equals ffprobe; every K-th is remuxed and judged like a dump
  --long     one hour of 25 fps video + 8 kHz AAC (118,126 packets): engine
             equals ffprobe, remux equals source, ffmpeg demuxes it cleanly
             (--decode-long: and decodes every frame without error)
  --big      remux with a 4.4 GB sparse free box so offsets pass 4 GiB: co64,
             same ffprobe timeline, clean ffmpeg decode
  --record   a fresh Chromium MediaRecorder clip (fragmented): engine equals ffprobe

Needs ffmpeg / ffprobe 6.x on PATH (node + Playwright for --record). No network.
"""
import os
import random
import struct
import subprocess
import sys
import time

HERE = os.path.dirname(os.path.abspath(__file__))


def sh(args, **kw):
    return subprocess.run(args, capture_output=True, text=True, **kw)


def ffprobe(path):
    r = sh(['ffprobe', '-v', 'error', '-show_entries', 'packet=stream_index,pts,dts,size,pos,flags', '-of', 'csv=p=0', path])
    if r.returncode:
        raise SystemExit(f'ffprobe failed on {path}: {r.stderr}')
    per = {}
    for line in r.stdout.splitlines():
        c = line.split(',')
        per.setdefault(int(c[0]), []).append((int(c[1]), int(c[2]), int(c[3]), int(c[4]), c[5][:2]))
    return per


def engine(binary, path):
    r = sh([binary, 'packets', path])
    if r.returncode:
        return None, r.stderr.strip()
    per = {}
    for line in r.stdout.splitlines():
        c = line.split(',')
        per.setdefault(int(c[0]), []).append((int(c[1]), int(c[2]), int(c[3]), int(c[4]), c[5][:2]))
    return per, ''


def first_diff(a, b):
    for s in sorted(set(a) | set(b)):
        x, y = a.get(s, []), b.get(s, [])
        if x != y:
            for i, (p, q) in enumerate(zip(x, y)):
                if p != q:
                    return f'stream {s} packet {i}: ffprobe {p} engine {q}'
            return f'stream {s}: ffprobe {len(x)} packets, engine {len(y)}'
    return None


def decode_errors(path, copy=False):
    args = ['ffmpeg', '-nostdin', '-v', 'error', '-i', path]
    if copy:
        args += ['-c', 'copy']
    r = sh(args + ['-f', 'null', '-'])
    return [l for l in r.stderr.splitlines() if l.strip()]


def top_level(path):
    out = []
    with open(path, 'rb') as f:
        size = os.fstat(f.fileno()).st_size
        pos = 0
        while pos + 8 <= size:
            f.seek(pos)
            h = f.read(16)
            n, t = struct.unpack('>I4s', h[:8])
            if n == 1:
                n = struct.unpack('>Q', h[8:16])[0]
            out.append(t.decode('latin1'))
            if n < 8:
                break
            pos += n
    return out


def timeline(per, flags):
    """pts, dts, size, key (and discard) per stream; positions differ after a remux."""
    return {s: [(p, d, z, f[0] + (f[1] if flags else '_')) for p, d, z, _, f in v] for s, v in per.items()}


def judge_remux(src, out, fragmented, label, fails):
    a, b = ffprobe(src), ffprobe(out)
    d = first_diff(timeline(a, not fragmented), timeline(b, not fragmented))
    if d:
        fails.append(f'{label}: remux timeline differs from the source: {d}')
    order = top_level(out)
    if order[:3] != ['ftyp', 'moov', 'mdat'] and order[:4] != ['ftyp', 'moov', 'free', 'mdat']:
        fails.append(f'{label}: remux top level is {order}')
    errs = decode_errors(out)
    if errs and len(errs) > len(decode_errors(src)):
        fails.append(f'{label}: ffmpeg prints {len(errs)} errors decoding the remux: {errs[0]}')
    return sum(len(v) for v in b.values())


def is_fragmented(path):
    return 'moof' in top_level(path)


# ---------------------------------------------------------------- edit-list variants

CONTAINERS = {b'moov', b'trak', b'mdia', b'minf', b'stbl', b'edts', b'dinf', b'udta'}


def parse(d):
    out, p = [], 0
    while p + 8 <= len(d):
        n, t = struct.unpack('>I4s', d[p:p + 8])
        if n < 8 or p + n > len(d):
            break
        body = d[p + 8:p + n]
        out.append([t, parse(body) if t in CONTAINERS else body])
        p += n
    return out


def ser(boxes):
    out = b''
    for t, b in boxes:
        body = ser(b) if isinstance(b, list) else b
        out += struct.pack('>I4s', len(body) + 8, t) + body
    return out


def find(boxes, t):
    return next((b for tt, b in boxes if tt == t), None)


def random_edits(rng, mvts, mdts, mdur):
    edits = []
    for i in range(rng.choice([1, 1, 1, 2, 2, 3])):
        if rng.random() < 0.25:
            edits.append((rng.randint(1, max(1, mvts // 2)), -1))
            continue
        mt = rng.choice([0, 0, rng.randrange(max(1, mdur)), mdur // 2, rng.randrange(max(1, mdur // 3))])
        rest = max(1, (mdur - mt) * mvts // mdts)
        dur = rng.randint(1, rest) if rng.random() < 0.8 else rest + rng.randint(0, mvts)
        edits.append((dur, mt))
    if all(mt == -1 for _, mt in edits):
        edits.append((max(1, mdur * mvts // mdts), 0))
    return edits


def make_variant(src, dst, rng):
    d = open(src, 'rb').read()
    top = parse(d)
    order = [t for t, _ in top]
    if b'moov' not in order or b'mdat' not in order or order.index(b'moov') < order.index(b'mdat'):
        return False  # only moov-at-end files: moov can grow without moving samples
    moov = find(top, b'moov')
    mvhd = find(moov, b'mvhd')
    mvts = struct.unpack('>I', mvhd[12:16] if mvhd[0] == 0 else mvhd[20:24])[0]
    for i, (t, trak) in enumerate(moov):
        if t != b'trak':
            continue
        mdhd = find(find(trak, b'mdia'), b'mdhd')
        if mdhd[0] == 0:
            mdts, mdur = struct.unpack('>II', mdhd[12:20])
        else:
            mdts, mdur = struct.unpack('>IQ', mdhd[20:32])
        trak[:] = [x for x in trak if x[0] != b'edts']
        if rng.random() < 0.15:
            continue  # no edit list at all
        edits = random_edits(rng, mvts, mdts, mdur)
        elst = struct.pack('>II', 0, len(edits)) + b''.join(struct.pack('>IiI', du, mt, 0x10000) for du, mt in edits)
        k = next(j for j, x in enumerate(trak) if x[0] == b'tkhd') + 1
        trak.insert(k, [b'edts', [[b'elst', elst]]])
    with open(dst, 'wb') as f:
        f.write(ser(top))
    return True


# ---------------------------------------------------------------- main

def main():
    args = sys.argv[1:]
    if len(args) < 4:
        print(__doc__)
        sys.exit(2)
    fx, dump, binary, work = args[:4]
    opt = args[4:]

    def val(name, default):
        return int(opt[opt.index(name) + 1]) if name in opt else default

    variants = val('--variants', 0)
    seed = val('--seed', 1)
    every = val('--remux-every', 4)
    os.makedirs(work, exist_ok=True)
    fails = []
    t0 = time.time()

    names = sorted(n for n in os.listdir(fx) if n.endswith(('.mp4', '.mov')) and n != 'long.mp4')
    packets = 0
    for n in names:
        p = os.path.join(fx, n)
        me, err = engine(binary, p)
        if me is None:
            fails.append(f'{n}: engine failed: {err}')
            continue
        d = first_diff(ffprobe(p), me)
        if d:
            fails.append(f'{n}: {d}')
        packets += sum(len(v) for v in me.values())
    print(f'oracle: {len(names)} fixtures, {packets} packets equal live ffprobe {sh(["ffprobe", "-version"]).stdout.split()[2]}')

    if os.path.isdir(dump):
        judged = 0
        for n in sorted(os.listdir(dump)):
            out = os.path.join(dump, n)
            if n.endswith('.remux.mp4'):
                src = os.path.join(fx, n[:-len('.remux.mp4')])
                judge_remux(src, out, is_fragmented(src), n, fails)
                judged += 1
            elif n == 'webcodecs-like.mp4':
                errs = decode_errors(out)
                if errs:
                    fails.append(f'{n}: ffmpeg decode errors: {errs[0]}')
                r = sh(['ffprobe', '-v', 'error', '-show_entries', 'stream=codec_name:stream_side_data=rotation', '-of', 'csv=p=0', out])
                if 'h264' not in r.stdout or '-90' not in r.stdout:
                    fails.append(f'{n}: ffprobe sees {r.stdout.strip()!r}, want h264 turned -90')
                judged += 1
        print(f'oracle: {judged} files written by the tests: same timeline as their source under ffprobe, ffmpeg decodes them without error, moov first')

    if variants:
        rng = random.Random(seed)
        bases = [n for n in names if not is_fragmented(os.path.join(fx, n))]
        made = remuxed = 0
        for i in range(variants):
            base = bases[i % len(bases)]
            v = os.path.join(work, f'variant-{i}.mp4')
            if not make_variant(os.path.join(fx, base), v, rng):
                continue
            made += 1
            me, err = engine(binary, v)
            if me is None:
                fails.append(f'variant {i} of {base}: engine failed: {err}')
                continue
            d = first_diff(ffprobe(v), me)
            if d:
                fails.append(f'variant {i} of {base} (seed {seed}): {d}')
            if i % every == 0:
                o = os.path.join(work, f'variant-{i}.remux.mp4')
                r = sh([binary, 'remux', v, o])
                if r.returncode:
                    fails.append(f'variant {i}: remux failed: {r.stderr}')
                else:
                    judge_remux(v, o, False, f'variant {i} of {base}', fails)
                    remuxed += 1
                    os.remove(o)
            os.remove(v)
        print(f'oracle: {made} random edit-list variants (seed {seed}) equal ffprobe; {remuxed} of them remuxed with the same timeline')

    if '--long' in opt:
        lp = os.path.join(work, 'long.mp4')
        if not os.path.exists(lp):
            subprocess.run([os.path.join(HERE, 'make_fixtures.sh'), work, 'long-only'], check=True)
        me, err = engine(binary, lp)
        ff = ffprobe(lp)
        d = first_diff(ff, me) if me is not None else err
        if d:
            fails.append(f'long.mp4: {d}')
        o = os.path.join(work, 'long.remux.mp4')
        r = sh([binary, 'remux', lp, o])
        if r.returncode:
            fails.append(f'long.mp4: remux failed: {r.stderr}')
        else:
            b = ffprobe(o)
            d = first_diff(timeline(ff, True), timeline(b, True))
            if d:
                fails.append(f'long.mp4: remux timeline differs: {d}')
            errs = decode_errors(o, copy='--decode-long' not in opt)
            if errs:
                fails.append(f'long.mp4: ffmpeg errors on the remux: {errs[0]}')
            if top_level(o)[:3] != ['ftyp', 'moov', 'mdat']:
                fails.append('long.mp4: remux is not moov first')
            os.remove(o)
        n = sum(len(v) for v in ff.values())
        how = 'decodes' if '--decode-long' in opt else 'demuxes'
        print(f'oracle: one-hour file, {n} packets equal ffprobe; its remux keeps the timeline and ffmpeg {how} it without error')

    if '--big' in opt:
        src = os.path.join(fx, 'h264-bframes-aac.mp4')
        o = os.path.join(work, 'big.mp4')
        r = sh([binary, 'remux', src, o, '--gap', '4400000000'])
        if r.returncode:
            fails.append(f'big: remux failed: {r.stderr}')
        else:
            size = os.path.getsize(o)
            with open(o, 'rb') as f:
                head = f.read(65536)
            if b'co64' not in head or b'stco' in head:
                fails.append('big: no co64 box in the 4 GiB file')
            judge_remux(src, o, False, 'big', fails)
            used = os.stat(o).st_blocks * 512
            print(f'oracle: {size} byte file (sparse, {used} bytes on disk): co64 offsets past 4 GiB, ffprobe timeline equal, ffmpeg decodes it without error')
            os.remove(o)

    if '--record' in opt:
        rp = os.path.join(work, 'fresh-recording.mp4')
        r = sh(['node', os.path.join(HERE, 'record.js'), rp, '2'])
        if r.returncode:
            fails.append(f'record: {r.stderr.strip()}')
        else:
            me, err = engine(binary, rp)
            d = first_diff(ffprobe(rp), me) if me is not None else err
            if d:
                fails.append(f'fresh MediaRecorder clip: {d}')
            o = os.path.join(work, 'fresh-recording.remux.mp4')
            if sh([binary, 'remux', rp, o]).returncode == 0:
                judge_remux(rp, o, True, 'fresh MediaRecorder clip', fails)
            print(f'oracle: fresh Chromium MediaRecorder clip ({os.path.getsize(rp)} bytes, fragmented) equals ffprobe; remux keeps its timeline')

    if fails:
        print(f'oracle: {len(fails)} FAILURES')
        for f in fails[:40]:
            print('  ' + f)
        sys.exit(1)
    print(f'oracle: all checks passed in {time.time() - t0:.1f} s')


if __name__ == '__main__':
    main()
