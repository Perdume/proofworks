// photofit Web Worker: the WebAssembly engine and the JPEG encoder, off the page's
// thread so a 12-megapixel photo does not freeze the screen. The page builds this
// worker from a blob: URL out of glue.js + fit.js + this file. No network code.
let call = null;
const pics = new Map(); // photo id -> ImageBitmap, upright, full size
const make = (w, h) => new OffscreenCanvas(w, h);
async function encode(c, q) {
  const b = await c.convertToBlob({ type: 'image/jpeg', quality: q / 100 });
  return new Uint8Array(await b.arrayBuffer());
}
async function decode(bytes) {
  const blob = new Blob([bytes]);
  try {
    return await createImageBitmap(blob, { imageOrientation: 'from-image' });
  } catch (e) {
    if (e && e.name === 'TypeError') return await createImageBitmap(blob);
    throw e;
  }
}
self.onmessage = async (e) => {
  const m = e.data;
  if (m.wasm) {
    try {
      const r = await WebAssembly.instantiate(m.wasm, {});
      call = photofitGlue(r.instance);
      const canvas = typeof OffscreenCanvas === 'function' && typeof OffscreenCanvas.prototype.convertToBlob === 'function';
      self.postMessage({ ready: true, canvas });
    } catch (err) {
      self.postMessage({ ready: false, error: String(err) });
    }
    return;
  }
  try {
    if (m.op) {
      const r = call(m.op, m.bytes, m.opts);
      self.postMessage({ id: m.id, meta: r.meta, data: r.data }, [r.data.buffer]);
    } else if (m.load) {
      const bmp = await decode(m.bytes);
      const old = pics.get(m.load);
      if (old) old.close();
      pics.set(m.load, bmp);
      self.postMessage({ id: m.id, w: bmp.width, h: bmp.height });
    } else if (m.forget) {
      const b = pics.get(m.forget);
      if (b) b.close();
      pics.delete(m.forget);
      self.postMessage({ id: m.id });
    } else if (m.fit) {
      const j = m.fit;
      j.src = pics.get(j.pic);
      if (!j.src) throw new Error('사진을 다시 넣어 주세요.');
      j.k = 1;
      const r = await PF.fit(j, { make, encode, finish: (b, dpi) => call('finish', b, { dpi }) });
      self.postMessage({ id: m.id, result: r }, [r.data.buffer]);
    }
  } catch (err) {
    self.postMessage({ id: m.id, error: String((err && err.message) || err) });
  }
};
