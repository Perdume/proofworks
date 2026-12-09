/*GLUE*/
// csvfix WASM call convention: mem_alloc / mem_free, op_<name>(in, opts) -> u64
// (pointer << 32 | length) of [u32 LE JSON length][JSON][binary].
function csvfixCall(ex, op, bytes, opts) {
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
// Files for op_convert: [u32 name length][name UTF-8][u32 data length][data] ...
function csvfixPack(files) {
  const te = new TextEncoder();
  const parts = files.map((f) => ({ n: te.encode(f.name), d: f.data }));
  const out = new Uint8Array(parts.reduce((s, x) => s + 8 + x.n.length + x.d.length, 0)), dv = new DataView(out.buffer);
  let o = 0;
  for (const x of parts) {
    dv.setUint32(o, x.n.length, true); o += 4; out.set(x.n, o); o += x.n.length;
    dv.setUint32(o, x.d.length, true); o += 4; out.set(x.d, o); o += x.d.length;
  }
  return out;
}
/*END GLUE*/
