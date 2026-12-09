// JavaScript TOML parsers for tomlguard's oracle record.
// usage: node driver.js PARSER DOCS.json > OUT.json   (see py/driver.py)
// PARSER: iarna | smol | toml | jtoml | jstoml, each with default options.
'use strict';
const fs = require('fs');
const path = require('path');
const req = (m) => require(path.join(__dirname, 'node_modules', m));
const parsers = {
  iarna: () => req('@iarna/toml').parse,
  smol: () => req('smol-toml').parse,
  toml: () => req('toml').parse,
  jtoml: () => { const j = req('@ltd/j-toml'); return (s) => j.parse(s, { joiner: '\n' }); },
  jstoml: () => req('js-toml').load,
};
function bits(x) {
  if (Number.isNaN(x)) return 'nan';
  const b = Buffer.alloc(8); b.writeDoubleBE(x); return b.toString('hex');
}
function tag(v) {
  if (typeof v === 'boolean') return ['b', v];
  if (typeof v === 'bigint') return ['i', v.toString()];
  if (typeof v === 'number') return ['n', bits(v)];
  if (typeof v === 'string') return ['s', v];
  if (v === null || v === undefined) return ['?', String(v)];
  if (Array.isArray(v)) return ['a', v.map(tag)];
  if (v instanceof Date || typeof v.toISOString === 'function') {
    let s;
    try { s = v.toISOString(); } catch (e) { s = 'INVALID:' + String(v); }
    // A plain Date (not a library subclass) is an instant: toISOString is UTC.
    return ['dt', s];
  }
  if (typeof v === 'object') {
    const o = {};
    for (const k of Object.keys(v)) o[k] = tag(v[k]);
    return ['t', o];
  }
  return ['?', String(v)];
}
const parse = parsers[process.argv[2]]();
const docs = JSON.parse(fs.readFileSync(process.argv[3], 'utf8'));
const out = {};
for (const [name, text] of docs) {
  try { out[name] = { ok: true, v: tag(parse(text)) }; }
  catch (e) { out[name] = { ok: false, e: String(e && e.message || e).split('\n')[0].slice(0, 200) }; }
}
process.stdout.write(JSON.stringify(out));
