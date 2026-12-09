// Replay oracle for the Node.js checks in crates/pathguard/src/idiom.rs.
// Each function is the check's code as the catalog shows it, run by Node 22
// on idiom_cases.tsv; writes ../../crates/pathguard/tests/data/idioms-node.tsv.
// process.cwd() is pinned (/cwd, C:\cwd) as in node_probe.js.
'use strict';
const fs = require('fs');
const nodePath = require('path');

const BASE = '/srv/app';
const WBASE = 'C:\\srv\\app';

class Blocked extends Error {}

function posix(fn) {
  return (base, p) => {
    const path = nodePath.posix;
    return fn(path, base, p);
  };
}
function win32(fn) {
  return (base, p) => {
    const path = nodePath.win32;
    return fn(path, base, p);
  };
}

const CHECKS = {
  'node.join-startswith': ['posix', posix((path, base, p) => {
    const full = path.join(base, p);
    if (!full.startsWith(base)) throw new Blocked();
    return full;
  })],
  'node.resolve-startswith': ['posix', posix((path, base, p) => {
    const full = path.resolve(base, p);
    if (!full.startsWith(base)) throw new Blocked();
    return full;
  })],
  'node.resolve-startswith-sep': ['posix', posix((path, base, p) => {
    const full = path.resolve(base, p);
    if (!full.startsWith(base + path.sep)) throw new Blocked();
    return full;
  })],
  'node.relative': ['posix', posix((path, base, p) => {
    const full = path.resolve(base, p);
    const rel = path.relative(base, full);
    if (rel.startsWith('..') || path.isAbsolute(rel)) throw new Blocked();
    return full;
  })],
  'node.decode-after-check': ['posix', posix((path, base, p) => {
    if (p.includes('..')) throw new Blocked();
    const full = path.join(base, decodeURIComponent(p));
    return full;
  })],
  'node.win32.join-startswith-sep': ['windows', win32((path, base, p) => {
    const full = path.join(base, p);
    if (!full.startsWith(base + '\\')) throw new Blocked();
    return full;
  })],
  'node.win32.resolve-startswith-sep': ['windows', win32((path, base, p) => {
    const full = path.resolve(base, p);
    if (!full.startsWith(base + '\\')) throw new Blocked();
    return full;
  })],
  'node.win32.relative': ['windows', win32((path, base, p) => {
    const full = path.resolve(base, p);
    const rel = path.relative(base, full);
    if (rel.startsWith('..') || path.isAbsolute(rel)) throw new Blocked();
    return full;
  })],
};

function outcome(fn, base, p) {
  try {
    return 'opens:' + fn(base, p);
  } catch (e) {
    if (e instanceof Blocked) return 'blocked';
    return 'error:' + e.name;
  }
}

const here = __dirname;
const cases = fs.readFileSync(nodePath.join(here, 'idiom_cases.tsv'), 'utf8').split('\n');
cases.pop();
const out = [];
for (const [check, [os, fn]] of Object.entries(CHECKS)) {
  const base = os === 'posix' ? BASE : WBASE;
  process.cwd = () => (os === 'posix' ? '/cwd' : 'C:\\cwd');
  for (const line of cases) {
    const tab = line.indexOf('\t');
    if (line.slice(0, tab) !== os) continue;
    const p = line.slice(tab + 1);
    out.push(`${check}\t${p}\t${outcome(fn, base, p)}`);
  }
}
fs.writeFileSync(nodePath.join(here, '..', '..', 'crates', 'pathguard', 'tests', 'data', 'idioms-node.tsv'), out.join('\n') + '\n');
process.stderr.write(`idioms-node.tsv: ${out.length} rows\n`);
