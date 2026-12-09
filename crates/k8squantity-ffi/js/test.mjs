// node js/test.mjs <k8squantity_ffi.wasm> <labels.tsv>...
// Replays oracle-labeled parse records through the wasm build: String() and
// canonical form must match apimachinery byte for byte.
import fs from 'node:fs';
import { load } from './k8squantity.mjs';

const [wasm, ...files] = process.argv.slice(2);
const k = await load(fs.readFileSync(wasm));

function unesc(s) {
  const out = [];
  for (let i = 0; i < s.length; i++) {
    if (s[i] === '\\' && s[i + 1] === '\\') { out.push(0x5c); i++; continue; }
    if (s[i] === '\\' && s[i + 1] === 'x') { out.push(parseInt(s.slice(i + 2, i + 4), 16)); i += 3; continue; }
    out.push(s.charCodeAt(i));
  }
  return Uint8Array.from(out);
}
const esc = (s) => [...new TextEncoder().encode(s)].map((b) => (b === 0x5c ? '\\\\' : b >= 0x20 && b <= 0x7e ? String.fromCharCode(b) : '\\x' + b.toString(16).padStart(2, '0'))).join('');
const KIND = { format: 'format', numeric: 'numeric', suffix: 'suffix' };

let n = 0, bad = 0;
for (const f of files) {
  for (const line of fs.readFileSync(f, 'utf8').split('\n')) {
    if (!line) continue;
    const cols = line.split('\t');
    const input = unesc(cols[0]);
    let got;
    try {
      got = `OK\t${esc(k.string(input))}\t${esc(k.canonical(input))}`;
    } catch (e) {
      got = e.code === 'panic' ? 'PANIC' : `ERR\t${KIND[e.code]}`;
    }
    const want = cols[1] === 'OK' ? cols.slice(1, 4).join('\t') : cols.slice(1, cols[1] === 'ERR' ? 3 : 2).join('\t');
    n++;
    if (got !== want) { bad++; if (bad <= 10) console.log(`mismatch ${cols[0]}: want ${want} got ${got}`); }
  }
}
// API smoke checks
const d = k.describe('1.5Gi');
if (d.string !== '1536Mi' || d.value !== '1610612736' || d.format !== 'BinarySI') { bad++; console.log('describe', d); }
if (k.compare('1Gi', '1G') !== 1 || k.add('250m', '1.25') !== '1500m' || k.sub('1', '250m') !== '750m') { bad++; console.log('api'); }
if (!k.lint('1000E').some((x) => x.code === 'round-trip-changes-value')) { bad++; console.log('lint'); }
try { k.string('1KK'); bad++; } catch (e) { if (e.code !== 'suffix') bad++; }
console.log(`wasm: ${n} oracle records, ${bad} mismatches (${fs.statSync(wasm).size} bytes)`);
process.exit(bad ? 1 : 0);
