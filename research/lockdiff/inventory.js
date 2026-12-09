// npm's own reading of package-lock.json files: Arborist.loadVirtual, the code
// path behind `npm ls --all --package-lock-only`.
//
//   node inventory.js <npm-package-dir> <out-dir> < list
//
// Each stdin line is "<id>\t<lockfile path>". For each, the lockfile is copied
// alone into a scratch project directory (no package.json, as lockdiff sees it)
// and <out-dir>/<id>.tsv receives one sorted line per node:
//   location  name  version  resolved  integrity  flags  link-target
// followed by one line per dependency edge npm considers invalid or missing:
//   !edge  from-location  name  type  spec  invalid|missing
// A lockfile npm cannot load yields a single "!error  <code>" line.
const fs = require('fs');
const os = require('os');
const path = require('path');
const npmDir = path.resolve(process.argv[2]);
const outDir = path.resolve(process.argv[3]);
const Arborist = require(path.join(npmDir, 'node_modules/@npmcli/arborist'));

const rel = (root, r) => {
  if (!r) return '';
  if (r.startsWith('file:')) {
    const p = r.slice(5);
    if (path.isAbsolute(p)) return 'file:' + (path.relative(root, p).split(path.sep).join('/') || '.');
  }
  return r;
};

// A checkout has package.json files next to the lockfile, and Arborist reads
// them: without the root manifest and the workspace manifests it cannot match
// the lockfile's root edges and recomputes every dev/optional/peer flag. Write
// the manifests the lockfile itself records (packages[""] and each workspace
// entry, i.e. every package folder outside node_modules), as an in-sync
// checkout would have them.
const MANIFEST_KEYS = ['name', 'version', 'dependencies', 'devDependencies', 'optionalDependencies',
  'peerDependencies', 'peerDependenciesMeta', 'bundleDependencies', 'workspaces', 'bin', 'license', 'engines',
  'hasInstallScript'];
function materialize(proj, file) {
  let lock;
  try { lock = JSON.parse(fs.readFileSync(file, 'utf8').replace(/^\uFEFF/, '')); } catch { return; }
  const pk = lock && typeof lock.packages === 'object' && lock.packages;
  if (!pk) return;
  const pick = (m) => {
    const o = {};
    for (const k of MANIFEST_KEYS) if (m && m[k] !== undefined) o[k] = m[k];
    return o;
  };
  const write = (dir, m) => {
    const d = path.resolve(proj, dir);
    if (!d.startsWith(proj)) return;            // never outside the scratch project
    const manifest = pick(m);
    // a workspace manifest names its package; the lockfile omits the name
    // when it equals the folder name
    if (dir !== '.' && manifest.name === undefined) {
      const parts = dir.split('/');
      const base = parts.pop();
      const scope = parts.pop();
      manifest.name = scope && scope.startsWith('@') ? `${scope}/${base}` : base;
    }
    fs.mkdirSync(d, { recursive: true });
    fs.writeFileSync(path.join(d, 'package.json'), JSON.stringify(manifest, null, 2));
  };
  if (pk['']) write('.', pk['']);
  // every package folder outside node_modules: workspaces and link targets
  for (const [loc, m] of Object.entries(pk)) {
    if (!loc || loc.includes('node_modules') || !m || m.link) continue;
    write(loc, m);
  }
}

async function one(id, file) {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'lockdiff-inv-'));
  const proj = fs.realpathSync(dir);
  fs.copyFileSync(file, path.join(proj, path.basename(file) === 'npm-shrinkwrap.json' ? 'npm-shrinkwrap.json' : 'package-lock.json'));
  materialize(proj, file);
  let rows = [];
  try {
    const tree = await new Arborist({ path: proj }).loadVirtual();
    for (const n of tree.inventory.values()) {
      if (n.isRoot) continue;
      const f = [];
      if (n.dev) f.push('dev');
      if (n.optional) f.push('optional');
      if (n.devOptional && !n.dev && !n.optional) f.push('devOptional');
      if (n.peer) f.push('peer');
      if (n.inBundle) f.push('inBundle');
      if (n.isLink) f.push('link');
      if (n.hasInstallScript) f.push('install');
      rows.push([n.location, n.packageName || '', n.version || '', rel(proj, n.resolved), n.integrity || '', f.join(','),
        n.isLink ? (n.target ? n.target.location : '') : ''].join('\t'));
    }
    rows.sort();
    const edges = [];
    for (const n of tree.inventory.values()) {
      for (const e of n.edgesOut.values()) {
        if (e.valid) continue;
        if (e.missing && (e.type === 'optional' || e.type === 'peerOptional')) continue;
        edges.push(['!edge', n.location, e.name, e.type, e.spec, e.missing ? 'missing' : 'invalid'].join('\t'));
      }
    }
    edges.sort();
    rows = rows.concat(edges);
  } catch (e) {
    rows = ['!error\t' + (e.code || e.message.split('\n')[0])];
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
})().catch(e => { console.error(e.stack || String(e)); process.exit(1); });
