// panelassign WASM call convention: mem_alloc / mem_free, op_<name>(in, opts) -> u64
// (pointer << 32 | length) of [u32 LE JSON length][JSON][bytes]. The same function runs
// in the page, in its Web Worker, and in the Node tests (apps/panelassign/tests/dist.test.js).
function panelassignCall(ex, op, bytes, opts) {
  const enc = new TextEncoder().encode(JSON.stringify(opts || {}));
  const put = (b) => {
    const p = ex.mem_alloc(b.length) >>> 0;
    new Uint8Array(ex.memory.buffer, p, b.length).set(b);
    return p;
  };
  const ip = put(bytes), oq = put(enc);
  let r;
  try {
    r = ex['op_' + op](ip, bytes.length, oq, enc.length);
  } finally {
    ex.mem_free(ip, bytes.length);
    ex.mem_free(oq, enc.length);
  }
  r = BigInt.asUintN(64, BigInt(r));
  const ptr = Number(r >> 32n), len = Number(r & 0xffffffffn);
  const view = new Uint8Array(ex.memory.buffer, ptr, len);
  const jl = new DataView(ex.memory.buffer, ptr, 4).getUint32(0, true);
  const raw = new TextDecoder().decode(view.subarray(4, 4 + jl));
  const data = view.slice(4 + jl);
  ex.mem_free(ptr, len);
  return { meta: JSON.parse(raw), data, raw };
}
if (typeof module !== 'undefined') module.exports = { panelassignCall };
