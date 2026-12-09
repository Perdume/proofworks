const fs = require('fs'), semver = require('/tmp/r2/node/node_modules/semver');
const { pairs } = JSON.parse(fs.readFileSync('cases.json'));
const r = pairs.map(([v, rg]) => { try { if (semver.validRange(rg) === null) return 'ERR'; return semver.satisfies(v, rg); } catch (e) { return 'ERR'; } });
fs.writeFileSync('o_node.json', JSON.stringify({ 'node-semver 7 (npm, oracle)': r }));
