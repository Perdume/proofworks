// 사진 용량·규격 맞추기 (photofit) web app. The engine is the photofit WebAssembly
// module (Rust crates jpegmeta + zipkit + photofit); cropping and JPEG encoding use
// the browser's own canvas, in a Web Worker when the browser allows it. Nothing
// leaves the browser: there is no network code in this page.
'use strict';
(function () {
  const $ = (id) => document.getElementById(id);
  const MAX_FILE = 80e6;
  const PREVIEW = 1600; // longest side of the on-screen copy
  // APP1 EXIF with a location (Seoul City Hall) and a camera name, for the sample photo
  const SAMPLE_EXIF = '/+EA1kV4aWYAAE1NACoAAAAIAAQBDwACAAAACAAAAD4BEAACAAAADQAAAEYBMgACAAAAFAAAAFSIJQAEAAAAAQAAAGgAAAAARXhhbXBsZQBTYW1wbGUgUGhvbmUAADIwMjY6MTI6MDEgMDk6MzA6MDAAAAQAAQACAAAAAk4AAAAAAgAFAAAAAwAAAJ4AAwACAAAAAkUAAAAABAAFAAAAAwAAALYAAAAAAAAAJQAAAAEAAAAhAAAAAQAABbsAAAAZAAAAfgAAAAEAAAA6AAAAAQAAA/MAAAAZ';

  function b64(s) {
    const t = atob(s);
    const b = new Uint8Array(t.length);
    for (let i = 0; i < t.length; i++) b[i] = t.charCodeAt(i);
    return b;
  }
  function setStatus(id, text, cls) {
    const el = $(id);
    el.textContent = text || '';
    el.className = 'status' + (cls ? ' ' + cls : '');
  }
  function el(tag, cls, text) {
    const e = document.createElement(tag);
    if (cls) e.className = cls;
    if (text != null) e.textContent = text;
    return e;
  }
  const num = (n) => Number(n).toLocaleString('ko-KR');

  // ---------------------------------------------------------------- engine
  // The page runs the engine itself for quick calls (plan, inspect, clean, zip);
  // the worker runs it next to the JPEG encoder for the quality search.
  const engine = (() => {
    let direct = null;
    let worker = null;
    let seq = 0;
    const pending = new Map();
    const full = new Map(); // photo id -> full-size bitmap when fitting on the page
    const ready = (async () => {
      const bytes = b64(PHOTOFIT_WASM_B64);
      const r = await WebAssembly.instantiate(bytes, {});
      direct = photofitGlue(r.instance);
      try {
        const src = $('glue').textContent + '\n' + $('fit').textContent + '\n' + $('worker').textContent;
        const url = URL.createObjectURL(new Blob([src], { type: 'text/javascript' }));
        const w = new Worker(url);
        const ok = await new Promise((resolve, reject) => {
          const t = setTimeout(() => reject(new Error('worker timeout')), 5000);
          w.onmessage = (e) => { clearTimeout(t); e.data.ready ? resolve(e.data) : reject(new Error(e.data.error)); };
          w.onerror = (e) => { clearTimeout(t); reject(e); };
          w.postMessage({ wasm: bytes.slice().buffer });
        });
        if (!ok.canvas) throw new Error('no OffscreenCanvas in workers');
        w.onmessage = (e) => {
          const p = pending.get(e.data.id);
          if (!p) return;
          pending.delete(e.data.id);
          e.data.error ? p.reject(new Error(e.data.error)) : p.resolve(e.data);
        };
        worker = w;
      } catch (err) {
        worker = null; // fit on the page instead
      }
    })();
    function post(msg, transfer) {
      const id = ++seq;
      return new Promise((resolve, reject) => {
        pending.set(id, { resolve, reject });
        worker.postMessage(Object.assign({ id }, msg), transfer || []);
      });
    }
    const make = (w, h) => {
      if (typeof OffscreenCanvas === 'function') return new OffscreenCanvas(w, h);
      const c = document.createElement('canvas');
      c.width = w;
      c.height = h;
      return c;
    };
    async function encode(c, q) {
      const b = c.convertToBlob
        ? await c.convertToBlob({ type: 'image/jpeg', quality: q / 100 })
        : await new Promise((r) => c.toBlob(r, 'image/jpeg', q / 100));
      return new Uint8Array(await b.arrayBuffer());
    }
    return {
      ready,
      get mode() { return worker ? 'worker' : direct ? 'page' : 'starting'; },
      call(op, bytes, opts) { return direct(op, bytes || new Uint8Array(0), opts || {}); },
      async load(id, bytes, bmp) {
        if (worker) {
          if (bmp) bmp.close();
          const copy = bytes.slice();
          return post({ load: id, bytes: copy }, [copy.buffer]);
        }
        full.set(id, bmp || (await decode(bytes)));
        return {};
      },
      forget(id) {
        if (worker) post({ forget: id });
        const b = full.get(id);
        if (b && b.close) b.close();
        full.delete(id);
      },
      async fit(job) {
        if (worker) return (await post({ fit: job })).result;
        return PF.fit(Object.assign({}, job, { src: full.get(job.pic), k: 1 }), {
          make, encode, finish: (b, dpi) => direct('finish', b, { dpi }),
        });
      },
    };
  })();

  async function decode(bytes) {
    const blob = new Blob([bytes]);
    try {
      return await createImageBitmap(blob, { imageOrientation: 'from-image' });
    } catch (e) {
      if (e && e.name === 'TypeError') return await createImageBitmap(blob);
      throw e;
    }
  }

  // ---------------------------------------------------------------- state
  const S = {
    mode: 'fit',
    photos: [],
    sel: -1,
    specs: [],
    spec: 'passport',
    kb: '200',
    target: null,
    cmode: 'location',
    gen: 0,
  };
  let pid = 0;
  const sel = () => S.photos[S.sel] || null;
  const usable = (p) => p && !p.error && p.prev;

  // ---------------------------------------------------------------- downloads
  const downloadsP = window.claude && typeof window.claude.use === 'function'
    ? window.claude.use('downloads').catch(() => null)
    : Promise.resolve(null);
  async function saveFile(filename, bytes, mime, statusId) {
    // a viewer that never answers resolves null only after a minute: do not wait
    const dl = await Promise.race([downloadsP, new Promise((r) => setTimeout(() => r(null), 1500))]);
    if (dl && typeof dl.save === 'function') {
      try {
        await dl.save({ filename, data: new Blob([bytes], { type: mime }) });
        return true;
      } catch (e) {
        const code = e && e.code;
        setStatus(statusId, code === 'declined' ? '저장을 취소했어요.'
          : code === 'rate_limited' ? '저장 창이 이미 열려 있어요. 잠시 뒤 다시 눌러 주세요.'
          : '이 화면에서는 파일로 저장할 수 없어요. 내려받은 HTML 파일로 열어 주세요.', 'warn');
        return false;
      }
    }
    const url = URL.createObjectURL(new Blob([bytes], { type: mime }));
    const a = document.createElement('a');
    a.href = url;
    a.download = filename;
    document.body.append(a);
    a.click();
    a.remove();
    setTimeout(() => URL.revokeObjectURL(url), 10000);
    return true;
  }

  // ---------------------------------------------------------------- specs
  function specLabel(t) {
    if (t.id === 'custom') return ['직접 입력', 'cm 또는 픽셀'];
    if (t.id === 'original') return ['크기 그대로', '용량만 줄이기'];
    return [t.name, t.cm + 'cm · ' + t.w + '×' + t.h];
  }
  function buildSpecs() {
    const box = $('specs');
    const list = S.specs.concat([{ id: 'custom' }, { id: 'original' }]);
    for (const t of list) {
      const [name, sub] = specLabel(t);
      const lab = el('label', 'spec');
      const r = document.createElement('input');
      r.type = 'radio';
      r.name = 'spec';
      r.value = t.id;
      r.checked = t.id === S.spec;
      lab.append(r);
      const s = el('span');
      s.append(el('b', null, name), el('span', 'muted', sub));
      lab.append(s);
      box.append(lab);
    }
    box.addEventListener('change', (e) => {
      if (e.target.name !== 'spec') return;
      S.spec = e.target.value;
      const t = S.specs.find((x) => x.id === S.spec);
      if (t) S.kb = String(t.kb);
      if (S.spec === 'original') S.kb = '500';
      $('kb').value = S.kb;
      $('custom-box').hidden = S.spec !== 'custom';
      for (const p of S.photos) p.st = { rot: p.st.rot, zoom: 1, ux: 0.5, uy: 0.5 };
      retarget();
    });
    // the table under "자세히"
    const tb = $('spec-table').tBodies[0];
    for (const t of S.specs) {
      const tr = document.createElement('tr');
      const g = t.guide;
      const head = g ? (g.head_min_mm10 / 10) + '~' + (g.head_max_mm10 / 10) + 'mm' + (g.kind === 'official' ? '' : ' (참고)') : '-';
      const src = t.source.match(/^(.*?)\s*(https:\/\/\S+)?$/);
      const td5 = el('td');
      td5.append(document.createTextNode(src[1] + ' '));
      if (src[2]) {
        const a = el('a', null, '보기');
        a.href = src[2];
        a.rel = 'noopener noreferrer';
        a.target = '_blank';
        td5.append(a);
      }
      tr.append(el('td', null, t.name), el('td', null, t.cm + 'cm'), el('td', null, t.w + '×' + t.h), el('td', null, head), td5);
      tb.append(tr);
    }
  }

  function retarget() {
    const opts = { spec: S.spec, kb: S.kb.trim() === '' ? -1 : S.kb };
    if (S.spec === 'custom') Object.assign(opts, { unit: $('cunit').value, w: $('cw').value, h: $('ch').value, dpi: $('cdpi').value });
    const r = engine.call('plan', null, opts).meta;
    for (const b of $('kbchips').children) b.setAttribute('aria-pressed', String(Number(b.dataset.kb) === Number(S.kb)));
    if (r.error) {
      S.target = null;
      setStatus('spec-status', r.message, 'warn');
      $('spec-rule').textContent = '';
    } else {
      S.target = r;
      const size = r.id === 'original' ? '사진 크기 그대로' : r.w + '×' + r.h + '픽셀' + (r.cm ? ' (' + r.cm + 'cm, ' + r.dpi + 'DPI)' : '');
      setStatus('spec-status', size + ' · ' + (r.kb ? r.kb + 'KB 이하' : '용량 제한 없음'), 'ok');
      $('spec-rule').textContent = r.rule || '';
    }
    S.gen++;
    for (const p of S.photos) p.res = null;
    refresh();
    schedule(0);
  }

  // ---------------------------------------------------------------- photos in
  function badge(p) {
    if (p.error) return [p.heic ? 'HEIC' : '열 수 없음', 'bad'];
    if (p.summary && p.summary.gps) return ['위치정보 있음', 'warn'];
    if (p.summary && p.summary.exif) return ['촬영정보 있음', 'info'];
    return ['', ''];
  }
  function thumb(p) {
    const c = document.createElement('canvas');
    c.className = 'thumb';
    if (!p.prev) return c;
    const s = 96 / Math.max(p.prev.width, p.prev.height);
    c.width = Math.max(1, Math.round(p.prev.width * s));
    c.height = Math.max(1, Math.round(p.prev.height * s));
    c.getContext('2d').drawImage(p.prev, 0, 0, c.width, c.height);
    return c;
  }

  async function addFiles(files) {
    await engine.ready;
    const list = Array.from(files).filter((f) => f && f.size !== 0);
    if (!list.length) return;
    setStatus('drop-status', list.length + '장 읽는 중…');
    let gps = 0;
    for (const f of list) {
      const p = { id: ++pid, name: f.name || '사진.jpg', st: { rot: 0, zoom: 1, ux: 0.5, uy: 0.5 }, res: null, ver: 0 };
      try {
        if (f.size > MAX_FILE) throw new Error('파일이 너무 커요(80MB 넘음).');
        // the sample arrives as {name, size, data}; Blob.prototype.bytes() is a method, not this
        p.bytes = f instanceof Blob ? new Uint8Array(await f.arrayBuffer()) : f.data;
        const ins = engine.call('inspect', p.bytes, {});
        if (ins.meta.error) {
          p.heic = ins.meta.error === 'heic';
          throw new Error(ins.meta.message);
        }
        p.summary = ins.meta.summary;
        p.heic = p.summary.heic;
        if (p.summary.gps) gps++;
        let bmp;
        try {
          bmp = await decode(p.bytes);
        } catch (e) {
          // a photo the browser cannot draw can still lose its metadata
          if (p.summary.heic) throw new Error(HEIC_TEXT);
          if (!p.summary.editable) throw new Error('이 사진은 브라우저가 열지 못해요.');
          p.nodraw = true;
        }
        if (bmp) {
          p.W = bmp.width;
          p.H = bmp.height;
          const s = Math.min(1, PREVIEW / Math.max(p.W, p.H));
          const c = document.createElement('canvas');
          c.width = Math.max(1, Math.round(p.W * s));
          c.height = Math.max(1, Math.round(p.H * s));
          const x = c.getContext('2d');
          x.imageSmoothingQuality = 'high';
          x.drawImage(bmp, 0, 0, c.width, c.height);
          p.prev = c;
          p.k = c.width / p.W;
          p.loading = engine.load(p.id, p.bytes, bmp).catch((e) => { p.error = '사진을 열지 못했어요: ' + e.message; });
        }
      } catch (e) {
        p.error = e.message;
      }
      S.photos.push(p);
      if (S.sel < 0 && usable(p)) S.sel = S.photos.length - 1;
    }
    const bad = S.photos.filter((p) => p.error).length;
    setStatus('drop-status', S.photos.length + '장' + (gps ? ' · 위치정보가 든 사진 ' + gps + '장' : '') + (bad ? ' · 열 수 없는 사진 ' + bad + '장' : ''), bad ? 'warn' : 'ok');
    const heic = S.photos.some((p) => p.heic && p.error);
    $('heic-help').hidden = !heic;
    $('heic-help').textContent = heic ? HEIC_TEXT : '';
    if (S.sel < 0 && S.photos.length) S.sel = 0;
    refresh();
    schedule(0);
  }
  const HEIC_TEXT = '아이폰 HEIC 사진은 대부분의 브라우저가 열지 못해요. 아이폰 설정 > 카메라 > 포맷에서 \'높은 호환성\'을 고르면 다음부터 JPG로 찍혀요. 이미 찍은 사진은 설정 > 사진 > \'Mac 또는 PC로 전송\'을 \'자동\'으로 두고 컴퓨터로 옮기면 JPG로 바뀌어요.';

  function removePhoto(i) {
    const p = S.photos[i];
    engine.forget(p.id);
    if (p.url) URL.revokeObjectURL(p.url);
    S.photos.splice(i, 1);
    if (S.sel >= S.photos.length) S.sel = S.photos.length - 1;
    if (S.sel >= 0 && !usable(sel())) S.sel = S.photos.findIndex(usable);
    refresh();
    schedule(0);
  }

  // ---------------------------------------------------------------- sample
  async function makeSample() {
    const W = 1800;
    const H = 2400;
    const c = document.createElement('canvas');
    c.width = W;
    c.height = H;
    const g = c.getContext('2d');
    const bg = g.createLinearGradient(0, 0, 0, H);
    bg.addColorStop(0, '#dfe6ee');
    bg.addColorStop(1, '#c9d3de');
    g.fillStyle = bg;
    g.fillRect(0, 0, W, H);
    // shoulders and jacket
    g.fillStyle = '#26324a';
    g.beginPath();
    g.moveTo(80, H);
    g.bezierCurveTo(120, 2050, 420, 1930, 900, 1930);
    g.bezierCurveTo(1380, 1930, 1680, 2050, 1720, H);
    g.fill();
    g.fillStyle = '#f3f3f0';
    g.beginPath();
    g.moveTo(760, 1935);
    g.lineTo(900, 2200);
    g.lineTo(1040, 1935);
    g.fill();
    // neck, head, hair
    g.fillStyle = '#e4b998';
    g.fillRect(780, 1650, 240, 330);
    g.beginPath();
    g.ellipse(900, 1170, 560, 790, 0, 0, Math.PI * 2);
    g.fill();
    g.fillStyle = '#2b211c';
    g.beginPath();
    g.ellipse(900, 900, 620, 560, 0, Math.PI, Math.PI * 2);
    g.ellipse(900, 760, 560, 420, 0, Math.PI, Math.PI * 2);
    g.fill();
    g.fillStyle = '#3a2c25';
    for (const x of [680, 1120]) {
      g.beginPath();
      g.ellipse(x, 1120, 70, 38, 0, 0, Math.PI * 2);
      g.fill();
    }
    g.strokeStyle = '#a5614f';
    g.lineWidth = 18;
    g.beginPath();
    g.arc(900, 1420, 150, Math.PI * 0.2, Math.PI * 0.8);
    g.stroke();
    // camera noise, so the file is as hard to compress as a real photo
    const img = g.getImageData(0, 0, W, H);
    let s = 12345;
    for (let i = 0; i < img.data.length; i += 4) {
      s = (s * 1103515245 + 12345) >>> 0;
      const n = ((s >>> 24) & 15) - 8;
      img.data[i] += n;
      img.data[i + 1] += n;
      img.data[i + 2] += n;
    }
    g.putImageData(img, 0, 0);
    const blob = await new Promise((r) => c.toBlob(r, 'image/jpeg', 0.92));
    const jpg = new Uint8Array(await blob.arrayBuffer());
    const exif = b64(SAMPLE_EXIF);
    const out = new Uint8Array(jpg.length + exif.length);
    out.set(jpg.subarray(0, 2), 0);
    out.set(exif, 2);
    out.set(jpg.subarray(2), 2 + exif.length);
    return { name: '예시_휴대폰사진.jpg', size: out.length, data: out };
  }

  // ---------------------------------------------------------------- crop view
  function dims(p, t) {
    if (t.id !== 'original') return { w: t.w, h: t.h };
    const R = PF.rotated(p.W, p.H, p.st.rot);
    let s = Math.min(1, 8000 / Math.max(R.W, R.H), Math.sqrt(40e6 / (R.W * R.H)));
    return { w: Math.max(16, Math.round(R.W * s)), h: Math.max(16, Math.round(R.H * s)) };
  }
  function cropOf(p, t, w, h) {
    if (t.id === 'original') {
      const R = PF.rotated(p.W, p.H, p.st.rot);
      return { x: 0, y: 0, w: R.W, h: R.H, W: R.W, H: R.H };
    }
    return PF.crop(p.st, p.W, p.H, w, h);
  }
  function normalize(p) {
    const t = S.target;
    if (!t) return;
    const { w, h } = dims(p, t);
    const r = cropOf(p, t, w, h);
    p.st.ux = (r.x + r.w / 2) / r.W;
    p.st.uy = (r.y + r.h / 2) / r.H;
  }
  function drawView() {
    const p = sel();
    const t = S.target;
    const stage = $('stage');
    if (!usable(p) || !t) return;
    const { w, h } = dims(p, t);
    stage.style.aspectRatio = w + ' / ' + h;
    const cv = $('view');
    const dpr = window.devicePixelRatio || 1;
    const sw = stage.clientWidth || 300;
    const cw = Math.max(1, Math.round(sw * dpr));
    const ch = Math.max(1, Math.round((sw * h / w) * dpr));
    if (cv.width !== cw || cv.height !== ch) {
      cv.width = cw;
      cv.height = ch;
    }
    PF.draw(cv.getContext('2d'), p.prev, p.st.rot, cropOf(p, t, w, h), cw, ch, p.k);
    const g = t.guide;
    const on = !!g && $('showguide').checked;
    $('guides').hidden = !on;
    if (on) {
      $('guides').querySelector('.g-top').style.top = (g.top * 100) + '%';
      const band = $('guides').querySelector('.g-band');
      band.style.top = (g.chin_min * 100) + '%';
      band.style.height = ((g.chin_max - g.chin_min) * 100) + '%';
    }
    const orig = t.id === 'original';
    $('zoom').disabled = orig;
    $('zoom').value = String(Math.round(p.st.zoom * 100));
    $('guide-hint').textContent = orig
      ? '크기 그대로 모드는 사진 전체를 써요. 돌리기만 할 수 있어요.'
      : g
        ? '사진을 끌어서 옮기고 휠·두 손가락·크기 막대로 키우세요. 정수리(머리카락 제외)를 위 선에, 턱 끝을 아래 띠 안에 맞추면 ' + (g.head_min_mm10 / 10) + '~' + (g.head_max_mm10 / 10) + 'mm 규격' + (g.kind === 'official' ? '' : '(참고)') + '에 맞아요.'
        : '사진을 끌어서 옮기고 휠·두 손가락·크기 막대로 크기를 바꾸세요.';
  }

  function changed(p) {
    normalize(p);
    p.res = null;
    p.ver++;
    drawView();
    showResult();
    schedule(300);
  }

  (function cropInput() {
    const stage = $('stage');
    const pts = new Map();
    let start = null;
    stage.addEventListener('pointerdown', (e) => {
      const p = sel();
      if (!usable(p) || !S.target || S.target.id === 'original') return;
      stage.setPointerCapture(e.pointerId);
      pts.set(e.pointerId, { x: e.clientX, y: e.clientY });
      start = { st: Object.assign({}, p.st), pts: new Map(Array.from(pts, ([k, v]) => [k, Object.assign({}, v)])) };
      e.preventDefault();
    });
    stage.addEventListener('pointermove', (e) => {
      const p = sel();
      if (!pts.has(e.pointerId) || !start || !usable(p)) return;
      pts.set(e.pointerId, { x: e.clientX, y: e.clientY });
      const t = S.target;
      const { w, h } = dims(p, t);
      const ids = Array.from(pts.keys());
      if (ids.length === 1) {
        const a = start.pts.get(ids[0]);
        const b = pts.get(ids[0]);
        if (!a) return;
        const r = PF.crop(start.st, p.W, p.H, w, h);
        const per = r.w / stage.clientWidth;
        p.st.ux = start.st.ux - ((b.x - a.x) * per) / r.W;
        p.st.uy = start.st.uy - ((b.y - a.y) * per) / r.H;
      } else if (ids.length >= 2) {
        const d = (m) => { const [u, v] = ids.slice(0, 2).map((k) => m.get(k)); return u && v ? Math.hypot(u.x - v.x, u.y - v.y) : 0; };
        const d0 = d(start.pts);
        if (d0 > 0) p.st.zoom = Math.min(4, Math.max(0.5, (start.st.zoom * d(pts)) / d0));
      }
      normalize(p);
      drawView();
    });
    const end = (e) => {
      if (!pts.has(e.pointerId)) return;
      pts.delete(e.pointerId);
      const p = sel();
      if (pts.size) {
        start = { st: Object.assign({}, p.st), pts: new Map(Array.from(pts, ([k, v]) => [k, Object.assign({}, v)])) };
      } else {
        start = null;
        if (p) changed(p);
      }
    };
    stage.addEventListener('pointerup', end);
    stage.addEventListener('pointercancel', end);
    stage.addEventListener('wheel', (e) => {
      const p = sel();
      if (!usable(p) || !S.target || S.target.id === 'original') return;
      e.preventDefault();
      p.st.zoom = Math.min(4, Math.max(0.5, p.st.zoom * Math.exp(-e.deltaY * 0.0015)));
      changed(p);
    }, { passive: false });
    stage.addEventListener('keydown', (e) => {
      const p = sel();
      if (!usable(p) || !S.target || S.target.id === 'original') return;
      const step = e.shiftKey ? 0.05 : 0.01;
      const k = e.key;
      if (k === 'ArrowLeft') p.st.ux -= step;
      else if (k === 'ArrowRight') p.st.ux += step;
      else if (k === 'ArrowUp') p.st.uy -= step;
      else if (k === 'ArrowDown') p.st.uy += step;
      else if (k === '+' || k === '=') p.st.zoom = Math.min(4, p.st.zoom * 1.05);
      else if (k === '-' || k === '_') p.st.zoom = Math.max(0.5, p.st.zoom / 1.05);
      else return;
      e.preventDefault();
      changed(p);
    });
    $('zoom').addEventListener('input', () => {
      const p = sel();
      if (!usable(p)) return;
      p.st.zoom = Number($('zoom').value) / 100;
      changed(p);
    });
    const turn = (d) => () => {
      const p = sel();
      if (!usable(p)) return;
      p.st = { rot: (p.st.rot + d) % 360, zoom: 1, ux: 0.5, uy: 0.5 };
      changed(p);
    };
    $('rotl').addEventListener('click', turn(270));
    $('rotr').addEventListener('click', turn(90));
    $('reset').addEventListener('click', () => {
      const p = sel();
      if (!usable(p)) return;
      p.st = { rot: p.st.rot, zoom: 1, ux: 0.5, uy: 0.5 };
      changed(p);
    });
    $('showguide').addEventListener('change', drawView);
    window.addEventListener('resize', drawView);
  })();

  // ---------------------------------------------------------------- fitting
  let timer = 0;
  let running = false;
  function schedule(ms) {
    clearTimeout(timer);
    timer = setTimeout(pump, ms);
  }
  async function fitOne(p, t) {
    const { w, h } = dims(p, t);
    const r = cropOf(p, t, w, h);
    await p.loading;
    if (p.error) throw new Error(p.error);
    return engine.fit({ pic: p.id, rot: p.st.rot, r, w, h, limit: t.limit, dpi: t.dpi, keep: t.id === 'original' });
  }
  async function pump() {
    if (running) return;
    running = true;
    try {
      for (;;) {
        const t = S.target;
        if (!t || S.mode !== 'fit') break;
        const s = sel();
        const p = usable(s) && !s.res ? s : S.photos.find((x) => usable(x) && !x.res);
        if (!p) break;
        const ver = p.ver;
        const gen = S.gen;
        p.busy = true;
        showResult();
        let res;
        try {
          res = await fitOne(p, t);
        } catch (e) {
          res = { error: e.message };
        }
        p.busy = false;
        if (ver === p.ver && gen === S.gen) {
          p.res = res;
          if (p.url) URL.revokeObjectURL(p.url);
          p.url = res.data ? URL.createObjectURL(new Blob([res.data], { type: 'image/jpeg' })) : null;
        }
        showResult();
      }
    } finally {
      running = false;
      document.body.dataset.fitIdle = String(S.photos.every((x) => !usable(x) || x.res));
    }
  }
  async function allDone() {
    for (let i = 0; i < 600; i++) {
      if (!running && S.photos.every((x) => !usable(x) || x.res)) return true;
      schedule(0);
      await new Promise((r) => setTimeout(r, 100));
    }
    return false;
  }

  function stat(dl, k, v, cls) {
    const dt = el('dt', null, k);
    const dd = el('dd', cls || null, v);
    dl.append(dt, dd);
  }
  function resultLine(p, t) {
    const r = p.res;
    if (!r) return p.busy ? '맞추는 중…' : '기다리는 중';
    if (r.error) return '실패: ' + r.error;
    const ok = r.fits ? '' : ' · 상한 넘음';
    return r.w + '×' + r.h + ' · ' + PF.kbText(r.data.length) + ' · 화질 ' + r.q + ok;
  }
  function showResult() {
    const p = sel();
    const t = S.target;
    const dl = $('stats');
    dl.textContent = '';
    $('save').disabled = true;
    $('out').hidden = true;
    document.body.dataset.fitIdle = String(S.photos.every((x) => !usable(x) || x.res));
    if (!usable(p) || !t) {
      setStatus('fit-status', p && p.error ? p.error : '', 'warn');
      renderFitList();
      return;
    }
    const r = p.res;
    if (!r) {
      setStatus('fit-status', '맞추는 중…');
    } else if (r.error) {
      setStatus('fit-status', '만들지 못했어요: ' + r.error, 'warn');
    } else {
      $('out').src = p.url;
      $('out').hidden = false;
      $('save').disabled = false;
      const m = r.meta;
      stat(dl, '크기', r.w + '×' + r.h + '픽셀' + (t.cm && t.id !== 'original' ? ' · ' + t.cm + 'cm' : '') + (t.dpi ? ' (' + t.dpi + 'DPI)' : ''));
      const size = r.data.length;
      stat(dl, '용량', PF.kbText(size) + ' (' + num(size) + '바이트)' + (t.kb ? (r.fits ? ' · ' + t.kb + 'KB 이하 ✓' : ' · ' + t.kb + 'KB 넘음') : ''), r.fits ? 'ok' : 'warn');
      stat(dl, '화질', r.q + ' / 95' + (r.q < 40 ? ' · 많이 낮아요' : ''), r.q < 40 ? 'warn' : null);
      stat(dl, '사진 정보', m.clean ? '위치정보·촬영정보 없음 (결과 파일을 다시 읽어 확인함)' : '정보가 남아 있어요', m.clean ? 'ok' : 'warn');
      if (p.summary && p.summary.gps) stat(dl, '원본', '원본의 위치정보는 결과에 들어가지 않았어요', 'ok');
      let msg = '';
      let cls = 'ok';
      if (!r.fits) {
        msg = '화질을 가장 낮춰도 ' + PF.kbText(size) + '예요. 용량 상한을 늘리거나 더 작은 규격을 고르세요.';
        cls = 'warn';
      } else if (t.id === 'original' && r.rounds > 1) {
        msg = '상한에 맞추려고 사진을 ' + r.w + '×' + r.h + '로 줄였어요.';
      } else {
        msg = '준비됐어요. ' + r.encodes + '번 압축해 상한 안에서 가장 좋은 화질을 골랐어요.';
      }
      setStatus('fit-status', msg, cls);
    }
    renderFitList();
  }
  function renderFitList() {
    const box = $('fit-list');
    const n = S.photos.length;
    $('saveall').hidden = n < 2;
    $('saveall').disabled = !S.photos.some(usable);
    box.hidden = n < 2;
    if (n < 2) return;
    box.textContent = '';
    const t = S.target;
    S.photos.forEach((p, i) => {
      const row = el('div', 'row' + (i === S.sel ? ' on' : ''));
      row.append(thumb(p));
      const info = el('div', 'rowinfo');
      info.append(el('b', null, p.name), el('span', p.res && p.res.fits ? 'ok' : 'muted', p.error ? p.error : t ? resultLine(p, t) : ''));
      row.append(info);
      if (usable(p)) {
        const pick = el('button', 'link', i === S.sel ? '편집 중' : '위치 맞추기');
        pick.type = 'button';
        pick.disabled = i === S.sel;
        pick.addEventListener('click', () => select(i));
        const get = el('button', null, '받기');
        get.type = 'button';
        get.disabled = !(p.res && p.res.data);
        get.addEventListener('click', () => saveOne(p));
        row.append(pick, get);
      }
      box.append(row);
    });
  }
  function select(i) {
    S.sel = i;
    refresh();
    schedule(0);
  }
  async function saveOne(p) {
    const t = S.target;
    if (!p || !p.res || !p.res.data || !t) return;
    await saveFile(PF.outName(p.name, t, p.res.w, p.res.h), p.res.data, 'image/jpeg', 'fit-status');
  }
  $('save').addEventListener('click', () => saveOne(sel()));
  $('saveall').addEventListener('click', async () => {
    setStatus('fit-status', '모든 사진을 맞추는 중…');
    if (!(await allDone())) return;
    const t = S.target;
    const done = S.photos.filter((p) => p.res && p.res.data);
    const files = done.map((p) => [PF.outName(p.name, t, p.res.w, p.res.h), p.res.data.length]);
    const all = new Uint8Array(files.reduce((a, f) => a + f[1], 0));
    let at = 0;
    for (const p of done) {
      all.set(p.res.data, at);
      at += p.res.data.length;
    }
    const z = engine.call('zip', all, { files });
    if (z.meta.error) {
      setStatus('fit-status', z.meta.message, 'warn');
      return;
    }
    const ok = await saveFile('증명사진_' + PF.short(t) + '_' + done.length + '장.zip', z.data, 'application/zip', 'fit-status');
    if (ok) setStatus('fit-status', done.length + '장을 ZIP 하나로 받았어요.', 'ok');
  });

  // ---------------------------------------------------------------- clean mode
  const KIND = {
    exif: '촬영 정보(EXIF)', xmp: '편집 정보(XMP)', iptc: '설명·저작권(IPTC)', comment: '메모',
    mpf: '보조 이미지 목록', trailer: '사진 뒤에 붙은 데이터', other: '기타 정보', icc: '색 프로필',
  };
  function cleanName(p, fmt) {
    const e = fmt === 'jpeg' ? 'jpg' : fmt;
    return PF.stem(p.name) + (S.cmode === 'all' ? '_정보삭제.' : '_위치정보삭제.') + e;
  }
  function runClean() {
    const dpi = $('cdpion').checked ? Number($('cdpi2').value) || 0 : 0;
    for (const p of S.photos) {
      if (!p.bytes || (p.error && !p.summary)) continue;
      if (p.summary && !p.summary.editable) {
        p.clean = { meta: { error: 'unsupported', message: p.heic ? HEIC_TEXT : '이 형식은 정리할 수 없어요.' } };
        continue;
      }
      p.clean = engine.call('clean', p.bytes, { mode: S.cmode, dpi });
    }
    renderClean();
  }
  function renderClean() {
    const box = $('clean-list');
    box.textContent = '';
    let ok = 0;
    for (const p of S.photos) {
      const row = el('div', 'row');
      row.append(thumb(p));
      const info = el('div', 'rowinfo');
      info.append(el('b', null, p.name));
      const c = p.clean;
      if (!c || c.meta.error) {
        info.append(el('span', 'warn', c ? c.meta.message : p.error || ''));
        row.append(info);
        box.append(row);
        continue;
      }
      const m = c.meta;
      ok++;
      const b = m.before;
      const a = m.after;
      const facts = el('ul', 'facts');
      const li = (text, cls) => facts.append(el('li', cls, text));
      li(b.gps ? (a.gps ? '위치정보가 남아 있어요' : '위치정보 지움 ✓') : '위치정보 없음 (원래 없었어요)', a.gps ? 'warn' : 'ok');
      if (S.cmode === 'all') li(b.exif || b.xmp || b.iptc || b.comment ? '촬영 날짜·기기·설명 지움 ✓' : '촬영정보 없음', 'ok');
      else if (a.exif) li('촬영 날짜·기기·방향은 남겼어요', 'muted');
      li(m.pixels_same ? '그림 데이터가 원본과 바이트 단위로 같아요 (화질 그대로) ✓' : '그림 데이터가 달라졌어요', m.pixels_same ? 'ok' : 'warn');
      li(PF.kbText(m.size_before) + ' → ' + PF.kbText(m.size_after) + (a.dpi ? ' · ' + a.dpi + 'DPI' : ''), 'muted');
      info.append(facts);
      if (m.removed.length || m.edited.length) {
        const d = el('details', 'small');
        d.append(el('summary', null, '지운 부분 ' + m.removed.length + '곳' + (m.edited.length ? ', 고친 부분 ' + m.edited.length + '곳' : '')));
        const ul = el('ul');
        for (const [k, id, len] of m.removed) ul.append(el('li', null, (KIND[k] || k) + ' · ' + id + ' · ' + num(len) + '바이트'));
        for (const [k, id, len] of m.edited) ul.append(el('li', null, (KIND[k] || k) + ' · ' + id + ' · ' + num(len) + '바이트 (위치 부분만 0으로 지움)'));
        d.append(ul);
        info.append(d);
      }
      row.append(info);
      const get = el('button', 'primary', '받기');
      get.type = 'button';
      get.addEventListener('click', () => saveFile(cleanName(p, b.format), c.data, 'image/' + b.format, 'clean-status'));
      row.append(get);
      box.append(row);
    }
    $('cleanall').disabled = ok === 0;
    setStatus('clean-status', S.photos.length ? ok + '장 정리했어요.' : '먼저 사진을 넣으세요.', ok ? 'ok' : null);
  }
  document.querySelectorAll('input[name="cmode"]').forEach((r) => r.addEventListener('change', () => {
    S.cmode = document.querySelector('input[name="cmode"]:checked').value;
    runClean();
  }));
  $('cdpion').addEventListener('change', () => {
    $('cdpi2').disabled = !$('cdpion').checked;
    runClean();
  });
  $('cdpi2').addEventListener('change', runClean);
  $('cleanall').addEventListener('click', async () => {
    const done = S.photos.filter((p) => p.clean && !p.clean.meta.error);
    const files = done.map((p) => [cleanName(p, p.clean.meta.before.format), p.clean.data.length]);
    const all = new Uint8Array(files.reduce((a, f) => a + f[1], 0));
    let at = 0;
    for (const p of done) {
      all.set(p.clean.data, at);
      at += p.clean.data.length;
    }
    const z = engine.call('zip', all, { files });
    if (z.meta.error) return setStatus('clean-status', z.meta.message, 'warn');
    const ok = await saveFile('위치정보삭제_' + done.length + '장.zip', z.data, 'application/zip', 'clean-status');
    if (ok) setStatus('clean-status', done.length + '장을 ZIP 하나로 받았어요.', 'ok');
  });

  // ---------------------------------------------------------------- layout
  function renderPhotos() {
    const box = $('photos');
    box.hidden = !S.photos.length;
    box.textContent = '';
    S.photos.forEach((p, i) => {
      const item = el('div', 'photo' + (i === S.sel && S.mode === 'fit' ? ' on' : '') + (p.error ? ' err' : ''));
      item.setAttribute('role', 'option');
      item.setAttribute('aria-selected', String(i === S.sel));
      const b = el('button', 'pick');
      b.type = 'button';
      b.title = p.name;
      b.append(thumb(p));
      const [txt, cls] = badge(p);
      if (txt) b.append(el('span', 'badge ' + cls, txt));
      b.append(el('span', 'pname', p.name));
      b.addEventListener('click', () => { if (usable(p)) select(i); });
      const x = el('button', 'x', '×');
      x.type = 'button';
      x.setAttribute('aria-label', p.name + ' 빼기');
      x.addEventListener('click', () => removePhoto(i));
      item.append(b, x);
      box.append(item);
    });
  }
  function refresh() {
    renderPhotos();
    const fit = S.mode === 'fit';
    $('panel-fit').hidden = !fit;
    $('panel-clean').hidden = fit;
    $('tab-fit').setAttribute('aria-selected', String(fit));
    $('tab-clean').setAttribute('aria-selected', String(!fit));
    $('drop-hint').textContent = fit
      ? 'JPG·PNG·WebP. 여러 장을 한 번에 넣으면 같은 규격으로 모두 맞추고 ZIP으로 받아요.'
      : 'JPG·PNG·WebP. 사진은 다시 압축하지 않고 정보 부분만 빼요. 여러 장은 ZIP으로 받아요.';
    if (fit) {
      $('step-crop').hidden = !S.photos.some(usable);
      drawView();
      showResult();
    } else {
      runClean();
    }
  }
  function setMode(m) {
    S.mode = m;
    refresh();
    schedule(0);
  }
  $('tab-fit').addEventListener('click', () => setMode('fit'));
  $('tab-clean').addEventListener('click', () => setMode('clean'));

  // ---------------------------------------------------------------- input
  const drop = $('drop');
  $('pick').addEventListener('click', (e) => { e.stopPropagation(); $('file').click(); });
  drop.addEventListener('click', (e) => { if (e.target === drop) $('file').click(); });
  drop.addEventListener('keydown', (e) => { if ((e.key === 'Enter' || e.key === ' ') && e.target === drop) { e.preventDefault(); $('file').click(); } });
  $('file').addEventListener('change', () => {
    const f = Array.from($('file').files); // the list empties when the input is reset
    $('file').value = '';
    addFiles(f);
  });
  ['dragenter', 'dragover'].forEach((t) => drop.addEventListener(t, (e) => { e.preventDefault(); drop.classList.add('over'); }));
  ['dragleave', 'drop'].forEach((t) => drop.addEventListener(t, (e) => { e.preventDefault(); drop.classList.remove('over'); }));
  drop.addEventListener('drop', (e) => addFiles(Array.from(e.dataTransfer.files)));
  document.addEventListener('paste', (e) => {
    const f = e.clipboardData && Array.from(e.clipboardData.files || []).filter((x) => /^image\//.test(x.type));
    if (f && f.length) addFiles(f.map((x, i) => (x.name ? x : new File([x], '붙여넣은사진' + (i + 1) + '.png', { type: x.type }))));
  });
  $('sample').addEventListener('click', async () => addFiles([await makeSample()]));
  $('kb').addEventListener('input', () => { S.kb = $('kb').value; retarget(); });
  $('kbchips').addEventListener('click', (e) => {
    const b = e.target.closest('button');
    if (!b) return;
    S.kb = b.dataset.kb;
    $('kb').value = S.kb === '0' ? '0' : S.kb;
    retarget();
  });
  ['cw', 'ch', 'cdpi'].forEach((id) => $(id).addEventListener('input', retarget));
  $('cunit').addEventListener('change', () => {
    const px = $('cunit').value === 'px';
    $('cw').value = px ? '413' : '3.5';
    $('ch').value = px ? '531' : '4.5';
    retarget();
  });

  // ---------------------------------------------------------------- start
  engine.ready.then(() => {
    S.specs = engine.call('specs', null, {}).meta.specs;
    buildSpecs();
    retarget();
    document.body.dataset.engine = engine.mode;
  }).catch((e) => {
    setStatus('drop-status', '이 브라우저에서는 엔진을 시작하지 못했어요: ' + e.message, 'warn');
  });
  // for the tests: the page's engine, file input and state
  window.photofit = { engine, S, addFiles, makeSample, allDone };
})();
