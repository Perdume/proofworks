/*GLUE*/
// copycheck WASM call convention: mem_alloc / mem_free, op_<name>(in, opts) -> u64
// (pointer << 32 | length) of [u32 LE JSON length][JSON][binary].
function ccCall(ex, op, bytes, opts) {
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
// The files: [u32 count], then per file [u8 role: 0 assignment, 1 handout, 2 more when it could
// not be opened][u32 name length][name][u32 data length][data].
function ccPack(files) {
  const te = new TextEncoder();
  const parts = files.map((f) => ({ r: (f.role ? 1 : 0) + (f.lost ? 2 : 0), n: te.encode(f.name || ''), d: f.data || new Uint8Array(0) }));
  const out = new Uint8Array(parts.reduce((s, x) => s + 9 + x.n.length + x.d.length, 4)), dv = new DataView(out.buffer);
  dv.setUint32(0, parts.length, true);
  let o = 4;
  for (const x of parts) {
    out[o++] = x.r;
    dv.setUint32(o, x.n.length, true); o += 4; out.set(x.n, o); o += x.n.length;
    dv.setUint32(o, x.d.length, true); o += 4; out.set(x.d, o); o += x.d.length;
  }
  return out;
}
// A zlib stream (RFC 1950/1951) inflated, for browsers without DecompressionStream; the
// engine ships compressed to fit the page in its size budget.
function ccInflate(src) {
  let pos = 2, buf = 0, bits = 0, n = 0, out = new Uint8Array(src.length * 3);
  const room = (k) => {
    if (n + k <= out.length) return;
    const o = new Uint8Array(Math.max(out.length * 2, n + k));
    o.set(out.subarray(0, n));
    out = o;
  };
  const get = (k) => {
    while (bits < k) {
      if (pos >= src.length) throw new Error('inflate: data ends early');
      buf |= src[pos++] << bits;
      bits += 8;
    }
    const v = buf & ((1 << k) - 1);
    buf >>>= k;
    bits -= k;
    return v;
  };
  const table = (lens) => {
    const count = new Uint16Array(16), offs = new Uint16Array(16), sym = new Uint16Array(lens.length);
    for (const l of lens) count[l]++;
    count[0] = 0;
    for (let i = 1; i < 16; i++) offs[i] = offs[i - 1] + count[i - 1];
    for (let i = 0; i < lens.length; i++) if (lens[i]) sym[offs[lens[i]]++] = i;
    return { count, sym };
  };
  const decode = (t) => {
    let code = 0, first = 0, index = 0;
    for (let len = 1; len < 16; len++) {
      code |= get(1);
      const c = t.count[len];
      if (code - first < c) return t.sym[index + code - first];
      index += c;
      first = (first + c) << 1;
      code <<= 1;
    }
    throw new Error('inflate: bad code');
  };
  const LB = [3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131, 163, 195, 227, 258];
  const LE = [0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0];
  const DB = [1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537, 2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577];
  const DE = [0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13, 13];
  const ORDER = [16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15];
  if ((src[0] & 15) !== 8 || ((src[0] << 8) | src[1]) % 31) throw new Error('inflate: not a zlib stream');
  for (let last = 0; !last;) {
    last = get(1);
    const type = get(2);
    if (type === 0) {
      buf = bits = 0;
      const len = src[pos] | (src[pos + 1] << 8);
      pos += 4;
      if (pos + len > src.length) throw new Error('inflate: data ends early');
      room(len);
      out.set(src.subarray(pos, pos + len), n);
      n += len;
      pos += len;
      continue;
    }
    let lt, dt;
    if (type === 1) {
      const l = new Uint8Array(288);
      l.fill(8, 0, 144); l.fill(9, 144, 256); l.fill(7, 256, 280); l.fill(8, 280, 288);
      lt = table(l);
      dt = table(new Uint8Array(30).fill(5));
    } else if (type === 2) {
      const hl = get(5) + 257, hd = get(5) + 1, hc = get(4) + 4;
      const cl = new Uint8Array(19);
      for (let i = 0; i < hc; i++) cl[ORDER[i]] = get(3);
      const ct = table(cl), lens = new Uint8Array(hl + hd);
      for (let i = 0; i < hl + hd;) {
        const s = decode(ct);
        if (s < 16) lens[i++] = s;
        else if (s === 16) {
          if (!i) throw new Error('inflate: bad lengths');
          for (let r = 3 + get(2), p = lens[i - 1]; r--;) lens[i++] = p;
        } else i += s === 17 ? 3 + get(3) : 11 + get(7);
      }
      lt = table(lens.subarray(0, hl));
      dt = table(lens.subarray(hl));
    } else throw new Error('inflate: bad block');
    for (;;) {
      const s = decode(lt);
      if (s < 256) { room(1); out[n++] = s; continue; }
      if (s === 256) break;
      const len = LB[s - 257] + get(LE[s - 257]), d = decode(dt), dist = DB[d] + get(DE[d]);
      if (!(dist <= n) || !(len >= 3)) throw new Error('inflate: bad distance');
      room(len);
      for (let k = 0; k < len; k++, n++) out[n] = out[n - dist];
    }
  }
  return out.slice(0, n);
}
/*END GLUE*/
