const fs = require('fs'); const M = '/tmp/r2/node/node_modules/';
const xs = JSON.parse(fs.readFileSync('strings.json', 'utf8'));
const sq = require(M + 'shell-quote'), se = require(M + 'shell-escape'), ase = require(M + 'any-shell-escape');
const out = { 'npm shell-quote': [], 'npm shell-escape': [], 'npm any-shell-escape': [] };
for (const x of xs) {
  for (const [k, f] of [['npm shell-quote', () => sq.quote([x])], ['npm shell-escape', () => se([x])], ['npm any-shell-escape', () => ase([x])]]) {
    try { out[k].push(f()); } catch (e) { out[k].push(null); }
  }
}
import(M + 'shescape/src/index.js').then(({ Shescape }) => {
  for (const sh of ['bash', 'dash']) {
    const s = new Shescape({ shell: sh, flagProtection: false }); out['npm shescape(' + sh + ')'] = xs.map(x => { try { return s.quote(x); } catch (e) { return null; } });
  }
  fs.writeFileSync('q_node.json', JSON.stringify(out));
});
