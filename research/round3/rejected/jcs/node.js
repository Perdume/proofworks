const fs = require('fs'), M = '/tmp/r2/node/node_modules/'; const docs = JSON.parse(fs.readFileSync('docs.json', 'utf8'));
const _c = require(M + 'canonicalize'); const canonicalize = typeof _c === 'function' ? _c : (_c.default || _c.canonicalize); const jc = require(M + 'json-canonicalize');
const out = { 'npm canonicalize (RFC 8785 author, oracle)': [], 'npm json-canonicalize': [] };
for (const d of docs) { const v = JSON.parse(d);
  try { out['npm canonicalize (RFC 8785 author, oracle)'].push(canonicalize(v)); } catch (e) { out['npm canonicalize (RFC 8785 author, oracle)'].push('ERR'); }
  try { out['npm json-canonicalize'].push(jc.canonicalize(v)); } catch (e) { out['npm json-canonicalize'].push('ERR'); } }
fs.writeFileSync('o_node.json', JSON.stringify(out));
