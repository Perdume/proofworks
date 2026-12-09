# Probe 2: are the three CP949 definitions (WHATWG index-euc-kr = browsers, Microsoft CP949.TXT,
# Python cp949) the same table? Exhaustive over every double-byte pair.
import time
whatwg = {}
for line in open('/tmp/ucd/index-euc-kr.txt'):
    if line.startswith('#') or not line.strip(): continue
    p, cp = line.split()[:2]
    p = int(p); lead = p // 190 + 0x81; trail = p % 190 + 0x41
    whatwg[(lead, trail)] = int(cp, 16)
ms = {}
for line in open('/tmp/ucd/CP949.TXT', encoding='latin-1'):
    if line.startswith('#') or not line.strip(): continue
    parts = line.split()
    if len(parts) < 2 or not parts[1].startswith('0x'): continue
    b = int(parts[0], 16)
    if b > 0xFF: ms[(b >> 8, b & 0xFF)] = int(parts[1], 16)
py = {}
t = time.time()
for lead in range(0x81, 0xFF):
    for trail in range(0x00, 0x100):
        try:
            s = bytes([lead, trail]).decode('cp949')
            if len(s) == 1: py[(lead, trail)] = ord(s)
        except UnicodeDecodeError:
            pass
dt = time.time() - t
print(f'pairs: whatwg={len(whatwg)} ms={len(ms)} python={len(py)}  (python decode of 32,256 pairs: {dt*1000:.0f} ms)')
for name, a, b in [('whatwg vs ms', whatwg, ms), ('whatwg vs python', whatwg, py), ('ms vs python', ms, py)]:
    only_a = set(a) - set(b); only_b = set(b) - set(a)
    diff = [k for k in set(a) & set(b) if a[k] != b[k]]
    print(f'{name}: only-left={len(only_a)} only-right={len(only_b)} different={len(diff)}', sorted(only_a)[:3], sorted(only_b)[:3], diff[:3])
hangul = sum(1 for v in whatwg.values() if 0xAC00 <= v <= 0xD7A3)
print(f'hangul syllables covered by whatwg table: {hangul} / 11172')
print(f'decode table size if dense u16 [126 leads x 190 trails]: {126*190*2} bytes; reverse pairs: {len(whatwg)*4} bytes')
# encode side: how many distinct code points, and which common chars are NOT in CP949
rev = {}
for k, v in whatwg.items(): rev.setdefault(v, k)
samples = '😀👍✔︎·•‧—–’“”…€™©®℃㎡①⑳ⅰ囍喆昇珉炅暻'  # emoji, punctuation, units, rare name hanja
missing = [c for c in samples if ord(c) >= 0x80 and ord(c) not in rev]
print('distinct code points encodable:', len(rev), ' sample chars NOT encodable in CP949:', ''.join(missing))
