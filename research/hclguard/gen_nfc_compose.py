"""Emit x/text's recomposition map (recompMapPacked) as a Rust table.

The table is keyed exactly like x/text's lookup key
(`uint32(uint16(a))<<16 + uint32(uint16(b))`), and hclguard's `combine`
builds the key the same way.

usage: python3 gen_nfc_compose.py .../x/text/unicode/norm/tables15.0.0.go >> tables_nfc.rs
"""
import re
import sys

src = open(sys.argv[1]).read()
i = src.index('const recompMapPacked')
pairs = re.findall(r'// 0x([0-9A-F]{8}): 0x([0-9A-F]{8})', src[i:i + 200000])
pairs = sorted((int(k, 16), int(v, 16)) for k, v in pairs)
print(f'\n/// x/text recompMap: (key = uint16(a)<<16 | uint16(b), composite), sorted.')
print(f'pub(crate) static COMPOSE: [(u32, u32); {len(pairs)}] = [')
for n in range(0, len(pairs), 5):
    print('   ' + ''.join(f' (0x{k:08X}, 0x{v:X}),' for k, v in pairs[n:n + 5]))
print('];')
