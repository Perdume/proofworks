const fs = require('fs'); const ignore = require('/tmp/r2/node/node_modules/ignore');
const cases = fs.readFileSync('cases.jsonl', 'utf8').trim().split('\n').map(JSON.parse);
const res = []; const t = Date.now();
for (const c of cases) {
  try { const ig = ignore().add(c.pats); res.push(c.files.filter(f => ig.ignores(f)).sort()); }
  catch (e) { res.push('ERR:' + e.name); }
}
console.error('node-ignore', Math.round(cases.length / ((Date.now() - t) / 1000)), 'cases/s');
fs.writeFileSync('out_node.json', JSON.stringify({'node-ignore': res}));
