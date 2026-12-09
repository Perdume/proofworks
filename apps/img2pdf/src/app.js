// 사진을 PDF로 (img2pdf) web app. The engine is the img2pdf WebAssembly module
// (Rust crates img2pdf + jpegmeta, with a stand-in for pdfpages), run in a Web
// Worker. Pictures the engine takes as they are (JPEG, opaque PNG) go into the
// PDF byte for byte; the rest is drawn on a canvas here first. Nothing leaves
// the browser: no network code exists in this file.
'use strict';
(function () {
  const $ = (id) => document.getElementById(id);
  const MB = 1000000;          // 1 MB = 1,000,000 bytes: also under the 1,048,576 reading
  const CONVERT_MAX = 6000;    // long edge of pictures the browser re-saves (memory bound)
  const JPEG_Q = 0.92;         // quality of those re-saves when no size limit asks for less
  const THUMB = 360;

  // ---------------------------------------------------------------- engine
  function wasmBytes() {
    const s = atob(IMG2PDF_WASM_B64);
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
          '\nlet call;self.onmessage=async(e)=>{const m=e.data;if(m.wasm){try{const r=await WebAssembly.instantiate(m.wasm,{});call=img2pdfGlue(r.instance);self.postMessage({ready:true});}catch(err){self.postMessage({ready:false,error:String(err)});}return;}' +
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
        direct = img2pdfGlue(r.instance);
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

  // ---------------------------------------------------------------- state
  const S = {
    items: [],   // {id, name, bytes, blob, info, natW, natH, turns, quad, thumb}
    seq: 0,
    busy: false,
    result: null, // {pdf, meta, notes, name}
    heic: [],
    broken: [],
  };
  const FORMAT_NAME = { jpeg: 'JPEG', png: 'PNG', webp: 'WebP', gif: 'GIF', bmp: 'BMP', heic: 'HEIC', avif: 'AVIF', tiff: 'TIFF' };
  const MIME = { jpeg: 'image/jpeg', png: 'image/png', webp: 'image/webp', gif: 'image/gif', bmp: 'image/bmp', heic: 'image/heic', avif: 'image/avif', tiff: 'image/tiff' };

  function opts() {
    const v = (n) => document.querySelector(`input[name=${n}]:checked`).value;
    const capSel = $('cap').value;
    let cap = 0;
    if (capSel === 'custom') cap = Math.round(parseFloat($('cap-custom').value) * MB) || 0;
    else cap = Number(capSel) * MB;
    return { paper: v('paper'), margin: Number(v('margin')), gray: v('color') === 'gray', cap };
  }

  function fmtMB(n) {
    if (n < 1000) return n + ' B';
    if (n < MB) return (n / 1000).toFixed(n < 10000 ? 1 : 0) + ' KB';
    return (n / MB).toFixed(n < 10 * MB ? 2 : 1) + ' MB';
  }

  // ---------------------------------------------------------------- pictures
  // Decode with the EXIF orientation applied, as an <img> shows it.
  async function bitmap(blob) {
    try {
      return await createImageBitmap(blob, { imageOrientation: 'from-image' });
    } catch (e) {
      if (e && e.name === 'TypeError') return createImageBitmap(blob);
      throw e;
    }
  }

  function canvas(w, h) {
    const c = document.createElement('canvas');
    c.width = Math.max(1, Math.round(w));
    c.height = Math.max(1, Math.round(h));
    return c;
  }

  // the view: the decoded picture turned by `turns`, at scale s
  function rotated(bm, turns, s) {
    const t = ((turns % 4) + 4) % 4;
    const w = bm.width * s, h = bm.height * s;
    const c = t % 2 ? canvas(h, w) : canvas(w, h);
    const x = c.getContext('2d');
    x.imageSmoothingQuality = 'high';
    x.fillStyle = '#fff';
    x.fillRect(0, 0, c.width, c.height);
    x.translate(c.width / 2, c.height / 2);
    x.rotate(t * Math.PI / 2);
    x.drawImage(bm, -w / 2, -h / 2, w, h);
    return c;
  }

  const dist = (a, b) => Math.hypot(a[0] - b[0], a[1] - b[1]);
  function quadSize(q) {
    return [(dist(q[0], q[1]) + dist(q[3], q[2])) / 2, (dist(q[0], q[3]) + dist(q[1], q[2])) / 2];
  }
  function isRect(q) {
    const e = 0.5;
    return Math.abs(q[0][1] - q[1][1]) < e && Math.abs(q[3][1] - q[2][1]) < e &&
      Math.abs(q[0][0] - q[3][0]) < e && Math.abs(q[1][0] - q[2][0]) < e;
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

  // the quad of `src` (pixels) straightened into a w x h canvas
  function warp(src, q, w, h) {
    const out = canvas(w, h);
    const ox = out.getContext('2d');
    if (isRect(q)) {
      ox.imageSmoothingQuality = 'high';
      ox.drawImage(src, q[0][0], q[0][1], q[1][0] - q[0][0], q[3][1] - q[0][1], 0, 0, out.width, out.height);
      return out;
    }
    const sw = src.width, sh = src.height;
    const sd = src.getContext('2d').getImageData(0, 0, sw, sh).data;
    const img = ox.createImageData(out.width, out.height);
    const od = img.data;
    const map = squareToQuad(q);
    const W = out.width, H = out.height;
    let o = 0;
    for (let j = 0; j < H; j++) {
      const v = (j + 0.5) / H;
      for (let i = 0; i < W; i++) {
        let [x, y] = map((i + 0.5) / W, v);
        x -= 0.5; y -= 0.5;
        const x0 = Math.max(0, Math.min(sw - 1, Math.floor(x))), y0 = Math.max(0, Math.min(sh - 1, Math.floor(y)));
        const x1 = Math.min(sw - 1, x0 + 1), y1 = Math.min(sh - 1, y0 + 1);
        const fx = Math.max(0, Math.min(1, x - x0)), fy = Math.max(0, Math.min(1, y - y0));
        const a = (y0 * sw + x0) * 4, b = (y0 * sw + x1) * 4, c = (y1 * sw + x0) * 4, d = (y1 * sw + x1) * 4;
        for (let k = 0; k < 3; k++) {
          const top = sd[a + k] + (sd[b + k] - sd[a + k]) * fx;
          const bot = sd[c + k] + (sd[d + k] - sd[c + k]) * fx;
          od[o + k] = top + (bot - top) * fy;
        }
        od[o + 3] = 255;
        o += 4;
      }
    }
    ox.putImageData(img, 0, 0);
    return out;
  }

  function grayscale(c) {
    const x = c.getContext('2d');
    const img = x.getImageData(0, 0, c.width, c.height);
    const d = img.data;
    for (let i = 0; i < d.length; i += 4) {
      const y = Math.round(0.299 * d[i] + 0.587 * d[i + 1] + 0.114 * d[i + 2]);
      d[i] = d[i + 1] = d[i + 2] = y;
    }
    x.putImageData(img, 0, 0);
  }

  // Size of the picture as the page will show it, at full resolution.
  function outSize(item) {
    let vw = item.natW, vh = item.natH;
    if (item.turns % 2) [vw, vh] = [vh, vw];
    if (!item.quad) return [vw, vh];
    return quadSize(item.quad.map(([x, y]) => [x * vw, y * vh]));
  }

  // The picture as shown (EXIF, turns, crop), long edge at most maxLong.
  function drawFrom(bm, item, maxLong, gray) {
    let vw = bm.width, vh = bm.height;
    if (item.turns % 2) [vw, vh] = [vh, vw];
    const [ow, oh] = item.quad ? quadSize(item.quad.map(([x, y]) => [x * vw, y * vh])) : [vw, vh];
    const s = maxLong ? Math.min(1, maxLong / Math.max(ow, oh)) : 1;
    const view = rotated(bm, item.turns, s);
    let out = view;
    if (item.quad) {
      const q = item.quad.map(([x, y]) => [x * view.width, y * view.height]);
      out = warp(view, q, Math.max(1, Math.round(ow * s)), Math.max(1, Math.round(oh * s)));
    }
    if (gray) grayscale(out);
    return out;
  }

  async function draw(item, maxLong, gray) {
    const bm = await bitmap(item.blob);
    try {
      return drawFrom(bm, item, maxLong, gray);
    } finally {
      if (bm.close) bm.close();
    }
  }

  function toBlob(c, type, q) {
    return new Promise((resolve, reject) => c.toBlob((b) => (b ? resolve(b) : reject(new Error('encode'))), type, q));
  }
  async function jpeg(c, q) {
    return new Uint8Array(await (await toBlob(c, 'image/jpeg', q)).arrayBuffer());
  }
  async function pngOf(c) {
    const d = c.getContext('2d').getImageData(0, 0, c.width, c.height).data;
    const r = await engine.call('png', new Uint8Array(d.buffer, d.byteOffset, d.byteLength), { width: c.width, height: c.height });
    if (r.meta.error) throw new Error(r.meta.message);
    return r.data;
  }

  async function makeThumb(item) {
    const c = await draw(item, THUMB, false);
    if (item.thumb) URL.revokeObjectURL(item.thumb);
    item.thumb = URL.createObjectURL(await toBlob(c, 'image/jpeg', 0.85));
  }

  // ---------------------------------------------------------------- adding files
  async function addFiles(list) {
    const files = Array.from(list || []).filter((f) => f && f.size > 0);
    if (!files.length) return;
    S.result = null;
    setProgress(files.length > 1 ? `사진 ${files.length}장을 읽는 중…` : '사진을 읽는 중…');
    for (const f of files) {
      const bytes = new Uint8Array(await f.arrayBuffer());
      const { meta: info } = await engine.call('inspect', bytes, {});
      const item = { id: ++S.seq, name: f.name || '붙여넣은 사진', bytes, info, turns: 0, quad: null };
      item.blob = new Blob([bytes], { type: MIME[info.format] || f.type || 'application/octet-stream' });
      try {
        const bm = await bitmap(item.blob);
        item.natW = bm.width;
        item.natH = bm.height;
        if (bm.close) bm.close();
      } catch (e) {
        if (info.format === 'heic' || info.format === 'avif' || /\.hei[cf]$/i.test(item.name)) S.heic.push(item.name);
        else S.broken.push(item.name);
        continue;
      }
      await makeThumb(item);
      S.items.push(item);
    }
    setProgress('');
    renderAll();
  }

  // ---------------------------------------------------------------- what each picture needs
  function reasonOf(item, gray) {
    if (!item.info.direct) {
      const r = item.info.reason;
      if (r === 'format') return (FORMAT_NAME[item.info.format] || '이 형식') + '은 PDF에 바로 못 넣어요';
      if (r === 'alpha') return '투명 부분을 흰 바탕에 얹어요';
      if (r === 'interlaced') return '인터레이스 PNG라서';
      if (r === 'gps') return '위치정보를 빼려고';
      return '이 파일 그대로는 못 넣어요';
    }
    if (item.quad) return '자른 부분만 남기려고';
    if (gray) return '흑백으로 바꾸려고';
    return null;
  }
  const keepsBytes = (item, gray) => reasonOf(item, gray) === null;
  const lossless = (item) => ['png', 'gif', 'bmp'].includes(item.info.format);

  // ---------------------------------------------------------------- rendering the page
  function setProgress(t) { $('progress').textContent = t; }

  function renderAll() {
    const has = S.items.length > 0;
    $('step-arrange').hidden = !has;
    $('step-options').hidden = !has;
    $('step-result').hidden = !has;
    const hn = $('heic-note');
    hn.hidden = S.heic.length === 0;
    $('heic-names').textContent = S.heic.length ? '(' + S.heic.join(', ') + ')' : '';
    renderGrid();
    renderEstimate();
    renderPages();
    renderResult();
  }

  function renderGrid() {
    const o = opts();
    const grid = $('grid');
    grid.textContent = '';
    S.items.forEach((item, i) => {
      const li = document.createElement('li');
      li.className = 'tile';
      li.draggable = true;
      li.dataset.id = item.id;
      const pic = document.createElement('div');
      pic.className = 'pic';
      const img = document.createElement('img');
      img.src = item.thumb;
      img.alt = item.name;
      pic.append(img);
      const no = document.createElement('span');
      no.className = 'no';
      no.textContent = i + 1;
      const name = document.createElement('div');
      name.className = 'name';
      name.title = item.name;
      name.textContent = item.name;
      const badges = document.createElement('div');
      badges.className = 'badges';
      const badge = (cls, text, title) => {
        const b = document.createElement('span');
        b.className = 'badge ' + cls;
        b.textContent = text;
        if (title) b.title = title;
        badges.append(b);
      };
      const why = reasonOf(item, o.gray);
      if (why === null) badge('keep', '원본 그대로', '사진을 다시 저장하지 않고 넣어요');
      else badge('re', '다시 저장', why);
      if (item.info.has_gps) badge('gps', '위치정보 뺌', '찍은 곳 정보가 있었지만 PDF에는 넣지 않아요');
      if (item.quad) badge('', '잘림');
      const tools = document.createElement('div');
      tools.className = 'tools';
      const tool = (label, title, f, dis) => {
        const b = document.createElement('button');
        b.type = 'button';
        b.textContent = label;
        b.title = title;
        b.setAttribute('aria-label', `${i + 1}번 ${title}`);
        b.disabled = !!dis;
        b.onclick = f;
        tools.append(b);
      };
      tool('◀', '앞으로', () => move(item, -1), i === 0);
      tool('⟲', '왼쪽으로 돌리기', () => turn(item, -1));
      tool('⟳', '오른쪽으로 돌리기', () => turn(item, 1));
      tool('✂', '자르기', () => openEditor(item));
      tool('✕', '빼기', () => remove(item));
      tool('▶', '뒤로', () => move(item, 1), i === S.items.length - 1);
      li.append(pic, no, name, badges, tools);
      grid.append(li);
    });
  }

  function summaryText() {
    const n = S.items.length;
    const gps = S.items.filter((x) => x.info.has_gps).length;
    let t = `사진 ${n}장 → PDF ${n}쪽.`;
    if (gps) t += ` 위치정보가 든 사진 ${gps}장: PDF에는 위치정보를 넣지 않아요.`;
    if (S.broken.length) t += ` 열 수 없는 파일 ${S.broken.length}개는 뺐어요(${S.broken.join(', ')}).`;
    return t;
  }

  function estimate(o) {
    let n = 600;
    for (const it of S.items) {
      if (keepsBytes(it, o.gray)) n += it.bytes.length - (it.info.metadata_bytes || 0) + 600;
      else {
        const [w, h] = outSize(it);
        const px = Math.min(1, CONVERT_MAX / Math.max(w, h)) ** 2 * w * h;
        n += (lossless(it) && !o.gray ? px * 1.2 : px * (o.gray ? 0.18 : 0.3)) + 600;
      }
    }
    return Math.round(n);
  }

  function renderEstimate() {
    if (!S.items.length) return;
    $('summary').textContent = summaryText();
    const o = opts();
    const est = estimate(o);
    const kept = S.items.filter((x) => keepsBytes(x, o.gray)).length;
    let t = `예상 크기 약 <b>${fmtMB(est)}</b>. `;
    if (kept === S.items.length) t += '모든 사진을 원본 화질 그대로 넣어요.';
    else t += `${S.items.length - kept}장은 브라우저에서 다시 저장해요(카드의 '다시 저장'에 이유가 있어요).`;
    if (o.cap && est > o.cap) t += ` 상한 ${fmtMB(o.cap)}보다 커서, 만들 때 사진을 줄여 다시 저장해요.`;
    else if (o.cap) t += ` 상한 ${fmtMB(o.cap)} 안이면 줄이지 않아요.`;
    $('estimate').innerHTML = t;
  }

  const PAPER = { a4: [210, 297], letter: [215.9, 279.4] };
  function renderPages() {
    const box = $('pages');
    box.textContent = '';
    const o = opts();
    S.items.forEach((item, i) => {
      const [w, h] = outSize(item);
      let pw, ph;
      if (o.paper === 'original') {
        const dpi = item.info.dpi && item.info.dpi[0] >= 1 ? item.info.dpi[0] : 96;
        pw = w / dpi * 25.4 + 2 * o.margin;
        ph = h / dpi * 25.4 + 2 * o.margin;
      } else {
        [pw, ph] = PAPER[o.paper];
        if (w > h) [pw, ph] = [ph, pw];
      }
      const H = 150;
      const k = H / Math.max(ph, pw * 0.75);
      const paper = document.createElement('div');
      paper.className = 'paper';
      paper.style.width = Math.round(pw * k) + 'px';
      paper.style.height = Math.round(ph * k) + 'px';
      const m = o.margin * k;
      const bw = pw * k - 2 * m, bh = ph * k - 2 * m;
      const s = Math.min(bw / w, bh / h);
      const img = document.createElement('img');
      img.src = item.thumb;
      img.alt = '';
      img.style.width = (w * s) + 'px';
      img.style.height = (h * s) + 'px';
      img.style.left = (m + (bw - w * s) / 2) + 'px';
      img.style.top = (m + (bh - h * s) / 2) + 'px';
      if (o.gray) img.style.filter = 'grayscale(1)';
      const pn = document.createElement('span');
      pn.className = 'pn';
      pn.textContent = i + 1;
      paper.append(img, pn);
      box.append(paper);
    });
  }

  function renderResult() {
    const r = S.result;
    $('result').hidden = !r;
    if (!r) return;
    $('result-summary').innerHTML = r.summary;
    const ul = $('result-notes');
    ul.textContent = '';
    for (const n of r.notes) {
      const li = document.createElement('li');
      li.textContent = n;
      ul.append(li);
    }
    if (!$('fname').value) $('fname').value = r.name;
  }

  // ---------------------------------------------------------------- arranging
  function changed() {
    S.result = null;
    $('fname').value = '';
    renderAll();
  }
  function move(item, d) {
    const i = S.items.indexOf(item);
    const j = i + d;
    if (j < 0 || j >= S.items.length) return;
    S.items.splice(i, 1);
    S.items.splice(j, 0, item);
    changed();
  }
  function remove(item) {
    S.items.splice(S.items.indexOf(item), 1);
    if (item.thumb) URL.revokeObjectURL(item.thumb);
    changed();
  }
  async function turn(item, d) {
    item.turns = (((item.turns + d) % 4) + 4) % 4;
    if (item.quad) {
      const q = item.quad;
      if (d > 0) item.quad = [q[3], q[0], q[1], q[2]].map(([x, y]) => [1 - y, x]);
      else item.quad = [q[1], q[2], q[3], q[0]].map(([x, y]) => [y, 1 - x]);
    }
    await makeThumb(item);
    changed();
  }

  // drag to reorder
  let dragId = null;
  function tileOf(e) { return e.target.closest && e.target.closest('.tile'); }
  function clearMarks() { document.querySelectorAll('.drop-before,.drop-after').forEach((t) => t.classList.remove('drop-before', 'drop-after')); }
  $('grid').addEventListener('dragstart', (e) => {
    const t = tileOf(e);
    if (!t) return;
    dragId = Number(t.dataset.id);
    t.classList.add('dragging');
    e.dataTransfer.effectAllowed = 'move';
    e.dataTransfer.setData('text/plain', String(dragId));
  });
  $('grid').addEventListener('dragend', () => { dragId = null; clearMarks(); document.querySelectorAll('.dragging').forEach((t) => t.classList.remove('dragging')); });
  $('grid').addEventListener('dragover', (e) => {
    const t = tileOf(e);
    if (dragId === null || !t) return;
    e.preventDefault();
    clearMarks();
    const r = t.getBoundingClientRect();
    t.classList.add(e.clientX < r.left + r.width / 2 ? 'drop-before' : 'drop-after');
  });
  $('grid').addEventListener('drop', (e) => {
    const t = tileOf(e);
    if (dragId === null || !t) return;
    e.preventDefault();
    e.stopPropagation();
    const r = t.getBoundingClientRect();
    const after = e.clientX >= r.left + r.width / 2;
    const from = S.items.findIndex((x) => x.id === dragId);
    const item = S.items[from];
    S.items.splice(from, 1);
    let to = S.items.findIndex((x) => x.id === Number(t.dataset.id));
    if (to < 0) to = S.items.length;
    S.items.splice(after ? to + 1 : to, 0, item);
    dragId = null;
    changed();
  });

  // ---------------------------------------------------------------- crop editor
  const E = { item: null, pts: null, w: 0, h: 0, drag: -1 };
  const FULL = () => [[0, 0], [1, 0], [1, 1], [0, 1]];
  async function openEditor(item) {
    E.item = item;
    E.pts = (item.quad || FULL()).map((p) => p.slice());
    $('ed-free').checked = !!item.quad && !isRect(item.quad.map(([x, y]) => [x * 1000, y * 1000]));
    const bm = await bitmap(item.blob);
    let vw = bm.width, vh = bm.height;
    if (item.turns % 2) [vw, vh] = [vh, vw];
    const maxW = Math.min(940, window.innerWidth - 60), maxH = Math.max(240, window.innerHeight * 0.6);
    const k = Math.min(maxW / vw, maxH / vh);
    E.w = Math.max(40, Math.round(vw * k));
    E.h = Math.max(40, Math.round(vh * k));
    const dpr = Math.min(2, window.devicePixelRatio || 1);
    const view = rotated(bm, item.turns, (E.w * dpr) / vw);
    if (bm.close) bm.close();
    const c = $('ed-canvas');
    c.width = view.width;
    c.height = view.height;
    c.getContext('2d').drawImage(view, 0, 0);
    const stage = $('ed-stage');
    stage.style.width = E.w + 'px';
    stage.style.height = E.h + 'px';
    drawHandles();
    const dlg = $('editor');
    if (typeof dlg.showModal === 'function') dlg.showModal();
    else dlg.setAttribute('open', '');
  }
  function drawHandles() {
    const svg = $('ed-svg');
    const P = E.pts.map(([x, y]) => [x * E.w, y * E.h]);
    const poly = P.map((p) => p.join(',')).join(' ');
    svg.setAttribute('viewBox', `0 0 ${E.w} ${E.h}`);
    svg.innerHTML =
      `<path class="shade" d="M0 0H${E.w}V${E.h}H0Z M${P.map((p) => p.join(' ')).join(' L')} Z"/>` +
      `<polygon class="edge" points="${poly}"/>` +
      P.map((p, i) => `<circle class="h" data-i="${i}" cx="${p[0]}" cy="${p[1]}" r="11" tabindex="0" role="slider" aria-label="모서리 ${i + 1}"/>`).join('');
  }
  function setPoint(i, x, y) {
    x = Math.max(0, Math.min(1, x));
    y = Math.max(0, Math.min(1, y));
    if ($('ed-free').checked) {
      E.pts[i] = [x, y];
    } else {
      // rectangle: the corner and its two neighbours move together
      const sameX = [3, 2, 1, 0][i], sameY = [1, 0, 3, 2][i];
      E.pts[i] = [x, y];
      E.pts[sameX] = [x, E.pts[sameX][1]];
      E.pts[sameY] = [E.pts[sameY][0], y];
    }
    drawHandles();
  }
  $('ed-svg').addEventListener('pointerdown', (e) => {
    const h = e.target.closest('.h');
    if (!h) return;
    E.drag = Number(h.dataset.i);
    $('ed-svg').setPointerCapture(e.pointerId);
    e.preventDefault();
  });
  $('ed-svg').addEventListener('pointermove', (e) => {
    if (E.drag < 0) return;
    const r = $('ed-svg').getBoundingClientRect();
    setPoint(E.drag, (e.clientX - r.left) / r.width, (e.clientY - r.top) / r.height);
  });
  const endDrag = () => { E.drag = -1; };
  $('ed-svg').addEventListener('pointerup', endDrag);
  $('ed-svg').addEventListener('pointercancel', endDrag);
  $('ed-svg').addEventListener('keydown', (e) => {
    const h = e.target.closest('.h');
    if (!h) return;
    const i = Number(h.dataset.i);
    const step = e.shiftKey ? 0.05 : 0.01;
    const d = { ArrowLeft: [-step, 0], ArrowRight: [step, 0], ArrowUp: [0, -step], ArrowDown: [0, step] }[e.key];
    if (!d) return;
    e.preventDefault();
    setPoint(i, E.pts[i][0] + d[0], E.pts[i][1] + d[1]);
    const again = $('ed-svg').querySelector(`.h[data-i="${i}"]`);
    if (again) again.focus();
  });
  $('ed-free').addEventListener('change', () => {
    if (!$('ed-free').checked) {
      const xs = E.pts.map((p) => p[0]), ys = E.pts.map((p) => p[1]);
      const [l, r, t, b] = [Math.min(...xs), Math.max(...xs), Math.min(...ys), Math.max(...ys)];
      E.pts = [[l, t], [r, t], [r, b], [l, b]];
      drawHandles();
    }
  });
  $('ed-reset').onclick = () => { E.pts = FULL(); drawHandles(); };
  function closeEditor() {
    const dlg = $('editor');
    if (typeof dlg.close === 'function') dlg.close();
    else dlg.removeAttribute('open');
    E.item = null;
  }
  $('ed-cancel').onclick = closeEditor;
  $('ed-apply').onclick = async () => {
    const item = E.item;
    const P = E.pts.map(([x, y]) => [x * 1000, y * 1000]);
    // a quad turned inside out or folded over would mirror the page
    const cross = (a, b, c) => (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
    const signs = [0, 1, 2, 3].map((i) => Math.sign(cross(P[i], P[(i + 1) % 4], P[(i + 2) % 4])));
    const [qw, qh] = quadSize(P);
    if (!signs.every((s) => s > 0) || qw < 20 || qh < 20) {
      $('ed-title').textContent = '자르기: 네 점이 꼬였거나 너무 작아요';
      return;
    }
    $('ed-title').textContent = '자르기';
    const full = E.pts.every((p, i) => Math.abs(p[0] - FULL()[i][0]) < 1e-6 && Math.abs(p[1] - FULL()[i][1]) < 1e-6);
    item.quad = full ? null : E.pts.map((p) => p.slice());
    closeEditor();
    setProgress('자른 모습을 만드는 중…');
    await makeThumb(item);
    setProgress('');
    changed();
  };

  // ---------------------------------------------------------------- building
  // A picture ready for the engine: as it is, or drawn and re-saved here.
  async function prepared(item, gray) {
    if (keepsBytes(item, gray)) return { bytes: item.bytes, turns: item.turns, exif: true, re: false };
    const c = await draw(item, CONVERT_MAX, gray);
    const bytes = !gray && lossless(item) ? await pngOf(c) : await jpeg(c, JPEG_Q);
    return { bytes, turns: 0, exif: false, re: true };
  }

  async function buildPdf(parts, o) {
    const total = parts.reduce((a, p) => a + p.bytes.length, 0);
    const input = new Uint8Array(total);
    let at = 0;
    for (const p of parts) { input.set(p.bytes, at); at += p.bytes.length; }
    const images = parts.map((p) => ({ len: p.bytes.length, turns: p.turns, exif: p.exif }));
    const r = await engine.call('build', input, { paper: o.paper, margin_mm: o.margin, fit: 'contain', orient: 'auto', images });
    if (r.meta.error) throw new Error(r.meta.message);
    return r;
  }

  // Re-save one picture as JPEG within `budget` bytes: the largest size, then the
  // best quality, that fit. Returns {bytes, long, q} (the smallest tried when none fits).
  const LEVELS = [4000, 3200, 2600, 2048, 1600, 1280, 1024, 800, 640, 480, 320, 240];
  async function fit(item, budget, gray) {
    const bm = await bitmap(item.blob);
    try {
      const [ow, oh] = outSize(item);
      const full = Math.round(Math.max(ow, oh));
      const levels = [full, ...LEVELS].filter((l, i, a) => l <= full && a.indexOf(l) === i);
      let smallest = null;
      for (let li = 0; li < levels.length; li++) {
        const L = levels[li];
        const c = drawFrom(bm, item, L, gray);
        const lo = li >= levels.length - 3 ? 0.3 : 0.5;
        const enc = async (q) => ({ bytes: await jpeg(c, q), long: L, q });
        const hi = await enc(0.85);
        if (hi.bytes.length <= budget) return hi;
        const low = await enc(lo);
        if (!smallest || low.bytes.length < smallest.bytes.length) smallest = low;
        if (low.bytes.length > budget) {
          // skip the levels that cannot fit either: bytes go roughly with pixels
          const want = L * Math.sqrt(budget / low.bytes.length) * 1.05;
          while (li + 1 < levels.length && levels[li + 1] > want) li++;
          continue;
        }
        let best = low, a = lo, b = 0.85;
        for (let k = 0; k < 4; k++) {
          const m = (a + b) / 2;
          const t = await enc(m);
          if (t.bytes.length <= budget) { best = t; a = m; } else b = m;
        }
        return best;
      }
      return smallest;
    } finally {
      if (bm.close) bm.close();
    }
  }

  async function make() {
    if (S.busy || !S.items.length) return;
    S.busy = true;
    $('make').disabled = true;
    S.result = null;
    renderResult();
    const o = opts();
    const notes = [];
    try {
      let parts = [];
      for (let i = 0; i < S.items.length; i++) {
        setProgress(`PDF를 만드는 중… ${i + 1}/${S.items.length}`);
        parts.push(await prepared(S.items[i], o.gray));
      }
      let r = await buildPdf(parts, o);
      let shrunk = null;
      if (o.cap && r.data.length > o.cap) {
        const sizes = S.items.map((it) => { const [w, h] = outSize(it); return w * h; });
        const area = sizes.reduce((a, b) => a + b, 0);
        let room = o.cap - 1500 - 800 * S.items.length;
        for (let round = 0; round < 3 && room > 0; round++) {
          parts = [];
          const used = [];
          for (let i = 0; i < S.items.length; i++) {
            setProgress(`용량 ${fmtMB(o.cap)}에 맞추는 중… ${i + 1}/${S.items.length}`);
            const f = await fit(S.items[i], room * sizes[i] / area, o.gray);
            used.push(f);
            parts.push({ bytes: f.bytes, turns: 0, exif: false, re: true });
          }
          r = await buildPdf(parts, o);
          shrunk = used;
          if (r.data.length <= o.cap) break;
          room = room * (o.cap / r.data.length) * 0.97;
        }
      }
      const meta = r.meta;
      const n = S.items.length;
      const kept = parts.filter((p) => !p.re).length;
      const gps = S.items.filter((it) => it.info.has_gps).length;
      const removed = meta.pages.reduce((a, p) => a + p.removed_bytes, 0);
      let summary = `<b>${fmtMB(r.data.length)}</b>, ${n}쪽 PDF를 만들었어요.`;
      if (o.cap && r.data.length > o.cap) summary = `가장 작게 줄여도 <b>${fmtMB(r.data.length)}</b>라서 상한 ${fmtMB(o.cap)}를 넘어요. 사진 수를 줄이거나 상한을 높여 주세요.`;
      if (kept === n) notes.push('모든 사진을 원본 화질 그대로 넣었어요(다시 저장하지 않음).');
      else if (kept) notes.push(`${kept}장은 원본 화질 그대로, ${n - kept}장은 다시 저장해 넣었어요.`);
      else notes.push(`${n}장 모두 다시 저장해 넣었어요.`);
      if (shrunk) {
        const qs = shrunk.map((f) => f.q), ls = shrunk.map((f) => f.long);
        notes.push(`용량 상한에 맞추려고 긴 변 최대 ${Math.max(...ls).toLocaleString()}화소, 화질 ${Math.round(Math.min(...qs) * 100)}~${Math.round(Math.max(...qs) * 100)}%로 다시 저장했어요.`);
      } else if (o.cap) {
        notes.push(`상한 ${fmtMB(o.cap)} 안이라 줄이지 않았어요.`);
      }
      if (gps) notes.push(`위치정보(GPS)가 있던 사진 ${gps}장: PDF에는 위치정보가 들어가지 않았어요.`);
      if (removed > 0) notes.push(`촬영 정보(날짜·기종 등 EXIF, XMP) ${fmtMB(removed)}를 빼고 넣었어요.`);
      const first = S.items[0].name.replace(/\.[^.]*$/, '') || '사진';
      S.result = { pdf: r.data, meta, summary, notes, name: (n > 1 ? `${first} 외 ${n - 1}장` : first) + '.pdf' };
      setProgress('');
    } catch (e) {
      setProgress('만들지 못했어요: ' + (e && e.message ? e.message : e));
    } finally {
      S.busy = false;
      $('make').disabled = false;
      renderResult();
    }
  }

  // ---------------------------------------------------------------- saving
  // The Claude artifact viewer blocks <a download>; its downloads capability
  // saves instead. Elsewhere window.claude does not exist and the link works.
  const downloadsP = window.claude && typeof window.claude.use === 'function'
    ? Promise.resolve(window.claude.use('downloads')).catch(() => null)
    : Promise.resolve(null);

  async function save() {
    const r = S.result;
    if (!r) return;
    let name = ($('fname').value || r.name).trim().replace(/[\\/:*?"<>|]/g, '_');
    if (!/\.pdf$/i.test(name)) name += '.pdf';
    const blob = new Blob([r.pdf], { type: 'application/pdf' });
    const dl = await Promise.race([downloadsP, new Promise((res) => setTimeout(() => res(null), 1500))]);
    const st = $('dl-status');
    if (dl && typeof dl.save === 'function') {
      try {
        await dl.save({ filename: name, data: blob });
        st.textContent = '저장했어요.';
        st.className = 'status ok';
      } catch (e) {
        const code = e && e.code;
        st.textContent = code === 'declined' ? '저장을 취소했어요.'
          : code === 'rate_limited' ? '저장 창이 이미 열려 있어요. 잠시 뒤 다시 눌러 주세요.'
          : '이 화면에서는 저장하지 못했어요. 단독판(img2pdf.html)을 내려받아 열면 바로 저장돼요.';
        st.className = 'status warn';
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
    st.textContent = '';
  }

  // ---------------------------------------------------------------- sample
  async function sample() {
    const make1 = async (name, w, h, paint) => {
      const c = canvas(w, h);
      paint(c.getContext('2d'), w, h);
      return new File([await toBlob(c, 'image/jpeg', 0.9)], name, { type: 'image/jpeg' });
    };
    const doc = (title, skew) => (x, w, h) => {
      x.fillStyle = '#6b5b4a';
      x.fillRect(0, 0, w, h);
      x.save();
      x.translate(w / 2, h / 2);
      x.rotate(skew);
      const pw = w * 0.72, ph = pw * 1.414;
      x.fillStyle = '#fbfaf6';
      x.fillRect(-pw / 2, -ph / 2, pw, ph);
      x.fillStyle = '#222';
      x.font = `bold ${Math.round(pw / 14)}px sans-serif`;
      x.textAlign = 'center';
      x.fillText(title, 0, -ph / 2 + pw / 8);
      x.fillStyle = '#555';
      for (let i = 0; i < 16; i++) x.fillRect(-pw * 0.4, -ph / 2 + pw / 4 + i * ph / 22, pw * (i % 5 === 4 ? 0.5 : 0.8), Math.max(2, pw / 160));
      x.restore();
    };
    const files = [
      await make1('예시-진단서.jpg', 900, 1200, doc('진 단 서', -0.04)),
      await make1('예시-영수증.jpg', 1200, 900, doc('영 수 증', 0.03)),
    ];
    await addFiles(files);
  }

  // ---------------------------------------------------------------- wiring
  const drop = $('drop');
  $('pick').onclick = (e) => { e.stopPropagation(); $('file').click(); };
  $('more').onclick = () => $('file').click();
  drop.addEventListener('click', (e) => { if (e.target === drop || e.target.closest('.drop-big')) $('file').click(); });
  drop.addEventListener('keydown', (e) => { if ((e.key === 'Enter' || e.key === ' ') && e.target === drop) { e.preventDefault(); $('file').click(); } });
  $('file').addEventListener('change', async () => { const f = Array.from($('file').files); $('file').value = ''; await addFiles(f); });
  $('sample').onclick = (e) => { e.stopPropagation(); sample(); };
  $('clear').onclick = () => {
    for (const it of S.items) if (it.thumb) URL.revokeObjectURL(it.thumb);
    S.items = [];
    S.heic = [];
    S.broken = [];
    changed();
  };
  for (const ev of ['dragenter', 'dragover']) {
    document.addEventListener(ev, (e) => {
      if (dragId !== null || !e.dataTransfer || !Array.from(e.dataTransfer.types || []).includes('Files')) return;
      e.preventDefault();
      drop.classList.add('over');
    });
  }
  document.addEventListener('dragleave', (e) => { if (!e.relatedTarget) drop.classList.remove('over'); });
  document.addEventListener('drop', (e) => {
    if (dragId !== null || !e.dataTransfer || !e.dataTransfer.files.length) return;
    e.preventDefault();
    drop.classList.remove('over');
    addFiles(e.dataTransfer.files);
  });
  document.addEventListener('paste', (e) => {
    const files = Array.from((e.clipboardData && e.clipboardData.files) || []).filter((f) => /^image\//.test(f.type));
    if (files.length) { e.preventDefault(); addFiles(files); }
  });
  document.querySelectorAll('input[name=paper],input[name=margin],input[name=color]').forEach((r) => r.addEventListener('change', changed));
  $('cap').addEventListener('change', () => { $('cap-custom-box').hidden = $('cap').value !== 'custom'; changed(); });
  $('cap-custom').addEventListener('input', changed);
  $('make').onclick = make;
  $('download').onclick = save;

  // for the browser tests
  window.img2pdf = { engine, S, opts, squareToQuad };
})();
