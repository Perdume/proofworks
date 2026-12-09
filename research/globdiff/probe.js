// Oracle for crates/globdiff: asks the pinned npm glob libraries.
//   node probe.js < groups.jsonl > answers.jsonl
// Input: one JSON object per line, {"p": pattern, "o": {dot, nocase, matchBase, posix}, "f": [paths]}.
// Output: one line per input line, {"minimatch9": "01E..", ...}: per path '1' match, '0' no
// match, 'E' the library threw (for the pattern or for this path).
'use strict';
const M = __dirname + '/node_modules/';
const mm = (name) => {
  const { minimatch } = require(M + name);
  return (p, o) => (f) => minimatch(f, p, o);
};
const pm = (name) => {
  const picomatch = require(M + name);
  return (p, o) => picomatch(p, o);
};
const libs = {
  minimatch9: mm('minimatch9'),
  minimatch10: mm('minimatch10'),
  minimatch11: mm('minimatch11'),
  picomatch4: pm('picomatch4'),
  picomatch403: pm('picomatch403'),
  picomatch2: pm('picomatch2'),
};
const lines = require('fs').readFileSync(0, 'utf8').split('\n').filter(Boolean);
const out = [];
for (const line of lines) {
  const g = JSON.parse(line);
  const r = {};
  for (const [name, make] of Object.entries(libs)) {
    const o = { dot: !!g.o.dot, nocase: !!g.o.nocase, matchBase: !!g.o.matchBase };
    // picomatch `posix: true` (fast-glob, tinyglobby); minimatch has no such option.
    if (g.o.posix && name.startsWith('picomatch')) o.posix = true;
    let m = null;
    try { m = make(g.p, o); } catch (e) { m = null; }
    let s = '';
    for (const f of g.f) {
      if (m === null) { s += 'E'; continue; }
      try { s += m(f) ? '1' : '0'; } catch (e) { s += 'E'; }
    }
    r[name] = s;
  }
  out.push(JSON.stringify(r));
}
process.stdout.write(out.join('\n') + (out.length ? '\n' : ''));
