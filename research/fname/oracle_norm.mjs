// NFC and NFD from Node's ICU for every scalar value and for random strings, as hex lines
// "input<TAB>nfc<TAB>nfd" (code points in hex, space separated). The fname gate compares
// its own tables against this file.
//
// Usage: node oracle_norm.mjs OUT [RANDOM_COUNT] [SEED]
import { writeFileSync } from "node:fs";

const out = process.argv[2];
const count = Number(process.argv[3] ?? 50000);
let seed = BigInt(process.argv[4] ?? 12345) | 1n;
const next = () => {
  seed ^= seed << 13n; seed &= (1n << 64n) - 1n;
  seed ^= seed >> 7n;
  seed ^= seed << 17n; seed &= (1n << 64n) - 1n;
  return Number(seed % 1000000007n);
};
const hex = (s) => Array.from(s, (c) => c.codePointAt(0).toString(16)).join(" ");
const lines = [];
const add = (s) => lines.push(`${hex(s)}\t${hex(s.normalize("NFC"))}\t${hex(s.normalize("NFD"))}`);
for (let cp = 0; cp <= 0x10ffff; cp++) {
  if (cp >= 0xd800 && cp <= 0xdfff) continue;
  add(String.fromCodePoint(cp));
}
// Random strings over the troublesome parts: Hangul syllables and jamo (old ones too),
// combining marks of every class, Latin, Greek, Vietnamese, Indic, CJK compatibility.
const pools = [
  [0xac00, 0xd7a3], [0x1100, 0x11ff], [0xa960, 0xa97f], [0xd7b0, 0xd7ff], [0x0300, 0x036f],
  [0x0041, 0x007a], [0x00c0, 0x017f], [0x1e00, 0x1eff], [0x0391, 0x03c9], [0x1f00, 0x1fff],
  [0x0900, 0x097f], [0x0b00, 0x0b7f], [0xf900, 0xfaff], [0x0591, 0x05c7], [0x1ab0, 0x1aff],
  [0x20d0, 0x20ff], [0x3099, 0x309a], [0x3040, 0x30ff], [0x0f00, 0x0fff], [0x1d15e, 0x1d1c0],
];
for (let i = 0; i < count; i++) {
  const n = 1 + (next() % 12);
  let s = "";
  for (let k = 0; k < n; k++) {
    const [a, b] = pools[next() % pools.length];
    s += String.fromCodePoint(a + (next() % (b - a + 1)));
  }
  if (next() % 3 === 0) s = s.normalize("NFD");
  add(s);
}
writeFileSync(out, lines.join("\n") + "\n");
console.log(`oracle_norm: ${lines.length} strings from Node ${process.versions.node}, ICU ${process.versions.icu}, Unicode ${process.versions.unicode}`);
