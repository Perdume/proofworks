// eemeli/yaml's yaml-test-suite event writer over many files in one process.
// Input: file paths on stdin. Output per file: "### <path>" then the events
// or "ERROR".
// usage: node js_batch.js node/node_modules < list
const path = require('path');
const fs = require('fs');
const { testEvents } = require(path.join(path.resolve(process.argv[2]), 'yaml/dist/test-events.js'));
const files = fs.readFileSync(0, 'utf8').split('\n').filter(Boolean);
const out = [];
for (const f of files) {
  const src = fs.readFileSync(f, 'utf8');
  let r;
  try {
    r = testEvents(src);
  } catch (e) {
    r = { events: [], error: e };
  }
  out.push('### ' + f);
  out.push(r.error ? 'ERROR' : r.events.join('\n'));
}
process.stdout.write(out.join('\n') + '\n');
