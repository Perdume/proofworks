const fs = require('fs'); const semver = require('/tmp/r2/node/node_modules/semver');
const d = JSON.parse(fs.readFileSync('cases.json'));
const r = d.semver.pairs.map(([a, b]) => { try { if (!semver.valid(a) || !semver.valid(b)) return 'ERR'; return semver.compare(a, b); } catch (e) { return 'ERR'; } });
fs.writeFileSync('o_node.json', JSON.stringify({ 'semver/node-semver(oracle)': r }));
