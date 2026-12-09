// Yarn Berry's own reading of yarn.lock files: a Yarn plugin that adds the
// command `yarn lockdiff-inventory`, run by the pinned Yarn 4.19.0
// (node_modules/@yarnpkg/cli-dist). The plugin receives Yarn's bundled
// @yarnpkg/core, so the reading is `Project#setupResolutions`, the code behind
// `yarn install --immutable`: parseSyml (FAILSAFE YAML, duplicate keys keep
// the last value), descriptor normalization for lockfile versions <= 6,
// checksums prefixed with the cacheKey.
//
//   node inventory-berry.cjs <yarn-cli-dist-dir> <out-dir> < list
//
// Each stdin line is "<id>\t<lockfile path>". <out-dir>/<id>.tsv gets one
// sorted line per lockfile entry except the root workspace (`workspace:.`):
//
//   id  name  version  resolved  integrity  flags  link-target
//
//   id         the locator (`ms@npm:2.1.3`, `@fx/a@workspace:packages/a`)
//   name       its ident; for an http(s) tarball reference, the package a
//              registry-form URL names (`ms-tarball@https://r/ms/-/ms-2.1.2.tgz`:
//              ms), as inventory-yarn.js does for Yarn 1
//   version    the entry's version; empty for a workspace, whose entry holds
//              the placeholder 0.0.0-use.local rather than its version
//   resolved   the locator's reference (`npm:2.1.3`, `https://...`,
//              `file:./local#./local::hash=...`), except that an npm reference
//              carrying `__archiveUrl` resolves to that URL
//   integrity  the checksum as Yarn stores it (`<cacheKey>/<hash>`)
//   flags      none
//
// then one "!edge  from  name  type  spec  invalid" line per workspace
// dependency whose locked version is outside its semver range (npm's
// node-semver, strict like Yarn's own and lockdiff's semverreq), `from` empty
// for the root workspace and the workspace's locator otherwise, `type` prod
// or optional (dependenciesMeta); dependencies on workspaces are not checked
// (their lockfile version is the placeholder 0.0.0-use.local). A file Yarn
// refuses yields "!error\t<message>"; a file without a truthy `__metadata` (not a
// Yarn 2+ lockfile, which Yarn would only migrate) yields "!note\tnot-berry",
// and one that is not YAML at all "!note\tnot-yaml" (Yarn 2+ fails on it;
// Yarn 1 may read it).
const fs = require('fs');
const os = require('os');
const path = require('path');
const { spawnSync } = require('child_process');

const PLUGIN = `
// Node's own require: the factory's require only serves Yarn's bundled modules.
const fs = require('fs');
const path = require('path');
const semver = require(process.env.LOCKDIFF_SEMVER);
module.exports = {
  name: 'lockdiff-oracle',
  factory: (require) => {
    const { Command, Option } = require('clipanion');
    const { Configuration, Project, structUtils } = require('@yarnpkg/core');
    const { parseSyml } = require('@yarnpkg/parsers');
    // the package a registry-form tarball URL names (inventory-yarn.js)
    function tarballName(url) {
      let u;
      try { u = new URL(url); } catch { return null; }
      if (u.protocol !== 'http:' && u.protocol !== 'https:') return null;
      const p = u.pathname.replace(/^\\//, '');
      const base = p.split('/').pop();
      if (!base.endsWith('.tgz')) return null;
      const parts = p.split('/-/');
      if (parts.length < 2) return null;
      const after = parts[parts.length - 1];
      const pre = parts[parts.length - 2];
      if (after !== base && !(after.startsWith('@') && after.split('/').slice(1).join('/') === base)) return null;
      const segs = pre.split(/\\/|%2[fF]/);
      const project = segs[segs.length - 1];
      const scope = segs.length >= 2 ? segs[segs.length - 2] : null;
      if (!base.startsWith(project + '-')) return null;
      return scope && scope.startsWith('@') ? scope + '/' + project : project;
    }
    function aliasRange(spec) {
      if (!spec.startsWith('npm:')) return spec;
      const rest = spec.slice(4);
      const at = rest.startsWith('@') ? rest.indexOf('@', 1) : rest.indexOf('@');
      if (at === -1) return semver.validRange(rest) ? rest : '*';
      return rest.slice(at + 1).trim();
    }
    class Inventory extends Command {
      static paths = [['lockdiff-inventory']];
      list = Option.String();
      out = Option.String();
      async execute() {
        const configuration = await Configuration.find(this.context.cwd, this.context.plugins);
        const lines = fs.readFileSync(this.list, 'utf8').split('\\n').filter(Boolean);
        for (const line of lines) {
          const [id, dir] = line.split('\\t');
          let rows = [];
          try {
            let parsed;
            try {
              parsed = parseSyml(fs.readFileSync(path.join(dir, 'yarn.lock'), 'utf8'));
            } catch {
              parsed = null;
            }
            if (!parsed || !parsed.__metadata) {
              fs.writeFileSync(path.join(this.out, id + '.tsv'), parsed ? '!note\\tnot-berry\\n' : '!note\\tnot-yaml\\n');
              continue;
            }
            const project = new Project(dir, { configuration });
            await project.setupResolutions();
            const edges = [];
            for (const pkg of project.originalPackages.values()) {
              const ref = pkg.reference;
              if (ref === 'workspace:.' ) {
                // the project itself
              } else {
                let resolved = ref;
                if (ref.startsWith('npm:')) {
                  const r = structUtils.parseRange(ref);
                  if (r.params && typeof r.params.__archiveUrl === 'string') resolved = r.params.__archiveUrl;
                }
                const ident = structUtils.stringifyIdent(pkg);
                const name = /^https?:/.test(ref) ? tarballName(ref) ?? ident : ident;
                // a workspace's lockfile version is the placeholder 0.0.0-use.local
                const version = ref.startsWith('workspace:') ? '' : pkg.version ?? '';
                rows.push([structUtils.stringifyLocator(pkg), name, version,
                  resolved, project.storedChecksums.get(pkg.locatorHash) ?? '', '', ''].join('\\t'));
              }
              if (!ref.startsWith('workspace:')) continue;
              const from = ref === 'workspace:.' ? '' : structUtils.stringifyLocator(pkg);
              for (const d of pkg.dependencies.values()) {
                const norm = configuration.normalizeDependency(d);
                const lh = project.storedResolutions.get(norm.descriptorHash);
                const target = lh && project.originalPackages.get(lh);
                // a workspace's lockfile version is the placeholder 0.0.0-use.local
                if (!target || !target.version || target.reference.startsWith('workspace:')) continue;
                const name = structUtils.stringifyIdent(d);
                const meta = pkg.dependenciesMeta.get(name);
                const optional = meta && meta.get(null) && meta.get(null).optional;
                const range = aliasRange(d.range);
                if (!range || range === '*' || !semver.validRange(range)) continue;
                if (!semver.valid(target.version)) continue;
                if (!semver.satisfies(target.version, range)) {
                  edges.push(['!edge', from, name, optional ? 'optional' : 'prod', d.range, 'invalid'].join('\\t'));
                }
              }
            }
            rows.sort();
            edges.sort();
            rows = rows.concat(edges);
          } catch (e) {
            rows = ['!error\\t' + String(e.message).split('\\n')[0]];
          }
          fs.writeFileSync(path.join(this.out, id + '.tsv'), rows.join('\\n') + (rows.length ? '\\n' : ''));
        }
      }
    }
    return { commands: [Inventory] };
  },
};
`;

const cliDir = path.resolve(process.argv[2]);
const outDir = path.resolve(process.argv[3]);
const semverDir = path.resolve(__dirname, 'node_modules', 'npm', 'node_modules', 'semver');
fs.mkdirSync(outDir, { recursive: true });

const work = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), 'lockdiff-berry-')));
try {
  fs.writeFileSync(path.join(work, 'plugin.cjs'), PLUGIN);
  fs.writeFileSync(path.join(work, '.yarnrc.yml'), 'plugins:\n  - path: ./plugin.cjs\nenableTelemetry: false\nenableGlobalCache: false\n');
  fs.writeFileSync(path.join(work, 'package.json'), '{"name":"lockdiff-berry-oracle","private":true}\n');
  fs.writeFileSync(path.join(work, 'yarn.lock'), '');
  const list = [];
  const lines = fs.readFileSync(0, 'utf8').split('\n').filter(Boolean);
  lines.forEach((line, i) => {
    const [id, file] = line.split('\t');
    const dir = path.join(work, 'p' + i);
    fs.mkdirSync(dir);
    fs.copyFileSync(file, path.join(dir, 'yarn.lock'));
    list.push(`${id}\t${dir}`);
  });
  fs.writeFileSync(path.join(work, 'list.tsv'), list.join('\n') + '\n');
  const r = spawnSync(process.execPath, [path.join(cliDir, 'bin', 'yarn.js'), 'lockdiff-inventory', path.join(work, 'list.tsv'), outDir], {
    cwd: work,
    encoding: 'utf8',
    env: { ...process.env, LOCKDIFF_SEMVER: semverDir, YARN_IGNORE_PATH: '1', YARN_ENABLE_TELEMETRY: '0', COREPACK_ENABLE_STRICT: '0' },
  });
  if (r.status !== 0) {
    process.stderr.write(r.stdout + r.stderr);
    process.exit(1);
  }
} finally {
  fs.rmSync(work, { recursive: true, force: true });
}
