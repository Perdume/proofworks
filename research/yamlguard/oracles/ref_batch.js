// Run the YAML reference parser (parser-1.2/javascript) over many files in
// one process. Input: file paths, one per line, on stdin. Output, per file:
// "### <path>" then the yaml-test-suite events, or "ERROR" (the grammar
// rejects the input) or "CRASH <message>" (the parser threw a JavaScript
// error, which is a defect of the parser, not a verdict).
// usage: NODE_PATH=node/node_modules node ref_batch.js ref/parser-1.2/javascript < list
const path = require('path');
const fs = require('fs');
const dir = path.resolve(process.argv[2]);
require(path.join(dir, 'lib/prelude'));
require(path.join(dir, 'lib/parser'));
require(path.join(dir, 'lib/test-receiver'));
const files = fs.readFileSync(0, 'utf8').split('\n').filter(Boolean);
const out = [];
for (const f of files) {
  const yaml = fs.readFileSync(f, 'utf8');
  const parser = new Parser(new TestReceiver());
  let verdict = null;
  try {
    parser.parse(yaml);
  } catch (e) {
    verdict = (e instanceof TypeError || e instanceof RangeError || e instanceof ReferenceError)
      ? 'CRASH ' + String(e.message).split('\n')[0]
      : 'ERROR';
  }
  out.push('### ' + f);
  out.push(verdict === null ? parser.receiver.output().replace(/\n$/, '') : verdict);
}
process.stdout.write(out.join('\n') + '\n');
