// vidshrink WebAssembly glue: call(op, bytes, opts) -> { meta, data }.
// The module exports mem_alloc(len) -> ptr, mem_free(ptr, len) and
// op_<name>(in_ptr, in_len, opt_ptr, opt_len) -> u64 (pointer << 32 | length) of
// a buffer [u32 LE: JSON length][JSON metadata][bytes] that the caller frees.
// The file being worked on is not passed in: the module reads it through its
// imports (see vidshrinkEngine). This file is inlined into the page, into its
// Web Worker, and loaded by the Node tests, so all three run the same code.
function vidshrinkGlue(instance) {
  const ex = instance.exports;
  const enc = new TextEncoder();
  const dec = new TextDecoder();
  function put(bytes) {
    const p = ex.mem_alloc(bytes.length) >>> 0;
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
if (typeof module !== 'undefined') module.exports = { vidshrinkGlue };
