// FNV-1a 64 over the UTF-8 of String.prototype.normalize('NFD') of every Unicode scalar value,
// each followed by the byte 0xFF. hangulkit's NFD must give the same digest
// (crates/hangulkit/tests/properties.rs, tests/data/nfd-digest.txt).
//
//   node research/hangulkit/nfd_digest.mjs     # prints the digest and Node's Unicode version
const enc = new TextEncoder();
let h = 0xcbf29ce484222325n;
const P = 0x100000001b3n;
const M = (1n << 64n) - 1n;
let changed = 0;
for (let cp = 0; cp <= 0x10ffff; cp++) {
  if (cp >= 0xd800 && cp <= 0xdfff) continue;
  const s = String.fromCodePoint(cp);
  const d = s.normalize('NFD');
  if (d !== s) changed++;
  for (const b of enc.encode(d)) h = ((h ^ BigInt(b)) * P) & M;
  h = ((h ^ 0xffn) * P) & M;
}
console.log(h.toString(16).padStart(16, '0'));
console.error(`nfd_digest: node ${process.version}, unicode ${process.versions.unicode}, icu ${process.versions.icu}, ${changed} scalar values change`);
