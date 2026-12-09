// Number.prototype.toString (ECMAScript Number::toString) for f64 bit patterns.
// stdin: "<width> <bits hex>" lines; f32 lines print "-" (JS has no binary32 printer).
'use strict';
const lines = require('fs').readFileSync(0, 'utf8').split('\n');
const out = ['# node ' + process.version];
const buf = new DataView(new ArrayBuffer(8));
for (const l of lines) {
  if (!l) continue;
  const [w, h] = l.split(' ');
  if (w !== 'f64') { out.push('-'); continue; }
  buf.setBigUint64(0, BigInt('0x' + h));
  out.push(buf.getFloat64(0).toString());
}
process.stdout.write(out.join('\n') + '\n');
