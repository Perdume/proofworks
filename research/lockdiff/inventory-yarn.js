// Yarn 1's own reading of yarn.lock files: the Lockfile class inside the
// pinned yarn 1.22.22 CLI bundle (node_modules/yarn/lib/cli.js), the code
// behind `yarn install --frozen-lockfile`.
//
//   node inventory-yarn.js <yarn-package-dir> <out-dir> < list
//
// Each stdin line is "<id>\t<lockfile path>". The lockfile is copied alone
// into a scratch directory and read with `Lockfile.fromDirectory` (strip BOM,
// merge-conflict handling, the v1 tokenizer, the YAML fallback, Berry files
// read as empty), then every key is looked up with `getLocked` (string
// aliases followed, `explodeEntry` defaults applied). <out-dir>/<id>.tsv gets
// one sorted line per distinct entry, in lockdiff's inventory columns:
//
//   id  name  version  resolved  integrity  flags  link-target
//
//   id         the entry's patterns, in file order, joined with ", "
//   name       Yarn's name for the entry (`name` field or the first pattern's
//              name), except that an `npm:` alias pattern (`a@npm:b@^1`)
//              names the aliased package (b), and a pattern whose range is
//              the entry's own registry-form tarball URL names the package
//              that URL names (`ms-tarball@https://r/ms/-/ms-2.1.2.tgz`: ms)
//   integrity  the `integrity` field; without one, the sha1 Yarn checks from
//              the `#<40 hex>` fragment of a non-git `resolved` URL, as SRI
//              (`sha1-<base64>`)
//   flags      none (yarn.lock records no dev, optional or install-script facts)
//
// then one "!edge  yarn.lock  name  (empty)  range  invalid" line per pattern
// of an entry (its id split at ", ") whose semver range, or the range of an
// `npm:` alias, the entry's version does not satisfy (npm's node-semver,
// strict like lockdiff's semverreq; Yarn 1 itself is loose, which differs
// only on version and range strings registries do not publish): Yarn 1
// records no project declarations, but every pattern is one.
//
// A file Yarn refuses yields "!error\t<message>". A trailing "!note\tmerge"
// or "!note\tconflict" line says Yarn merged conflict markers or gave up on
// them (and then ignores the lockfile); "!note\tberry" alone says the parsed
// file has a truthy `__metadata`, which Yarn 1 takes for a Yarn 2+ lockfile
// and ignores.
//
// Where Yarn 1 would go on with values it cannot use, this reading stops with
// an error, as an install that reaches them does: a lockfile that parses to
// something other than a mapping, an entry that is a list or a truthy
// non-object (explodeEntry throws on those), and a `name`, `version`,
// `resolved` or `integrity` that is an object.
const fs = require('fs');
const os = require('os');
const path = require('path');
const Module = require('module');

const semver = require(path.resolve(__dirname, 'node_modules', 'npm', 'node_modules', 'semver'));
const yarnDir = path.resolve(process.argv[2]);
const outDir = path.resolve(process.argv[3]);

// The bundle is a webpack image whose bootstrap runs the CLI entry module.
// Returning the module loader instead gives the bundled modules themselves.
function loadYarn() {
  const file = path.join(yarnDir, 'lib', 'cli.js');
  let src = fs.readFileSync(file, 'utf8').replace(/^#!.*\n/, '');
  const entry = /return __webpack_require__\(__webpack_require__\.s = \d+\);/;
  if (!entry.test(src)) throw new Error('no webpack entry in ' + file);
  src = src.replace(entry, 'return __webpack_require__;');
  const m = new Module(file, module);
  m.filename = file;
  m.paths = Module._nodeModulePaths(path.dirname(file));
  m._compile(src, file);
  const req = m.exports;
  const find = (marker) => {
    const ids = Object.keys(req.m).filter((id) => req.m[id].toString().includes(marker));
    if (ids.length !== 1) throw new Error(`${ids.length} modules contain ${marker}`);
    return req(ids[0]);
  };
  return {
    Lockfile: find('Lockfile.fromDirectory = ').default,
    parse: find('function extractConflictVariants(str)').default,
    normalizePattern: find('function normalizePattern(pattern)').normalizePattern,
  };
}

// `/<name>/-/<name>-<version>.tgz` (also `@scope/name`, `@scope%2fname`):
// the package a registry-form tarball URL names, as lockdiff's
// source::registry_tarball reads it.
function tarballName(url) {
  let u;
  try { u = new URL(url); } catch { return null; }
  if (u.protocol !== 'http:' && u.protocol !== 'https:') return null;
  const p = u.pathname.replace(/^\//, '');
  const base = p.split('/').pop();
  if (!base.endsWith('.tgz')) return null;
  const parts = p.split('/-/');
  if (parts.length < 2) return null;
  const after = parts[parts.length - 1];
  const pre = parts[parts.length - 2];
  if (after !== base && !(after.startsWith('@') && after.split('/').slice(1).join('/') === base)) return null;
  const segs = pre.split(/\/|%2[fF]/);
  const project = segs[segs.length - 1];
  const scope = segs.length >= 2 ? segs[segs.length - 2] : null;
  if (!base.startsWith(project + '-')) return null;
  return scope && scope.startsWith('@') ? `${scope}/${project}` : project;
}

function sha1Sri(resolved) {
  if (!resolved || /^git[+:@]|^(github|gitlab|bitbucket):/.test(resolved)) return '';
  const m = /#([0-9a-fA-F]{40})$/.exec(resolved);
  return m ? 'sha1-' + Buffer.from(m[1], 'hex').toString('base64') : '';
}

// String(v) for an entry field; an object (null-prototype ones included,
// where String() would throw) is an error
function str(v, field) {
  if (v === undefined || v === null) return '';
  if (typeof v === 'object') throw new Error(`${field} is not a string`);
  return String(v);
}

function lockdiffName(y, keys, obj) {
  for (const k of keys) {
    const { range } = y.normalizePattern(k);
    if (range.startsWith('npm:')) return y.normalizePattern(range.slice(4)).name;
  }
  const resolved = typeof obj.resolved === 'string' ? obj.resolved.replace(/#.*$/, '') : '';
  for (const k of keys) {
    const { range } = y.normalizePattern(k);
    if (resolved && range === resolved) {
      const n = tarballName(resolved);
      if (n) return n;
    }
  }
  return str(obj.name, 'name');
}

// The entry's patterns (its id split at ", ") whose semver range the
// entry's version does not satisfy (node-semver, strict).
function keyEdges(y, id, version) {
  const out = [];
  if (!semver.valid(version)) return out;
  for (const pattern of id.split(', ')) {
    const { name, range: spec } = y.normalizePattern(pattern);
    let range = spec;
    if (spec.startsWith('npm:')) {
      const rest = spec.slice(4);
      const at = rest.startsWith('@') ? rest.indexOf('@', 1) : rest.indexOf('@');
      if (at === -1) continue;
      range = rest.slice(at + 1);
    }
    range = range.trim();
    if (!range || range === '*' || !semver.validRange(range)) continue;
    if (!semver.satisfies(version, range)) out.push(['!edge', 'yarn.lock', name, '', spec, 'invalid'].join('\t'));
  }
  return out;
}

async function one(y, id, file) {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'lockdiff-yarn-'));
  fs.copyFileSync(file, path.join(dir, 'yarn.lock'));
  let rows = [];
  try {
    // fromDirectory reads the file this way and drops a parsed __metadata
    const parsed = y.parse(fs.readFileSync(file, 'utf8').replace(/\r\n/g, '\n'), path.join(dir, 'yarn.lock'));
    if (parsed.object && parsed.object.__metadata) {
      rows = ['!note\tberry'];
      throw null;
    }
    const lf = await y.Lockfile.fromDirectory(dir);
    if (lf.cache && (typeof lf.cache !== 'object' || Array.isArray(lf.cache))) throw new Error('yarn.lock is not a mapping of entries');
    const groups = new Map(); // entry object -> its keys, in file order
    const edges = [];
    for (const key of Object.keys(lf.cache || {})) {
      const obj = lf.getLocked(key);
      if (!obj || typeof obj !== 'object') continue;
      if (Array.isArray(obj)) throw new Error(`entry ${key} is a list`);
      if (!groups.has(obj)) groups.set(obj, []);
      groups.get(obj).push(key);
    }
    for (const [obj, keys] of groups) {
      const resolved = str(obj.resolved, 'resolved');
      const version = str(obj.version, 'version');
      if (obj.integrity !== null && typeof obj.integrity === 'object') throw new Error('integrity is not a string');
      const integrity = typeof obj.integrity === 'string' && obj.integrity ? obj.integrity : sha1Sri(resolved);
      rows.push([keys.join(', '), lockdiffName(y, keys, obj), version, resolved, integrity, '', ''].join('\t'));
      edges.push(...keyEdges(y, keys.join(', '), version));
    }
    rows.sort();
    rows.push(...edges.sort());
    if (lf.parseResultType === 'merge' || lf.parseResultType === 'conflict') rows.push('!note\t' + lf.parseResultType);
  } catch (e) {
    if (e !== null) rows = ['!error\t' + String(e.message).split('\n')[0]];
  }
  fs.rmSync(dir, { recursive: true, force: true });
  fs.writeFileSync(path.join(outDir, id + '.tsv'), rows.join('\n') + (rows.length ? '\n' : ''));
}

(async () => {
  const y = loadYarn();
  fs.mkdirSync(outDir, { recursive: true });
  const lines = fs.readFileSync(0, 'utf8').split('\n').filter(Boolean);
  for (const line of lines) {
    const [id, file] = line.split('\t');
    await one(y, id, file);
  }
})().catch((e) => { console.error(e.stack || String(e)); process.exit(1); });
