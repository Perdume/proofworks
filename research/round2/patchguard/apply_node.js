const fs = require('fs'), Diff = require('/tmp/r2/node/node_modules/diff');
const cases = JSON.parse(fs.readFileSync('cases.json', 'utf8'));
const r = {}; for (const fz of [0, 2]) r[`jsdiff applyPatch fuzz=${fz}`] = cases.map(c => { const o = Diff.applyPatch(c.base, c.patch, { fuzzFactor: fz }); return o === false ? null : o; });
fs.writeFileSync('o_node.json', JSON.stringify(r));
