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
// into a scratch directory and read with `readWantedLockfile` (BOM, a leading
// env document, js-yaml with duplicate keys refused, v9 packages+snapshots
// merged, v6 depPaths converted, merge-conflict autofix). <out-dir>/<id>.tsv
// gets one sorted line per package snapshot, in lockdiff's inventory columns:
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
// dependency whose locked version is outside its specifier (node-semver,
// loose; `npm:` aliases checked against their range), `from` empty for the
// root importer. A file pnpm refuses yields "!error\t<code or message>".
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
  for (const k of ['fs', 'utils', 'dp']) if (!names[k]) throw new Error(`${file}: module ${k} not found`);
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

function aliasRange(spec) {
  if (!spec.startsWith('npm:')) return spec;
  const rest = spec.slice(4);
  const at = rest.startsWith('@') ? rest.indexOf('@', 1) : rest.indexOf('@');
  if (at === -1) return semver.validRange(rest) ? rest : '*';
  return rest.slice(at + 1).trim();
}

async function read(dir) {
  // what `pnpm install --frozen-lockfile` does: the current format, else the old one
  try {
    return { lib: pnpm10, v9: true, lf: await pnpm10.fs.readWantedLockfile(dir, { wantedVersions: ['9.0'], ignoreIncompatible: false }) };
  } catch (e) {
    if (e.code !== 'ERR_PNPM_LOCKFILE_BREAKING_CHANGE') throw e;
  }
  return { lib: pnpm8, v9: false, lf: await pnpm8.fs.readWantedLockfile(dir, { wantedVersions: ['5.4', '6.0'], ignoreIncompatible: false }) };
}

async function one(id, file) {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'lockdiff-pnpm-'));
  fs.copyFileSync(file, path.join(dir, 'pnpm-lock.yaml'));
  let rows = [];
  try {
    const { lib, v9, lf } = await read(dir);
    if (!lf) throw Object.assign(new Error('no lockfile'), { code: 'NO_LOCKFILE' });
    // pnpm 8 holds 6.x lockfiles in the 5.x form; its own writer maps the
    // depPaths back to what the file says
    const fileId = new Map();
    const v6 = !v9 && String(lf.lockfileVersion).startsWith('6.');
    const keys = Object.keys(lf.packages ?? {});
    if (v6) {
      const back = Object.keys(lib.inline.convertToInlineSpecifiersFormat(lf).packages ?? {});
      keys.forEach((k, i) => fileId.set(k, back[i]));
    }
    const idOf = (dp) => (v6 ? fileId.get(dp) ?? dp : dp);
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
      for (const [field, type] of [['dependencies', 'prod'], ['devDependencies', 'dev'], ['optionalDependencies', 'optional']]) {
        for (const [name, ref] of Object.entries(imp[field] ?? {})) {
          const spec = imp.specifiers?.[name];
          if (typeof spec !== 'string' || typeof ref !== 'string') continue;
          const dp = lib.dp.refToRelative(ref, name);
          const snap = dp && lf.packages?.[dp];
          if (!snap) continue;
          const nv = lib.utils.nameVerFromPkgSnapshot(dp, snap);
          const version = nv.version == null ? '' : String(nv.version);
          const range = aliasRange(spec);
          if (!range || range === '*' || !semver.validRange(range, true)) continue;
          if (!semver.valid(version, true)) continue;
          if (!semver.satisfies(version, range, true)) {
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
