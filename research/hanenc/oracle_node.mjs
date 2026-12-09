// Digests of what Node 22 (ICU) does, in the serialization tests/tables.rs uses:
//   decode: per input, u32 LE character count then u32 LE code points
//   normalization: per scalar value 0..=0x10FFFF (no surrogates), the same
// Prints one JSON object.
import { createHash } from 'node:crypto';

function serializer() {
  const h = createHash('sha256');
  const buf = Buffer.alloc(4 * 64);
  return {
    put(str) {
      const cps = Array.from(str, (c) => c.codePointAt(0));
      const b = cps.length + 1 <= 64 ? buf : Buffer.alloc(4 * (cps.length + 1));
      b.writeUInt32LE(cps.length, 0);
      cps.forEach((cp, i) => b.writeUInt32LE(cp, 4 * (i + 1)));
      h.update(b.subarray(0, 4 * (cps.length + 1)));
    },
    hex() { return h.digest('hex'); },
  };
}

const out = { icu: process.versions.icu, unicode: process.versions.unicode };
const td = new TextDecoder('euc-kr');
let s = serializer(); let n = 0;
for (let lead = 0x81; lead <= 0xfe; lead++)
  for (let trail = 0; trail <= 0xff; trail++) { s.put(td.decode(Uint8Array.of(lead, trail))); n++; }
out['cp949-decode-pairs'] = [n, s.hex()];
s = serializer(); n = 0;
for (let b = 0; b <= 0xff; b++) { s.put(td.decode(Uint8Array.of(b))); n++; }
out['cp949-decode-single'] = [n, s.hex()];
for (const form of ['NFC', 'NFD', 'NFKC', 'NFKD']) {
  s = serializer(); n = 0;
  for (let cp = 0; cp <= 0x10ffff; cp++) {
    if (cp >= 0xd800 && cp <= 0xdfff) continue;
    s.put(String.fromCodePoint(cp).normalize(form)); n++;
  }
  out[form.toLowerCase() + '-scalars'] = [n, s.hex()];
}
console.log(JSON.stringify(out));
