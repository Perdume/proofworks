#!/usr/bin/env python3
"""Inflate differential corpus: raw DEFLATE streams made by zlib (every level,
strategy, window and memory setting), plus mutated copies, each with zlib's
verdict. zipkit's inflate must reach the same verdict and, when zlib accepts,
the same output (length + CRC-32).

  zlib_corpus.py <out.bin> [count] [seed]

Record: u8 verdict (0 ok, 1 error) | u32 stream length | u32 output length |
u32 output CRC-32 | stream bytes. Little endian.
"""
import random, struct, sys, zlib

def sample(rng):
    kind = rng.randrange(7)
    n = rng.choice([0, 1, 2, 3, 10, 100, 258, 259, 1000, 4096, rng.randrange(1, 9000)])
    if kind == 0:
        return bytes(rng.randrange(256) for _ in range(n))
    if kind == 1:
        return bytes(rng.choice(b'ab') for _ in range(n))
    if kind == 2:
        return b'A' * n
    if kind == 3:
        words = ['보고서', '매출', ' ', '\n', 'the ', 'zip', '2026', '<row r="1">', '</c>']
        return ''.join(rng.choice(words) for _ in range(n // 4 + 1)).encode()[:n]
    if kind == 4:
        seed = bytes(rng.randrange(256) for _ in range(rng.randrange(1, 40)))
        return (seed * (n // len(seed) + 1))[:n]
    if kind == 5:
        return bytes((i * 7 + (i >> 5)) & 0xff for i in range(n))
    return bytes(rng.choice(b'\x00\x00\x00\xff') for _ in range(n))

def compress(rng, data):
    level = rng.randrange(0, 10)
    strategy = rng.choice([zlib.Z_DEFAULT_STRATEGY, zlib.Z_FILTERED, zlib.Z_HUFFMAN_ONLY, zlib.Z_RLE, zlib.Z_FIXED])
    wbits = -rng.randrange(9, 16)
    mem = rng.randrange(1, 10)
    c = zlib.compressobj(level, zlib.DEFLATED, wbits, mem, strategy)
    if rng.random() < 0.3 and len(data) > 10:
        # several flushes make several blocks, including empty stored ones
        out = b''
        cut = sorted(rng.sample(range(len(data)), min(3, len(data))))
        prev = 0
        for k in cut:
            out += c.compress(data[prev:k]) + c.flush(rng.choice([zlib.Z_SYNC_FLUSH, zlib.Z_FULL_FLUSH]))
            prev = k
        return out + c.compress(data[prev:]) + c.flush()
    return c.compress(data) + c.flush()

def mutate(rng, z):
    z = bytearray(z)
    m = rng.randrange(4)
    if not z:
        return bytes([rng.randrange(256)])
    if m == 0:
        i = rng.randrange(len(z) * 8)
        z[i // 8] ^= 1 << (i % 8)
    elif m == 1:
        del z[rng.randrange(len(z)):]
    elif m == 2:
        z[rng.randrange(len(z))] = rng.randrange(256)
    else:
        z.insert(rng.randrange(len(z) + 1), rng.randrange(256))
    return bytes(z)

def verdict(z):
    try:
        d = zlib.decompressobj(-15)
        out = d.decompress(z, 1 << 24)
        if not d.eof or d.unconsumed_tail:
            return None
        return out
    except zlib.error:
        return None

def main():
    path = sys.argv[1]
    count = int(sys.argv[2]) if len(sys.argv) > 2 else 400
    rng = random.Random(int(sys.argv[3]) if len(sys.argv) > 3 else 1)
    recs = bytearray()
    ok = bad = 0
    for i in range(count):
        z = compress(rng, sample(rng))
        if i % 3 == 2:
            z = mutate(rng, z)
        out = verdict(z)
        if out is None:
            recs += struct.pack('<BIII', 1, len(z), 0, 0) + z
            bad += 1
        else:
            recs += struct.pack('<BIII', 0, len(z), len(out), zlib.crc32(out)) + z
            ok += 1
    open(path, 'wb').write(recs)
    print(f'zlib corpus: {count} streams ({ok} zlib-accepted, {bad} zlib-rejected), {len(recs)} bytes -> {path}')

if __name__ == '__main__':
    main()
