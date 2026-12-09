// pnpm's own reading of pnpm-lock.yaml files, taken from the pinned pnpm CLI
// bundles: pnpm 10.34.9 (node_modules/pnpm10) for lockfileVersion 9.x and
// pnpm 8.15.9 (node_modules/pnpm8) for 5.x and 6.x, the newest pnpm that
// reads each (pnpm 9+ ignores 6.x lockfiles, pnpm 8 refuses 9.x). Both are
// CommonJS esbuild images; every module before the CLI entry (`// lib/pnpm.js`)
// is a lazy wrapper, so the text before that line defines the modules without
// running pnpm.
//
//   node inventory-pnpm.js <research-dir> <out-dir> < list
//
// Each stdin line is "<id>\t<lockfile path>". The lockfile is copied alone
// into a scratch directory and read with `readWantedLockfileAndAutofixConflicts`
// (BOM, a leading env document, js-yaml with duplicate keys refused, v9
// packages+snapshots merged, v6 depPaths converted, git conflict markers
// merged), first by pnpm 10; pnpm 8 reads it when pnpm 10 calls it a breaking
// change, or broken while its YAML does not say lockfileVersion 9 (a 6.x file
// pnpm 10's converter trips on is a pnpm 8 file). <out-dir>/<id>.tsv gets one
// sorted line per package snapshot, in lockdiff's inventory columns:
//
//   id  name  version  resolved  integrity  flags  link-target
//
//   id         the depPath as the file writes it (`debug@4.4.3(supports-color@7.2.0)`,
//              `/is-number@7.0.0`, `/is-number/7.0.0`)
//   name, version   nameVerFromPkgSnapshot (version empty when not semver)
//   resolved   pkgSnapshotToResolution with the default registry
//              https://registry.npmjs.org/: the tarball URL pnpm fetches
//              (computed for registry packages), `git+<repo>#<commit>` for git
//              (no `git+` added when the repo URL already starts with `git`),
//              `file:<dir>` for directories, empty for other resolution types.
//              pnpm 10 refuses a registry entry without integrity
//              (MISSING_TARBALL_INTEGRITY); its tarball is still listed.
//   integrity  resolution.integrity
//   flags      dev / optional / install for `dev: true`, `optional: true`,
//              `requiresBuild: true`
//
// then one "!edge  from  name  type  spec  invalid" line per importer
// dependency whose locked version is outside its specifier (npm's node-semver,
// strict like lockdiff's semverreq; `npm:` aliases checked against their
// range), `from` empty for the
// root importer. A name in several dependency fields of one importer is
// checked once, from the field npm would install it as (dev over optional
// over prod), as lockdiff reports one edge per name. A file pnpm refuses
// yields "!error\t<code or message>"; a file pnpm only reads by merging its
// conflict sides yields "!note\tmerge" first (lockdiff refuses those).
const fs = require('fs');
const os = require('os');
const path = require('path');
const Module = require('module');

const here = path.resolve(process.argv[2]);
const outDir = path.resolve(process.argv[3]);
const semver = require(path.join(here, 'node_modules', 'npm', 'node_modules', 'semver'));
const REGISTRIES = { default: 'https://registry.npmjs.org/' };

function loadPnpm(dir) {
  const file = path.join(dir, 'dist', 'pnpm.cjs');
  const src = fs.readFileSync(file, 'utf8');
  const cut = src.indexOf('\n// lib/pnpm.js\n');
  if (cut < 0) throw new Error('no CLI entry marker in ' + file);
  const want = {
    fs: ['../lockfile/fs/lib/index.js', '../lockfile/lockfile-file/lib/index.js'],
    utils: ['../lockfile/utils/lib/index.js', '../lockfile/lockfile-utils/lib/index.js'],
    dp: ['../packages/dependency-path/lib/index.js'],
    inline: ['../lockfile/lockfile-file/lib/experiments/inlineSpecifiersLockfileConverters.js'],
  };
  const names = {};
  for (const [k, paths] of Object.entries(want)) {
    for (const p of paths) {
      const re = new RegExp('\\nvar (require_[A-Za-z0-9_$]+) = __commonJS\\(\\{\\n  "' + p.replace(/[.\/]/g, '\\$&') + '"');
      const m = src.match(re);
      if (m) { names[k] = m[1]; break; }
    }
  }
  const y = src.match(/\nvar (require_[A-Za-z0-9_$]+) = __commonJS\(\{\n  "[^"]*@zkochan\/js-yaml\/index\.js"/);
  if (y) names.yaml = y[1];
  for (const k of ['fs', 'utils', 'dp', 'yaml']) if (!names[k]) throw new Error(`${file}: module ${k} not found`);
  const code = src.slice(0, cut) + '\nmodule.exports = {' +
    Object.entries(names).map(([k, v]) => `${k}: ${v}()`).join(', ') + '};\n';
  const m = new Module(file, module);
  m.filename = file;
  m.paths = Module._nodeModulePaths(path.dirname(file));
  m._compile(code, file);
  return m.exports;
}

const pnpm8 = loadPnpm(path.join(here, 'node_modules', 'pnpm8'));
const pnpm10 = loadPnpm(path.join(here, 'node_modules', 'pnpm10'));

function resolvedOf(res) {
  if (!res) return '';
  if (res.type === 'git') {
    const repo = String(res.repo ?? '');
    return (/^git[+:@]/.test(repo) ? repo : 'git+' + repo) + '#' + String(res.commit ?? '');
  }
  if (res.type === 'directory') return 'file:' + String(res.directory ?? '');
  if (res.type != null) return '';
  return res.tarball == null ? '' : String(res.tarball);
}

// `npm:<name>@<range>` is checked against its range; pnpm reads a bare
// `npm:<x>` as the package named x at `latest`, so it has no range
function aliasRange(spec) {
  if (!spec.startsWith('npm:')) return spec;
  const rest = spec.slice(4);
  const at = rest.startsWith('@') ? rest.indexOf('@', 1) : rest.indexOf('@');
  if (at === -1) return '*';
  return rest.slice(at + 1).trim();
}

// pnpm 10's extractMainDocument
function mainDocument(content) {
  if (!content.startsWith('---\n')) return content;
  const sep = content.indexOf('\n---\n', 4);
  return sep === -1 ? content : content.slice(sep + 5);
}

function yamlSaysV9(text) {
  try {
    const doc = pnpm10.yaml.load(mainDocument(text.replace(/^\uFEFF/, '')));
    const v = String(doc?.lockfileVersion ?? 0);
    const sv = v.includes('.') ? v + '.0' : v + '.0.0';
    return semver.valid(sv) != null && semver.major(sv) === 9;
  } catch {
    return false;
  }
}

async function read(dir, text) {
  // what `pnpm install --frozen-lockfile` does: the current format, else the old one
  try {
    const r = await pnpm10.fs.readWantedLockfileAndAutofixConflicts(dir, { wantedVersions: ['9.0'], ignoreIncompatible: false });
    return { lib: pnpm10, v9: true, lf: r.lockfile, merged: r.hadConflicts };
  } catch (e) {
    const old = e.code === 'ERR_PNPM_LOCKFILE_BREAKING_CHANGE' || (e.code === 'ERR_PNPM_BROKEN_LOCKFILE' && !yamlSaysV9(text));
    if (!old) throw e;
  }
  const r = await pnpm8.fs.readWantedLockfileAndAutofixConflicts(dir, { wantedVersions: ['5.4', '6.0'], ignoreIncompatible: false });
  return { lib: pnpm8, v9: false, lf: r.lockfile, merged: r.hadConflicts };
}

async function one(id, file) {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'lockdiff-pnpm-'));
  fs.copyFileSync(file, path.join(dir, 'pnpm-lock.yaml'));
  let rows = [];
  try {
    const text = fs.readFileSync(file, 'utf8');
    const { lib, v9, lf, merged } = await read(dir, text);
    if (!lf) throw Object.assign(new Error('no lockfile'), { code: 'NO_LOCKFILE' });
    if (merged) rows.push('!note\tmerge');
    // pnpm 8 holds 6.x lockfiles in the 5.x form (`/a/1.0.0`); the id is
    // the key the file writes (`/a@1.0.0`), the last one when two convert
    // to the same depPath
    const fileId = new Map();
    if (!v9 && !merged) {
      const raw = lib.yaml.load(text.replace(/^\uFEFF/, ''));
      if (lib.inline.isExperimentalInlineSpecifiersFormat(raw)) {
        for (const k of Object.keys(raw.packages ?? {})) fileId.set(lib.inline.convertLockfileV6DepPathToV5DepPath(k), k);
      }
    }
    const idOf = (dp) => fileId.get(dp) ?? dp;
    for (const [dp, snap] of Object.entries(lf.packages ?? {})) {
      const nv = lib.utils.nameVerFromPkgSnapshot(dp, snap);
      let res;
      try {
        res = lib.utils.pkgSnapshotToResolution(dp, snap, REGISTRIES);
      } catch (e) {
        if (e.code !== 'ERR_PNPM_MISSING_TARBALL_INTEGRITY') throw e;
        const tarball = lib.utils.pkgSnapshotToResolution(dp, { ...snap, resolution: { ...snap.resolution, integrity: 'x' } }, REGISTRIES).tarball;
        res = { ...snap.resolution, tarball };
      }
      const flags = [];
      if (snap.dev === true) flags.push('dev');
      if (snap.optional === true) flags.push('optional');
      if (snap.requiresBuild === true) flags.push('install');
      const version = nv.version == null ? '' : String(nv.version);
      rows.push([idOf(dp), nv.name ?? '', version, resolvedOf(res), res && res.integrity != null ? String(res.integrity) : '', flags.join(','), ''].join('\t'));
    }
    rows.sort();
    const edges = [];
    for (const [importerId, imp] of Object.entries(lf.importers ?? {})) {
      const effective = new Map();
      for (const [field, type] of [['dependencies', 'prod'], ['optionalDependencies', 'optional'], ['devDependencies', 'dev']]) {
        for (const [name, ref] of Object.entries(imp[field] ?? {})) {
          if (typeof imp.specifiers?.[name] === 'string') effective.set(name, [type, ref]);
        }
      }
      for (const [name, [type, ref]] of effective) {
        {
          const spec = imp.specifiers[name];
          if (typeof ref !== 'string') continue;
          const dp = lib.dp.refToRelative(ref, name);
          const snap = dp && lf.packages?.[dp];
          if (!snap) continue;
          const nv = lib.utils.nameVerFromPkgSnapshot(dp, snap);
          const version = nv.version == null ? '' : String(nv.version);
          const range = aliasRange(spec);
          if (!range || range === '*' || !semver.validRange(range)) continue;
          if (!semver.valid(version)) continue;
          if (!semver.satisfies(version, range)) {
            edges.push(['!edge', importerId === '.' ? '' : importerId, name, type, spec, 'invalid'].join('\t'));
          }
        }
      }
    }
    edges.sort();
    rows = rows.concat(edges);
  } catch (e) {
    rows = ['!error\t' + (e.code || String(e.message).split('\n')[0])];
  }
  fs.rmSync(dir, { recursive: true, force: true });
  fs.writeFileSync(path.join(outDir, id + '.tsv'), rows.join('\n') + (rows.length ? '\n' : ''));
}

(async () => {
  fs.mkdirSync(outDir, { recursive: true });
  const lines = fs.readFileSync(0, 'utf8').split('\n').filter(Boolean);
  for (const line of lines) {
    const [id, file] = line.split('\t');
    await one(id, file);
  }
})().catch((e) => { console.error(e.stack || String(e)); process.exit(1); });
