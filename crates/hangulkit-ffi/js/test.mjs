// Replays hangulkit's native answers through the WebAssembly build and js/hangulkit.mjs.
//
//   node js/test.mjs <hangulkit_ffi.wasm> <native.jsonl>...
//
// Each line of a native.jsonl is {fn, args, ok | err}: what the Rust crate answered for one call of the
// es-hangul corpus (written by `cargo test -p hangulkit`). The WebAssembly build must give the same
// answer, or throw with the same message. Calls the wrapper cannot express are counted as skipped:
// functions it does not export, special values ({"$": ...}) and lone surrogates, which UTF-8 cannot carry.
import { readFileSync } from 'node:fs';
import { strict as assert } from 'node:assert';
import { load, HangulkitError, ERROR_CODES } from './hangulkit.mjs';

const [wasmPath, ...files] = process.argv.slice(2);
if (!wasmPath || files.length === 0) {
  console.error('usage: node js/test.mjs <hangulkit_ffi.wasm> <native.jsonl>...');
  process.exit(2);
}
const h = await load(readFileSync(wasmPath));

const loneSurrogate = /[\uD800-\uDBFF](?![\uDC00-\uDFFF])|(?<![\uD800-\uDBFF])[\uDC00-\uDFFF]/;
function plain(v) {
  if (typeof v === 'string') return !loneSurrogate.test(v);
  if (Array.isArray(v)) return v.every(plain);
  if (v && typeof v === 'object') return !('$' in v) && Object.values(v).every(plain);
  return true;
}
function fn(name) {
  if (name === 'josa.pick') return h.josa.pick;
  return Object.hasOwn(h, name) ? h[name] : undefined;
}

let total = 0;
let checked = 0;
const skipped = {};
const failures = [];
const perFn = {};
for (const file of files) {
  for (const line of readFileSync(file, 'utf8').split('\n')) {
    if (!line) continue;
    total++;
    const rec = JSON.parse(line);
    const f = fn(rec.fn);
    const why = !f ? `${rec.fn} is not in the wrapper` : !plain(rec.args) || !plain(rec.ok ?? rec.err) ? 'special value or lone surrogate' : null;
    if (why) {
      skipped[why] = (skipped[why] ?? 0) + 1;
      continue;
    }
    let got;
    try {
      got = { ok: f(...rec.args) };
    } catch (e) {
      if (!(e instanceof HangulkitError)) throw e;
      got = { err: e.message };
    }
    try {
      if ('ok' in rec) assert.deepStrictEqual(got, { ok: rec.ok });
      else assert.deepStrictEqual(got, { err: rec.err });
      checked++;
      perFn[rec.fn] = (perFn[rec.fn] ?? 0) + 1;
    } catch {
      failures.push(`${rec.fn}(${JSON.stringify(rec.args).slice(1, -1)}): native ${JSON.stringify(rec.ok ?? rec.err)}, wasm ${JSON.stringify(got.ok ?? got.err)}`);
    }
  }
}

// The extras, and the buffer-retry path with an answer far longer than the first buffer.
const extras = [
  [h.hangulToNumber('일억이천만'), 120000000n],
  [h.hangulToNumber('사과'), null],
  [h.gongmunWords(1100), '일천일백'],
  [h.gongmunAmount('113,560'), '금113,560원(금일십일만삼천오백육십원)'],
  [h.disassemble('값'.repeat(5000)), 'ㄱㅏㅂㅅ'.repeat(5000)],
  [h.choseongIncludes('프론트엔드', 'ㅍㄹㅌ'), true],
];
for (const [got, want] of extras) {
  try {
    assert.deepStrictEqual(got, want);
    checked++;
  } catch {
    failures.push(`extra: got ${String(got)}, want ${String(want)}`);
  }
}
try {
  h.days(31);
  failures.push('days(31) did not throw');
} catch (e) {
  if (!(e instanceof HangulkitError) || e.code !== ERROR_CODES.OUT_OF_RANGE) failures.push(`days(31) threw ${e}`);
}

const skips = Object.entries(skipped).map(([k, v]) => `  wasm: skipped (${k}): ${v}`).join('\n');
console.log(`wasm: ${total} native answers, ${checked} identical through WebAssembly, ${Object.keys(perFn).length} functions, ${failures.length} failures`);
if (skips) console.log(skips);
for (const f of failures.slice(0, 20)) console.log(`  FAIL ${f}`);
process.exit(failures.length ? 1 : 0);
