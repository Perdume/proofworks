const fs = require('fs');
const iarna = require('/tmp/r2/node/node_modules/@iarna/toml');
const smol = require('/tmp/r2/node/node_modules/smol-toml');
const docs = JSON.parse(fs.readFileSync('/tmp/probe_r11/toml/docs.json'));
function norm(v) {
  if (v === null) return null;
  if (Array.isArray(v)) return v.map(norm);
  if (v instanceof Date) return 'DT:' + v.toISOString();
  if (typeof v === 'bigint') return 'i:' + v.toString();
  if (typeof v === 'object') {
    const o = {};
    for (const k of Object.keys(v).sort()) o[k] = norm(v[k]);
    return o;
  }
  if (typeof v === 'number') return (Number.isInteger(v) ? 'i:' : 'f:') + v;
  return v;
}
function run(lib, d) {
  try { return { ok: true, val: norm(lib.parse(d)) }; }
  catch (e) { return { ok: false }; }
}
const oi = docs.map(d => run(iarna, d));
const os_ = docs.map(d => run(smol, d));
fs.writeFileSync('/tmp/probe_r11/toml/o_node.json',
  JSON.stringify({ 'js @iarna/toml': oi, 'js smol-toml': os_ }));
console.log('node done');
