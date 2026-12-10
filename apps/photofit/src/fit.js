// photofit core: crop geometry, rendering and the JPEG quality search. The page,
// its Web Worker and the Node tests load this same file. Nothing here reads or
// sends anything: canvases come in through `io`.
'use strict';
const PF = (() => {
  const QMAX = 95;  // above 95 a JPEG grows fast and looks the same
  const QMIN = 5;
  const QMIN_KEEP = 60; // "크기 그대로": shrink the picture before the quality drops below this

  // The largest crop of aspect w:h inside a W×H picture (zoom 1).
  function cover(W, H, w, h) {
    if (W * h >= H * w) return { cw: (H * w) / h, ch: H };
    return { cw: W, ch: (W * h) / w };
  }

  // Size of the picture after a quarter turn.
  function rotated(W, H, rot) {
    return rot % 180 ? { W: H, H: W } : { W, H };
  }

  // Keep a crop of `size` on a picture side of `full`: inside it when it fits,
  // around it (white margins) when the crop is the bigger one.
  function clampAxis(c, size, full) {
    if (size <= full) return Math.min(full - size / 2, Math.max(size / 2, c));
    return Math.min(size / 2, Math.max(full - size / 2, c));
  }

  // The crop rectangle, in pixels of the upright picture turned by `st.rot`, for a
  // view state {rot, zoom, ux, uy}: zoom 1 fills the frame, zoom < 1 leaves white
  // around the picture, (ux, uy) is the centre as fractions of the turned picture.
  function crop(st, W0, H0, w, h) {
    const { W, H } = rotated(W0, H0, st.rot);
    const c = cover(W, H, w, h);
    const cw = c.cw / st.zoom;
    const ch = c.ch / st.zoom;
    const cx = clampAxis(st.ux * W, cw, W);
    const cy = clampAxis(st.uy * H, ch, H);
    return { x: cx - cw / 2, y: cy - ch / 2, w: cw, h: ch, W, H };
  }

  // Draw crop `r` (pixels of the turned full-size picture) of `src` into a cw×ch
  // context. `k` is src.width / (full-size width), below 1 for a preview copy.
  function draw(ctx, src, rot, r, cw, ch, k) {
    ctx.setTransform(1, 0, 0, 1, 0, 0);
    ctx.fillStyle = '#fff';
    ctx.fillRect(0, 0, cw, ch);
    ctx.imageSmoothingEnabled = true;
    ctx.imageSmoothingQuality = 'high';
    const s = cw / r.w;
    ctx.setTransform(s, 0, 0, s, -r.x * s, -r.y * s);
    ctx.scale(1 / k, 1 / k);
    const sw = src.width;
    const sh = src.height;
    if (rot === 90) ctx.transform(0, 1, -1, 0, sh, 0);
    else if (rot === 180) ctx.transform(-1, 0, 0, -1, sw, sh);
    else if (rot === 270) ctx.transform(0, -1, 1, 0, 0, sw);
    ctx.drawImage(src, 0, 0);
    ctx.setTransform(1, 0, 0, 1, 0, 0);
  }

  // How many halvings a reduction from `from` to `to` pixels takes (0..3): one
  // drawImage from 4000 px straight to 400 px skips pixels and looks jagged.
  function halvings(from, to) {
    return Math.min(3, Math.max(0, Math.floor(Math.log2(from / to))));
  }

  // The crop drawn at exactly w×h, reduced in halving steps.
  function render(src, rot, r, w, h, make, k) {
    const n = halvings(r.w * (k || 1), w);
    let cw = w * 2 ** n;
    let ch = h * 2 ** n;
    let c = make(cw, ch);
    draw(c.getContext('2d'), src, rot, r, cw, ch, k || 1);
    for (let i = 0; i < n; i++) {
      const d = make(cw / 2, ch / 2);
      const x = d.getContext('2d');
      x.imageSmoothingEnabled = true;
      x.imageSmoothingQuality = 'high';
      x.drawImage(c, 0, 0, cw / 2, ch / 2);
      c = d;
      cw /= 2;
      ch /= 2;
    }
    return c;
  }

  // The highest quality in qmin..QMAX whose finished file is at most `limit` bytes
  // (0: no limit, QMAX). `encode(q)` resolves {size, ...}. QMAX is tried first, then
  // a binary search over the integers below it: at most 8 encodes. Only results
  // that fit are kept, so the answer fits even where size is not monotone in q.
  async function search(encode, limit, qmin) {
    const lo0 = qmin || QMIN;
    const tries = [];
    const at = async (q) => {
      const r = await encode(q);
      tries.push([q, r.size]);
      return r;
    };
    const top = await at(QMAX);
    if (!limit || top.size <= limit) return { q: QMAX, r: top, tries, fits: true };
    let lo = lo0;
    let hi = QMAX - 1;
    let best = null;
    let bq = 0;
    let small = top;
    let sq = QMAX;
    while (lo <= hi) {
      const mid = (lo + hi) >> 1;
      const r = await at(mid);
      if (r.size < small.size) {
        small = r;
        sq = mid;
      }
      if (r.size <= limit) {
        best = r;
        bq = mid;
        lo = mid + 1;
      } else {
        hi = mid - 1;
      }
    }
    if (best) return { q: bq, r: best, tries, fits: true };
    return { q: sq, r: small, tries, fits: false };
  }

  // One photo, start to finish. job: {src, rot, r, w, h, limit, dpi, keep, k};
  // io: {make(w, h) -> canvas, encode(canvas, q) -> Promise<Uint8Array>,
  //      finish(bytes, dpi) -> {meta, data}} (the engine's finish: DPI in, nothing else).
  // "keep" (크기 그대로) shrinks the picture by steps when even quality 60 is too big.
  async function fit(job, io) {
    let w = job.w;
    let h = job.h;
    const t0 = Date.now();
    let encodes = 0;
    for (let round = 1; ; round++) {
      const c = render(job.src, job.rot, job.r, w, h, io.make, job.k);
      const s = await search(async (q) => {
        encodes++;
        const raw = await io.encode(c, q);
        const f = io.finish(raw, job.dpi);
        if (f.meta.error) throw new Error(f.meta.message);
        return { size: f.data.length, data: f.data, meta: f.meta };
      }, job.limit, job.keep ? QMIN_KEEP : QMIN);
      if (s.fits || !job.keep || round >= 8 || (w <= 64 && h <= 64)) {
        return { w, h, q: s.q, fits: s.fits, data: s.r.data, meta: s.r.meta, tries: s.tries, rounds: round, encodes, ms: Date.now() - t0 };
      }
      const f = Math.max(0.3, Math.min(0.92, Math.sqrt(job.limit / s.r.size) * 0.95));
      w = Math.max(16, Math.round(w * f));
      h = Math.max(16, Math.round(h * f));
    }
  }

  // File names.
  function stem(name) {
    const b = String(name || '').replace(/^.*[\\/]/, '');
    const i = b.lastIndexOf('.');
    return (i > 0 ? b.slice(0, i) : b).trim() || '사진';
  }
  function ext(name) {
    const m = /\.([A-Za-z0-9]{1,5})$/.exec(String(name || ''));
    return m ? m[1].toLowerCase() : 'jpg';
  }
  function short(t) {
    return String(t.name).replace(/\(.*?\)/g, '').replace(/\s+/g, '');
  }
  function outName(name, t, w, h) {
    return stem(name) + '_' + short(t) + '_' + w + 'x' + h + '.jpg';
  }
  // Bytes as KB the way Windows counts them (1 KB = 1024 bytes), one decimal, rounded down.
  function kbText(n) {
    return (Math.floor((n / 1024) * 10) / 10).toFixed(1) + 'KB';
  }

  return { QMAX, QMIN, QMIN_KEEP, cover, rotated, clampAxis, crop, draw, halvings, render, search, fit, stem, ext, short, outName, kbText };
})();
if (typeof module !== 'undefined') module.exports = PF;
