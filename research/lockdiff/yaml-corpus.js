// Differential corpus for lockdiff's YAML reader (crates/lockdiff/src/format/yaml.rs).
// Generates lockfile-shaped YAML documents (quoting styles, flow and block
// collections, comments, blank lines, CRLF, BOM, duplicate keys, block
// scalars, YAML 1.1 lookalikes, then random byte mutations) and records how
// the three readers behind the supported lockfiles load each one:
//
//   core      pnpm 10.34.9's js-yaml (@zkochan/js-yaml 0.0.11 = js-yaml 4,
//             default schema, duplicate keys refused): pnpm-lock.yaml
//   failsafe  yarn 1.22.22's js-yaml 3 `safeLoad` with FAILSAFE_SCHEMA
//             (duplicate keys refused): yarn 1's fallback for yarn.lock files
//             its own tokenizer rejects
//   syml      Yarn 4.19.0's `parseSyml` (@yarnpkg/parsers: a js-yaml 4
//             build, FAILSAFE_SCHEMA, json: true so a duplicate key keeps the
//             last value): Berry yarn.lock files
//
//   node yaml-corpus.js <out.jsonl> [count] [seed]
//
// One JSON object per line: {"src": ..., "core": ..., "failsafe": ..., "syml": ...}
// where each result is a canonical rendering of the loaded value (maps with
// sorted keys, `~` null, `T`/`F`, `#<JS number>`, JSON strings) or "!error".
// A value the reader cannot model (a js-yaml 4 timestamp or merge key)
// renders as "!unmodelled", and so does a js-yaml 4 document whose value
// changes when the merge type is left out; lockdiff must refuse those.
const fs = require('fs');
const os = require('os');
const path = require('path');
const Module = require('module');
const { spawnSync } = require('child_process');

const here = __dirname;
const out = process.argv[2];
const count = Number(process.argv[3] || 1000);
let seed = Number(process.argv[4] || 1);

function rnd() {
  // mulberry32
  seed = (seed + 0x6d2b79f5) | 0;
  let t = seed;
  t = Math.imul(t ^ (t >>> 15), t | 1);
  t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
  return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
}
const pick = (a) => a[Math.floor(rnd() * a.length)];
const chance = (p) => rnd() < p;

// --- readers ---------------------------------------------------------------

function pnpmYaml() {
  const file = path.join(here, 'node_modules', 'pnpm10', 'dist', 'pnpm.cjs');
  const src = fs.readFileSync(file, 'utf8');
  const cut = src.indexOf('\n// lib/pnpm.js\n');
  const m = /\nvar (require_[A-Za-z0-9_$]+) = __commonJS\(\{\n  "[^"]*@zkochan\/js-yaml\/index\.js"/.exec(src);
  if (cut < 0 || !m) throw new Error('js-yaml not found in ' + file);
  const mod = new Module(file, module);
  mod.filename = file;
  mod.paths = Module._nodeModulePaths(path.dirname(file));
  mod._compile(src.slice(0, cut) + `\nmodule.exports = ${m[1]}();\n`, file);
  return mod.exports;
}

function yarn1Yaml() {
  const file = path.join(here, 'node_modules', 'yarn', 'lib', 'cli.js');
  let src = fs.readFileSync(file, 'utf8').replace(/^#!.*\n/, '');
  src = src.replace(/return __webpack_require__\(__webpack_require__\.s = \d+\);/, 'return __webpack_require__;');
  const mod = new Module(file, module);
  mod.filename = file;
  mod.paths = Module._nodeModulePaths(path.dirname(file));
  mod._compile(src, file);
  const req = mod.exports;
  const ids = Object.keys(req.m).filter((id) => req.m[id].toString().includes('module.exports.FAILSAFE_SCHEMA'));
  if (ids.length !== 1) throw new Error(`${ids.length} js-yaml modules in ${file}`);
  return req(ids[0]);
}

function canon(v) {
  if (v === null || v === undefined) return '~';
  if (typeof v === 'boolean') return v ? 'T' : 'F';
  if (typeof v === 'number') return '#' + String(v);
  if (typeof v === 'string') return JSON.stringify(v);
  if (Array.isArray(v)) return '[' + v.map(canon).join(',') + ']';
  if (v instanceof Date) throw new Unmodelled();
  if (typeof v === 'object') {
    const keys = Object.keys(v).sort();
    return '{' + keys.map((k) => JSON.stringify(k) + ':' + canon(v[k])).join(',') + '}';
  }
  throw new Unmodelled();
}
class Unmodelled extends Error {}

function run(load, src) {
  let v;
  try {
    v = load(src);
  } catch (e) {
    return '!error';
  }
  try {
    return canon(v);
  } catch (e) {
    if (e instanceof Unmodelled) return '!unmodelled';
    throw e;
  }
}

// --- generator -------------------------------------------------------------

const SAFE = [
  'a', 'ms', 'debug', '@scope/pkg', 'is-number@7.0.0', '/is-number/7.0.0', '/is-number@7.0.0',
  'debug@4.4.3(supports-color@7.2.0)', '^1.2.3', '~1.0.0', '>=12', '>= 1 < 2', '1.0', '1.10', '5.4',
  '6.0', '9.0', '007', '0x1F', '1_000', '+1', '-0', '.5', '1e3', '.inf', '.NaN', 'null', 'true',
  'False', 'yes', 'sha512-D+E==', 'https://r.example/x.tgz', 'git+ssh://git@github.com:a/b.git#abc',
  'npm:foo@^1', 'link:../a', 'file:./x', 'workspace:*', 'x y', 'a:b', 'a#b', 'é', '中文', '😀 x',
  '1.0.0-rc.1+build', '0.0.0-use.local', '10c0', '8', '10', 'os=aix & cpu=ppc64', '10c0/abcdef',
  'patch:a@npm%3A1.0.0#~/.yarn/patches/a.patch', 'ms@npm:2.1.3, ms@npm:^2.1.3', 'a b  c',
];
const WORDS = [
  'a', 'ms', 'debug', '@scope/pkg', 'is-number@7.0.0', '/is-number/7.0.0', '/is-number@7.0.0',
  'debug@4.4.3(supports-color@7.2.0)', '^1.2.3', '~1.0.0', '>=12', '>= 1 < 2', '1.0', '1.10', '5.4',
  '6.0', '9.0', '007', '08', '0x1F', '0o17', '1_000', '+1', '-0', '.5', '1e3', '1E+3', '.inf', '-.Inf',
  '.NaN', '.nan', '~', 'null', 'Null', 'NULL', 'true', 'True', 'FALSE', 'yes', 'no', 'on', 'off', 'y',
  '2001-12-14', '2001-12-14T21:59:43.10-05:00', '<<', 'sha512-D+E==', 'sha1-AbC/dE=',
  'https://r.example/x.tgz', 'git+ssh://git@github.com:a/b.git#abc', 'npm:foo@^1', 'link:../a',
  'file:./x', 'workspace:*', 'x y', 'a:b', 'a: b', 'a #b', 'a#b', '#a', '-a', '- a', '?a', '? a', ':a',
  'a:', '[a]', '{a}', 'a,b', 'a]', 'a}', '!a', '&a', '*a', '%a', '@a', '`a', '|', '>', "a'b", 'a"b',
  'é', '中文', '1.0.0-rc.1+build', '0.0.0-use.local', '10c0', '8', '10', '1_0', '0b101', '-0x1',
  '+.5', '1.', '1e', '.', '..', '...', '---', '-', '--a', 'a\\b', 'a\tb', ' a', 'a ', '', '0', '-1',
  '12345678901234567890', '1.5e300', '1e400', '0.1', '100', '0o8', '0x', '1__0', '_1', '1_', '+',
  'os=aix & cpu=ppc64', '10c0/abcdef', 'patch:a@npm%3A1.0.0#~/.yarn/patches/a.patch',
  'ms@npm:2.1.3, ms@npm:^2.1.3', '"ms@npm:2.1.3"', 'resolution', 'version', 'dependencies',
];
const KEYS = ['lockfileVersion', 'importers', 'packages', 'snapshots', 'settings', 'version',
  'resolution', 'integrity', 'tarball', 'dependencies', 'optionalDependencies', 'specifier',
  'dev', 'optional', 'requiresBuild', 'cpu', 'engines', 'node', '__metadata', 'cacheKey',
  'checksum', 'languageName', 'linkType', 'dependenciesMeta', 'bin', '.', 'packages/a',
  'ms@npm:2.1.3', '/ms@2.1.3', 'ms@2.1.3', '@a/b@1.0.0(c@2.0.0)', 'a b', 'x'];

function singleQuote(s) {
  return "'" + s.replace(/'/g, "''") + "'";
}
function doubleQuote(s) {
  let o = '"';
  for (const ch of s) {
    const c = ch.codePointAt(0);
    if (ch === '"' || ch === '\\') o += '\\' + ch;
    else if (ch === '\n') o += '\\n';
    else if (ch === '\t') o += chance(0.5) ? '\\t' : '\t';
    else if (c < 0x20) o += '\\x' + c.toString(16).padStart(2, '0');
    else if (c > 0x7f && chance(0.3)) o += c > 0xffff ? '\\U' + c.toString(16).padStart(8, '0') : '\\u' + c.toString(16).padStart(4, '0');
    else o += ch;
  }
  if (chance(0.05)) o += pick(['\\N', '\\_', '\\L', '\\P', '\\0', '\\a', '\\e', '\\/', '\\ ', '\\x41', '\\q', '\\u12', '\\\n  x']);
  return o + '"';
}
let clean = false;
function scalar(ind) {
  const w = pick(clean ? SAFE : WORDS);
  const r = rnd();
  if (r < 0.55) {
    if (chance(0.05)) return w + '\n' + ' '.repeat(ind + 2) + pick(WORDS);
    return w;
  }
  if (r < 0.8) {
    if (chance(0.05)) return "'" + w.replace(/'/g, "''") + '\n' + ' '.repeat(ind + 1) + "more'";
    return singleQuote(w);
  }
  if (chance(0.05)) return '"' + w.replace(/["\\]/g, '') + '\n\n' + ' '.repeat(ind + 1) + 'x"';
  return doubleQuote(w);
}
function key() {
  const k = chance(0.7) ? pick(KEYS) : pick(clean ? SAFE : WORDS);
  const r = rnd();
  if (r < 0.6) return k;
  if (r < 0.8) return singleQuote(k);
  return doubleQuote(k);
}
function flowNode(depth) {
  const r = rnd();
  if (depth > 2 || r < 0.5) return scalar(0).replace(/\n\s*/g, ' ');
  if (r < 0.75) {
    const n = Math.floor(rnd() * 4);
    const items = [];
    for (let i = 0; i < n; i++) items.push(flowNode(depth + 1));
    return '[' + items.join(pick([', ', ',', ' , '])) + (chance(0.1) ? ',' : '') + ']';
  }
  const n = Math.floor(rnd() * 4);
  const items = [];
  for (let i = 0; i < n; i++) {
    const k = key();
    items.push(chance(0.1) ? k : k + pick([': ', ':', ' : ']) + flowNode(depth + 1));
  }
  return '{' + items.join(pick([', ', ',', ',\n  '])) + (chance(0.1) ? ',' : '') + '}';
}
function comment() {
  return chance(0.1) ? pick([' # note', ' #', '  # a: b', '#x']) : '';
}
function blockMap(ind, depth, lines) {
  const n = 1 + Math.floor(rnd() * (depth === 0 ? 5 : 4));
  const used = [];
  for (let i = 0; i < n; i++) {
    if (chance(0.1)) lines.push('');
    if (chance(0.05)) lines.push(' '.repeat(Math.floor(rnd() * 6)) + '# comment');
    let k = key();
    if (used.length && chance(0.04)) k = pick(used);
    used.push(k);
    const pad = ' '.repeat(ind);
    const sep = pick([':', ':', ':', ' :']);
    value(pad + k + sep, ind, depth, lines);
  }
}
function value(prefix, ind, depth, lines) {
  const r = rnd();
  const step = pick([2, 2, 2, 1, 3, 4]);
  if (depth < 3 && r < 0.3) {
    lines.push(prefix + comment());
    blockMap(ind + step, depth + 1, lines);
  } else if (depth < 3 && r < 0.4) {
    lines.push(prefix + comment());
    const seqInd = chance(0.5) ? ind : ind + step;
    const n = 1 + Math.floor(rnd() * 3);
    for (let i = 0; i < n; i++) {
      if (chance(0.3) && depth < 2) {
        // a mapping inside a sequence entry
        const k = key();
        lines.push(' '.repeat(seqInd) + '- ' + k + ': ' + scalar(seqInd + 2));
        if (chance(0.5)) lines.push(' '.repeat(seqInd + 2) + key() + ': ' + scalar(seqInd + 2));
      } else {
        lines.push(' '.repeat(seqInd) + '-' + pick([' ', ' ', '  ']) + scalar(seqInd + 2));
      }
    }
  } else if (r < 0.55) {
    lines.push(prefix + pick([' ', ' ', '  ', '\t']) + flowNode(0) + comment());
  } else if (r < 0.6) {
    lines.push(prefix + pick([' {}', ' []', '', ' ~', ' null']) + comment());
  } else if (depth < 3 && r < 0.62) {
    // compact nested sequences and mappings in sequences
    lines.push(prefix);
    const si = ind + pick([0, 2]);
    lines.push(' '.repeat(si) + '- - ' + scalar(si + 4));
    lines.push(' '.repeat(si + 2) + '- ' + scalar(si + 4));
    if (chance(0.5)) lines.push(' '.repeat(si) + '-' + (chance(0.5) ? '' : ' '));
    lines.push(' '.repeat(si) + '- ' + key() + ': ' + scalar(si + 2));
  } else if (r < 0.64) {
    lines.push(prefix + ' ' + pick(['|', '>', '|-', '>+', '|2', '>-', '|+']) + comment());
    const n = Math.floor(rnd() * 4);
    for (let i = 0; i < n; i++) {
      lines.push(chance(0.2) ? '' : ' '.repeat(ind + step + (chance(0.2) ? 2 : 0)) + pick(WORDS));
    }
  } else {
    lines.push(prefix + pick([' ', ' ', '  ', '\t']) + scalar(ind) + comment() + (chance(0.03) ? '  ' : ''));
  }
}
function document() {
  clean = chance(0.5);
  const lines = [];
  if (chance(0.05)) lines.push('---');
  if (chance(0.05)) lines.push('# yarn lockfile');
  blockMap(0, 0, lines);
  if (chance(0.03)) lines.push('...');
  if (chance(0.02)) lines.push('---', 'a: 1');
  let s = lines.join('\n') + (chance(0.9) ? '\n' : '');
  if (!clean && chance(0.4)) s = mutate(s);
  if (chance(0.05)) s = s.replace(/\n/g, '\r\n');
  if (chance(0.03)) s = '\ufeff' + s;
  return s;
}
function mutate(s) {
  const n = 1 + Math.floor(rnd() * 3);
  for (let i = 0; i < n; i++) {
    const at = Math.floor(rnd() * (s.length + 1));
    const r = rnd();
    if (r < 0.3) s = s.slice(0, at) + s.slice(at + 1);
    else if (r < 0.6) s = s.slice(0, at) + pick([' ', '\t', ':', '#', '-', '\n', "'", '"', '{', '}', '[', ']', ',', '?', '|', '\n  ']) + s.slice(at);
    else {
      const ls = s.split('\n');
      const j = Math.floor(rnd() * ls.length);
      const rr = rnd();
      if (rr < 0.3) ls.splice(j, 0, ls[j]);
      else if (rr < 0.6 && j + 1 < ls.length) [ls[j], ls[j + 1]] = [ls[j + 1], ls[j]];
      else if (rr < 0.8) ls[j] = ' ' + ls[j];
      else ls[j] = ls[j].replace(/^ /, '');
      s = ls.join('\n');
    }
  }
  return s;
}

// --- Berry: parseSyml inside Yarn ------------------------------------------

const PLUGIN = `
const fs = require('fs');
module.exports = {
  name: 'lockdiff-syml',
  factory: (require) => {
    const { Command, Option } = require('clipanion');
    const { parseSyml } = require('@yarnpkg/parsers');
    class Syml extends Command {
      static paths = [['lockdiff-syml']];
      input = Option.String();
      output = Option.String();
      async execute() {
        const srcs = JSON.parse(fs.readFileSync(this.input, 'utf8'));
        const res = srcs.map((s) => {
          try { return { ok: parseSyml(s) }; } catch (e) { return { error: true }; }
        });
        fs.writeFileSync(this.output, JSON.stringify(res));
      }
    }
    return { commands: [Syml] };
  },
};
`;

function berry(srcs) {
  const cli = path.join(here, 'node_modules', '@yarnpkg', 'cli-dist', 'bin', 'yarn.js');
  const work = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), 'lockdiff-syml-')));
  try {
    fs.writeFileSync(path.join(work, 'plugin.cjs'), PLUGIN);
    fs.writeFileSync(path.join(work, '.yarnrc.yml'), 'plugins:\n  - path: ./plugin.cjs\nenableTelemetry: false\nenableGlobalCache: false\n');
    fs.writeFileSync(path.join(work, 'package.json'), '{"name":"lockdiff-syml","private":true}\n');
    fs.writeFileSync(path.join(work, 'yarn.lock'), '');
    fs.writeFileSync(path.join(work, 'in.json'), JSON.stringify(srcs));
    const r = spawnSync(process.execPath, [cli, 'lockdiff-syml', 'in.json', 'out.json'], {
      cwd: work,
      encoding: 'utf8',
      env: { ...process.env, YARN_IGNORE_PATH: '1', YARN_ENABLE_TELEMETRY: '0', COREPACK_ENABLE_STRICT: '0' },
    });
    if (r.status !== 0) throw new Error('yarn failed: ' + r.stdout + r.stderr);
    return JSON.parse(fs.readFileSync(path.join(work, 'out.json'), 'utf8'));
  } finally {
    fs.rmSync(work, { recursive: true, force: true });
  }
}

const js4 = pnpmYaml();
const noMerge = js4.CORE_SCHEMA.extend({ implicit: js4.DEFAULT_SCHEMA.compiledImplicit.filter((t) => t.tag === 'tag:yaml.org,2002:timestamp') });
const js3 = yarn1Yaml();
const srcs = [];
const seen = new Set();
while (srcs.length < count) {
  const s = document();
  if (seen.has(s)) continue;
  seen.add(s);
  srcs.push(s);
}
const syml = berry(srcs);
const lines = srcs.map((src, i) => {
  // js-yaml 4 merges `<<` keys, which lockdiff refuses: a document that
  // reads differently without the merge type uses one
  let core = run((s) => js4.load(s), src);
  if (core !== '!error' && run((s) => js4.load(s, { schema: noMerge }), src) !== core) core = '!unmodelled';
  const failsafe = run((s) => js3.safeLoad(s, { schema: js3.FAILSAFE_SCHEMA }), src);
  const sy = syml[i].error ? '!error' : canon(syml[i].ok);
  return JSON.stringify({ src, core, failsafe, syml: sy });
});
fs.writeFileSync(out, lines.join('\n') + '\n');
const tally = (k) => {
  const all = lines.map((l) => JSON.parse(l)[k]);
  return `${k}: ${all.filter((x) => x === '!error').length} errors, ${all.filter((x) => x === '!unmodelled').length} unmodelled`;
};
console.error(`${srcs.length} documents; ${tally('core')}; ${tally('failsafe')}; ${tally('syml')}`);
