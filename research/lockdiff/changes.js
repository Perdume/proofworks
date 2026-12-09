// The package changes between two npm inventories (inventory.js output),
// computed with npm's own semver: the oracle for lockdiff's change list.
//
//   node changes.js <semver-dir> < pairs     (each line: "<id>\t<before.tsv>\t<after.tsv>")
//
// Prints, per pair, one sorted line per change:
//   <id>  kind  name  from  to  level  breaking
// Spec (lockdiff README "Changes"): per package name, the distinct versions of
// its non-link instances before and after; versions only after are added,
// only before are removed. A name absent on one side is added/removed. An
// empty version (npm v1 does not record directory and link dependency
// versions) only marks presence: it is dropped when the name has other
// versions, and a name whose version is unknown on one side is skipped. Else
// each added version (in precedence order) pairs with the highest removed
// version of the same caret group (^ accepts it: same major, or 0.same-minor,
// or 0.0.same-patch); leftovers pair in precedence order; unpaired versions
// are added-version / removed-version. A pair is upgraded or downgraded by
// semver.compare (changed when either is not a valid version), level is
// semver.diff, breaking is an upgrade with !semver.satisfies(to, '^' + from).
const fs = require('fs');
const path = require('path');
const semver = require(path.resolve(process.argv[2]));

const valid = (v) => semver.valid(v) !== null && /^\s*v?\d/.test(v) && !/^\s*=/.test(v);
function order(a, b) {
  const va = valid(a), vb = valid(b);
  if (va && vb) { const c = semver.compare(a, b); if (c) return c; }
  if (va !== vb) return va ? -1 : 1;
  return a < b ? -1 : a > b ? 1 : 0;
}
function versions(file) {
  const m = new Map();
  for (const line of fs.readFileSync(file, 'utf8').split('\n')) {
    if (!line || line.startsWith('!')) continue;
    const f = line.split('\t');
    if (f[5].split(',').includes('link')) continue;
    if (!m.has(f[1])) m.set(f[1], new Set());
    m.get(f[1]).add(f[2]);
  }
  for (const [k, s] of m) {
    if (s.size > 1) s.delete('');               // '' = version not recorded (npm v1 directory deps)
    m.set(k, [...s].sort(order));
  }
  return m;
}
function group(v) {
  if (!valid(v)) return null;
  const s = semver.parse(v);
  return s.major > 0 ? `${s.major}` : s.minor > 0 ? `0.${s.minor}` : `0.0.${s.patch}`;
}
function pair(removed, added) {
  const usedR = removed.map(() => false), usedA = added.map(() => false), pairs = [];
  added.forEach((a, j) => {
    const ga = group(a);
    if (ga === null) return;
    let best = -1;
    removed.forEach((r, i) => { if (!usedR[i] && group(r) === ga) best = i; });
    if (best >= 0) { usedR[best] = true; usedA[j] = true; pairs.push([removed[best], a]); }
  });
  const rr = removed.filter((_, i) => !usedR[i]), ra = added.filter((_, i) => !usedA[i]);
  const n = Math.min(rr.length, ra.length);
  for (let k = 0; k < n; k++) pairs.push([rr[k], ra[k]]);
  return [pairs, rr.slice(n), ra.slice(n)];
}
const out = [];
for (const line of fs.readFileSync(0, 'utf8').split('\n').filter(Boolean)) {
  const [id, bf, af] = line.split('\t');
  const b = versions(bf), a = versions(af);
  const names = [...new Set([...b.keys(), ...a.keys()])].sort();
  const rows = [];
  const row = (kind, name, from, to) => {
    let level = '', breaking = 'false';
    if (from !== null && to !== null && valid(from) && valid(to)) {
      level = semver.diff(from, to) || '';
      if (kind === 'upgraded' && !semver.satisfies(to, '^' + from)) breaking = 'true';
    }
    rows.push([id, kind, name, from ?? '', to ?? '', level, breaking].join('\t'));
  };
  for (const name of names) {
    const vb = b.get(name) || [], va = a.get(name) || [];
    const removed = vb.filter((v) => !va.includes(v)), added = va.filter((v) => !vb.includes(v));
    if (!removed.length && !added.length) continue;
    const unknown = (vs) => vs.length === 1 && vs[0] === '';
    if (vb.length && va.length && (unknown(vb) || unknown(va))) continue;
    if (!vb.length) { added.forEach((v) => row('added', name, null, v)); continue; }
    if (!va.length) { removed.forEach((v) => row('removed', name, v, null)); continue; }
    const [pairs, onlyR, onlyA] = pair(removed, added);
    for (const [f, t] of pairs) {
      const kind = valid(f) && valid(t) ? (semver.compare(f, t) < 0 ? 'upgraded' : semver.compare(f, t) > 0 ? 'downgraded' : 'changed') : 'changed';
      row(kind, name, f, t);
    }
    onlyR.forEach((v) => row('removed-version', name, v, null));
    onlyA.forEach((v) => row('added-version', name, null, v));
  }
  rows.sort();
  out.push(...rows);
}
process.stdout.write(out.join('\n') + (out.length ? '\n' : ''));
