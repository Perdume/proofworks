// Node-side glob libraries. Reads JOBS.jsonl, prints one JSON line per (impl, job).
//   node node_glob.js JOBS.jsonl > out_node.jsonl
// Matchers (asked about every path of the tree; for a pattern that ends in /,
// a directory also as "dir/"):
//   picomatch 4.0.7, micromatch 4.0.8, minimatch 11.0.12
// File-system globbers (run in the laid-out tree):
//   fast-glob 3.3.3, tinyglobby 0.2.17, glob 15.0.3, node:fs globSync (Node's own)
// Every library runs with its defaults except what makes it list directories
// as well as files (bash lists both); picomatch and micromatch also run with
// {posix: true}, the option that turns on POSIX brackets.
const fs = require('fs');
const M = (process.env.ORACLES || '/tmp/ignorespec-oracles') + '/glob-node/node_modules/';
const picomatch = require(M + 'picomatch');
const micromatch = require(M + 'micromatch');
const { minimatch } = require(M + 'minimatch');
const fg = require(M + 'fast-glob');
const { globSync: tinyglob } = require(M + 'tinyglobby');
const { globSync: isaacs } = require(M + 'glob');

const matchers = {
  picomatch: (w) => picomatch(w),
  'picomatch {posix:true}': (w) => picomatch(w, { posix: true }),
  micromatch: (w) => (p) => micromatch.isMatch(p, w),
  'micromatch {posix:true}': (w) => (p) => micromatch.isMatch(p, w, { posix: true }),
  minimatch: (w) => (p) => minimatch(p, w),
};
const globbers = {
  'fast-glob': (w, cwd) => fg.sync(w, { cwd, onlyFiles: false }),
  tinyglobby: (w, cwd) => tinyglob([w], { cwd, onlyFiles: false, expandDirectories: false }),
  glob: (w, cwd) => isaacs(w, { cwd }),
  'node:fs.globSync': (w, cwd) => fs.globSync(w, { cwd }),
};

const lines = fs.readFileSync(process.argv[2], 'utf8').split('\n').filter(Boolean);
const out = [];
for (const line of lines) {
  const j = JSON.parse(line);
  for (const [name, make] of Object.entries(matchers)) {
    try {
      const m = make(j.word);
      const slash = j.word.endsWith('/');
      out.push({ id: j.id, impl: name, out: j.paths.filter(([p, d]) => m(p) || (d && slash && m(p + '/'))).map(([p]) => p) });
    } catch (e) {
      out.push({ id: j.id, impl: name, error: String(e.message || e) });
    }
  }
  for (const [name, run] of Object.entries(globbers)) {
    try {
      out.push({ id: j.id, impl: name, out: run(j.word, j.root).map(String) });
    } catch (e) {
      out.push({ id: j.id, impl: name, error: String(e.message || e) });
    }
  }
}
process.stdout.write(out.map((o) => JSON.stringify(o)).join('\n') + '\n');
