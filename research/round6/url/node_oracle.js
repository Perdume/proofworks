// Node's WHATWG URL as executable cross-check of the WPT expected host.
const fs = require('fs');
const cases = JSON.parse(fs.readFileSync('/tmp/probe_r6/url/cases.json'));
const conf = JSON.parse(fs.readFileSync('/tmp/probe_r6/url/conf.json'));
function host(input, base) {
  try {
    const u = base ? new URL(input, base) : new URL(input);
    return u.hostname;
  } catch (e) { return 'ERR'; }
}
const out = cases.map(c => host(c.input, c.base));
const outc = conf.map(s => host(s, undefined));
fs.writeFileSync('/tmp/probe_r6/url/o_node.json', JSON.stringify({ cases: out, conf: outc }));
console.log('node done');
