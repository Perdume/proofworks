const fs = require('fs'); const qs = JSON.parse(fs.readFileSync('qs.json'));
import('/tmp/r2/node/node_modules/@kubernetes/client-node/dist/util.js').then(u => {
  const out = qs.map(s => { try { const v = u.quantityToScalar(s); return (typeof v === 'bigint') ? v.toString() : String(v); } catch (e) { return 'ERR'; } });
  fs.writeFileSync('o_node.json', JSON.stringify({ 'js @kubernetes/client-node quantityToScalar': out }));
}).catch(e => console.log('import failed', e.message));
