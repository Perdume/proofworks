// renamer WebAssembly glue: call(op, bytes, opts) -> { meta, data }.
// The module exports mem_alloc(len) -> ptr, mem_free(ptr, len) and
// op_<name>(in_ptr, in_len, opt_ptr, opt_len) -> u64 (pointer << 32 | length) of
// a buffer [u32 LE: JSON length][JSON metadata][bytes] that the caller frees.
// renamerCrc reads one File (or Blob) in 8 MB slices for the CRC-32 of a copy
// in the zip. renamerRun carries out a plan's steps in a folder, one rename at
// a time, and stops at the first that cannot be done. This file is inlined
// into the page, into its Web Worker, and loaded by the Node tests, so all
// three run the same code.
function renamerGlue(instance) {
  const ex = instance.exports;
  const enc = new TextEncoder();
  const dec = new TextDecoder();
  function put(bytes) {
    const p = ex.mem_alloc(bytes.length);
    new Uint8Array(ex.memory.buffer, p, bytes.length).set(bytes);
    return p;
  }
  return function call(op, bytes, opts) {
    if (typeof bytes === 'string') bytes = enc.encode(bytes);
    const o = enc.encode(JSON.stringify(opts || {}));
    const ip = put(bytes);
    const oq = put(o);
    let r;
    try {
      r = ex['op_' + op](ip, bytes.length, oq, o.length);
    } finally {
      ex.mem_free(ip, bytes.length);
      ex.mem_free(oq, o.length);
    }
    r = BigInt.asUintN(64, BigInt(r));
    const ptr = Number(r >> 32n);
    const len = Number(r & 0xffffffffn);
    const buf = new Uint8Array(ex.memory.buffer, ptr, len).slice();
    ex.mem_free(ptr, len);
    const jl = new DataView(buf.buffer).getUint32(0, true);
    return { meta: JSON.parse(dec.decode(buf.subarray(4, 4 + jl))), data: buf.subarray(4 + jl) };
  };
}

let renamerCrcSeq = 0;
// -> { crc32, size }
async function renamerCrc(call, file) {
  const CHUNK = 8 << 20;
  const id = ++renamerCrcSeq;
  const size = file.size;
  if (size === 0) return call('crc', new Uint8Array(0), { id, final: true }).meta;
  let m = null;
  for (let off = 0; off < size; off += CHUNK) {
    const b = new Uint8Array(await file.slice(off, Math.min(size, off + CHUNK)).arrayBuffer());
    m = call('crc', b, { id, final: off + CHUNK >= size }).meta;
  }
  return m;
}

// Carry out `steps` ([{from, to, temp}], in the plan's order) in a folder.
// dir.get(name) -> the entry now called `name`, or null;
// dir.taken(name, entry) -> true when another entry already has that name;
// dir.move(entry, to) renames the entry (it keeps being the same entry).
// Returns { done: steps carried out, error: null or what stopped it }.
async function renamerRun(dir, steps, progress) {
  for (let i = 0; i < steps.length; i++) {
    const st = steps[i];
    let e;
    try {
      e = await dir.get(st.from);
    } catch (err) {
      e = null;
    }
    if (!e) return { done: i, error: `'${st.from}' 파일이 폴더에 없어요` };
    if (await dir.taken(st.to, e)) return { done: i, error: `'${st.to}' 이름의 파일이 이미 있어요` };
    try {
      await dir.move(e, st.to);
    } catch (err) {
      return { done: i, error: `'${st.from}' → '${st.to}': ${err && err.message || err}` };
    }
    if (progress) progress(i + 1, steps.length);
  }
  return { done: steps.length, error: null };
}

// The steps that undo the first `done` steps of a run, in order.
function renamerBack(steps, done) {
  return steps.slice(0, done).reverse().map((s) => ({ from: s.to, to: s.from, temp: s.temp, reason: '되돌리기' }));
}

if (typeof module !== 'undefined') module.exports = { renamerGlue, renamerCrc, renamerRun, renamerBack };
