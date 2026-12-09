#!/usr/bin/env python3
"""Decode every stream zipkit's deflate wrote (tests/deflate.rs with
ZIPKIT_DUMP=<file>) with zlib and require the original bytes back.
Record: u32 input length | u32 stream length | input | stream."""
import struct, sys, zlib
data = open(sys.argv[1], 'rb').read()
p = n = raw = packed = 0
while p < len(data):
    dl, zl = struct.unpack_from('<II', data, p); p += 8
    d = data[p:p + dl]; p += dl
    z = data[p:p + zl]; p += zl
    o = zlib.decompressobj(-15)
    out = o.decompress(z)
    if out != d or not o.eof or o.unused_data:
        sys.exit(f'deflate stream {n}: zlib decodes it differently (eof={o.eof}, {len(out)} vs {dl} bytes)')
    n += 1; raw += dl; packed += zl
print(f'deflate vs zlib: {n} zipkit streams, all decode to the original with zlib {zlib.ZLIB_RUNTIME_VERSION} ({raw} -> {packed} bytes)')
