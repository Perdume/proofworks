// photosort WebAssembly glue: call(op, bytes, opts) -> { meta, data }.
// The module exports mem_alloc(len) -> ptr, mem_free(ptr, len) and
// op_<name>(in_ptr, in_len, opt_ptr, opt_len) -> u64 (pointer << 32 | length) of
// a buffer [u32 LE: JSON length][JSON metadata][bytes] that the caller frees.
// photosortScan reads one File (or Blob) through `call`: the whole file when it
// is small, otherwise the first megabyte and then each range the engine asks
// for (a phone video keeps its metadata after gigabytes of picture data), and
// hashes it in 8 MB slices. This file is inlined into the page, into its Web
// Worker, and loaded by the Node tests, so all three run the same code.
function photosortGlue(instance) {
  const ex = instance.exports;
  const enc = new TextEncoder();
  const dec = new TextDecoder();
  function put(bytes) {
    const p = ex.mem_alloc(bytes.length);
    new Uint8Array(ex.memory.buffer, p, bytes.length).set(bytes);
    return p;
  }
  return function call(op, bytes, opts) {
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

let photosortHashSeq = 0;
// -> { info: probe answer (kind, format, ext, when, camera, ...), hash: {sha256, crc32, size} }
async function photosortScan(call, file, opts) {
  const WHOLE = opts.whole !== undefined ? opts.whole : 64 << 20;
  const HEAD = 1 << 20;
  const CHUNK = 8 << 20;
  const size = file.size;
  const base = { size, name: opts.name, mtime_ms: opts.mtime, zone: opts.zone };
  const read = async (o, l) => new Uint8Array(await file.slice(o, o + l).arrayBuffer());
  const id = ++photosortHashSeq;
  if (size <= WHOLE) {
    const b = await read(0, size);
    const p = call('probe', b, base);
    if (p.meta.need) throw new Error('engine asked for more than the whole file');
    return { info: p.meta, hash: call('hash', b, { id, final: true }).meta };
  }
  const pieces = [[0, Math.min(size, HEAD)]];
  const bufs = [await read(0, Math.min(size, HEAD))];
  let info = null;
  for (let round = 0; round < 32 && !info; round++) {
    let n = 0;
    for (const b of bufs) n += b.length;
    const joined = new Uint8Array(n);
    n = 0;
    for (const b of bufs) { joined.set(b, n); n += b.length; }
    const r = call('probe', joined, { ...base, pieces });
    if (r.meta.error) throw new Error(r.meta.message);
    if (!r.meta.need) { info = r.meta; break; }
    const [o, l] = r.meta.need[0];
    pieces.push([o, l]);
    bufs.push(await read(o, l));
  }
  if (!info) throw new Error('too many reads');
  let hash = null;
  for (let off = 0; off < size; off += CHUNK) {
    const last = off + CHUNK >= size;
    hash = call('hash', await read(off, Math.min(CHUNK, size - off)), { id, final: last }).meta;
  }
  return { info, hash };
}

if (typeof module !== 'undefined') module.exports = { photosortGlue, photosortScan };
