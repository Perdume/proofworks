// Runs the WASM engine and the glue exactly as they sit inside dist/hwpconv.html
// (and checks the artifact edition carries the same engine), then compares with
// the hwpconv CLI built from the same sources:
//   - op_show: the report (moved, read, warnings, lines) and refusals as
//     `hwpconv report --json` gives them, plus a preview and the output names
//   - op_convert: every format byte-identical to `hwpconv <format> -o`
//   - op_bundle: the zip of many files byte-identical to the CLI's zip
//   - broken input (random bytes, cut files, garbage options) is an answer, not a trap
// usage: node node_wasm.mjs <dist dir> <hwpconv binary> <work dir> [<.hwp dir>...]
// (default .hwp dir: crates/hwpconv/tests/data)
import fs from 'node:fs';
import path from 'node:path';
import { execFileSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';

const here = path.dirname(fileURLToPath(import.meta.url));
const [dist, cli, work, ...dirs] = process.argv.slice(2);
if (!dirs.length) dirs.push(path.join(here, '..', '..', '..', 'crates', 'hwpconv', 'tests', 'data'));
const html = fs.readFileSync(path.join(dist, 'hwpconv.html'), 'utf8');
const art = fs.readFileSync(path.join(dist, 'hwpconv.artifact.html'), 'utf8');
const b64 = html.match(/const WASM_B64 = '([A-Za-z0-9+/=]+)'/)[1];
if (art.match(/const WASM_B64 = '([A-Za-z0-9+/=]+)'/)[1] !== b64) throw new Error('editions carry different engines');
if (!html.includes("default-src 'none'") || art.includes('Content-Security-Policy')) throw new Error('CSP: only the stand-alone edition carries it');
const glue = html.slice(html.indexOf('/*GLUE*/'), html.indexOf('/*END GLUE*/'));
const { hwpconvCall } = new Function(glue + '\nreturn { hwpconvCall };')();
const ex = (await WebAssembly.instantiate(Buffer.from(b64, 'base64'), {})).instance.exports;

fs.rmSync(work, { recursive: true, force: true });
fs.mkdirSync(work, { recursive: true });
const run = (args) => {
  try {
    return { code: 0, out: execFileSync(cli, args, { stdio: 'pipe', maxBuffer: 256 << 20 }) };
  } catch (e) {
    return { code: e.status, out: e.stdout };
  }
};
const CMD = { hwpx: 'hwpx', docx: 'docx', md: 'md', txt: 'text', images: 'images' };
const same = (a, b) => JSON.stringify(a) === JSON.stringify(b);

const files = dirs.flatMap((d) => fs.readdirSync(d).filter((f) => /\.hwp$/i.test(f)).sort().map((f) => path.join(d, f)));
let shown = 0, converted = 0, refused = 0;
const t0 = Date.now();
for (const file of files) {
  const name = path.basename(file);
  const src = new Uint8Array(fs.readFileSync(file));
  const s = hwpconvCall(ex, 'show', src, { name });
  if (s.data.length) throw new Error(`${name}: show carries a binary part`);
  const m = s.meta;
  const r = run(['report', '--json', file]);
  const line = JSON.parse(r.out.toString());
  if (m.ok !== line.ok) throw new Error(`${name}: show ok ${m.ok}, CLI ${line.ok}`);
  if (!m.ok) {
    for (const k of ['error', 'error_kind', 'locked', 'detail']) if (!same(m[k], line[k])) throw new Error(`${name}: ${k} differs: ${m[k]} / ${line[k]}`);
    if (r.code !== (m.locked ? 3 : 1)) throw new Error(`${name}: CLI exit ${r.code}`);
    const c = hwpconvCall(ex, 'convert', src, { name, format: 'docx' });
    if (c.meta.ok !== false || c.data.length || c.meta.error !== m.error) throw new Error(`${name}: convert of a refused file`);
    refused++;
    continue;
  }
  for (const k of ['version', 'moved', 'read', 'stored_pictures', 'usable_pictures', 'chars', 'warnings', 'lines']) {
    if (!same(m[k], line[k])) throw new Error(`${name}: ${k} differs from the CLI report`);
  }
  if (typeof m.preview !== 'string' || !m.preview.length) throw new Error(`${name}: no preview`);
  shown++;
  for (const fmt of Object.keys(CMD)) {
    const { meta, data } = hwpconvCall(ex, 'convert', src, { name, format: fmt });
    const out = path.join(work, `out.${fmt}`);
    const c = run([CMD[fmt], file, '-o', out]);
    if (c.code !== 0) throw new Error(`${name} ${fmt}: CLI exit ${c.code}`);
    if (Buffer.compare(Buffer.from(data), fs.readFileSync(out)) !== 0) throw new Error(`${name} ${fmt}: WASM file differs from the CLI`);
    if (!meta.ok || meta.bytes !== data.length || meta.file !== m.outputs[fmt]) throw new Error(`${name} ${fmt}: meta ${JSON.stringify(meta)}`);
    converted++;
  }
}

// many files in one zip, as the page sends them
function container(list) {
  const enc = new TextEncoder();
  const parts = [Buffer.alloc(4)];
  parts[0].writeUInt32LE(list.length);
  for (const f of list) {
    const n = Buffer.from(enc.encode(path.basename(f)));
    const d = fs.readFileSync(f);
    const a = Buffer.alloc(4), b = Buffer.alloc(4);
    a.writeUInt32LE(n.length); b.writeUInt32LE(d.length);
    parts.push(a, n, b, d);
  }
  return new Uint8Array(Buffer.concat(parts));
}
const some = files.slice(0, 12);
let zips = 0;
for (const fmt of Object.keys(CMD)) {
  const { meta, data } = hwpconvCall(ex, 'bundle', container(some), { format: fmt });
  const out = path.join(work, `all-${fmt}.zip`);
  const c = run([CMD[fmt], ...some, '-o', out]);
  const anyOk = meta.files.some((f) => f.ok);
  if (meta.ok !== anyOk || meta.files.length !== some.length) throw new Error(`bundle ${fmt}: meta ${JSON.stringify(meta).slice(0, 200)}`);
  if (anyOk) {
    if (Buffer.compare(Buffer.from(data), fs.readFileSync(out)) !== 0) throw new Error(`bundle ${fmt}: WASM zip differs from the CLI`);
    zips++;
  }
  const failed = meta.files.filter((f) => !f.ok);
  const want = failed.some((f) => !f.locked) ? 1 : failed.length ? 3 : 0;
  if (c.code !== want) throw new Error(`bundle ${fmt}: CLI exit ${c.code}, want ${want}`);
}

// broken input: random bytes, cut and flipped files, garbage options
let junk = 0;
let seed = 0x2545f491;
const rnd = () => { seed ^= seed << 13; seed ^= seed >>> 17; seed ^= seed << 5; return seed >>> 0; };
const raw = (op, bytes, optText) => {
  const enc = new TextEncoder().encode(optText);
  const put = (b) => { const p = ex.mem_alloc(b.length) >>> 0; new Uint8Array(ex.memory.buffer, p, b.length).set(b); return p; };
  const ip = put(bytes), oq = put(enc);
  const r = ex['op_' + op](ip, bytes.length, oq, enc.length);
  ex.mem_free(ip, bytes.length); ex.mem_free(oq, enc.length);
  const ptr = Number(BigInt.asUintN(64, r) >> 32n), len = Number(BigInt.asUintN(64, r) & 0xffffffffn);
  const view = new Uint8Array(ex.memory.buffer, ptr, len);
  const jl = new DataView(ex.memory.buffer, ptr, 4).getUint32(0, true);
  const meta = JSON.parse(new TextDecoder().decode(view.subarray(4, 4 + jl)));
  ex.mem_free(ptr, len);
  return meta;
};
const base = new Uint8Array(fs.readFileSync(files.find((f) => /보도자료|\.hwp$/.test(f))));
for (let k = 0; k < 300; k++) {
  let b;
  if (k % 3 === 0) b = Uint8Array.from({ length: rnd() % 4096 }, () => rnd() & 255);
  else if (k % 3 === 1) b = base.slice(0, rnd() % base.length);
  else { b = base.slice(); for (let i = 0; i < 1 + (rnd() % 12); i++) b[rnd() % b.length] = rnd() & 255; }
  const opts = ['{"name":"x.hwp","format":"docx"}', '{"format":', '{"name":7,"format":[]}', ''][k % 4];
  for (const op of ['show', 'convert', 'bundle']) {
    const meta = raw(op, b, opts);
    if (typeof meta.ok !== 'boolean') throw new Error(`junk ${k} ${op}: no ok`);
  }
  junk++;
}
console.log(`app engine (dist/hwpconv.html WASM + glue in Node ${process.version}): ${shown} documents shown = CLI report, ${refused} refused alike, ${converted} files and ${zips} zips byte-identical to the CLI, ${junk} broken inputs answered (${((Date.now() - t0) / 1000).toFixed(1)} s)`);
