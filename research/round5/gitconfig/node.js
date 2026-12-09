const fs = require('fs');
const ini = require('/tmp/r2/node/node_modules/ini');
const docs = JSON.parse(fs.readFileSync('/tmp/probe_r5/gitconfig/docs.json'));
const out = [];
function flatten(obj, prefix, m) {
  for (const k of Object.keys(obj)) {
    const v = obj[k];
    if (v && typeof v === 'object' && !Array.isArray(v)) {
      flatten(v, prefix ? prefix + '.' + k : k, m);
    } else {
      const key = (prefix ? prefix + '.' + k : k).toLowerCase();
      const vals = Array.isArray(v) ? v : [v];
      m[key] = (m[key] || []).concat(vals.map(String));
    }
  }
}
for (const d of docs) {
  try {
    const parsed = ini.parse(d);
    const m = {};
    flatten(parsed, '', m);
    out.push(m);
  } catch (e) {
    out.push('ERR');
  }
}
fs.writeFileSync('/tmp/probe_r5/gitconfig/o_node.json',
  JSON.stringify({ 'js ini 7.0.0': out }));
console.log('node done');
