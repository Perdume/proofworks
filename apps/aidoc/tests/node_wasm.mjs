// Runs the WASM engine and the glue exactly as they sit inside dist/aidoc.html
// (and checks the artifact edition carries the same engine), then compares
// with the aidoc CLI built from the same sources, for every answer fixture in
// every form (기본 / 보고서 / 공문) and a few option sets:
//   - op_show: the same JSON as `aidoc show --json` (preview, summary, notes,
//     gongmun check), and its clean text = `aidoc text`
//   - op_hwpx / op_docx: byte-identical files to `aidoc hwpx|docx -o`
//   - broken input (invalid UTF-8, NULs, garbage options) is an answer, not a trap
// usage: node node_wasm.mjs <dist dir> <aidoc binary> <answers dir>
import fs from 'node:fs';
import path from 'node:path';
import os from 'node:os';
import { execFileSync } from 'node:child_process';

const [dist, cli, answers] = process.argv.slice(2);
const html = fs.readFileSync(path.join(dist, 'aidoc.html'), 'utf8');
const art = fs.readFileSync(path.join(dist, 'aidoc.artifact.html'), 'utf8');
const b64 = html.match(/const WASM_B64 = '([A-Za-z0-9+/=]+)'/)[1];
if (art.match(/const WASM_B64 = '([A-Za-z0-9+/=]+)'/)[1] !== b64) throw new Error('editions carry different engines');
const glue = html.slice(html.indexOf('/*GLUE*/'), html.indexOf('/*END GLUE*/'));
const { aidocCall } = new Function(glue + '\nreturn { aidocCall };')();
const ex = (await WebAssembly.instantiate(Buffer.from(b64, 'base64'), {})).instance.exports;

const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'aidoc-node-'));
const run = (args) => execFileSync(cli, args, { stdio: 'pipe', maxBuffer: 64 << 20 });
// page options -> CLI flags
const flags = (o) => [
  '--form', o.form,
  ...(o.input === 'md' ? ['--md'] : o.input === 'html' ? ['--html'] : []),
  ...(o.end_mark === false ? ['--no-end-mark'] : []),
  ...(o.link_urls === false ? ['--no-link-urls'] : []),
  ...(o.fix_notation === false ? ['--no-fix'] : []),
  ...(o.title ? ['--title', o.title] : []),
];
const sets = [];
for (const form of ['basic', 'report', 'gongmun']) sets.push({ form });
sets.push({ form: 'gongmun', end_mark: false, fix_notation: false, link_urls: false, title: '2027년 업무 계획(안)' });
sets.push({ form: 'report', input: 'md' });

let files = 0, shows = 0;
const fixtures = fs.readdirSync(answers).filter((f) => /\.(md|html)$/.test(f)).sort();
for (const f of fixtures) {
  const file = path.join(answers, f);
  const src = new Uint8Array(fs.readFileSync(file));
  for (const o of sets) {
    const tag = `${f} ${JSON.stringify(o)}`;
    const shown = aidocCall(ex, 'show', src, o);
    if (shown.data.length) throw new Error(`${tag}: show carries a binary part`);
    const want = JSON.parse(run(['show', '--json', file, ...flags(o)]).toString());
    if (JSON.stringify(shown.meta) !== JSON.stringify(want)) throw new Error(`${tag}: show JSON differs from the CLI`);
    if (shown.meta.text !== run(['text', file, ...flags(o)]).toString()) throw new Error(`${tag}: clean text differs from the CLI`);
    shows++;
    for (const kind of ['hwpx', 'docx']) {
      const { meta, data } = aidocCall(ex, kind, src, o);
      const out = path.join(tmp, `out.${kind}`);
      run([kind, file, '-o', out, ...flags(o)]);
      if (Buffer.compare(Buffer.from(data), fs.readFileSync(out)) !== 0) throw new Error(`${tag} ${kind}: WASM file differs from the CLI`);
      if (meta.bytes !== data.length || meta.file !== `${shown.meta.file}.${kind}`) throw new Error(`${tag} ${kind}: meta ${JSON.stringify(meta)}`);
      files++;
    }
  }
}
// broken input: invalid UTF-8, NULs, unclosed tags, garbage options
const junk = [
  new Uint8Array([0xff, 0xfe, 0x00, 0x23, 0x20, 0xc3, 0x28, 0x0a, 0x2d, 0x20]),
  new TextEncoder().encode('<table><tr><td><ol><li><pre>' + '<div>'.repeat(5000)),
  new TextEncoder().encode('> '.repeat(3000) + '- [ ] **x'),
  new Uint8Array(0),
];
for (const [k, j] of junk.entries()) {
  for (const opts of [{ form: 'gongmun' }, '{"form":', { form: 7, input: [], title: null }]) {
    const raw = typeof opts === 'string' ? opts : JSON.stringify(opts);
    const enc = new TextEncoder().encode(raw);
    // call with raw option bytes (aidocCall stringifies objects)
    const call = (op) => {
      const put = (b) => { const p = ex.mem_alloc(b.length) >>> 0; new Uint8Array(ex.memory.buffer, p, b.length).set(b); return p; };
      const ip = put(j), oq = put(enc);
      const r = ex['op_' + op](ip, j.length, oq, enc.length);
      ex.mem_free(ip, j.length); ex.mem_free(oq, enc.length);
      const ptr = Number(BigInt.asUintN(64, r) >> 32n), len = Number(BigInt.asUintN(64, r) & 0xffffffffn);
      const jl = new DataView(ex.memory.buffer, ptr, 4).getUint32(0, true);
      const meta = JSON.parse(new TextDecoder().decode(new Uint8Array(ex.memory.buffer, ptr + 4, jl)));
      ex.mem_free(ptr, len);
      return meta;
    };
    for (const op of ['show', 'hwpx', 'docx']) {
      const m = call(op);
      if (op !== 'show' && !(m.bytes > 0)) throw new Error(`junk ${k} ${op}: no file`);
    }
  }
}
fs.rmSync(tmp, { recursive: true });
console.log(`app engine (dist/aidoc.html WASM + glue in Node ${process.version}): ${fixtures.length} answers × ${sets.length} option sets: ${shows} descriptions identical to \`aidoc show --json\` and \`aidoc text\`, ${files} files byte-identical to the CLI; ${junk.length * 3} broken inputs answered`);
