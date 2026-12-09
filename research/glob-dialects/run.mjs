// Asks the real tools which files their ignore / include patterns select, for
// the cases the glob-dialects skill cites (skills/glob-dialects/reference/
// dialects.md). Every case lays out a small tree in a scratch directory, writes
// the tool's own configuration file and runs the tool the way a user would:
//
//   gitignore     git ls-files -o -i --exclude-standard  (system git)
//   dockerignore  dockerignore/ (Go): patternmatcher's ignorefile + fsutil's
//                 FilterFS walk, the code docker build / BuildKit run
//   prettier      prettier --list-different .   (every file is unformatted,
//                 so the list is exactly the files Prettier does not ignore)
//   eslint        eslint --format json .        (the files ESLint lints)
//   tsc           tsc -p tsconfig.json --listFilesOnly (TypeScript 6 and 7)
//   jest          jest --listTests
//   npm           npm pack --dry-run --json     (the npm bundled with Node)
//
//   node run.mjs [--docker-oracle PATH] > results.md
//
// Pins: package.json + package-lock.json (npm ci --ignore-scripts),
// dockerignore/go.mod + go.sum. Output is deterministic for fixed versions.

import { execFileSync, spawnSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

const HERE = path.dirname(fileURLToPath(import.meta.url));
const BIN = (p) => path.join(HERE, "node_modules", p);
const args = process.argv.slice(2);
let dockerOracle = null;
for (let i = 0; i < args.length; i++) {
  if (args[i] === "--docker-oracle") dockerOracle = path.resolve(args[++i]);
}
if (!dockerOracle) {
  dockerOracle = path.join(os.tmpdir(), "glob-dialects-dockerignore");
  execFileSync("go", ["build", "-o", dockerOracle, "."], {
    cwd: path.join(HERE, "dockerignore"),
    env: { ...process.env, GOFLAGS: "-mod=readonly" },
    stdio: ["ignore", "ignore", "inherit"],
  });
}

const JS = "x  =  1\n"; // unformatted for Prettier, `no-undef` for ESLint
const MD = "#  Title\n";
const TS = "export const x: number = 1\n";

// The tree the ignore-file cases share.
const TREE = [
  ".env", "README.md", "a.log",
  "build/keep.js", "build/out.js",
  "docs/README.md", "docs/guide/intro.md",
  "lib/build/gen.js",
  "src/.env", "src/_helper.test.js", "src/app.test.js", "src/index.js",
  "src/util/x.test.js",
  "sub/a.log", "sub/deep/a.log",
];

function content(p) {
  if (p.endsWith(".js")) return JS;
  if (p.endsWith(".md")) return MD;
  if (p.endsWith(".ts")) return TS;
  return "x\n";
}

function layout(files, extra) {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "glob-dialects-"));
  for (const f of files) write(dir, f, content(f));
  for (const [f, text] of Object.entries(extra)) write(dir, f, text);
  return dir;
}
function write(dir, f, text) {
  const p = path.join(dir, f);
  fs.mkdirSync(path.dirname(p), { recursive: true });
  fs.writeFileSync(p, text);
}
function rm(dir) { fs.rmSync(dir, { recursive: true, force: true }); }
function run(cmd, argv, cwd, env = {}) {
  const r = spawnSync(cmd, argv, {
    cwd, encoding: "utf8",
    env: { ...process.env, LC_ALL: "C", NO_COLOR: "1", FORCE_COLOR: "0", ...env },
  });
  return { status: r.status, stdout: r.stdout, stderr: r.stderr };
}
const sorted = (xs) => [...new Set(xs)].sort();

// ---- tools: each returns { selected: [...], note?: string } ----------------

function git(dir) {
  run("git", ["init", "-q"], dir);
  const r = run("git", ["ls-files", "-o", "-i", "--exclude-standard"], dir);
  return { selected: sorted(r.stdout.split("\n").filter(Boolean)) };
}

function docker(dir) {
  const r = run(dockerOracle, [dir], dir);
  if (r.status !== 0) return { error: (r.stdout + r.stderr).trim() };
  return { kept: sorted(r.stdout.split("\n").filter(Boolean)) };
}

function prettier(dir, from = "") {
  const r = run(process.execPath, [BIN("prettier/bin/prettier.cjs"), "--list-different", "."], path.join(dir, from));
  const kept = r.stdout.split("\n").filter(Boolean).map((f) => (from ? `${from}/${f}` : f));
  return { kept: sorted(kept), under: from, note: r.stderr.trim() };
}

function eslint(dir) {
  const r = run(process.execPath, [BIN("eslint/bin/eslint.js"), "--format", "json", "."], dir);
  let out;
  try { out = JSON.parse(r.stdout); } catch { return { error: (r.stdout + r.stderr).trim() }; }
  const rel = (f) => path.relative(dir, f.filePath).split(path.sep).join("/");
  const flagged = out.filter((f) => f.errorCount)
    .map((f) => `${rel(f)} (${f.messages.map((m) => m.ruleId).join(",")})`);
  return { kept: sorted(out.map(rel)), flagged: sorted(flagged), note: r.stderr.trim() };
}

function tsc(version) {
  return (dir) => {
    const r = run(process.execPath, [BIN(`${version}/bin/tsc`), "-p", "tsconfig.json", "--listFilesOnly"], dir);
    const real = fs.realpathSync(dir);
    const lines = r.stdout.split("\n").filter(Boolean);
    const mine = lines.filter((l) => l.startsWith(real + "/") || l.startsWith(dir + "/"))
      .map((l) => path.relative(l.startsWith(real) ? real : dir, l));
    const errs = lines.filter((l) => /error TS\d+/.test(l)).map((l) => l.replace(/^.*?(error TS\d+:)/, "$1"));
    return { selected: sorted(mine), note: errs.join("\n") };
  };
}

function jest(dir) {
  const r = run(process.execPath, [BIN("jest/bin/jest.js"), "--listTests", "--no-watchman", "--ci"], dir);
  const real = fs.realpathSync(dir);
  const lines = r.stdout.split("\n").filter(Boolean);
  const sel = lines.filter((l) => l.startsWith(real + "/")).map((l) => path.relative(real, l));
  const err = r.status === 0 ? "" : (r.stderr || r.stdout).trim().split("\n")[0];
  return { selected: sorted(sel), note: err };
}

const NPM_CACHE = fs.mkdtempSync(path.join(os.tmpdir(), "glob-dialects-npm-"));
process.on("exit", () => rm(NPM_CACHE));
function npmPack(dir) {
  const r = run("npm", ["pack", "--dry-run", "--json", "--ignore-scripts"], dir, {
    npm_config_cache: NPM_CACHE, npm_config_loglevel: "silent", npm_config_update_notifier: "false",
  });
  let out;
  try { out = JSON.parse(r.stdout); } catch { return { error: (r.stdout + r.stderr).trim() }; }
  return { selected: sorted(out[0].files.map((f) => f.path)) };
}

// ---- cases -----------------------------------------------------------------

const CASES = [];
const c = (tool, id, meaning, files, extra, fn, why) => CASES.push({ tool, id, meaning, files, extra, fn, why });

// .gitignore
const G = "ignored by git";
c("gitignore", "slashless", G, TREE, { ".gitignore": "*.log\n" }, git);
c("gitignore", "leading-slash", G, TREE, { ".gitignore": "/*.log\n" }, git);
c("gitignore", "bare-name", G, TREE, { ".gitignore": "build\n" }, git);
c("gitignore", "middle-slash", G, TREE, { ".gitignore": "docs/*.md\n" }, git);
c("gitignore", "dir-then-reinclude", G, TREE, { ".gitignore": "build/\n!build/keep.js\n" }, git);
c("gitignore", "contents-then-reinclude", G, TREE, { ".gitignore": "build/*\n!build/keep.js\n" }, git);
c("gitignore", "star-dotfiles", G, TREE, { ".gitignore": "*\n!*/\n!*.js\n" }, git);

// .dockerignore
const D = "excluded from the build context";
const DT = [...TREE, "Dockerfile"];
c("dockerignore", "slashless", D, DT, { ".dockerignore": "*.log\n" }, docker);
c("dockerignore", "globstar", D, DT, { ".dockerignore": "**/*.log\n" }, docker);
c("dockerignore", "bare-name", D, DT, { ".dockerignore": "build\n" }, docker);
c("dockerignore", "slashes-stripped", D, DT, { ".dockerignore": "/build/\n" }, docker);
c("dockerignore", "middle-slash", D, DT, { ".dockerignore": "docs/*.md\n" }, docker);
c("dockerignore", "dir-then-reinclude", D, DT, { ".dockerignore": "build\n!build/keep.js\n" }, docker);
c("dockerignore", "allowlist", D, DT, { ".dockerignore": "*\n!src\n" }, docker);
c("dockerignore", "exception-first", D, DT, { ".dockerignore": "!README.md\n*.md\n" }, docker);
c("dockerignore", "exception-last", D, DT, { ".dockerignore": "**/*.md\n!README.md\n" }, docker);

// .prettierignore (and .gitignore, which Prettier 3 also reads)
const P = "ignored by prettier";
c("prettier", "prettierignore-bare-name", P, TREE, { ".prettierignore": "build\n" }, prettier);
c("prettier", "prettierignore-middle-slash", P, TREE, { ".prettierignore": "docs/*.md\n" }, prettier);
c("prettier", "gitignore-read", P, TREE, { ".gitignore": "build/\n" }, prettier);
c("prettier", "reinclude-across-files", P, TREE, { ".gitignore": "build/\n", ".prettierignore": "!build/keep.js\n" }, prettier);
c("prettier", "reinclude-file-across-files", P, TREE, { ".gitignore": "docs/*.md\n", ".prettierignore": "!docs/README.md\n" }, prettier);
c("prettier", "reinclude-within-prettierignore", P, TREE, { ".prettierignore": "docs/*.md\n!docs/README.md\n" }, prettier);
c("prettier", "run-from-subdirectory", P + " (run in docs/)", [...TREE, "docs/build/c.js"], { ".prettierignore": "build\n" }, (d) => prettier(d, "docs"));

// ESLint flat config (eslint.config.mjs) and the old .eslintignore
const E = "ignored by eslint";
const ecfg = (ignores, extra = "") => `export default [\n  { ignores: ${JSON.stringify(ignores)} },${extra}\n];\n`;
const ETREE = TREE.filter((f) => f.endsWith(".js"));
c("eslint", "eslintignore-file", E, ETREE, { ".eslintignore": "build\n", "eslint.config.mjs": "export default [];\n" }, eslint);
c("eslint", "gitignore-not-read", E, ETREE, { ".gitignore": "build/\n", "eslint.config.mjs": "export default [];\n" }, eslint);
c("eslint", "bare-name", E, ETREE, { "eslint.config.mjs": ecfg(["build"]) }, eslint);
c("eslint", "globstar-dir", E, ETREE, { "eslint.config.mjs": ecfg(["**/build/"]) }, eslint);
c("eslint", "slashless-file", E, ETREE, { "eslint.config.mjs": ecfg(["*.test.js"]) }, eslint);
c("eslint", "globstar-file", E, ETREE, { "eslint.config.mjs": ecfg(["**/*.test.js"]) }, eslint);
c("eslint", "dir-then-reinclude", E, ETREE, { "eslint.config.mjs": ecfg(["build/**", "!build/keep.js"]) }, eslint);
c("eslint", "contents-then-reinclude", E, ETREE, { "eslint.config.mjs": ecfg(["build/**/*", "!build/keep.js"]) }, eslint);
c("eslint", "ignores-next-to-rules", E, ETREE, {
  "eslint.config.mjs": 'export default [\n  { ignores: ["build/**"], rules: { "no-undef": "error" } },\n];\n',
}, eslint);

// tsconfig.json include / exclude
const TTREE = [
  "src/index.ts", "src/a.test.ts", "src/.hidden.ts", "src/.cache/c.ts",
  "src/util/helper.ts", "src/gen/g.ts", "src/x.js", "scripts/s.ts",
];
const tscfg = (o) => JSON.stringify({ compilerOptions: { noEmit: true, types: [] }, ...o }, null, 2) + "\n";
for (const v of ["ts6", "ts7"]) {
  const T = `compiled by tsc (${v === "ts6" ? "TypeScript 6.0.3" : "TypeScript 7.0.2"})`;
  c(`tsc-${v.slice(2)}`, "no-include", T, TTREE, { "tsconfig.json": tscfg({}) }, tsc(v));
  c(`tsc-${v.slice(2)}`, "star", T, TTREE, { "tsconfig.json": tscfg({ include: ["src/*"] }) }, tsc(v));
  c(`tsc-${v.slice(2)}`, "directory", T, TTREE, { "tsconfig.json": tscfg({ include: ["src"] }) }, tsc(v));
  c(`tsc-${v.slice(2)}`, "globstar", T, TTREE, { "tsconfig.json": tscfg({ include: ["src/**/*"] }) }, tsc(v));
  c(`tsc-${v.slice(2)}`, "dot-explicit", T, TTREE, { "tsconfig.json": tscfg({ include: ["src/**/*", "src/.cache/*", "src/.*.ts"] }) }, tsc(v));
  c(`tsc-${v.slice(2)}`, "braces", T, TTREE, { "tsconfig.json": tscfg({ include: ["src/**/*.{ts,tsx}"] }) }, tsc(v));
  c(`tsc-${v.slice(2)}`, "exclude", T, TTREE, { "tsconfig.json": tscfg({ include: ["src"], exclude: ["**/*.test.ts", "src/gen"] }) }, tsc(v));
}

// jest testMatch
const J = "run by jest --listTests";
const JTREE = [
  "src/app.test.js", "src/_helper.test.js", "src/util/x.test.js", "src/app.spec.js",
  "__tests__/a.js", "__tests__/fixtures/data.js", "test/e2e.js",
];
const jcfg = (o) => JSON.stringify({ name: "j", version: "1.0.0", jest: o }, null, 2) + "\n";
c("jest", "default", J, JTREE, { "package.json": jcfg({}) }, jest);
c("jest", "relative", J, JTREE, { "package.json": jcfg({ testMatch: ["src/**/*.test.js"] }) }, jest);
c("jest", "rootdir", J, JTREE, { "package.json": jcfg({ testMatch: ["<rootDir>/src/**/*.test.js"] }) }, jest);
c("jest", "bang-bracket", J, JTREE, { "package.json": jcfg({ testMatch: ["**/[!_]*.test.js"] }) }, jest);
c("jest", "caret-bracket", J, JTREE, { "package.json": jcfg({ testMatch: ["**/[^_]*.test.js"] }) }, jest);
c("jest", "ignore-is-regex", J, JTREE, { "package.json": jcfg({ testPathIgnorePatterns: ["**/util/**"] }) }, jest);

// package.json files
const N = "packed by npm pack";
const NTREE = ["README.md", "LICENSE", "index.js", "lib/a.js", "lib/a.test.js", "lib/sub/b.js", "dist/x.js", "src/c.js", ".env"];
const pkg = (o) => JSON.stringify({ name: "p", version: "1.0.0", ...o }, null, 2) + "\n";
c("npm", "no-files-gitignore", N, NTREE, { "package.json": pkg({}), ".gitignore": "dist/\n" }, npmPack);
c("npm", "files-beats-gitignore", N, NTREE, { "package.json": pkg({ files: ["dist"] }), ".gitignore": "dist/\n" }, npmPack);
c("npm", "files-star", N, NTREE, { "package.json": pkg({ files: ["*.js"] }) }, npmPack);
c("npm", "files-negate", N, NTREE, { "package.json": pkg({ files: ["lib", "!lib/**/*.test.js"] }) }, npmPack);
c("npm", "files-and-npmignore", N, NTREE, { "package.json": pkg({ files: ["lib"] }), ".npmignore": "*.test.js\n" }, npmPack);

// ---- run -------------------------------------------------------------------

const versions = [
  `git: ${run("git", ["--version"], HERE).stdout.trim()}`,
  `docker build matcher: ${fs.readFileSync(path.join(HERE, "dockerignore/go.mod"), "utf8").match(/moby\/patternmatcher \S+/)[0]}, ${fs.readFileSync(path.join(HERE, "dockerignore/go.mod"), "utf8").match(/tonistiigi\/fsutil \S+/)[0]}`,
  `prettier ${JSON.parse(fs.readFileSync(BIN("prettier/package.json"))).version}`,
  `eslint ${JSON.parse(fs.readFileSync(BIN("eslint/package.json"))).version}`,
  `typescript ${JSON.parse(fs.readFileSync(BIN("ts6/package.json"))).version} and ${JSON.parse(fs.readFileSync(BIN("ts7/package.json"))).version}`,
  `jest ${JSON.parse(fs.readFileSync(BIN("jest/package.json"))).version}`,
  `npm ${run("npm", ["--version"], HERE).stdout.trim()}`,
];

const out = [];
out.push("# glob-dialects: recorded answers", "");
out.push("Generated by `node run.mjs` (research/glob-dialects). Do not edit by hand.", "");
for (const v of versions) out.push(`- ${v}`);
out.push("");
const cfgNames = new Set([".gitignore", ".dockerignore", ".prettierignore", ".eslintignore", ".npmignore", "eslint.config.mjs", "tsconfig.json", "package.json", "Dockerfile"]);
for (const k of CASES) {
  const dir = layout(k.files, k.extra);
  let r;
  try { r = k.fn(dir); } finally { rm(dir); }
  out.push(`## ${k.tool}/${k.id}`, "");
  for (const [f, text] of Object.entries(k.extra)) {
    out.push(`${f}:`, "```", text.replace(/\n$/, ""), "```");
  }
  if (r.error) {
    out.push("", `error: ${r.error}`, "");
    continue;
  }
  let sel = r.selected;
  if (r.kept) { // an ignore-style tool: report what it drops of the files it handles
    const handles = (f) => (k.tool === "prettier" ? /\.(js|md)$/.test(f) : true)
      && (!r.under || f.startsWith(r.under + "/"));
    sel = k.files.filter((f) => handles(f) && !r.kept.includes(f));
  }
  sel = sel.filter((f) => !cfgNames.has(f.split(" ")[0]));
  const list = (xs) => xs.length ? xs.map((f) => `- \`${f}\``).join("\n") : "- (none)";
  out.push("", `${k.meaning}:`, "", list(sel));
  if (r.flagged && r.flagged.length) out.push("", "linted with errors:", "", list(r.flagged));
  if (r.note) out.push("", "tool output:", "```", r.note.replace(/\(node:\d+\)/g, "(node)").replaceAll(dir, "<dir>").replaceAll(fs.realpathSync(os.tmpdir()), "<tmp>"), "```");
  out.push("");
}
process.stdout.write(out.join("\n"));
