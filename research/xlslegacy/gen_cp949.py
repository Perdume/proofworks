# Writes the CP949 tables of crates/xlslegacy/src/tables/ from Python's cp949 codec
# (which agrees with the WHATWG euc-kr index on all 17,048 two-byte codes; the crate's
# tests compare the result with the workspace's hanenc on every pair).
#
#   ksx1001.bin   94 x 94 little-endian u16: lead 0xA1..0xFE, trail 0xA1..0xFE (0 = none)
#   hangul.bin    175 little-endian u64: bit i of word w set when syllable U+AC00+64w+i
#                 is one of KS X 1001's 2,350 (the other 8,822 are the UHC extension,
#                 in code point order, at lead 0x81..0xC6)
#
# usage: gen_cp949.py OUTDIR
import os, struct, sys

out = sys.argv[1]
os.makedirs(out, exist_ok=True)
grid = bytearray()
for lead in range(0xA1, 0xFF):
    for trail in range(0xA1, 0xFF):
        try:
            s = bytes([lead, trail]).decode("cp949")
            cp = ord(s) if len(s) == 1 else 0
        except UnicodeDecodeError:
            cp = 0
        grid += struct.pack("<H", cp)
words = [0] * 175
for i in range(11172):
    b = chr(0xAC00 + i).encode("cp949")
    if 0xB0 <= b[0] <= 0xC8 and b[1] >= 0xA1:
        words[i // 64] |= 1 << (i % 64)
with open(os.path.join(out, "ksx1001.bin"), "wb") as f:
    f.write(grid)
with open(os.path.join(out, "hangul.bin"), "wb") as f:
    f.write(b"".join(struct.pack("<Q", w) for w in words))
print(f"ksx1001.bin {len(grid)} bytes, hangul.bin {175 * 8} bytes, KS syllables {sum(bin(w).count('1') for w in words)}")
