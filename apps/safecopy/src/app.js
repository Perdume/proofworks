// 신분증 사본 안전하게 (safecopy) web app. The engine is the safecopy
// WebAssembly module (Rust crates safecopy + maskcheck + jpegmeta + pdfpages
// + kpii), run in a Web Worker. The browser decodes pictures and draws the
// copy; the engine reads files, judges covers, writes the PDF and checks
// every file before it is saved. Nothing leaves the browser: no network code
// exists in this file, and the page never shows hidden text or a thumbnail.
'use strict';
(function () {
  const $ = (id) => document.getElementById(id);
  const SVGNS = 'http://www.w3.org/2000/svg';
  const OUT_W = 1280;      // the copy's width in pixels (85.6 mm: 380 dpi)
  const GRID = 16;         // JPEG 4:2:0 block: covers snap outward to it and stay flat after compression
  const SRC_MAX = 4096;    // long edge kept of a photo (memory bound)
  const VIEW_MAX = 1000;   // long edge of the corner editor's picture
  const PREVIEW_W = 640;   // the card preview
  const JPEG_Q = 0.9;
  const MARGIN_MM = 5;

  // ---------------------------------------------------------------- engine
  function wasmBytes() {
    const s = atob(SAFECOPY_WASM_B64);
    const b = new Uint8Array(s.length);
    for (let i = 0; i < s.length; i++) b[i] = s.charCodeAt(i);
    return b;
  }

  const engine = (() => {
    let worker = null;
    let direct = null;
    let seq = 0;
    const pending = new Map();
    const ready = (async () => {
      const bytes = wasmBytes();
      try {
        const src = document.getElementById('glue').textContent +
          '\nlet call;self.onmessage=async(e)=>{const m=e.data;if(m.wasm){try{const r=await WebAssembly.instantiate(m.wasm,{});call=safecopyGlue(r.instance);self.postMessage({ready:true});}catch(err){self.postMessage({ready:false,error:String(err)});}return;}' +
          'try{const r=call(m.op,m.bytes,m.opts);self.postMessage({id:m.id,meta:r.meta,data:r.data},[r.data.buffer]);}catch(err){self.postMessage({id:m.id,error:String(err)});}};';
        const url = URL.createObjectURL(new Blob([src], { type: 'text/javascript' }));
        const w = new Worker(url);
        await new Promise((resolve, reject) => {
          const t = setTimeout(() => reject(new Error('worker timeout')), 4000);
          w.onmessage = (e) => { clearTimeout(t); e.data.ready ? resolve() : reject(new Error(e.data.error)); };
          w.onerror = (e) => { clearTimeout(t); reject(e); };
          w.postMessage({ wasm: bytes.slice().buffer });
        });
        w.onmessage = (e) => {
          const p = pending.get(e.data.id);
          if (!p) return;
          pending.delete(e.data.id);
          e.data.error ? p.reject(new Error(e.data.error)) : p.resolve({ meta: e.data.meta, data: e.data.data });
        };
        worker = w;
      } catch (err) {
        // the page runs the engine itself where workers are not allowed
        const r = await WebAssembly.instantiate(bytes, {});
        direct = safecopyGlue(r.instance);
      }
    })();
    return {
      ready,
      get mode() { return worker ? 'worker' : direct ? 'page' : 'starting'; },
      async call(op, bytes, opts) {
        await ready;
        if (direct) return direct(op, bytes, opts);
        const id = ++seq;
        return new Promise((resolve, reject) => {
          pending.set(id, { resolve, reject });
          worker.postMessage({ id, op, bytes, opts });
        });
      },
    };
  })();
  window.safecopyEngine = engine; // for the tests

  // ---------------------------------------------------------------- helpers
  function canvas(w, h) {
    const c = document.createElement('canvas');
    c.width = Math.max(1, Math.round(w));
    c.height = Math.max(1, Math.round(h));
    return c;
  }
  function svg(tag, attrs, parent) {
    const e = document.createElementNS(SVGNS, tag);
    for (const k in attrs) e.setAttribute(k, attrs[k]);
    if (parent) parent.append(e);
    return e;
  }
  function el(tag, attrs, text) {
    const e = document.createElement(tag);
    for (const k in attrs || {}) e.setAttribute(k, attrs[k]);
    if (text != null) e.textContent = text;
    return e;
  }
  function concat(parts) {
    const n = parts.reduce((a, p) => a + p.length, 0);
    const out = new Uint8Array(n);
    let o = 0;
    for (const p of parts) { out.set(p, o); o += p.length; }
    return out;
  }
  function toBlob(c, type, q) {
    return new Promise((resolve, reject) => c.toBlob((b) => (b ? resolve(b) : reject(new Error('encode'))), type, q));
  }
  async function bytesOf(blob) { return new Uint8Array(await blob.arrayBuffer()); }
  async function bitmap(blob, upright) {
    const opts = { colorSpaceConversion: 'none' };
    if (upright) opts.imageOrientation = 'from-image';
    try {
      return await createImageBitmap(blob, opts);
    } catch (e) {
      if (e && e.name === 'TypeError') return createImageBitmap(blob);
      throw e;
    }
  }
  // grey values (luma, one byte a pixel) of a canvas
  function grayOfCanvas(c) {
    const d = c.getContext('2d').getImageData(0, 0, c.width, c.height).data;
    const px = new Uint8Array(c.width * c.height);
    for (let i = 0, j = 0; j < px.length; i += 4, j++) px[j] = Math.round(0.299 * d[i] + 0.587 * d[i + 1] + 0.114 * d[i + 2]);
    return { w: c.width, h: c.height, px };
  }
  // the browser's decoding of exactly these bytes, as grey
  async function grayOf(bytes, type) {
    const bm = await bitmap(new Blob([bytes], { type }), false);
    try {
      const c = canvas(bm.width, bm.height);
      c.getContext('2d').drawImage(bm, 0, 0);
      return grayOfCanvas(c);
    } finally {
      if (bm.close) bm.close();
    }
  }
  // EXIF orientation applied to a canvas (thumbnails are stored like the main picture)
  function oriented(src, o) {
    const w = src.width, h = src.height;
    const c = o >= 5 && o <= 8 ? canvas(h, w) : canvas(w, h);
    const x = c.getContext('2d');
    const T = { 2: [-1, 0, 0, 1, w, 0], 3: [-1, 0, 0, -1, w, h], 4: [1, 0, 0, -1, 0, h], 5: [0, 1, 1, 0, 0, 0],
      6: [0, 1, -1, 0, h, 0], 7: [0, -1, -1, 0, h, w], 8: [0, -1, 1, 0, 0, w] }[o];
    if (T) x.setTransform(...T);
    x.drawImage(src, 0, 0);
    return c;
  }
  function isPdf(b) {
    const n = Math.min(b.length, 1024);
    for (let i = 0; i + 5 <= n; i++) {
      if (b[i] === 0x25 && b[i + 1] === 0x50 && b[i + 2] === 0x44 && b[i + 3] === 0x46 && b[i + 4] === 0x2d) return true;
    }
    return false;
  }
  function today() {
    const d = new Date();
    return `${d.getFullYear()}.${String(d.getMonth() + 1).padStart(2, '0')}.${String(d.getDate()).padStart(2, '0')}`;
  }
  const fmtInt = (n) => n.toLocaleString('ko-KR');
  // svg coordinates of a pointer event, for an svg whose viewBox is w x h
  function svgPoint(svgEl, e) {
    const r = svgEl.getBoundingClientRect();
    const vb = svgEl.viewBox.baseVal;
    return [vb.x + (e.clientX - r.left) / r.width * vb.width, vb.y + (e.clientY - r.top) / r.height * vb.height];
  }

  // Map the unit square onto the quad p0 p1 p2 p3 (top-left, top-right,
  // bottom-right, bottom-left): Heckbert's square-to-quad projective map.
  function squareToQuad(p) {
    const [[x0, y0], [x1, y1], [x2, y2], [x3, y3]] = p;
    const sx = x0 - x1 + x2 - x3, sy = y0 - y1 + y2 - y3;
    let a, b, c, d, e, f, g, h;
    if (Math.abs(sx) < 1e-9 && Math.abs(sy) < 1e-9) {
      a = x1 - x0; b = x2 - x1; c = x0; d = y1 - y0; e = y2 - y1; f = y0; g = 0; h = 0;
    } else {
      const dx1 = x1 - x2, dx2 = x3 - x2, dy1 = y1 - y2, dy2 = y3 - y2;
      const den = dx1 * dy2 - dx2 * dy1;
      g = (sx * dy2 - dx2 * sy) / den;
      h = (dx1 * sy - sx * dy1) / den;
      a = x1 - x0 + g * x1; b = x3 - x0 + h * x3; c = x0;
      d = y1 - y0 + g * y1; e = y3 - y0 + h * y3; f = y0;
    }
    return (u, v) => {
      const w = g * u + h * v + 1;
      return [(a * u + b * v + c) / w, (d * u + e * v + f) / w];
    };
  }

  // the quad q of the picture (RGBA data sd, sw x sh) straightened into w x h
  function warp(sd, sw, sh, q, w, h) {
    const out = canvas(w, h);
    const ox = out.getContext('2d');
    const img = ox.createImageData(out.width, out.height);
    const od = img.data;
    const map = squareToQuad(q);
    const W = out.width, H = out.height;
    // supersample 2x2 when the source is much larger than the copy
    const ss = Math.hypot(q[1][0] - q[0][0], q[1][1] - q[0][1]) > 1.6 * W ? 2 : 1;
    let o = 0;
    for (let j = 0; j < H; j++) {
      for (let i = 0; i < W; i++) {
        let r = 0, g = 0, b = 0;
        for (let sj = 0; sj < ss; sj++) {
          for (let si = 0; si < ss; si++) {
            let [x, y] = map((i + (si + 0.5) / ss) / W, (j + (sj + 0.5) / ss) / H);
            x -= 0.5; y -= 0.5;
            const x0 = Math.max(0, Math.min(sw - 1, Math.floor(x))), y0 = Math.max(0, Math.min(sh - 1, Math.floor(y)));
            const x1 = Math.min(sw - 1, x0 + 1), y1 = Math.min(sh - 1, y0 + 1);
            const fx = Math.max(0, Math.min(1, x - x0)), fy = Math.max(0, Math.min(1, y - y0));
            const A = (y0 * sw + x0) * 4, B = (y0 * sw + x1) * 4, C = (y1 * sw + x0) * 4, D = (y1 * sw + x1) * 4;
            const px = (k) => {
              const top = sd[A + k] + (sd[B + k] - sd[A + k]) * fx;
              const bot = sd[C + k] + (sd[D + k] - sd[C + k]) * fx;
              return top + (bot - top) * fy;
            };
            r += px(0); g += px(1); b += px(2);
          }
        }
        const n = ss * ss;
        od[o] = r / n; od[o + 1] = g / n; od[o + 2] = b / n; od[o + 3] = 255;
        o += 4;
      }
    }
    ox.putImageData(img, 0, 0);
    return out;
  }

  // ---------------------------------------------------------------- card kinds
  // Templates: boxes as fractions of the straightened card [x, y, w, h].
  // They follow each card's printed layout; the user moves them to fit.
  const KINDS = {
    rrc: { name: '주민등록증', mm: [85.6, 54], boxes: [
      ['주민번호 뒷자리', [0.27, 0.31, 0.30, 0.12]],
      ['주소', [0.03, 0.48, 0.66, 0.20]]] },
    dl: { name: '운전면허증', mm: [85.6, 54], boxes: [
      ['면허번호 일부', [0.56, 0.12, 0.26, 0.10]],
      ['주민번호 뒷자리', [0.58, 0.35, 0.25, 0.10]],
      ['주소', [0.31, 0.47, 0.66, 0.21]],
      ['암호일련번호', [0.04, 0.80, 0.26, 0.10]]] },
    passport: { name: '여권', mm: [125, 88], boxes: [
      ['여권번호', [0.70, 0.11, 0.27, 0.09]],
      ['생년월일', [0.33, 0.44, 0.28, 0.08]],
      ['기계판독 영역(MRZ) 두 줄', [0.02, 0.76, 0.96, 0.21]]] },
    arc: { name: '외국인등록증', mm: [85.6, 54], boxes: [
      ['등록번호 뒷자리', [0.50, 0.16, 0.27, 0.11]]] },
  };

  // ---------------------------------------------------------------- make: state
  const M = {
    name: '', bytes: null, facts: null,
    src: null,       // {w, h, data}: the upright photo, long edge <= SRC_MAX
    view: null,      // canvas: the photo for the corner editor
    quad: null,      // four corners, fractions of the photo
    kind: 'rrc',
    boxes: [],       // {label, r: [x, y, w, h] fractions of the card}
    sel: -1,
    color: 'black',
    wm: { to: '', use: '', date: today(), text: '', custom: false, alpha: 28, size: 5 },
    warped: null,    // preview of the straightened card (before cover and watermark)
    busy: false,
  };
  const outSize = () => { const mm = KINDS[M.kind].mm; return [OUT_W, Math.round(OUT_W * mm[1] / mm[0])]; };

  // covers in the copy's pixels, snapped outward to the JPEG block grid
  function covers() {
    const [W, H] = outSize();
    const out = [];
    for (const b of M.boxes) {
      const [x, y, w, h] = b.r;
      const x0 = Math.max(0, Math.floor(x * W / GRID) * GRID), y0 = Math.max(0, Math.floor(y * H / GRID) * GRID);
      const x1 = Math.min(W, Math.ceil((x + w) * W / GRID) * GRID), y1 = Math.min(H, Math.ceil((y + h) * H / GRID) * GRID);
      if (x1 - x0 >= GRID && y1 - y0 >= GRID) out.push([x0, y0, x1 - x0, y1 - y0]);
    }
    return out;
  }

  function wmText() {
    const who = [M.wm.to.trim(), M.wm.use.trim()].filter(Boolean).join(' ');
    return [who, M.wm.date.trim(), '다른 용도 사용 금지'].filter(Boolean).join(' · ');
  }

  // the diagonal, repeated purpose line
  function drawWatermark(x, W, H) {
    const t = M.wm.text.trim();
    if (!t) return;
    const fs = Math.max(8, Math.round(H * M.wm.size / 100));
    x.save();
    x.globalAlpha = M.wm.alpha / 100;
    x.fillStyle = '#1d2330';
    x.font = `700 ${fs}px system-ui, "Apple SD Gothic Neo", "Malgun Gothic", "Noto Sans KR", sans-serif`;
    x.textBaseline = 'middle';
    x.translate(W / 2, H / 2);
    x.rotate(-Math.PI / 7);
    const unit = t + '      ';
    const uw = Math.max(fs, x.measureText(unit).width);
    const half = Math.hypot(W, H) / 2;
    let row = 0;
    for (let y = -half; y <= half; y += fs * 3, row++) {
      const off = (row % 2) * uw / 2;
      for (let xx = -half - uw + off; xx <= half; xx += uw) x.fillText(unit, xx, y);
    }
    x.restore();
  }

  // card picture -> watermark -> covers on top (so every cover stays one flat colour)
  function compose(warped, W, H) {
    const c = canvas(W, H);
    const x = c.getContext('2d');
    x.drawImage(warped, 0, 0, W, H);
    drawWatermark(x, W, H);
    const s = W / OUT_W;
    x.fillStyle = M.color === 'white' ? '#ffffff' : '#000000';
    for (const [bx, by, bw, bh] of covers()) x.fillRect(bx * s, by * s, bw * s, bh * s);
    return c;
  }

  // ---------------------------------------------------------------- make: input
  async function loadPhoto(file) {
    $('heic-note').hidden = true;
    $('in-note').hidden = true;
    const bytes = await bytesOf(file);
    const r = await engine.call('inspect', bytes, {});
    if (r.meta.error) {
      note(isPdf(bytes) ? 'PDF는 "검사만"에서 검사할 수 있어요. 사본은 신분증 사진으로 만들어요.' : '사진으로 읽지 못했어요: JPEG·PNG·WebP 사진을 넣어 주세요.');
      return;
    }
    const f = r.meta;
    if (f.format === 'heic' || f.format === 'avif') {
      $('heic-note').hidden = false;
      return;
    }
    let bm;
    try {
      bm = await bitmap(file, true);
    } catch (e) {
      note('이 브라우저가 사진을 열지 못했어요.');
      return;
    }
    const s = Math.min(1, SRC_MAX / Math.max(bm.width, bm.height));
    const c = canvas(bm.width * s, bm.height * s);
    const cx = c.getContext('2d');
    cx.imageSmoothingQuality = 'high';
    cx.drawImage(bm, 0, 0, c.width, c.height);
    const vs = Math.min(1, VIEW_MAX / Math.max(c.width, c.height));
    const view = canvas(c.width * vs, c.height * vs);
    const vx = view.getContext('2d');
    vx.imageSmoothingQuality = 'high';
    vx.drawImage(c, 0, 0, view.width, view.height);
    if (bm.close) bm.close();
    M.name = file.name || '사진';
    M.bytes = bytes;
    M.facts = f;
    M.src = { w: c.width, h: c.height, data: cx.getImageData(0, 0, c.width, c.height).data };
    M.view = view;
    M.quad = [[0, 0], [1, 0], [1, 1], [0, 1]];
    if (!M.boxes.length || !M.keepBoxes) setTemplate();
    M.keepBoxes = false;
    const had = [];
    if (f.has_gps) had.push('찍은 곳 위치정보');
    if (f.has_thumbnail) had.push('미리보기(썸네일)');
    if (f.metadata.some((m) => m !== 'icc' && m !== 'trailer')) had.push('촬영 정보' + (f.camera ? `(${f.camera})` : ''));
    if (f.trailer) had.push(`그림 끝 뒤 ${fmtInt(f.trailer)}바이트`);
    note(`${M.name}: ${f.width}×${f.height}` + (f.orientation > 1 ? ', 돌려 찍은 사진이라 바로 세웠어요' : '') +
      (had.length ? `. ${had.join('·')}이(가) 들어 있었는데, 사본에는 하나도 들어가지 않아요.` : '.'));
    for (const id of ['step-corners', 'step-mask', 'step-wm', 'step-out']) $(id).hidden = false;
    $('q-canvas').dataset.w = String(M.src.w);
    $('q-canvas').dataset.h = String(M.src.h);
    drawQuadView();
    updateWarp();
    resetName();
  }
  function note(t) {
    $('in-note').textContent = t;
    $('in-note').hidden = !t;
  }

  // ---------------------------------------------------------------- make: corners
  let qDrag = -1;
  function drawQuadView() {
    const v = M.view;
    const c = $('q-canvas');
    c.width = v.width;
    c.height = v.height;
    c.getContext('2d').drawImage(v, 0, 0);
    $('q-stage').style.aspectRatio = `${v.width} / ${v.height}`;
    $('q-stage').style.maxWidth = `${Math.round(Math.min(860, 560 * v.width / v.height))}px`;
    drawQuadOverlay();
  }
  function drawQuadOverlay() {
    const v = M.view, s = $('q-svg');
    s.setAttribute('viewBox', `0 0 ${v.width} ${v.height}`);
    s.setAttribute('preserveAspectRatio', 'none');
    s.textContent = '';
    const p = M.quad.map(([u, w]) => [u * v.width, w * v.height]);
    const poly = p.map((q) => q.join(',')).join(' ');
    svg('path', { class: 'shade', d: `M0,0H${v.width}V${v.height}H0Z M${p.map((q) => q.join(',')).join('L')}Z` }, s);
    svg('polygon', { class: 'edge', points: poly }, s);
    const k = v.width / Math.max(1, s.getBoundingClientRect().width || v.width);
    p.forEach(([x, y], i) => svg('circle', { class: 'h', cx: x, cy: y, r: 11 * k, 'data-i': i }, s));
    const [W, H] = outSize();
    $('q-size').textContent = `${KINDS[M.kind].name} ${KINDS[M.kind].mm[0]} × ${KINDS[M.kind].mm[1]} mm로 펴요 · 사본 ${W} × ${H} 픽셀`;
  }
  $('q-svg').addEventListener('pointerdown', (e) => {
    if (!M.view) return;
    const [x, y] = svgPoint($('q-svg'), e);
    const v = M.view;
    let best = -1, bd = Infinity;
    M.quad.forEach(([u, w], i) => {
      const d = Math.hypot(u * v.width - x, w * v.height - y);
      if (d < bd) { bd = d; best = i; }
    });
    const k = v.width / $('q-svg').getBoundingClientRect().width;
    if (bd > 60 * k) return;
    qDrag = best;
    $('q-svg').setPointerCapture(e.pointerId);
    e.preventDefault();
  });
  $('q-svg').addEventListener('pointermove', (e) => {
    if (qDrag < 0) return;
    const [x, y] = svgPoint($('q-svg'), e);
    M.quad[qDrag] = [Math.max(0, Math.min(1, x / M.view.width)), Math.max(0, Math.min(1, y / M.view.height))];
    drawQuadOverlay();
  });
  const qEnd = () => { if (qDrag >= 0) { qDrag = -1; updateWarp(); } };
  $('q-svg').addEventListener('pointerup', qEnd);
  $('q-svg').addEventListener('pointercancel', qEnd);
  $('q-reset').addEventListener('click', () => {
    M.quad = [[0, 0], [1, 0], [1, 1], [0, 1]];
    drawQuadOverlay();
    updateWarp();
  });
  for (const r of document.querySelectorAll('input[name=kind]')) {
    r.addEventListener('change', () => {
      M.kind = r.value;
      setTemplate();
      if (M.view) { drawQuadOverlay(); updateWarp(); }
    });
  }

  // ---------------------------------------------------------------- make: covers
  function setTemplate() {
    M.boxes = KINDS[M.kind].boxes.map(([label, r]) => ({ label, r: r.slice() }));
    M.sel = -1;
  }
  function updateWarp() {
    if (!M.src) return;
    const [W, H] = outSize();
    const pw = PREVIEW_W, ph = Math.round(PREVIEW_W * H / W);
    const v = M.view;
    const vd = v.getContext('2d').getImageData(0, 0, v.width, v.height).data;
    M.warped = warp(vd, v.width, v.height, M.quad.map(([u, w]) => [u * v.width, w * v.height]), pw, ph);
    drawCard();
  }
  function drawCard() {
    if (!M.warped) return;
    const [W, H] = outSize();
    const pw = M.warped.width, ph = M.warped.height;
    const c = $('c-canvas');
    c.width = pw;
    c.height = ph;
    c.getContext('2d').drawImage(compose(M.warped, pw, ph), 0, 0);
    $('c-stage').style.aspectRatio = `${W} / ${H}`;
    $('c-stage').style.maxWidth = '760px';
    drawBoxOverlay();
  }
  function drawBoxOverlay() {
    const [W, H] = outSize();
    const s = $('c-svg');
    s.setAttribute('viewBox', `0 0 ${W} ${H}`);
    s.setAttribute('preserveAspectRatio', 'none');
    s.textContent = '';
    const k = W / Math.max(1, s.getBoundingClientRect().width || W);
    M.boxes.forEach((b, i) => {
      const [x, y, w, h] = b.r;
      svg('rect', { class: 'bx' + (i === M.sel ? ' sel' : ''), x: x * W, y: y * H, width: w * W, height: h * H, 'data-i': i, 'data-role': 'move' }, s);
      svg('rect', { class: 'rz', x: (x + w) * W - 8 * k, y: (y + h) * H - 8 * k, width: 16 * k, height: 16 * k, 'data-i': i, 'data-role': 'size' }, s);
    });
    const list = $('box-list');
    list.textContent = '';
    M.boxes.forEach((b, i) => {
      const li = el('li', { class: i === M.sel ? 'sel' : '' });
      const pick = el('button', { type: 'button', title: '고르기' }, b.label);
      pick.addEventListener('click', () => { M.sel = i; drawBoxOverlay(); });
      const del = el('button', { type: 'button', title: `${b.label} 빼기`, 'aria-label': `${b.label} 빼기` }, '✕');
      del.addEventListener('click', () => { M.boxes.splice(i, 1); M.sel = -1; drawCard(); });
      li.append(pick, del);
      list.append(li);
    });
    $('box-del').disabled = M.sel < 0;
  }
  let bDrag = null;
  $('c-svg').addEventListener('pointerdown', (e) => {
    if (!M.warped) return;
    const [W, H] = outSize();
    const [x, y] = svgPoint($('c-svg'), e);
    const t = e.target;
    const i = t.dataset && t.dataset.i != null ? Number(t.dataset.i) : -1;
    if (i >= 0) {
      M.sel = i;
      bDrag = { mode: t.dataset.role, i, x, y, r: M.boxes[i].r.slice() };
    } else {
      // drag on the card: a new cover
      M.boxes.push({ label: `칸 ${M.boxes.length + 1}`, r: [x / W, y / H, 0, 0] });
      M.sel = M.boxes.length - 1;
      bDrag = { mode: 'new', i: M.sel, x, y, r: M.boxes[M.sel].r.slice() };
    }
    $('c-svg').setPointerCapture(e.pointerId);
    drawBoxOverlay();
    e.preventDefault();
  });
  $('c-svg').addEventListener('pointermove', (e) => {
    if (!bDrag) return;
    const [W, H] = outSize();
    const [x, y] = svgPoint($('c-svg'), e);
    const dx = (x - bDrag.x) / W, dy = (y - bDrag.y) / H;
    const r = bDrag.r.slice();
    const clamp = (v, lo, hi) => Math.max(lo, Math.min(hi, v));
    if (bDrag.mode === 'move') {
      r[0] = clamp(r[0] + dx, 0, 1 - r[2]);
      r[1] = clamp(r[1] + dy, 0, 1 - r[3]);
    } else if (bDrag.mode === 'size') {
      r[2] = clamp(r[2] + dx, 0.01, 1 - r[0]);
      r[3] = clamp(r[3] + dy, 0.01, 1 - r[1]);
    } else {
      const x0 = clamp(Math.min(bDrag.x / W, x / W), 0, 1), x1 = clamp(Math.max(bDrag.x / W, x / W), 0, 1);
      const y0 = clamp(Math.min(bDrag.y / H, y / H), 0, 1), y1 = clamp(Math.max(bDrag.y / H, y / H), 0, 1);
      r.splice(0, 4, x0, y0, x1 - x0, y1 - y0);
    }
    M.boxes[bDrag.i].r = r;
    drawCard();
  });
  const bEnd = () => {
    if (!bDrag) return;
    const b = M.boxes[bDrag.i];
    if (bDrag.mode === 'new' && (b.r[2] < 0.01 || b.r[3] < 0.01)) {
      M.boxes.splice(bDrag.i, 1);
      M.sel = -1;
    }
    bDrag = null;
    drawCard();
  };
  $('c-svg').addEventListener('pointerup', bEnd);
  $('c-svg').addEventListener('pointercancel', bEnd);
  $('box-add').addEventListener('click', () => {
    M.boxes.push({ label: `칸 ${M.boxes.length + 1}`, r: [0.35, 0.4, 0.3, 0.12] });
    M.sel = M.boxes.length - 1;
    drawCard();
  });
  $('box-del').addEventListener('click', () => {
    if (M.sel < 0) return;
    M.boxes.splice(M.sel, 1);
    M.sel = -1;
    drawCard();
  });
  $('box-template').addEventListener('click', () => { setTemplate(); drawCard(); });
  for (const r of document.querySelectorAll('input[name=color]')) {
    r.addEventListener('change', () => { M.color = r.value; drawCard(); });
  }

  // ---------------------------------------------------------------- make: watermark
  function syncWm(fromText) {
    M.wm.to = $('wm-to').value;
    M.wm.use = $('wm-use').value;
    M.wm.date = $('wm-date').value;
    if (fromText) {
      M.wm.custom = $('wm-text').value.trim() !== '' && $('wm-text').value !== wmText();
    }
    if (!M.wm.custom) $('wm-text').value = wmText();
    M.wm.text = $('wm-text').value;
    M.wm.alpha = Number($('wm-alpha').value);
    M.wm.size = Number($('wm-size').value);
    $('wm-alpha-v').textContent = `${M.wm.alpha}%`;
    $('wm-size-v').textContent = `${M.wm.size}%`;
    drawCard();
  }
  $('wm-date').value = M.wm.date;
  for (const id of ['wm-to', 'wm-use', 'wm-date', 'wm-alpha', 'wm-size']) $(id).addEventListener('input', () => { syncWm(false); if (id !== 'wm-alpha' && id !== 'wm-size') resetName(); });
  $('wm-text').addEventListener('input', () => syncWm(true));
  syncWm(false);

  // ---------------------------------------------------------------- make: output
  let nameTouched = false;
  $('fname').addEventListener('input', () => { nameTouched = true; });
  function resetName() {
    if (nameTouched) return;
    const parts = ['신분증 사본', M.wm.to.trim(), M.wm.date.trim().replace(/[.\s]+/g, '')].filter(Boolean);
    $('fname').value = parts.join('_');
  }
  function fileName(ext) {
    let n = ($('fname').value || '신분증 사본').trim().replace(/[\\/:*?"<>|]/g, '_');
    n = n.replace(/\.(jpe?g|png|pdf)$/i, '');
    return n + ext;
  }
  function status(t, cls) {
    const s = $('out-status');
    s.textContent = t;
    s.className = 'status' + (cls ? ' ' + cls : '');
  }

  // the copy at full size
  function renderCopy() {
    const [W, H] = outSize();
    const q = M.quad.map(([u, w]) => [u * M.src.w, w * M.src.h]);
    return compose(warp(M.src.data, M.src.w, M.src.h, q, W, H), W, H);
  }

  const CHECK_TEXT = {
    format: (ok, d) => ok ? `파일 형식: ${d.toUpperCase()}` : `파일 형식이 달라요(${d})`,
    metadata: (ok, d) => ok ? '촬영 정보(EXIF·XMP 등)가 없어요' : `촬영 정보가 들어 있어요(${d})`,
    gps: (ok) => ok ? '위치정보(GPS)가 없어요' : '위치정보(GPS)가 들어 있어요',
    thumbnail: (ok) => ok ? '가리기 전 미리보기(썸네일)가 없어요' : '미리보기(썸네일)가 들어 있어요',
    trailer: (ok, d) => ok ? '그림 끝 뒤에 붙은 바이트가 없어요' : `그림 끝 뒤에 ${d}가 붙어 있어요`,
    pixels: (ok, d) => ok ? '그림 크기가 맞아요' : `그림 크기가 달라요(${d})`,
    lock: (ok) => ok ? '암호 없이는, 틀린 암호로는 열리지 않아요' : '암호가 제대로 걸리지 않았어요',
    'pdf-open': (ok) => ok ? 'PDF가 열려요' : 'PDF가 열리지 않아요',
    'pdf-pages': (ok, d) => ok ? '한 쪽짜리예요' : `쪽 수가 ${d}이에요`,
    'pdf-text': (ok) => ok ? '글자(텍스트)가 들어 있지 않아요' : 'PDF에 글자(텍스트)가 들어 있어요',
    'pdf-info': (ok) => ok ? '문서 정보(만든 프로그램·날짜)가 없어요' : '문서 정보가 들어 있어요',
    'pdf-image': (ok, d) => ok ? '그림 한 장만 들어 있어요' : `그림이 ${d}`,
  };
  function showChecks(meta) {
    const list = $('check-list');
    list.textContent = '';
    let n = 0;
    for (const c of meta.checks) {
      let t;
      if (c.id === 'box') {
        n++;
        const m = / (\S+) std ([\d.]+)$/.exec(c.detail) || [];
        t = c.ok ? `가린 칸 ${n}: 불투명해요(밝기 흩어짐 ${m[2]})` : `가린 칸 ${n}: 불투명하지 않아요(${m[1] || '?'})`;
      } else {
        t = (CHECK_TEXT[c.id] || ((ok) => c.id + (ok ? '' : ' 실패')))(c.ok, c.detail);
      }
      const li = el('li', { class: c.ok ? 'yes' : 'no', 'data-id': c.id }, t);
      list.append(li);
    }
    $('check').hidden = false;
    $('check').className = 'checkbox ' + (meta.ok ? 'pass' : 'fail');
    $('check').dataset.ok = String(meta.ok);
    $('check-title').textContent = meta.ok ? '검사 통과: 저장했어요' : '검사를 통과하지 못해서 저장하지 않았어요';
  }

  async function makeFile(kind) {
    if (M.busy || !M.src) return;
    let password = null;
    if (kind === 'lock') {
      const a = $('pw1').value, b = $('pw2').value;
      if (!a) { status('암호를 넣어 주세요.', 'warn'); $('pw1').focus(); return; }
      if (a !== b) { status('암호 두 칸이 같지 않아요.', 'warn'); $('pw2').focus(); return; }
      password = a;
    }
    M.busy = true;
    for (const b of document.querySelectorAll('[data-out]')) b.disabled = true;
    $('check').hidden = true;
    try {
      status('사본을 만들고 있어요…');
      await new Promise((r) => setTimeout(r, 0));
      const c = renderCopy();
      const boxes = covers();
      let file, pic, type, ext;
      if (kind === 'png') {
        file = pic = await bytesOf(await toBlob(c, 'image/png'));
        type = 'image/png';
        ext = '.png';
      } else {
        pic = await bytesOf(await toBlob(c, 'image/jpeg', JPEG_Q));
        file = pic;
        type = 'image/jpeg';
        ext = '.jpg';
        if (kind === 'pdf' || kind === 'lock') {
          const opts = { width_mm: KINDS[M.kind].mm[0], margin_mm: MARGIN_MM };
          if (password) {
            const rng = crypto.getRandomValues(new Uint8Array(140));
            opts.password = password;
            opts.rng = Array.from(rng, (b) => b.toString(16).padStart(2, '0')).join('');
          }
          const r = await engine.call('pdf', pic, opts);
          if (r.meta.error) throw new Error(r.meta.message);
          file = r.data;
          type = 'application/pdf';
          ext = '.pdf';
          // check the picture that is inside the PDF, as the PDF gives it back
          const e = await engine.call('embedded', file, password ? { password } : {});
          if (e.meta.error) throw new Error(e.meta.message);
          pic = e.data;
        }
      }
      status('받기 전에 결과 파일을 검사하고 있어요…');
      const g = await grayOf(pic, kind === 'png' ? 'image/png' : 'image/jpeg');
      const opts = { file_len: file.length, kind: kind === 'png' ? 'png' : kind === 'jpeg' ? 'jpeg' : 'pdf', w: g.w, h: g.h, boxes };
      if (password) opts.password = password;
      const r = await engine.call('check', concat([file, g.px]), opts);
      if (r.meta.error) throw new Error(r.meta.message);
      showChecks(r.meta);
      if (!r.meta.ok) {
        status('저장하지 않았어요. 실패한 검사를 확인해 주세요.', 'warn');
        return;
      }
      await save(file, fileName(ext), type);
      if (password) status('암호는 파일과 다른 길(전화·문자)로 알려 주세요.', 'ok');
    } catch (e) {
      status('만들지 못했어요: ' + (e && e.message ? e.message : e), 'warn');
    } finally {
      M.busy = false;
      for (const b of document.querySelectorAll('[data-out]')) b.disabled = false;
    }
  }
  for (const b of document.querySelectorAll('[data-out]')) b.addEventListener('click', () => makeFile(b.dataset.out));

  // ---------------------------------------------------------------- saving
  // The Claude artifact viewer blocks <a download>; its downloads capability
  // saves instead. Elsewhere window.claude does not exist and the link works.
  const downloadsP = window.claude && typeof window.claude.use === 'function'
    ? Promise.resolve(window.claude.use('downloads')).catch(() => null)
    : Promise.resolve(null);

  async function save(bytes, name, type) {
    const blob = new Blob([bytes], { type });
    const dl = await Promise.race([downloadsP, new Promise((res) => setTimeout(() => res(null), 1500))]);
    if (dl && typeof dl.save === 'function') {
      try {
        await dl.save({ filename: name, data: blob });
        status('저장했어요.', 'ok');
      } catch (e) {
        const code = e && e.code;
        status(code === 'declined' ? '저장을 취소했어요.'
          : code === 'rate_limited' ? '저장 창이 이미 열려 있어요. 잠시 뒤 다시 눌러 주세요.'
          : '이 화면에서는 저장하지 못했어요. 단독판(safecopy.html)을 내려받아 열면 바로 저장돼요.', 'warn');
      }
      return;
    }
    const url = URL.createObjectURL(blob);
    const a = document.createElement('a');
    a.href = url;
    a.download = name;
    document.body.append(a);
    a.click();
    a.remove();
    setTimeout(() => URL.revokeObjectURL(url), 10000);
    status('저장했어요.', 'ok');
  }

  // ---------------------------------------------------------------- inspect
  const I = { photo: null };
  const BOX_NAME = { 'semi-transparent': '반투명', mosaic: '모자이크', blurred: '흐림', 'not-masked': '가려지지 않음', opaque: '불투명' };
  const PDF_TEXT = {
    'covered-text': (n) => `이 칸 밑에 글자 ${n}개가 남아 있어요. 끌어서 복사하면 그대로 나와요`,
    'semi-cover': (n) => `반투명 덮개 밑으로 글자 ${n}개가 비쳐 보여요`,
    'image-under-cover': () => '덮개 밑의 그림이 그대로 남아 있어요. 덮개는 그림 위에 따로 얹힌 도형이에요',
    'invisible-text': (n) => `보이지 않는 글자층(OCR)에 글자 ${n}개가 남아 있어요`,
    'unapplied-redact': (n) => `가리기(Redact) 표시만 하고 적용하지 않았어요. 밑에 글자 ${n}개가 그대로예요`,
    'old-revision': (n) => `파일 안의 이전 판에 지금은 없는 글자 ${n}개가 남아 있어요`,
    'thumbnail-leak': () => '미리보기에 가리기 전 모습이 남아 있어요',
  };
  const TIER = { sure: '확실', check: '확인 필요', info: '참고' };

  function iStatus(t) { $('i-status').textContent = t; }
  function finding(list, kind, tier, text, num) {
    const li = el('li', { 'data-kind': kind, 'data-tier': tier });
    li.append(el('span', { class: 'tier ' + tier }, TIER[tier]));
    if (num) li.append(el('b', {}, `${num} `));
    li.append(document.createTextNode(text));
    list.append(li);
    return li;
  }
  function verdict(ok, text) {
    const v = $('i-verdict');
    v.textContent = text;
    v.className = 'verdict ' + (ok ? 'pass' : 'fail');
    v.dataset.ok = String(ok);
  }

  async function inspectFile(file) {
    $('i-result').hidden = true;
    I.photo = null;
    iStatus('검사하고 있어요…');
    try {
      const bytes = await bytesOf(file);
      if (isPdf(bytes)) await inspectPdf(bytes);
      else await inspectPhoto(bytes, file);
      iStatus('');
    } catch (e) {
      iStatus('검사하지 못했어요: ' + (e && e.message ? e.message : e));
    }
  }

  async function inspectPhoto(bytes, file) {
    const r = await engine.call('inspect', bytes, {});
    if (r.meta.error) { iStatus('사진이나 PDF로 읽지 못했어요.'); throw new Error('읽을 수 없는 파일'); }
    const f = r.meta;
    if (f.format === 'heic' || f.format === 'avif') throw new Error('HEIC·AVIF 사진은 이 브라우저가 열지 못해요. JPEG로 바꿔 넣어 주세요');
    const bm = await bitmap(new Blob([bytes]), true);
    const s = Math.min(1, SRC_MAX / Math.max(bm.width, bm.height));
    const c = canvas(bm.width * s, bm.height * s);
    c.getContext('2d').drawImage(bm, 0, 0, c.width, c.height);
    if (bm.close) bm.close();
    let thumb = null;
    if (r.data.length) {
      try {
        const tb = await bitmap(new Blob([r.data], { type: 'image/jpeg' }), false);
        const tc = canvas(tb.width, tb.height);
        tc.getContext('2d').drawImage(tb, 0, 0);
        if (tb.close) tb.close();
        thumb = grayOfCanvas(oriented(tc, f.orientation || 1)); // grey values only, never shown
      } catch (e) { thumb = null; }
    }
    I.photo = { name: file.name || '사진', bytes, file, facts: f, canvas: c, gray: grayOfCanvas(c), thumb, marked: [], judged: [], leaks: [] };
    $('i-photo').hidden = false;
    $('i-pdf').hidden = true;
    const v = $('i-canvas');
    v.width = c.width;
    v.height = c.height;
    v.getContext('2d').drawImage(c, 0, 0);
    $('i-stage').style.aspectRatio = `${c.width} / ${c.height}`;
    $('i-stage').style.maxWidth = `${Math.round(Math.min(860, 520 * c.width / c.height))}px`;
    await judgePhoto();
  }

  async function judgePhoto() {
    const P = I.photo;
    const g = P.gray;
    const found = (await engine.call('judge', g.px, { w: g.w, h: g.h })).meta;
    if (found.error) throw new Error(found.message);
    let judged = found.boxes;
    if (P.marked.length) {
      const m = (await engine.call('judge', g.px, { w: g.w, h: g.h, boxes: P.marked, lossless: P.facts.format === 'png' })).meta;
      if (m.error) throw new Error(m.message);
      judged = judged.concat(m.boxes);
    }
    P.judged = judged;
    P.leaks = [];
    if (P.thumb && judged.length) {
      const t = (await engine.call('thumbleak', concat([g.px, P.thumb.px]), { w: g.w, h: g.h, tw: P.thumb.w, th: P.thumb.h, boxes: judged.map((b) => b.rect) })).meta;
      if (!t.error) P.leaks = t.leaks;
    }
    renderPhoto();
  }

  function renderPhoto() {
    const P = I.photo, f = P.facts;
    const list = $('i-list');
    list.textContent = '';
    let bad = 0;
    const leakKey = new Set(P.leaks.map((r) => r.join(',')));
    P.judged.forEach((b, i) => {
      const n = `칸 ${i + 1}:`;
      if (!b.safe) {
        bad++;
        const how = BOX_NAME[b.kind] + (b.kind === 'mosaic' && b.block ? `(${b.block}px)` : '');
        finding(list, b.kind, 'sure', b.kind === 'not-masked' ? '표시한 곳이 가려져 있지 않아요' : `${how}으로 가렸어요. 숫자를 되살릴 수 있어요. 불투명하게 다시 가리세요`, n);
      }
      if (leakKey.has(b.rect.join(','))) {
        bad++;
        finding(list, 'thumbnail-leak', 'sure', '파일 안의 미리보기(썸네일)에 가리기 전 모습이 그대로 남아 있어요', n);
      }
    });
    if (f.has_thumbnail && !P.leaks.length) {
      bad++;
      finding(list, 'thumbnail', 'check', '파일 안에 미리보기(썸네일)가 들어 있어요. 가리기 전 모습일 수 있어요');
    }
    if (f.trailer > 0) {
      bad++;
      finding(list, 'trailer', 'sure', `그림 끝 뒤에 ${fmtInt(f.trailer)}바이트가 더 붙어 있어요. 덮어쓰기 전 그림 조각일 수 있어요(aCropalypse)`);
    }
    if (f.has_gps) {
      bad++;
      finding(list, 'gps', 'sure', '찍은 곳의 위치정보(GPS)가 들어 있어요');
    }
    const meta = f.metadata.filter((m) => m !== 'icc' && m !== 'trailer');
    if (meta.length) finding(list, 'metadata', 'info', `촬영 정보(${meta.join(', ')}${f.camera ? ' · ' + f.camera : ''})가 들어 있어요`);
    const safe = P.judged.filter((b) => b.safe).length;
    if (bad) verdict(false, `안전하지 않아요: 되살리거나 알아낼 수 있는 곳이 ${bad}군데 있어요`);
    else if (!P.judged.length) verdict(true, '가린 칸을 찾지 못했어요. 가린 곳이 있으면 그림 위를 끌어서 표시하세요');
    else verdict(true, `검사 통과: 가린 칸 ${safe}개가 모두 불투명하고, 숨은 데이터가 없어요`);
    $('i-fix').hidden = !P.judged.some((b) => !b.safe) && !P.leaks.length && !f.has_thumbnail && !f.trailer && !f.has_gps;
    $('i-result').hidden = false;
    drawInspectOverlay();
  }

  function drawInspectOverlay(marking) {
    const P = I.photo, c = P.canvas, s = $('i-svg');
    s.setAttribute('viewBox', `0 0 ${c.width} ${c.height}`);
    s.setAttribute('preserveAspectRatio', 'none');
    s.textContent = '';
    const k = c.width / Math.max(1, s.getBoundingClientRect().width || c.width);
    const leakKey = new Set(P.leaks.map((r) => r.join(',')));
    P.judged.forEach((b, i) => {
      const [x, y, w, h] = b.rect;
      const ok = b.safe && !leakKey.has(b.rect.join(','));
      svg('rect', { class: ok ? 'ok' : 'bad', x, y, width: w, height: h, 'data-kind': b.kind }, s);
      const t = svg('text', { x, y: Math.max(14 * k, y - 4 * k), fill: ok ? 'var(--good)' : 'var(--bad)', 'font-size': 14 * k }, s);
      t.textContent = `${i + 1} ${ok ? '불투명(안전)' : b.safe ? '썸네일에 보임' : BOX_NAME[b.kind] || ''}`;
    });
    if (marking) svg('rect', { class: 'marking', x: marking[0], y: marking[1], width: marking[2], height: marking[3] }, s);
  }

  let mark = null;
  $('i-svg').addEventListener('pointerdown', (e) => {
    if (!I.photo) return;
    const [x, y] = svgPoint($('i-svg'), e);
    mark = { x, y };
    $('i-svg').setPointerCapture(e.pointerId);
    e.preventDefault();
  });
  $('i-svg').addEventListener('pointermove', (e) => {
    if (!mark) return;
    const [x, y] = svgPoint($('i-svg'), e);
    mark.r = [Math.min(mark.x, x), Math.min(mark.y, y), Math.abs(x - mark.x), Math.abs(y - mark.y)];
    drawInspectOverlay(mark.r);
  });
  $('i-svg').addEventListener('pointerup', async () => {
    const m = mark;
    mark = null;
    if (!m || !m.r || m.r[2] < 6 || m.r[3] < 6) { if (I.photo) drawInspectOverlay(); return; }
    const c = I.photo.canvas;
    const r = m.r.map(Math.round);
    r[2] = Math.min(r[2], c.width - r[0]);
    r[3] = Math.min(r[3], c.height - r[1]);
    I.photo.marked.push(r);
    iStatus('표시한 칸을 판정하고 있어요…');
    await judgePhoto();
    iStatus('');
  });

  // the inspected photo into the making flow, covers where it was not safe
  $('i-fix').addEventListener('click', async () => {
    const P = I.photo;
    if (!P) return;
    const c = P.canvas;
    const bad = P.judged.filter((b) => !b.safe || P.leaks.some((l) => l.join(',') === b.rect.join(',')));
    switchTab('make');
    M.keepBoxes = true;
    M.boxes = bad.map((b, i) => ({ label: `칸 ${i + 1}`, r: [b.rect[0] / c.width, b.rect[1] / c.height, b.rect[2] / c.width, b.rect[3] / c.height] }));
    await loadPhoto(P.file instanceof Blob ? P.file : new File([P.bytes], P.name));
  });

  async function inspectPdf(bytes) {
    const n = await engine.call('pdfneeds', bytes, {});
    if (n.meta.error) {
      const msg = /encrypted/.test(n.meta.message) ? '암호가 걸린 PDF예요. 암호를 푼 파일을 넣어 주세요.' : 'PDF로 읽지 못했어요.';
      iStatus(msg);
      throw new Error(msg);
    }
    const tiles = [], parts = [bytes];
    let off = 0;
    for (const need of n.meta.needs) {
      const jpeg = n.data.subarray(off, off + need.len);
      off += need.len;
      try {
        const g = await grayOf(jpeg, 'image/jpeg');
        tiles.push({ id: need.id, w: g.w, h: g.h });
        parts.push(g.px);
      } catch (e) { /* undecodable: the finding stays "check" */ }
    }
    const r = await engine.call('pdfcheck', concat(parts), { pdf_len: bytes.length, tiles });
    if (r.meta.error) throw new Error(r.meta.message);
    renderPdf(r.meta);
  }

  function renderPdf(rep) {
    $('i-photo').hidden = true;
    $('i-pdf').hidden = false;
    const list = $('i-list');
    list.textContent = '';
    const box = $('i-pages');
    box.textContent = '';
    let k = 0, sure = 0, check = 0;
    const line = (f, page) => {
      k++;
      f.tier === 'sure' ? sure++ : check++;
      const what = f.what ? ` (${f.what} 모양)` : '';
      finding(list, f.kind, f.tier, (PDF_TEXT[f.kind] || (() => f.kind))(f.glyphs) + what, page ? `${page}쪽:` : '이전 판:');
      return k;
    };
    rep.pages.forEach((p, i) => {
      const [x0, y0, x1, y1] = p.media;
      const w = x1 - x0, h = y1 - y0;
      const fig = el('figure', { class: 'pagebox' });
      const W = 300, H = Math.round(W * h / w);
      const s = svg('svg', { viewBox: `${x0} ${-y1} ${w} ${h}`, width: W, height: H, role: 'img', 'aria-label': `${i + 1}쪽 배치` });
      const r = (b, cls) => svg('rect', { class: cls, x: b[0], y: -b[3], width: Math.max(0.5, b[2] - b[0]), height: Math.max(0.5, b[3] - b[1]) }, s);
      for (const b of p.images) r(b, 'im');
      for (const b of p.glyphs) r(b, 'g');
      for (const b of p.covers) r(b, 'cv');
      for (const f of p.left) {
        const num = line(f, i + 1);
        r(f.at, 'f');
        const t = svg('text', { class: 'fn', x: f.at[0], y: -f.at[3] - 3, 'font-size': Math.max(10, w / 30) }, s);
        t.textContent = String(num);
      }
      fig.append(s, el('figcaption', { class: 'pn' }, `${i + 1}쪽`));
      box.append(fig);
    });
    for (const f of rep.old) line(f, 0);
    if (rep.undecoded) finding(list, 'undecoded', 'info', `그림 ${rep.undecoded}장은 이 브라우저가 풀지 못해서 덮개 밑 판정을 '확인 필요'로 했어요`);
    if (rep.pages.some((p) => p.truncated)) finding(list, 'truncated', 'info', '그리기 명령이 아주 많은 쪽이 있어서 앞부분만 검사했어요');
    if (k) verdict(false, `가린 곳 밑에 남은 것이 있어요: 확실 ${sure}건, 확인 필요 ${check}건`);
    else verdict(true, `검사 통과: ${rep.pages.length}쪽, 덮개 밑·숨은 글자층·이전 판에 남은 글자가 없어요`);
    $('i-advice').hidden = !k;
    $('i-result').hidden = false;
  }

  // ---------------------------------------------------------------- tabs, files
  function switchTab(which) {
    for (const t of ['make', 'inspect']) {
      $(t).hidden = t !== which;
      $('tab-' + t).setAttribute('aria-selected', String(t === which));
    }
  }
  $('tab-make').addEventListener('click', () => switchTab('make'));
  $('tab-inspect').addEventListener('click', () => switchTab('inspect'));

  function wireDrop(zone, input, pick, take) {
    $(pick).addEventListener('click', (e) => { e.stopPropagation(); $(input).click(); });
    $(zone).addEventListener('click', () => $(input).click());
    $(zone).addEventListener('keydown', (e) => { if (e.key === 'Enter' || e.key === ' ') { e.preventDefault(); $(input).click(); } });
    $(input).addEventListener('change', () => { const f = $(input).files[0]; $(input).value = ''; if (f) take(f); });
    $(zone).addEventListener('dragover', (e) => { e.preventDefault(); $(zone).classList.add('over'); });
    $(zone).addEventListener('dragleave', () => $(zone).classList.remove('over'));
    $(zone).addEventListener('drop', (e) => {
      e.preventDefault();
      $(zone).classList.remove('over');
      const f = e.dataTransfer.files[0];
      if (f) take(f);
    });
  }
  const takePhoto = (f) => loadPhoto(f).catch((e) => note('열지 못했어요: ' + (e && e.message ? e.message : e)));
  wireDrop('drop', 'file', 'pick', takePhoto);
  wireDrop('idrop', 'ifile', 'ipick', inspectFile);
  window.addEventListener('paste', (e) => {
    const f = [...(e.clipboardData ? e.clipboardData.files : [])][0];
    if (!f) return;
    e.preventDefault();
    if (!$('make').hidden) takePhoto(f);
    else inspectFile(f);
  });
  window.addEventListener('resize', () => {
    if (M.view) { drawQuadOverlay(); drawBoxOverlay(); }
    if (I.photo) drawInspectOverlay();
  });
  engine.ready.then(() => { document.body.dataset.engine = engine.mode; }, (e) => { document.body.dataset.engine = 'failed'; iStatus('엔진을 시작하지 못했어요: ' + e); });
})();
