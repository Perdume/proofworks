const fs = require('fs'), M = '/tmp/r2/node/node_modules/';
const { minimatch } = require(M + 'minimatch'); const picomatch = require(M + 'picomatch'); const micromatch = require(M + 'micromatch');
const cases = JSON.parse(fs.readFileSync('cases.json'));
const out = { minimatch: [], picomatch: [], micromatch: [] };
for (const c of cases) {
  out.minimatch.push(c.paths.filter(p => minimatch(p, c.pat)).sort());
  const pm = picomatch(c.pat); out.picomatch.push(c.paths.filter(p => pm(p)).sort());
  out.micromatch.push(micromatch(c.paths, c.pat).sort());
}
fs.writeFileSync('o_node.json', JSON.stringify(out));
