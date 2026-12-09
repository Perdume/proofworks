// 도장·서명 배경 제거 (stampcut) web app. The engine is the stampcut
// WebAssembly module (Rust crates stampcut, inkmask, jpegmeta, zipkit), run in
// a Web Worker so big photos do not freeze the page. The browser only decodes
// the dropped picture into pixels; the ink, the cut, the size and the PNG
// itself are made by the engine, so the file is the same on every computer.
// Nothing leaves the browser: no network code exists in this file.
'use strict';
(function () {
  const $ = (id) => document.getElementById(id);
  const PREVIEW_MAX = 1400;          // long side of the on-screen working copy
  const MAX_PIXELS = 40e6;           // bigger photos are scaled down when read
  const SAMPLE_B64 = '__SAMPLE_B64__';

  // ---------------------------------------------------------------- engine
  function b64bytes(s) {
    const t = atob(s);
    const b = new Uint8Array(t.length);
    for (let i = 0; i < t.length; i++) b[i] = t.charCodeAt(i);
    return b;
  }

  const engine = (() => {
    let worker = null;
    let direct = null;
    let seq = 0;
    const pending = new Map();
    const ready = (async () => {
      const bytes = b64bytes(STAMPCUT_WASM_B64);
      try {
        const src = document.getElementById('glue').textContent +
          '\nlet call;self.onmessage=async(e)=>{const m=e.data;if(m.wasm){try{const r=await WebAssembly.instantiate(m.wasm,{});call=stampcutGlue(r.instance);self.postMessage({ready:true});}catch(err){self.postMessage({ready:false,error:String(err)});}return;}' +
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
        // where workers are not allowed the page runs the engine itself
        const r = await WebAssembly.instantiate(bytes, {});
        direct = stampcutGlue(r.instance);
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
  // shared settings apply to every picture; crop and rotation are per picture
  const S = {
    files: [],   // {name, stem, w, h, full, pw, ph, prev, scale, dpi, crop, quarter, tilt, meta, out, outKey, bad, thumb}
    cur: -1,
    shared: { ink: 'auto', picked: null, threshold: null, softness: 35, flatten: true, recolor: '', mode: 'mm', mm: 18, mmTouched: false, dpi: 300 },
    picking: false,
  };
  const cur = () => S.files[S.cur];
  const num = (n, d = 1) => Number(n).toLocaleString('ko-KR', { maximumFractionDigits: d });

  function setStatus(id, text, kind) {
    const el = $(id);
    el.textContent = text || '';
    el.className = 'status' + (kind ? ' ' + kind : '');
  }

  // ---------------------------------------------------------------- reading pictures
  const stemOf = (name) => (name || '도장').replace(/\.[^.]+$/, '') || '도장';

  async function readFile(name, bytes) {
    const info = (await engine.call('inspect', bytes, {})).meta;
    if (info.heic) throw new Error('아이폰 HEIC 사진은 브라우저가 열지 못해요. 사진 앱에서 JPG로 내보내거나 화면을 캡처해서 놓아 주세요.');
    let bmp;
    try {
      bmp = await createImageBitmap(new Blob([bytes]));
    } catch (e) {
      throw new Error(info.error ? '그림 파일이 아니에요.' : '이 그림은 브라우저가 열지 못했어요. JPG나 PNG로 저장해서 놓아 주세요.');
    }
    let w = bmp.width, h = bmp.height, shrunk = false;
    if (w * h > MAX_PIXELS) {
      const k = Math.sqrt(MAX_PIXELS / (w * h));
      w = Math.max(1, Math.floor(w * k)); h = Math.max(1, Math.floor(h * k)); shrunk = true;
    }
    const full = pixels(bmp, w, h);
    const k = Math.min(1, PREVIEW_MAX / Math.max(w, h));
    const pw = Math.max(1, Math.round(w * k)), ph = Math.max(1, Math.round(h * k));
    const prev = k === 1 ? full : pixels(bmp, pw, ph);
    const thumb = thumbUrl(bmp);
    bmp.close && bmp.close();
    // a scan's DPI is only meaningful at the size it was scanned
    const dpi = !shrunk && info.dpi && info.dpi >= 50 && info.dpi <= 4800 ? info.dpi : null;
    return { name, stem: stemOf(name), w, h, full, pw, ph, prev, scale: pw / w, dpi, crop: null, quarter: 0, tilt: 0, meta: null, out: null, outKey: '', thumb, shrunk };
  }

  function pixels(bmp, w, h) {
    const c = document.createElement('canvas');
    c.width = w; c.height = h;
    const g = c.getContext('2d', { willReadFrequently: true });
    g.imageSmoothingEnabled = true;
    g.imageSmoothingQuality = 'high';
    g.drawImage(bmp, 0, 0, w, h);
    const d = g.getImageData(0, 0, w, h).data;
    return new Uint8Array(d.buffer, d.byteOffset, d.length);
  }

  function thumbUrl(bmp) {
    const k = Math.min(1, 192 / Math.max(bmp.width, bmp.height));
    const c = document.createElement('canvas');
    c.width = Math.max(1, Math.round(bmp.width * k)); c.height = Math.max(1, Math.round(bmp.height * k));
    c.getContext('2d').drawImage(bmp, 0, 0, c.width, c.height);
    return c.toDataURL('image/jpeg', 0.8);
  }

  async function addFiles(list) {
    const items = [...list].filter((f) => f && f.size !== 0);
    if (!items.length) return;
    setStatus('input-status', items.length > 1 ? `${items.length}장을 읽는 중…` : '읽는 중…');
    const first = S.files.length;
    const failed = [];
    for (const f of items) {
      const bytes = new Uint8Array(await f.arrayBuffer());
      try {
        S.files.push(await readFile(f.name || '붙여넣은 그림.png', bytes));
      } catch (e) {
        const rec = { name: f.name || '그림', stem: stemOf(f.name), bad: e.message };
        failed.push(rec);
        S.files.push(rec);
      }
    }
    const good = S.files.filter((f) => !f.bad).length;
    const read = items.length - failed.length;
    const msg = failed.length === 0 ? (good > 1 ? `${good}장을 읽었어요. 같은 설정으로 모두 만들어요.` : '')
      : (read ? `${read}장을 읽었어요. ` : '') + (failed.length === 1 ? `${failed[0].name}: ${failed[0].bad}` : `${failed.length}장은 열지 못했어요. ${failed[0].bad}`);
    setStatus('input-status', msg, failed.length ? 'warn' : '');
    renderFiles();
    const pick = S.files.findIndex((f, i) => i >= first && !f.bad);
    if (pick >= 0) select(pick);
    else if (S.cur < 0) { $('step-edit').hidden = true; $('step-save').hidden = true; }
  }

  function renderFiles() {
    const box = $('files');
    box.hidden = S.files.length < 2;
    box.textContent = '';
    S.files.forEach((f, i) => {
      const b = document.createElement('button');
      b.type = 'button';
      b.className = 'file' + (f.bad ? ' bad' : '');
      b.setAttribute('role', 'option');
      b.setAttribute('aria-selected', String(i === S.cur));
      if (f.thumb) { const im = document.createElement('img'); im.src = f.thumb; im.alt = ''; b.append(im); }
      const n = document.createElement('span'); n.className = 'fn'; n.textContent = f.name; b.append(n);
      const st = document.createElement('span'); st.className = 'st';
      st.textContent = f.bad ? '열지 못함' : f.meta && f.meta.error ? '잉크 없음' : f.meta ? inkName(f.meta.ink) : '…';
      b.append(st);
      b.onclick = () => (f.bad ? setStatus('input-status', `${f.name}: ${f.bad}`, 'warn') : select(i));
      box.append(b);
    });
    $('download-all').hidden = S.files.filter((f) => !f.bad).length < 2;
  }

  // ---------------------------------------------------------------- options
  function rotation(f) { return f.quarter * 90 + f.tilt; }

  function engineOpts(f) {
    const s = S.shared;
    const o = {};
    o.ink = s.ink === 'picked' ? s.picked : s.ink;
    if (s.threshold != null) o.threshold = s.threshold;
    o.softness = s.softness;
    if (!s.flatten) o.flatten = false;
    if (s.recolor) o.recolor = s.recolor === 'picked' ? s.picked : s.recolor;
    const r = rotation(f);
    if (r) o.rotate = r;
    return o;
  }

  function previewOpts(f) {
    const o = engineOpts(f);
    o.width = f.pw; o.height = f.ph;
    if (f.crop) {
      const k = f.scale;
      const x = Math.min(f.pw - 1, Math.floor(f.crop[0] * k)), y = Math.min(f.ph - 1, Math.floor(f.crop[1] * k));
      o.crop = [x, y, Math.max(1, Math.min(f.pw - x, Math.round(f.crop[2] * k))), Math.max(1, Math.min(f.ph - y, Math.round(f.crop[3] * k)))];
    }
    return o;
  }

  function outDpi(f) {
    return S.shared.mode === 'native' && f.dpi ? Math.round(f.dpi) : S.shared.dpi;
  }

  function exportOpts(f) {
    const o = engineOpts(f);
    if (f.crop) o.crop = f.crop.slice();
    if (S.shared.mode === 'mm') o.size_mm = S.shared.mm;
    o.dpi = outDpi(f);
    o.width = f.w; o.height = f.h;
    return o;
  }

  // ---------------------------------------------------------------- preview
  let previewSeq = 0;
  let previewTimer = 0;
  function schedulePreview(delay = 60) {
    clearTimeout(previewTimer);
    previewTimer = setTimeout(runPreview, delay);
  }

  async function runPreview() {
    const f = cur();
    if (!f || f.bad) return;
    const my = ++previewSeq;
    const r = await engine.call('preview', f.prev, previewOpts(f));
    if (my !== previewSeq) return;
    f.meta = r.meta;
    drawResult(r);
    describe(f);
    renderFiles();
    if (!S.shared.mmTouched && f === S.files.find((x) => !x.bad) && !r.meta.error) suggestSize(f);
    scheduleExport();
  }

  const INK_NAMES = [['빨간 인주', [200, 40, 50]], ['파란 잉크', [40, 60, 160]], ['검은 잉크', [40, 40, 40]]];
  function rgb(hex) { const v = parseInt(hex.slice(1), 16); return [v >> 16, (v >> 8) & 255, v & 255]; }
  function inkName(hex) {
    if (!hex) return '';
    const c = rgb(hex);
    const spread = Math.max(...c) - Math.min(...c);
    if (spread < 60) return '검은 잉크';
    let best = INK_NAMES[0], bd = 1e9;
    for (const n of INK_NAMES) {
      const d = n[1].reduce((s, v, i) => s + (v - c[i]) ** 2, 0);
      if (d < bd) { bd = d; best = n; }
    }
    return best[0];
  }

  function describe(f) {
    const m = f.meta;
    const el = $('summary');
    el.textContent = '';
    if (m.error) {
      el.append(m.error === 'no_ink'
        ? '잉크를 찾지 못했어요. 남길 잉크 범위를 왼쪽(옅은 잉크까지)으로 옮기거나, 잉크 색을 그림에서 직접 골라 보세요.'
        : '이 그림을 처리하지 못했어요. (' + (m.message || m.error) + ')');
      return;
    }
    const total = f.pw * f.ph;
    const pct = (m.ink_pixels / total) * 100;
    const b = document.createElement('b');
    b.textContent = inkName(m.ink);
    el.append(b, `로 보여요. 종이${S.shared.flatten ? '와 그림자' : ''}를 지우고 잉크 부분(그림의 ${num(pct, pct < 1 ? 2 : 1)}%)만 남겼어요.`);
    if (pct < 0.05) el.append(' 남은 잉크가 아주 적어요. 범위를 넓혀 보세요.');
    $('th-note').textContent = S.shared.threshold == null ? `자동으로 정했어요 (${m.auto_threshold}).` : `직접 정했어요 (${m.threshold}). 자동은 ${m.auto_threshold}예요.`;
    if (S.shared.threshold == null) $('threshold').value = m.auto_threshold;
  }

  function drawResult(r) {
    const c = $('out-canvas');
    const box = $('trim-box');
    if (r.meta.error) {
      c.width = 1; c.height = 1;
      box.hidden = true;
      return;
    }
    const { width: w, height: h } = r.meta;
    c.width = w; c.height = h;
    const img = new ImageData(new Uint8ClampedArray(r.data.buffer, r.data.byteOffset, w * h * 4), w, h);
    c.getContext('2d').putImageData(img, 0, 0);
    requestAnimationFrame(() => placeTrimBox(r.meta));
  }

  function placeTrimBox(m) {
    const box = $('trim-box');
    const c = $('out-canvas');
    if (!m || !m.trim_box) { box.hidden = true; return; }
    const cr = c.getBoundingClientRect(), sr = $('out-stage').getBoundingClientRect();
    const k = cr.width / m.width;
    const [x, y, w, h] = m.trim_box;
    Object.assign(box.style, {
      left: cr.left - sr.left + x * k - 3 + 'px', top: cr.top - sr.top + y * k - 3 + 'px',
      width: w * k + 6 + 'px', height: h * k + 6 + 'px',
    });
    box.hidden = false;
  }

  // ---------------------------------------------------------------- source view, crop, colour pick
  function drawSource() {
    const f = cur();
    const c = $('src-canvas');
    c.width = f.pw; c.height = f.ph;
    const g = c.getContext('2d');
    g.putImageData(new ImageData(new Uint8ClampedArray(f.prev.buffer, f.prev.byteOffset, f.pw * f.ph * 4), f.pw, f.ph), 0, 0);
    const r = drag || (f.crop && f.crop.map((v) => v * f.scale));
    if (r) {
      g.fillStyle = 'rgba(20,24,32,.45)';
      g.beginPath();
      g.rect(0, 0, f.pw, f.ph);
      g.rect(r[0], r[1], r[2], r[3]);
      g.fill('evenodd');
      g.strokeStyle = '#2456d6';
      g.lineWidth = Math.max(2, f.pw / 300);
      g.setLineDash([8, 6]);
      g.strokeRect(r[0], r[1], r[2], r[3]);
    }
    $('crop-clear').disabled = !f.crop;
  }

  function toImage(ev) {
    const c = $('src-canvas');
    const b = c.getBoundingClientRect();
    return [(ev.clientX - b.left) * (c.width / b.width), (ev.clientY - b.top) * (c.height / b.height)];
  }

  let drag = null, dragStart = null;
  function onDown(ev) {
    const f = cur();
    if (!f) return;
    const p = toImage(ev);
    if (S.picking) { pickColour(f, p); return; }
    dragStart = p;
    drag = null;
    $('src-canvas').setPointerCapture(ev.pointerId);
  }
  function onMove(ev) {
    if (!dragStart) return;
    const f = cur();
    const p = toImage(ev);
    const x0 = Math.max(0, Math.min(dragStart[0], p[0])), y0 = Math.max(0, Math.min(dragStart[1], p[1]));
    const x1 = Math.min(f.pw, Math.max(dragStart[0], p[0])), y1 = Math.min(f.ph, Math.max(dragStart[1], p[1]));
    drag = [x0, y0, x1 - x0, y1 - y0];
    drawSource();
  }
  function onUp() {
    if (!dragStart) return;
    const f = cur();
    dragStart = null;
    const r = drag;
    drag = null;
    if (r && r[2] >= 6 && r[3] >= 6) {
      const k = 1 / f.scale;
      const x = Math.max(0, Math.floor(r[0] * k)), y = Math.max(0, Math.floor(r[1] * k));
      f.crop = [x, y, Math.min(f.w - x, Math.ceil(r[2] * k)), Math.min(f.h - y, Math.ceil(r[3] * k))];
      invalidate(f);
      schedulePreview(0);
    }
    drawSource();
  }

  function pickColour(f, p) {
    const [cx, cy] = p.map(Math.floor);
    let r = 0, g = 0, b = 0, n = 0;
    for (let y = cy - 2; y <= cy + 2; y++) for (let x = cx - 2; x <= cx + 2; x++) {
      if (x < 0 || y < 0 || x >= f.pw || y >= f.ph) continue;
      const i = (y * f.pw + x) * 4;
      r += f.prev[i]; g += f.prev[i + 1]; b += f.prev[i + 2]; n++;
    }
    if (!n) return;
    const hex = '#' + [r, g, b].map((v) => Math.round(v / n).toString(16).padStart(2, '0')).join('');
    S.shared.picked = hex;
    S.shared.ink = 'picked';
    S.picking = false;
    $('picked-swatch').style.setProperty('--c', hex);
    $('recolor-picked').disabled = false;
    syncControls();
    invalidateAll();
    schedulePreview(0);
  }

  // ---------------------------------------------------------------- size and export
  function suggestSize(f) {
    const m = f.meta;
    if (!m || m.error || !m.trim_box) return;
    const long = Math.max(m.trim_box[2], m.trim_box[3]) / f.scale;
    let mm;
    if (f.dpi) mm = Math.round((long / f.dpi) * 25.4 * 2) / 2;
    else mm = m.trim_box[2] > m.trim_box[3] * 1.6 ? 40 : 18;
    mm = Math.min(500, Math.max(1, mm));
    if (mm !== S.shared.mm) { S.shared.mm = mm; $('mm').value = mm; invalidateAll(); }
  }

  function invalidate(f) { f.out = null; f.outKey = ''; }
  function invalidateAll() { S.files.forEach(invalidate); }

  let exportTimer = 0;
  function scheduleExport() {
    clearTimeout(exportTimer);
    $('download').disabled = true;
    exportTimer = setTimeout(() => exportFile(cur()).then(showFinal).catch(() => {}), 250);
  }

  async function exportFile(f) {
    if (!f || f.bad) return null;
    const o = exportOpts(f);
    const key = JSON.stringify(o);
    if (f.out && f.outKey === key) return f;
    const r = await engine.call('export', f.full, o);
    f.out = r.meta.error ? { error: r.meta } : { png: r.data, meta: r.meta };
    f.outKey = key;
    return f;
  }

  let finalUrl = null;
  function showFinal(f) {
    if (!f || f !== cur()) return;
    const info = $('final-info');
    if (!f.out || f.out.error) {
      info.textContent = f.out && f.out.error.error === 'output_too_large'
        ? '결과가 너무 커요(한 변 10,000픽셀 넘음). 크기나 해상도를 줄여 주세요.'
        : '받을 잉크가 없어요. 2단계에서 범위를 넓혀 보세요.';
      $('final-img').removeAttribute('src');
      $('download').disabled = true;
      return;
    }
    const m = f.out.meta;
    if (finalUrl) URL.revokeObjectURL(finalUrl);
    finalUrl = URL.createObjectURL(new Blob([f.out.png], { type: 'image/png' }));
    $('final-img').src = finalUrl;
    info.textContent = '';
    const b = document.createElement('b');
    b.textContent = `${num(m.mm_width)} × ${num(m.mm_height)} mm`;
    info.append(b, ` · ${num(m.width, 0)} × ${num(m.height, 0)} 픽셀 · ${m.dpi} DPI · ${kb(f.out.png.length)}`);
    $('download').disabled = false;
    $('native-note').textContent = f.dpi
      ? `${Math.round(f.dpi)} DPI로 스캔한 그림이라 실제 크기(긴 변 ${num(((Math.max(m.ink_width, m.ink_height)) / f.dpi) * 25.4)} mm)로 들어가요.`
      : '스캔 해상도 기록이 없어서, 아래 해상도로 크기가 정해져요.';
  }
  const kb = (n) => (n < 1024 ? n + ' B' : n < 1048576 ? num(n / 1024) + ' KB' : num(n / 1048576) + ' MB');

  function fileName(f) {
    const m = f.out.meta;
    const size = S.shared.mode === 'mm' ? `${S.shared.mm}mm` : `${num(Math.max(m.mm_width, m.mm_height))}mm`;
    return `${f.stem}_투명_${size}_${m.dpi}dpi.png`;
  }

  // The Claude artifact viewer blocks <a download>; its downloads capability
  // saves instead. Elsewhere window.claude does not exist and the link works.
  const downloadsP = window.claude && typeof window.claude.use === 'function'
    ? Promise.resolve(window.claude.use('downloads')).catch(() => null)
    : Promise.resolve(null);

  async function saveFile(filename, bytes, mime) {
    const dl = await Promise.race([downloadsP, new Promise((r) => setTimeout(() => r(null), 1500))]);
    if (dl && typeof dl.save === 'function') {
      try {
        await dl.save({ filename, data: new Blob([bytes], { type: mime }) });
        setStatus('save-status', '저장했어요.', 'ok');
      } catch (e) {
        const code = e && e.code;
        setStatus('save-status', code === 'declined' ? '저장을 취소했어요.'
          : code === 'rate_limited' ? '저장 창이 이미 열려 있어요. 잠시 뒤 다시 눌러 주세요.'
          : '이 화면에서는 저장하지 못했어요. 단독판(stampcut.html)을 내려받아 열면 바로 저장돼요.', 'warn');
      }
      return;
    }
    const url = URL.createObjectURL(new Blob([bytes], { type: mime }));
    const a = document.createElement('a');
    a.href = url;
    a.download = filename;
    document.body.append(a);
    a.click();
    a.remove();
    setTimeout(() => URL.revokeObjectURL(url), 10000);
    setStatus('save-status', `${filename} 을(를) 받았어요.`, 'ok');
  }

  async function downloadOne() {
    const f = await exportFile(cur());
    if (!f || !f.out || f.out.error) return;
    await saveFile(fileName(f), f.out.png, 'image/png');
  }

  async function downloadAll() {
    const good = S.files.filter((f) => !f.bad);
    setStatus('save-status', `${good.length}장을 만드는 중…`);
    const parts = [];
    const te = new TextEncoder();
    const used = new Set();
    let skipped = 0;
    for (const f of good) {
      await exportFile(f);
      if (!f.out || f.out.error) { skipped++; continue; }
      let name = fileName(f), k = 2;
      while (used.has(name)) name = fileName(f).replace(/\.png$/, `_${k++}.png`);
      used.add(name);
      parts.push([te.encode(name), f.out.png]);
    }
    const size = parts.reduce((s, [n, d]) => s + 8 + n.length + d.length, 0);
    const packed = new Uint8Array(size), dv = new DataView(packed.buffer);
    let o = 0;
    for (const [n, d] of parts) {
      dv.setUint32(o, n.length, true); o += 4; packed.set(n, o); o += n.length;
      dv.setUint32(o, d.length, true); o += 4; packed.set(d, o); o += d.length;
    }
    const r = await engine.call('zip', packed, {});
    await saveFile(`도장_투명PNG_${parts.length}장.zip`, r.data, 'application/zip');
    if (skipped) setStatus('save-status', `${parts.length}장을 ZIP으로 받았어요. 잉크를 찾지 못한 ${skipped}장은 뺐어요.`, 'warn');
  }

  // ---------------------------------------------------------------- controls
  function select(i) {
    S.cur = i;
    S.picking = false;
    const f = cur();
    $('step-edit').hidden = false;
    $('step-save').hidden = false;
    $('tilt').value = f.tilt;
    $('tilt-out').textContent = f.tilt + '°';
    renderFiles();
    drawSource();
    syncControls();
    schedulePreview(0);
  }

  function syncControls() {
    const s = S.shared;
    document.querySelectorAll('#ink-chips [data-ink]').forEach((b) => b.setAttribute('aria-pressed', String(s.ink === b.dataset.ink)));
    $('pick-ink').setAttribute('aria-pressed', String(s.ink === 'picked' || S.picking));
    $('pick-note').hidden = !S.picking;
    $('src-stage').classList.toggle('picking', S.picking);
    $('softness').value = s.softness;
    $('flatten').checked = s.flatten;
    $('recolor').value = s.recolor;
    $('mm').value = s.mm;
    $('dpi').value = String(s.dpi);
    document.querySelector(`input[name=mode][value=${s.mode}]`).checked = true;
  }

  function changed() { invalidateAll(); schedulePreview(); }

  function wire() {
    const drop = $('drop');
    $('pick').onclick = (e) => { e.stopPropagation(); $('file').click(); };
    drop.onclick = (e) => { if (e.target === drop || e.target.classList.contains('drop-main') || e.target.classList.contains('drop-sub')) $('file').click(); };
    drop.onkeydown = (e) => { if (e.key === 'Enter' || e.key === ' ') { e.preventDefault(); $('file').click(); } };
    $('file').onchange = (e) => { addFiles(e.target.files); e.target.value = ''; };
    $('sample').onclick = (e) => {
      e.stopPropagation();
      addFiles([new File([b64bytes(SAMPLE_B64)], '예시_도장.jpg', { type: 'image/jpeg' })]);
    };
    ['dragenter', 'dragover'].forEach((t) => drop.addEventListener(t, (e) => { e.preventDefault(); drop.classList.add('over'); }));
    ['dragleave', 'drop'].forEach((t) => drop.addEventListener(t, () => drop.classList.remove('over')));
    drop.addEventListener('drop', (e) => { e.preventDefault(); addFiles(e.dataTransfer.files); });
    document.addEventListener('paste', (e) => {
      const files = [...(e.clipboardData ? e.clipboardData.items : [])].filter((it) => it.kind === 'file').map((it) => it.getAsFile());
      if (files.length) { e.preventDefault(); addFiles(files); }
    });

    const c = $('src-canvas');
    c.addEventListener('pointerdown', onDown);
    c.addEventListener('pointermove', onMove);
    c.addEventListener('pointerup', onUp);
    c.addEventListener('pointercancel', onUp);

    document.querySelectorAll('#ink-chips [data-ink]').forEach((b) => (b.onclick = () => {
      S.shared.ink = b.dataset.ink; S.picking = false; syncControls(); changed();
    }));
    $('pick-ink').onclick = () => { S.picking = !S.picking; syncControls(); };
    $('threshold').oninput = (e) => { S.shared.threshold = +e.target.value; changed(); };
    $('th-auto').onclick = () => { S.shared.threshold = null; changed(); };
    $('softness').oninput = (e) => { S.shared.softness = +e.target.value; changed(); };
    $('flatten').onchange = (e) => { S.shared.flatten = e.target.checked; changed(); };
    $('recolor').onchange = (e) => { S.shared.recolor = e.target.value; changed(); };
    $('rot-left').onclick = () => { const f = cur(); f.quarter = (f.quarter + 3) % 4; invalidate(f); schedulePreview(0); };
    $('rot-right').onclick = () => { const f = cur(); f.quarter = (f.quarter + 1) % 4; invalidate(f); schedulePreview(0); };
    $('tilt').oninput = (e) => { const f = cur(); f.tilt = +e.target.value; $('tilt-out').textContent = f.tilt + '°'; invalidate(f); schedulePreview(); };
    $('crop-clear').onclick = () => { const f = cur(); f.crop = null; invalidate(f); drawSource(); schedulePreview(0); };
    document.querySelectorAll('input[name=bg]').forEach((r) => (r.onchange = () => {
      for (const id of ['out-stage', 'final-view']) {
        const el = $(id);
        el.classList.remove('checker', 'paper', 'dark');
        el.classList.add(r.value);
      }
    }));
    document.querySelectorAll('input[name=mode]').forEach((r) => (r.onchange = () => { S.shared.mode = r.value; invalidateAll(); scheduleExport(); }));
    $('mm').oninput = (e) => {
      const v = parseFloat(e.target.value);
      if (!(v > 0 && v <= 500)) return;
      S.shared.mm = v; S.shared.mmTouched = true; S.shared.mode = 'mm'; syncControls(); invalidateAll(); scheduleExport();
    };
    $('presets').onclick = (e) => {
      const v = e.target.dataset && e.target.dataset.mm;
      if (!v) return;
      e.preventDefault();
      S.shared.mm = +v; S.shared.mmTouched = true; S.shared.mode = 'mm'; syncControls(); invalidateAll(); scheduleExport();
    };
    $('dpi').onchange = (e) => { S.shared.dpi = +e.target.value; invalidateAll(); scheduleExport(); };
    $('download').onclick = downloadOne;
    $('download-all').onclick = downloadAll;
    window.addEventListener('resize', () => { const f = cur(); if (f && f.meta) placeTrimBox(f.meta); });
  }

  wire();
  // for the browser test: the engine and the state, nothing else
  window.stampcut = { engine, state: S, exportFile };
})();
