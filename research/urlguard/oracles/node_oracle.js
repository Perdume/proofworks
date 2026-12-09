// Node's built-in WHATWG URL over the differential inputs.
// Output per input: hostname <TAB> port <TAB> href   (\E = throws)
'use strict';
const fs = require('fs');
function esc(s) {
  if (s === null || s === undefined) return '\\N';
  let o = '';
  for (const ch of s) {
    const c = ch.codePointAt(0);
    if (ch === '\\') o += '\\\\';
    else if (ch === '\t') o += '\\t';
    else if (ch === '\n') o += '\\n';
    else if (ch === '\r') o += '\\r';
    else if (c < 0x20 || c === 0x7f || (c >= 0x80 && c <= 0x9f) || c === 0x2028 || c === 0x2029) o += '\\u{' + c.toString(16) + '}';
    else o += ch;
  }
  return o.startsWith('#') ? '\\u{23}' + o.slice(1) : o;
}
function unesc(s) {
  let o = '';
  for (let i = 0; i < s.length; ) {
    const ch = s[i];
    if (ch !== '\\') { o += ch; i++; continue; }
    const n = s[i + 1];
    if (n === 'u') { const j = s.indexOf('}', i); o += String.fromCodePoint(parseInt(s.slice(i + 3, j), 16)); i = j + 1; continue; }
    o += { '\\': '\\', t: '\t', n: '\n', r: '\r' }[n]; i += 2;
  }
  return o;
}
const lines = fs.readFileSync(process.argv[2], 'utf8').split('\n');
const out = ['# node ' + process.version + ' (ICU ' + process.versions.icu + ', Unicode ' + process.versions.unicode + ') new URL(input): hostname, port, href'];
for (const line of lines) {
  if (!line || line.startsWith('#')) continue;
  const s = unesc(line.split('\t')[0]);
  let u;
  try { u = new URL(s); } catch (e) { out.push('\\E\t\\E\t\\E'); continue; }
  out.push(esc(u.hostname) + '\t' + esc(u.port) + '\t' + esc(u.href));
}
fs.writeFileSync(process.argv[3], out.join('\n') + '\n');
