// Minimal PNG reader for the tests (8-bit grey, RGB and RGBA; not interlaced),
// on Node's zlib: an independent decoder to check the engine's PNGs with.
'use strict';
const zlib = require('node:zlib');

function chunks(buf) {
  const out = [];
  let p = 8;
  while (p + 8 <= buf.length) {
    const len = buf.readUInt32BE(p);
    const type = buf.toString('latin1', p + 4, p + 8);
    out.push({ type, data: buf.subarray(p + 8, p + 8 + len), crc: buf.readUInt32BE(p + 8 + len) });
    p += 12 + len;
    if (type === 'IEND') break;
  }
  return out;
}

function decode(buf) {
  buf = Buffer.from(buf);
  if (buf.toString('latin1', 1, 4) !== 'PNG') throw new Error('not a PNG');
  const cs = chunks(buf);
  const ihdr = cs.find((c) => c.type === 'IHDR').data;
  const width = ihdr.readUInt32BE(0), height = ihdr.readUInt32BE(4), depth = ihdr[8], ct = ihdr[9];
  if (depth !== 8 || ihdr[12] !== 0) throw new Error('only 8-bit, not interlaced');
  const ch = { 0: 1, 2: 3, 6: 4 }[ct];
  if (!ch) throw new Error('colour type ' + ct);
  const raw = zlib.inflateSync(Buffer.concat(cs.filter((c) => c.type === 'IDAT').map((c) => c.data)));
  const stride = width * ch;
  const px = Buffer.alloc(stride * height);
  for (let y = 0; y < height; y++) {
    const f = raw[y * (stride + 1)];
    for (let i = 0; i < stride; i++) {
      const s = raw[y * (stride + 1) + 1 + i];
      const a = i >= ch ? px[y * stride + i - ch] : 0;
      const b = y ? px[(y - 1) * stride + i] : 0;
      const c = i >= ch && y ? px[(y - 1) * stride + i - ch] : 0;
      let v;
      if (f === 0) v = 0;
      else if (f === 1) v = a;
      else if (f === 2) v = b;
      else if (f === 3) v = (a + b) >> 1;
      else {
        const p = a + b - c, pa = Math.abs(p - a), pb = Math.abs(p - b), pc = Math.abs(p - c);
        v = pa <= pb && pa <= pc ? a : pb <= pc ? b : c;
      }
      px[y * stride + i] = (s + v) & 255;
    }
  }
  const rgba = new Uint8Array(width * height * 4);
  for (let i = 0; i < width * height; i++) {
    if (ch === 1) rgba.set([px[i], px[i], px[i], 255], i * 4);
    else if (ch === 3) rgba.set([px[i * 3], px[i * 3 + 1], px[i * 3 + 2], 255], i * 4);
    else rgba.set(px.subarray(i * 4, i * 4 + 4), i * 4);
  }
  const phys = cs.find((c) => c.type === 'pHYs');
  const dpi = phys && phys.data[8] === 1 ? { x: phys.data.readUInt32BE(0) * 0.0254, y: phys.data.readUInt32BE(4) * 0.0254, ppm: phys.data.readUInt32BE(0) } : null;
  const crcOk = cs.every((c) => (zlib.crc32 ? zlib.crc32(Buffer.concat([Buffer.from(c.type, 'latin1'), c.data])) === c.crc : true));
  return { width, height, rgba, dpi, crcOk, types: cs.map((c) => c.type) };
}

const alpha = (rgba) => rgba.filter((_, i) => i % 4 === 3);

module.exports = { decode, alpha };
