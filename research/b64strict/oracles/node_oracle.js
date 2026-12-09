// Node.js base64 decoders over the corpus. Usage: node node_oracle.js CORPUS OUTDIR
'use strict';
const fs = require('fs');
const [corpus, outdir] = process.argv.slice(2);
const cases = fs.readFileSync(corpus, 'latin1').split('\n');
cases.pop(); // trailing newline
const strs = cases.map((h) => Buffer.from(h, 'hex').toString('latin1'));
const calls = {
  'node': (s) => Buffer.from(s, 'base64'),
  'node-base64url': (s) => Buffer.from(s, 'base64url'),
  'node-atob': (s) => Buffer.from(atob(s), 'latin1'),
};
for (const [name, f] of Object.entries(calls)) {
  const lines = [];
  for (const s of strs) {
    try {
      lines.push(f(s).toString('hex'));
    } catch (e) {
      lines.push('E');
    }
  }
  fs.writeFileSync(`${outdir}/${name}.txt`, lines.join('\n') + '\n');
}
console.error('node', process.version);
