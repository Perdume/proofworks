// Node oracle for mimeguard: util.MIMEType (Node's WHATWG MIME type parser)
// on every corpus value, decoded as ISO-8859-1 the way a browser decodes
// header bytes. stdout: `ok <serialization>` or `fail`.
'use strict';
const { MIMEType } = require('util');
const lines = require('fs').readFileSync(0, 'latin1').split('\n');
lines.pop();
const unesc = (s) => s.replace(/\\x([0-9a-f]{2})/g, (_, h) => String.fromCharCode(parseInt(h, 16)));
const esc = (s) => {
  let o = '';
  for (const ch of s) {
    const c = ch.codePointAt(0);
    if (c > 0xff) throw new Error('code point above U+00FF in a serialization');
    o += c >= 0x21 && c <= 0x7e && c !== 0x5c ? ch : '\\x' + c.toString(16).padStart(2, '0');
  }
  return o;
};
const out = lines.map((l) => {
  let m;
  try { m = new MIMEType(unesc(l)); } catch (e) { return 'fail'; }
  return 'ok ' + esc(String(m));
});
process.stdout.write(out.join('\n') + '\n');
