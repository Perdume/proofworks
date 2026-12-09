/*GLUE*/
// pdfmerge WASM call convention: mem_alloc / mem_free, op_<name>(in, opts) -> u64
// (pointer << 32 | length) of [u32 LE JSON length][JSON][binary].
function pdfmergeCall(ex, op, bytes, opts) {
  const enc = new TextEncoder().encode(JSON.stringify(opts || {}));
  const put = (b) => {
    const p = ex.mem_alloc(b.length) >>> 0;
    new Uint8Array(ex.memory.buffer, p, b.length).set(b);
    return p;
  };
  const ip = put(bytes), op_ = put(enc);
  const r = ex['op_' + op](ip, bytes.length, op_, enc.length);
  ex.mem_free(ip, bytes.length);
  ex.mem_free(op_, enc.length);
  const ptr = Number(BigInt.asUintN(64, r) >> 32n), len = Number(BigInt.asUintN(64, r) & 0xffffffffn);
  const view = new Uint8Array(ex.memory.buffer, ptr, len);
  const jl = new DataView(ex.memory.buffer, ptr, 4).getUint32(0, true);
  const meta = JSON.parse(new TextDecoder().decode(view.subarray(4, 4 + jl)));
  const data = view.slice(4 + jl);
  ex.mem_free(ptr, len);
  return { meta, data };
}
// Files for op_merge / op_split: repeated [u32 LE length][bytes]
function pdfmergePack(list) {
  const out = new Uint8Array(list.reduce((s, b) => s + 4 + b.length, 0)), dv = new DataView(out.buffer);
  let o = 0;
  for (const b of list) { dv.setUint32(o, b.length, true); o += 4; out.set(b, o); o += b.length; }
  return out;
}
/*END GLUE*/
