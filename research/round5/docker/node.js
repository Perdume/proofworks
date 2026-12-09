const fs = require('fs');
const dfp = require('/tmp/r2/node/node_modules/docker-file-parser');
const docs = JSON.parse(fs.readFileSync('/tmp/probe_r5/docker/docs.json'));
const out = [];
for (const d of docs) {
  try {
    const cmds = dfp.parse(d, { includeComments: false });
    out.push(cmds.map(c => [String(c.name).toUpperCase(), JSON.stringify(c.args)]));
  } catch (e) {
    out.push('ERR:' + (e.message || e).toString().slice(0, 30));
  }
}
fs.writeFileSync('/tmp/probe_r5/docker/o_node.json',
  JSON.stringify({ 'js docker-file-parser': out }));
console.log('node done');
