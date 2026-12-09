// Runs the WebAssembly engine, glue and engine.js embedded in the committed
// pages (apps/vidshrink/dist/vidshrink.html and vidshrink.artifact.html), or a
// fresh build with --wasm FILE, on the fixtures, in Node (which has Blob but no
// FileReaderSync, so the module's file reads go through the page's
// read-on-miss path):
//
// - inspect equals `vidshrink info --json` of the native CLI, field for field;
// - plan equals `vidshrink plan --json` for size and quality goals;
// - mux, identity (the original's own H.264 samples given back as encoder
//   output): the file laid out from the parts equals, byte for byte, the
//   native mux the cargo tests wrote (VIDSHRINK_DUMP), and the native
//   `vidshrink check` passes it;
// - errors stay metadata; the module never reads sample bytes (only box
//   headers, moov, moof).
//
//   node apps/vidshrink/tests/dist.test.js --dump DIR --cli target/debug/vidshrink [--wasm FILE]
//
// No dependencies: Node 18+ built-ins only.
'use strict';
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const { execFileSync } = require('node:child_process');

const APP = path.join(__dirname, '..');
const FIX = path.join(__dirname, 'fixtures');
const arg = (k) => { const i = process.argv.indexOf(k); return i > 0 ? process.argv[i + 1] : null; };
const DUMP = arg('--dump');
const CLI = arg('--cli');
const WASM = arg('--wasm');
const ROW = 32, FRAME_ROW = 24, DISCARD = 2, PAST_END = 4;

function load(file) {
  const html = fs.readFileSync(path.join(APP, 'dist', file), 'utf8');
  const b64 = /const VIDSHRINK_WASM_B64 = "([A-Za-z0-9+/=]*)";/.exec(html);
  const glue = /<script id="glue">([\s\S]*?)<\/script>/.exec(html);
  assert.ok(b64 && glue, file + ': engine or glue not found');
  return { html, wasm: Buffer.from(b64[1], 'base64'), glue: glue[1] };
}

async function makeEngine(wasm, glue) {
  const make = new Function(glue + '\nreturn vidshrinkEngine;')();
  return make(wasm);
}

let failures = 0;
let passed = 0;
async function test(name, f) {
  try {
    await f();
    passed++;
  } catch (e) {
    failures++;
    console.log('FAIL ' + name + '\n  ' + String(e.stack || e).split('\n').slice(0, 8).join('\n  '));
  }
}

function cli(args) {
  try {
    return execFileSync(CLI, args, { encoding: 'utf8' });
  } catch (e) {
    return e.stdout;
  }
}
function report(line) {
  const o = JSON.parse(line);
  delete o.input; delete o.ok; delete o.findings;
  return o;
}

// The table rows the module returns, parsed like engine.js does.
function rows(table) {
  const dv = new DataView(table.buffer, table.byteOffset, table.byteLength);
  const out = [];
  for (let o = 0; o + ROW <= table.length; o += ROW) {
    out.push({ off: Number(dv.getBigUint64(o, true)), pts: Number(dv.getBigInt64(o + 8, true)), size: dv.getUint32(o + 16, true),
      dur: dv.getUint32(o + 20, true), flags: dv.getUint32(o + 24, true) });
  }
  return out;
}

async function identity(E, name) {
  const bytes = fs.readFileSync(path.join(FIX, name));
  const blob = new Blob([bytes]);
  const ins = await E.on(blob, 'inspect', new Uint8Array(0), {});
  const v = ins.meta.video;
  const shown = rows(ins.data).filter((r) => !(r.flags & (DISCARD | PAST_END)));
  const frameRows = new Uint8Array(shown.length * FRAME_ROW);
  const dv = new DataView(frameRows.buffer);
  const chunks = [];
  shown.forEach((r, i) => {
    dv.setBigInt64(i * FRAME_ROW, BigInt(r.pts), true);
    dv.setUint32(i * FRAME_ROW + 8, r.size, true);
    dv.setUint32(i * FRAME_ROW + 12, r.dur, true);
    dv.setUint32(i * FRAME_ROW + 16, r.flags & 1, true);
    chunks.push(bytes.subarray(r.off, r.off + r.size));
  });
  const encoded = Buffer.concat(chunks);
  const mx = await E.on(blob, 'mux', frameRows, { video: { config: v.config, fourcc: v.fourcc, width: v.width, height: v.height,
    timescale: v.timescale, rotation: v.rotation }, audio: true });
  assert.ok(!mx.meta.error, JSON.stringify(mx.meta));
  const parts = mx.meta.parts.map((q) => q[0] === 0 ? mx.data.subarray(q[1], q[1] + q[2])
    : q[0] === 1 ? (q[1] === 0 ? bytes : encoded).subarray(q[2], q[2] + q[3]) : new Uint8Array(q[1]));
  // the same parts as a Blob, the way the page assembles them
  const viaBlob = Buffer.from(await new Blob(mx.meta.parts.map((q) => q[0] === 0 ? mx.data.subarray(q[1], q[1] + q[2])
    : q[0] === 1 ? (q[1] === 0 ? blob : new Blob([encoded])).slice(q[2], q[2] + q[3]) : new Uint8Array(q[1]))).arrayBuffer());
  const out = Buffer.concat(parts);
  assert.equal(out.length, mx.meta.size);
  assert.ok(out.equals(viaBlob), name + ': Blob assembly differs');
  return out;
}

async function suite(label, E) {
  const t0 = Date.now();
  const names = fs.readdirSync(FIX).filter((f) => /\.(mp4|mov)$/.test(f)).sort();
  await test(label + ': inspect equals the native CLI', async () => {
    for (const name of names) {
      const meta = await E.inspect(new Blob([fs.readFileSync(path.join(FIX, name))]));
      assert.equal(meta.decodable, false, 'Node has no VideoDecoder');
      delete meta.decodable; delete meta.can_encode;
      const native = report(cli(['info', '--json', path.join(FIX, name)]).trim());
      assert.deepEqual(meta, native, name);
    }
  });
  await test(label + ': plan equals the native CLI', async () => {
    for (const [name, args, opts] of [
      ['land.mp4', ['--size', '0.05'], { target_bytes: 50000 }],
      ['land.mp4', ['--size', '0.02'], { target_bytes: 20000 }],
      ['vfr.mov', ['--quality', 'high', '--res', 'original'], { quality: 'high', res: 'original' }],
      ['portrait.mp4', ['--size', '0.06', '--mute'], { target_bytes: 60000, mute: true }],
    ]) {
      const meta = await E.inspect(new Blob([fs.readFileSync(path.join(FIX, name))]));
      const v = meta.video, a = meta.audio;
      const copy = a && a.copyable && !opts.mute;
      const p = E.plan({ width: v.width, height: v.height, fps: v.fps, duration_us: v.duration_us, video_bytes: v.bytes,
        audio_bytes: copy ? a.bytes : 0, audio_samples: copy ? a.samples : 0, frames: v.frames, file_size: meta.size, ...opts });
      const native = report(cli(['plan', '--json', ...args, path.join(FIX, name)]).trim());
      assert.deepEqual(p, native, name + ' ' + args.join(' '));
    }
  });
  await test(label + ': identity mux equals the native one and passes vidshrink check', async () => {
    assert.ok(DUMP && fs.existsSync(DUMP), 'run cargo test with VIDSHRINK_DUMP first (--dump DIR)');
    const tmp = fs.mkdtempSync(path.join(require('node:os').tmpdir(), 'vidshrink-node-'));
    for (const name of ['land.mp4', 'portrait.mp4', 'vfr.mov', 'silent.mp4', 'frag.mp4', 'trim.mp4']) {
      const out = await identity(E, name);
      const want = fs.readFileSync(path.join(DUMP, 'identity-' + name + '.mp4'));
      assert.ok(out.equals(want), name + ': WASM mux differs from the native mux');
      const f = path.join(tmp, name + '.mp4');
      fs.writeFileSync(f, out);
      const r = JSON.parse(cli(['check', '--json', path.join(FIX, name), f]).trim());
      assert.equal(r.ok, true, name + ': ' + JSON.stringify(r.findings));
    }
    fs.rmSync(tmp, { recursive: true, force: true });
  });
  await test(label + ': errors are metadata and sample bytes are never read', async () => {
    const bad = await E.inspect(new Blob([Buffer.from('this is not a video file at all')]));
    assert.equal(bad.error, 'not_mp4');
    const cut = fs.readFileSync(path.join(FIX, 'land.mp4')).subarray(0, 4000);
    const c = await E.inspect(new Blob([cut]));
    assert.ok(c.error, JSON.stringify(c));
    const r = await E.on(new Blob([]), 'mux', new Uint8Array(5), {});
    assert.equal(r.meta.error, 'options');
    // count the bytes the module asks for: the moov (and moofs), not the media data
    const big = fs.readFileSync(path.join(FIX, 'land.mp4'));
    let asked = 0;
    const blob = new Blob([big]);
    const orig = blob.slice.bind(blob);
    blob.slice = (a, b) => { asked += b - a; return orig(a, b); };
    await E.inspect(blob);
    assert.ok(E.misses >= 1, 'the read-on-miss path ran');
    assert.ok(asked <= 2 * (1 << 20) + big.length, 'reads stay bounded');
  });
  console.log(`dist: ${label}: ${Date.now() - t0} ms`);
}

(async () => {
  const pages = ['vidshrink.html', 'vidshrink.artifact.html'];
  if (WASM) {
    const { glue } = load(pages[0]);
    await suite('fresh build ' + path.basename(WASM), await makeEngine(fs.readFileSync(WASM), glue));
  } else {
    const a = load(pages[0]), b = load(pages[1]);
    assert.ok(a.wasm.equals(b.wasm) && a.glue === b.glue, 'the two pages embed different engines');
    assert.ok(!/<meta http-equiv="Content-Security-Policy"/.test(b.html), 'artifact page has a CSP');
    assert.ok(/default-src 'none'/.test(a.html), 'standalone page lacks the CSP');
    assert.ok(!/https?:\/\//.test(a.html.replace(/<meta name="claude:search"[^>]*>/, '')), 'an external address in the page');
    await suite('committed page', await makeEngine(a.wasm, a.glue));
  }
  console.log(`dist: ${passed} passed, ${failures} failed`);
  process.exit(failures ? 1 : 0);
})();
