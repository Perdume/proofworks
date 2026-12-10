// Node oracle: path.posix and path.win32, decodeURIComponent.
//
// Run with `node node_probe.js` next to cases.txt; writes
// ../../crates/pathguard/tests/data/node.tsv. path.win32 is pure string code,
// so it gives Node's Windows semantics on any host. process.cwd() is pinned
// so path.resolve() is deterministic: /cwd for posix, C:\cwd for win32 (no
// per-drive `=D:` environment entries, so other drives resolve to their root).
'use strict';
const fs = require('fs');
const path = require('path');

const B = '/srv/app';
const W = 'C:\\srv\\app';

const COLS = [
  'posix.join', 'posix.normalize', 'posix.resolve', 'posix.relative', 'posix.isAbsolute',
  'win32.join', 'win32.normalize', 'win32.resolve', 'win32.relative', 'win32.isAbsolute',
  'decodeURIComponent',
];

const b = (v) => (v ? 'T' : 'F');
function guard(f) {
  try {
    return f();
  } catch (e) {
    return '!' + e.name;
  }
}

function withCwd(cwd, f) {
  const saved = process.cwd;
  process.cwd = () => cwd;
  try {
    return f();
  } finally {
    process.cwd = saved;
  }
}

function row(p) {
  const pr = withCwd('/cwd', () => path.posix.resolve(B, p));
  const wr = withCwd('C:\\cwd', () => path.win32.resolve(W, p));
  return [
    path.posix.join(B, p),
    path.posix.normalize(p),
    pr,
    withCwd('/cwd', () => path.posix.relative(B, pr)),
    b(path.posix.isAbsolute(p)),
    path.win32.join(W, p),
    path.win32.normalize(p),
    wr,
    withCwd('C:\\cwd', () => path.win32.relative(W, wr)),
    b(path.win32.isAbsolute(p)),
    guard(() => decodeURIComponent(p)),
  ];
}

const here = __dirname;
const cases = fs.readFileSync(path.join(here, 'cases.txt'), 'utf8').split('\n');
cases.pop(); // trailing newline
const out = ['# input\t' + COLS.join('\t')];
for (const p of cases) {
  const vals = row(p);
  for (const v of vals) {
    if (v.includes('\t') || v.includes('\n')) throw new Error('separator in output for ' + JSON.stringify(p));
  }
  out.push(p + '\t' + vals.join('\t'));
}
fs.writeFileSync(path.join(here, '..', '..', 'crates', 'pathguard', 'tests', 'data', 'node.tsv'), out.join('\n') + '\n');
process.stderr.write(`node.tsv: ${cases.length} rows\n`);
