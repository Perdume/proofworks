// Oracles that run in a JavaScript runtime. Usage:
//   node run_js.mjs CORPUS NODE_MODULES_DIR   -> {"node-fetch-undici", "axios", "node-fetch", "jsdom-data-urls"}
//   bun  run_js.mjs CORPUS                    -> {"bun-fetch"}
// Each result: [1, content type, body_hex] or [0, error name].
import { readFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import { pathToFileURL } from 'node:url';

const corpus = JSON.parse(readFileSync(process.argv[2], 'utf8'));
const hex = (buf) => Buffer.from(buf).toString('hex');
const isBun = typeof Bun !== 'undefined';

async function viaFetch(f, inp) {
  try {
    const r = await f(inp);
    return [1, r.headers.get('content-type'), hex(await r.arrayBuffer())];
  } catch (e) {
    return [0, e.name || 'Error'];
  }
}

const impls = {};
if (isBun) {
  impls['bun-fetch'] = (inp) => viaFetch(fetch, inp);
} else {
  const nm = process.argv[3];
  const imp = (p) => import(pathToFileURL(`${nm}/${p}`).href);
  const axios = (await imp('axios/index.js')).default;
  const nodeFetch = (await imp('node-fetch/src/index.js')).default;
  const req = createRequire(`${nm}/`);
  const parseDataURL = req('data-urls');
  impls['node-fetch-undici'] = (inp) => viaFetch(fetch, inp);
  impls['axios'] = async (inp) => {
    if (!/^data:/i.test(inp)) return [0, 'not-data']; // never let axios reach the network
    const cfg = { proxy: false, maxRedirects: 0, timeout: 2000 };
    try {
      const a = await axios.get(inp, { ...cfg, responseType: 'arraybuffer' });
      const b = await axios.get(inp, { ...cfg, responseType: 'blob' });
      return [1, b.data.type, hex(a.data)];
    } catch (e) {
      return [0, e.code || e.name || 'Error'];
    }
  };
  impls['node-fetch'] = async (inp) => {
    // Only data: URLs reach node-fetch (an http: URL would go to the network).
    let scheme;
    try { scheme = new URL(inp).protocol; } catch (e) { return [0, e.name || 'Error']; }
    if (scheme !== 'data:') return [0, 'not-data'];
    return viaFetch(nodeFetch, inp);
  };
  impls['jsdom-data-urls'] = async (inp) => {
    try {
      const d = parseDataURL(inp);
      return d === null ? [0, 'null'] : [1, d.mimeType.toString(), hex(d.body)];
    } catch (e) {
      return [0, e.name || 'Error'];
    }
  };
}

const out = {};
for (const [name, f] of Object.entries(impls)) {
  const rows = [];
  for (const inp of corpus) rows.push(await f(inp));
  out[name] = rows;
}
process.stdout.write(JSON.stringify(out) + '\n');
