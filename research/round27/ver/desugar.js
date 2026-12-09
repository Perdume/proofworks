// node-semver oracle for semverreq's Display/Ord API and maxSatisfying.
//
//   cd research/round27/ver && npm ci && node desugar.js
//
// Writes crates/semverreq/tests/data/desugar.tsv (deterministic: fixed PRNG
// seed, pinned semver from package-lock.json). Rows, tab separated:
//   R  range  valid(0/1)  new Range(range).range          (the desugared form)
//   V  input  valid(0/1)  new SemVer(input).version       (the printed version)
//   C  a  b  semver.compare(a, b)                         (-1, 0, 1)
//   M  range  maxSatisfying(pool, range) or "-"  then the pool, one per column
// The ranges are crafted edge cases plus a fuzz over npm's range grammar.
const fs = require('fs');
const path = require('path');
const semver = require('semver');

const ROOT = path.resolve(__dirname, '..', '..', '..');
const OUT = path.join(ROOT, 'crates', 'semverreq', 'tests', 'data', 'desugar.tsv');

// mulberry32: small deterministic PRNG.
let seed = 0x5e3a27;
function rnd() {
  seed |= 0; seed = (seed + 0x6d2b79f5) | 0;
  let t = Math.imul(seed ^ (seed >>> 15), 1 | seed);
  t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
  return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
}
const pick = (a) => a[Math.floor(rnd() * a.length)];
const int = (lo, hi) => lo + Math.floor(rnd() * (hi - lo + 1));

const CRAFT = [
  '*', '', 'x', 'X', '1', '1.2', '1.2.3', '1.x', '1.2.x', '1.X', '1.*', '1.2.*', '*.*.*',
  '=1.2.3', 'v1.2.3', '=v1.2.3', '==1.2.3', 'v=1.2.3', '>1.2.3', '<1.2.3', '>=1.2.3', '<=1.2.3',
  '> 1.2.3', '>=  1.2.3', '< =1.2.3', '^1.2.3', '^0.2.3', '^0.0.3', '^0.0', '^0', '^0.x', '^1.x',
  '^0.0.x', '^1.2.x', '^1.2', '^ 1.2.3', '^v1.2.3', '^0.2.3-beta.2', '^0.0.3-beta', '^1.2.3-alpha',
  '^1.2.3+build', '~1.2.3', '~1.2', '~1', '~0', '~0.2.3', '~1.2.3-beta.2', '~1.x', '~>1.2.3',
  '~> 1.2', '~ 1.2.3', '>=1.2.3 <2.0.0', '>1.0.0 <1.5.0', '>=1.2.0 <1.3.0', '1.2.3 - 2.3.4',
  '1.2 - 2.3', '1.2.3 - 2.3', '1 - 2', '1.2.3 - 2', '* - 2', '1.2.3 - *', 'x - x',
  '1.2.3-beta - 2.3.4-rc.1', '1.2.3+b - 2.3.4+b', '1.2.3 || 2.3.4', '^1.0.0 || ^2.0.0',
  '<1.0.0 || >=2.0.0', '1.2.3 ||', '|| 1.2.3', '||', ' || ', '1 || * || 2', '<0.0.0-0',
  '<0.0.0', '>=0.0.0', '>=0.0.0-0', '<0.0.0-0 || 1.2.3', '>*', '<*', '>=*', '<=*', '>1', '>1.2',
  '<1', '<1.2', '>=1', '>=1.2', '<=1', '<=1.2', '>x', '<x.x', '=1', '=1.2', '>1.x', '<=1.2.x',
  '>=1.2.3 >=1.2.3', '1.2.3 1.2.3', '>=1.2.3 >1.2.3', '1.2.3 - 2.3.4 || 3.x',
  '  1.2.3   ||   ^2.0.0  ', '1.2.3 ', '01.2.3', '1.02.3', '1.2.03', '1.2.3-01',
  '1.2.3-0.a', '1.2.3-a.b.c.10.d.5', '1.2.3-beta.2+build.11.e0f985a', '9007199254740991.0.0',
  '9007199254740992.0.0', '1.2.3.4', '1.2.3-', '1.2.3+', '>=', '<', 'foo', '1.2.3 2.3.4 -',
  '^^1', '~~1', '>= <', 'a.b.c', '1.x.3', '*.2.3', '1.*.3', 'x.1', '^1.x.3', '~x.1', '1.2.3 - x.1',
  '>=1.2.3-alpha <1.2.3', '>=1.0.0-alpha', '>=1.2.3-alpha.1 <1.2.4', '1.2.3 - 1.2.3',
  '>=1.2.3 <1.2.3', '>1.2.3 <1.2.3', '<1.2.3 >1.2.3', '^1.2.3 <1.0.0', '~1.2.3 >=1.3.0',
];

function rnum() { return pick([0, 0, 1, 1, 2, 3, 10]); }
function partial(allowWild = true, allowPre = true) {
  const k = rnd();
  if (allowWild && k < 0.12) return pick(['*', 'x', 'X']);
  if (allowWild && k < 0.25) return `${rnum()}.${pick(['x', 'X', '*'])}`;
  if (allowWild && k < 0.32) return `${rnum()}.${rnum()}.${pick(['x', '*'])}`;
  if (allowWild && k < 0.42) return `${rnum()}`;
  if (k < 0.55) return `${rnum()}.${rnum()}`;
  let base = `${rnum()}.${rnum()}.${rnum()}`;
  if (allowPre && rnd() < 0.3) base += '-' + pick(['alpha', 'alpha.1', 'beta', 'beta.2', 'rc.1', '0', '1', 'x.y']);
  if (rnd() < 0.05) base += '+build.' + int(1, 9);
  return base;
}
function comparator() {
  const k = rnd();
  const pre = rnd() < 0.08 ? pick(['v', '=', 'v=', '=v']) : '';
  if (k < 0.3) return pick(['^', '~', '~>']) + (rnd() < 0.1 ? ' ' : '') + pre + partial();
  if (k < 0.55) {
    const op = pick(['', '=', '>', '<', '>=', '<=']);
    return op + (rnd() < 0.1 ? ' ' : '') + pre + partial();
  }
  return pre + partial();
}
function andSet() {
  if (rnd() < 0.18) return partial(true) + ' - ' + partial(true);
  const n = int(1, 3);
  const out = [];
  for (let i = 0; i < n; i++) out.push(comparator());
  return out.join(rnd() < 0.1 ? '  ' : ' ');
}
function randRange() {
  const n = int(1, 3);
  const out = [];
  for (let i = 0; i < n; i++) out.push(andSet());
  return out.join(pick([' || ', '||', ' ||', '|| ']));
}

const ranges = [...CRAFT];
for (let i = 0; i < 3000; i++) ranges.push(randRange());

const POOL = [
  '0.0.0', '0.0.1', '0.0.3', '0.0.4', '0.1.0', '0.2.3', '0.2.5', '0.3.0', '1.0.0', '1.0.0-0',
  '1.0.0-alpha', '1.0.0-alpha.1', '1.0.0-alpha.beta', '1.0.0-beta', '1.0.0-beta.2', '1.0.0-beta.11',
  '1.0.0-rc.1', '1.2.0', '1.2.3', '1.2.3-alpha', '1.2.3-alpha.1', '1.2.3-beta', '1.2.3-rc.1',
  '1.2.3+build', '1.2.4', '1.2.4-alpha', '1.2.10', '1.3.0', '1.3.0-beta', '1.9.9', '2.0.0',
  '2.0.0-rc.1', '2.3.4', '2.3.5', '3.0.0', '10.0.0', 'v1.2.3', '=1.2.3', ' 1.2.3 ', 'v 1.2.3',
  '1.2', '1.2.3.4', '01.2.3', '1.2.3-01', 'x', '', '1.2.3-x.7.z.92', '9007199254740991.0.0',
  '9007199254740992.0.0', '1.2.3-9007199254740992', '1.2.3-0.3.7',
];

const rows = [];
const seen = new Set();
for (const r of ranges) {
  if (r.includes('\t') || r.includes('\n') || seen.has(r)) continue;
  seen.add(r);
  let valid = 0;
  let desugared = '';
  try {
    desugared = new semver.Range(r).range;
    valid = 1;
  } catch (e) { /* invalid */ }
  rows.push(['R', r, String(valid), desugared].join('\t'));
}
for (const v of POOL) {
  let valid = 0;
  let printed = '';
  try {
    printed = new semver.SemVer(v).version;
    valid = 1;
  } catch (e) { /* invalid */ }
  rows.push(['V', v, String(valid), printed].join('\t'));
}
const validPool = POOL.filter((v) => semver.valid(v) !== null);
for (const a of validPool) {
  for (const b of validPool) rows.push(['C', a, b, String(semver.compare(a, b))].join('\t'));
}
let i = 0;
for (const r of seen) {
  // A deterministic sub-pool per range keeps the file small.
  const sub = POOL.filter((_, k) => (k + i) % 3 === 0 || k % 7 === i % 7);
  i++;
  let max = '-';
  try {
    new semver.Range(r);
    max = semver.maxSatisfying(sub, r) ?? '-';
  } catch (e) { continue; }
  rows.push(['M', r, max, ...sub].join('\t'));
}

fs.mkdirSync(path.dirname(OUT), { recursive: true });
const head = [
  `# AUTO-GENERATED by research/round27/ver/desugar.js with semver ${require('semver/package.json').version} -- do not edit by hand.`,
  '# R range valid desugared | V input valid printed | C a b compare | M range maxSatisfying pool...',
];
fs.writeFileSync(OUT, head.concat(rows).join('\n') + '\n');
const count = (t) => rows.filter((x) => x.startsWith(t + '\t')).length;
console.log(`wrote ${path.relative(ROOT, OUT)}: ${count('R')} ranges, ${count('V')} versions, ${count('C')} comparisons, ${count('M')} maxSatisfying`);
