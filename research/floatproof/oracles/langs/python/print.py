"""CPython repr(float) for f64 bit patterns (stdin: "<width> <bits hex>").
f32 lines print "-": CPython has no binary32 printer."""
import struct, sys
print("# cpython", sys.version.split()[0])
for line in sys.stdin:
    w, h = line.split()
    if w != "f64":
        print("-")
        continue
    print(repr(struct.unpack("<d", int(h, 16).to_bytes(8, "little"))[0]))
