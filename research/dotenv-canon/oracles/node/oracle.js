// Node oracles. argv[2] selects the implementation:
//   npm   npm `dotenv` 18.0.10: dotenv.config({path, processEnv: {}}) (default regex parser)
//   node  Node.js built-in parser: process.loadEnvFile(path), the code path of --env-file
// For each .env path on stdin print one JSON line {"ok": {...}} or {"err": "..."}.
'use strict';
const fs = require('fs');
const which = process.argv[2];
let load;
if (which === 'npm') {
  const dotenv = require('dotenv');
  if (require('dotenv/package.json').version !== '18.0.10') throw new Error('dotenv version');
  load = (p) => {
    const target = Object.create(null);
    const r = dotenv.config({ path: p, processEnv: target, quiet: true });
    if (r.error) throw r.error;
    return target;
  };
} else if (which === 'node') {
  if (process.version !== 'v22.23.5') throw new Error('node version ' + process.version);
  load = (p) => {
    const before = new Set(Object.keys(process.env));
    process.loadEnvFile(p);
    const got = Object.create(null);
    for (const k of Object.keys(process.env)) {
      if (!before.has(k)) { got[k] = process.env[k]; delete process.env[k]; }
    }
    return got;
  };
} else {
  throw new Error('usage: oracle.js npm|node');
}
const sortObj = (o) => { const r = Object.create(null); for (const k of Object.keys(o).sort()) r[k] = o[k]; return r; };
const lines = fs.readFileSync(0, 'utf8').split('\n').filter(Boolean);
const out = [];
for (const p of lines) {
  let r;
  try { r = { ok: sortObj(load(p)) }; } catch (e) { r = { err: e.code || e.name || 'Error' }; }
  out.push(JSON.stringify(r));
}
process.stdout.write(out.join('\n') + (out.length ? '\n' : ''));
