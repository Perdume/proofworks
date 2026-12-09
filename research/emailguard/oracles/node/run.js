// validator.js oracle: isEmail(s) with default options on each hex line of stdin.
// Output: {"a": "<hex of s>"} or {"r": 1}.
const isEmail = require('validator/lib/isEmail');
const readline = require('readline');
const rl = readline.createInterface({ input: process.stdin, crlfDelay: Infinity });
const out = [];
rl.on('line', (line) => {
  const s = Buffer.from(line, 'hex').toString('utf8');
  let ok;
  try { ok = isEmail(s); } catch (e) { ok = false; }
  out.push(ok ? JSON.stringify({ a: Buffer.from(s, 'utf8').toString('hex') }) : '{"r":1}');
});
rl.on('close', () => { process.stdout.write(out.join('\n') + (out.length ? '\n' : '')); });
