// node bench.mjs <lockkit_wasmbench.wasm>: median of 5 runs per export, in ms.
import { readFileSync } from "node:fs";
const { instance } = await WebAssembly.instantiate(readFileSync(process.argv[2]), {});
const x = instance.exports;
const time = (f) => { const t = []; for (let i = 0; i < 5; i++) { const s = performance.now(); f(); t.push(performance.now() - s); } t.sort((a, b) => a - b); return t[2]; };
const agile = time(() => x.agile(100000));
const r = {
  "Office Agile key (SHA-512 x 100,000)": agile,
  "Office Standard key (SHA-1 x 50,000)": time(() => x.standard(50000)),
  "WinZip AES key (PBKDF2-HMAC-SHA1 x 1,000)": time(() => x.winzip()),
  "PDF R6 new encryption (four algorithm 2.B hashes)": time(() => x.pdf_r6()),
};
for (const [k, v] of Object.entries(r)) console.log(`wasm32 (Node ${process.versions.node}): ${k}: ${v.toFixed(1)} ms`);
if (agile > 500) { console.log("wasm32: SHA-512 x 100,000 over the 0.5 s budget"); process.exit(1); }
