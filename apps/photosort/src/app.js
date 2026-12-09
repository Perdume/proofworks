// 사진 정리 (photosort) web app. The engine is the photosort WebAssembly module
// (Rust crates photosort + jpegmeta + zipkit), run in a Web Worker that reads
// the dropped files itself. The browser only decodes photos small (72x72 grey)
// for the similar-photo fingerprint and for the thumbnails of the sets it
// shows. The ZIP is the engine's records around the original File objects, so
// the browser streams the files from disk while saving. Nothing leaves the
// browser: there is no network code in this file.
'use strict';
(function () {
  const $ = (id) => document.getElementById(id);
  const SIDE = 72;
  const ZONE = -new Date().getTimezoneOffset();
  const PAGE_ROWS = 200;
  const PAGE_GROUPS = 30;
  const MB = 1000000;

  // ---------------------------------------------------------------- engine
  function wasmBytes() {
    const s = atob(PHOTOSORT_WASM_B64);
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
          '\nlet call;self.onmessage=async(e)=>{const m=e.data;if(m.wasm){try{const r=await WebAssembly.instantiate(m.wasm,{});call=photosortGlue(r.instance);self.postMessage({ready:true});}catch(err){self.postMessage({ready:false,error:String(err)});}return;}' +
          'try{if(m.file){const r=await photosortScan(call,m.file,m.opts);self.postMessage({id:m.id,meta:r});return;}const r=call(m.op,m.bytes,m.opts);self.postMessage({id:m.id,meta:r.meta,data:r.data},[r.data.buffer]);}catch(err){self.postMessage({id:m.id,error:String(err)});}};';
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
        direct = photosortGlue(r.instance);
      }
    })();
    function send(msg) {
      const id = ++seq;
      return new Promise((resolve, reject) => {
        pending.set(id, { resolve, reject });
        worker.postMessage({ ...msg, id });
      });
    }
    return {
      ready,
      get mode() { return worker ? 'worker' : direct ? 'page' : 'starting'; },
      async call(op, bytes, opts) {
        await ready;
        if (direct) return direct(op, bytes, opts);
        return send({ op, bytes, opts });
      },
      async scan(file, opts) {
        await ready;
        if (direct) return photosortScan(direct, file, opts);
        return (await send({ file, opts })).meta;
      },
    };
  })();

  // ---------------------------------------------------------------- state
  const S = {
    items: [],      // {file, path, size, mtime, info, sha256, crc32, dhash, pixels, keep, error}
    keys: new Set(), // path|size|mtime of files already in
    plan: null,     // engine plan meta
    csv: null,      // 정리 목록.csv bytes
    rows: PAGE_ROWS,
    groups: PAGE_GROUPS,
    thumbs: new Map(),
    busy: false,
  };
  window.photosortState = S; // read by the browser test

  const SOURCE = {
    exif: ['사진 정보', 'meta'], xmp: ['사진 정보', 'meta'],
    quicktime: ['동영상 정보', 'meta'], userdata: ['동영상 정보', 'meta'], mvhd: ['동영상 정보', 'meta'],
    name: ['파일 이름', 'name'], modified: ['수정한 시각', 'guess'],
  };
  const DECODE = new Set(['jpeg', 'png', 'webp', 'gif', 'bmp', 'avif', 'heic']);

  function fmtBytes(n) {
    if (n < 1000) return n + ' B';
    if (n < MB) return (n / 1000).toFixed(0) + ' KB';
    if (n < 1000 * MB) return (n / MB).toFixed(n < 10 * MB ? 1 : 0) + ' MB';
    return (n / 1000 / MB).toFixed(2) + ' GB';
  }
  const esc = (s) => String(s).replace(/[&<>"]/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' }[c]));
  const baseName = (p) => p.slice(p.lastIndexOf('/') + 1);
  const dirName = (p) => p.slice(0, p.lastIndexOf('/') + 1);

  // ---------------------------------------------------------------- input
  async function entriesOf(entry, out) {
    if (entry.isFile) {
      const f = await new Promise((res, rej) => entry.file(res, rej));
      out.push({ file: f, path: entry.fullPath.replace(/^\/+/, '') });
    } else if (entry.isDirectory) {
      const reader = entry.createReader();
      for (;;) {
        const batch = await new Promise((res, rej) => reader.readEntries(res, rej));
        if (!batch.length) break;
        for (const e of batch) await entriesOf(e, out);
      }
    }
  }

  async function fromDrop(dt) {
    const out = [];
    const items = [...(dt.items || [])].filter((i) => i.kind === 'file');
    const entries = items.map((i) => (i.webkitGetAsEntry ? i.webkitGetAsEntry() : null));
    if (entries.length && entries.every(Boolean)) {
      for (const e of entries) await entriesOf(e, out);
    } else {
      for (const f of dt.files) out.push({ file: f, path: f.name });
    }
    return out;
  }

  function hidden(path) {
    return path.split('/').some((p) => p.startsWith('.')) || /(^|\/)(Thumbs\.db|desktop\.ini)$/i.test(path);
  }

  async function add(list) {
    if (S.busy) return;
    const fresh = [];
    for (const x of list) {
      const key = x.path + '|' + x.file.size + '|' + x.file.lastModified;
      if (hidden(x.path) || S.keys.has(key)) continue;
      S.keys.add(key);
      fresh.push({ file: x.file, path: x.path, size: x.file.size, mtime: x.file.lastModified, keep: null });
    }
    if (!fresh.length) return;
    S.busy = true;
    $('reading').hidden = false;
    const total = fresh.length;
    let done = 0;
    const tick = () => {
      $('reading-text').textContent = `${total}개 중 ${done}개 읽음`;
      $('bar').style.width = (100 * done / total) + '%';
    };
    tick();
    let next = 0;
    async function lane() {
      while (next < fresh.length) {
        const it = fresh[next++];
        await scanOne(it);
        done++;
        tick();
      }
    }
    await Promise.all([lane(), lane(), lane()]);
    S.items.push(...fresh);
    // a stable order: what was dropped, by path
    S.items.sort((a, b) => (a.path < b.path ? -1 : a.path > b.path ? 1 : 0));
    $('reading-text').textContent = `${S.items.length}개를 읽었어요.`;
    S.busy = false;
    await replan();
  }

  async function scanOne(it) {
    try {
      const r = await engine.scan(it.file, { name: it.path, mtime: it.mtime, zone: ZONE });
      it.info = r.info;
      it.sha256 = r.hash.sha256;
      it.crc32 = r.hash.crc32;
      it.pixels = (r.info.width || 0) * (r.info.height || 0);
    } catch (e) {
      it.error = String(e && e.message || e);
      it.info = { kind: 'other', format: '', ext: '', when: null, camera: null };
      return;
    }
    if (it.info.kind === 'photo' && DECODE.has(it.info.format)) {
      try {
        const g = await gray(it.file);
        it.dhash = (await engine.call('dhash', g.bytes, {})).meta.dhash;
        if (!it.pixels) it.pixels = g.pixels;
      } catch (e) {
        it.dhash = null; // the browser cannot decode it (HEIC outside Safari, damaged file)
      }
    }
  }

  // The photo as shown (EXIF orientation applied), squeezed to 72x72, grey.
  async function gray(blob) {
    let bm;
    let pixels = 0;
    try {
      bm = await createImageBitmap(blob, { imageOrientation: 'from-image', resizeWidth: SIDE, resizeHeight: SIDE, resizeQuality: 'high' });
    } catch (e) {
      const full = await createImageBitmap(blob);
      pixels = full.width * full.height;
      bm = full;
    }
    const c = document.createElement('canvas');
    c.width = SIDE;
    c.height = SIDE;
    const x = c.getContext('2d', { willReadFrequently: true });
    x.imageSmoothingQuality = 'high';
    x.drawImage(bm, 0, 0, SIDE, SIDE);
    if (bm.close) bm.close();
    const d = x.getImageData(0, 0, SIDE, SIDE).data;
    const g = new Uint8Array(SIDE * SIDE);
    for (let i = 0; i < g.length; i++) {
      // ITU-R 601 luma, rounded the way Pillow's convert('L') does
      g[i] = (d[4 * i] * 19595 + d[4 * i + 1] * 38470 + d[4 * i + 2] * 7471 + 0x8000) >> 16;
    }
    return { bytes: g, pixels };
  }

  // ---------------------------------------------------------------- plan
  function opt(name) {
    return document.querySelector(`input[name=${name}]:checked`).value;
  }

  async function replan() {
    if (!S.items.length) return;
    const near = opt('near');
    const items = S.items.map((it) => {
      const o = {
        path: it.path, size: it.size, sha256: it.sha256 || '', kind: it.info.kind, ext: it.info.ext,
        when: it.info.when, pixels: it.pixels || 0,
      };
      if (it.info.camera) o.camera = it.info.camera;
      if (it.keep !== null) o.keep = it.keep;
      if (it.dhash) o.dhash = it.dhash;
      return o;
    });
    const r = await engine.call('plan', new Uint8Array(0), {
      items, folders: opt('folders'), identical: opt('identical'), near: near === 'off' ? null : Number(near),
    });
    if (r.meta.error) throw new Error(r.meta.message);
    S.plan = r.meta;
    S.csv = r.data;
    render();
  }

  // ---------------------------------------------------------------- render
  function sourceOf(it) {
    const w = it.info.when;
    if (!w) return ['날짜 없음', 'guess', ''];
    const [label, cls] = SOURCE[w.source] || ['?', 'guess'];
    return [label, cls, w.at];
  }

  function reason(i) {
    const p = S.plan.items[i];
    const it = S.items[i];
    if (it.error) return '읽지 못해서 빼요';
    switch (p.why) {
      case 'identical': return `똑같은 파일이라 빼요 (${esc(S.items[p.of].path)})`;
      case 'left_out': return '직접 뺐어요';
      case 'not_media': return '사진·동영상이 아니라 빼요';
      default: return '';
    }
  }

  function render() {
    const P = S.plan;
    $('step-plan').hidden = false;
    $('step-save').hidden = false;
    const n = { photo: 0, video: 0 };
    let bytes = 0;
    P.items.forEach((p, i) => {
      if (p.path) {
        n[S.items[i].info.kind]++;
        bytes += S.items[i].size;
      }
    });
    const c = P.counts;
    const parts = [`사진 <b>${n.photo}장</b>, 동영상 <b>${n.video}개</b>를 정리해요.`];
    if (c.identical) parts.push(`똑같은 파일 ${c.identical}개는 빼요.`);
    if (c.not_media) parts.push(`사진·동영상이 아닌 파일 ${c.not_media}개는 넣지 않아요.`);
    if (P.near.length) parts.push(`비슷한 사진 ${P.near.length}묶음은 아래에서 골라 주세요.`);
    $('summary').innerHTML = parts.join(' ');
    const by = c.by_source;
    const chip = (label, cls, k) => (k ? `<li class="badge ${cls}">${label} ${k}</li>` : '');
    $('sources').innerHTML =
      chip('사진·동영상 정보', 'meta', (by.exif || 0) + (by.xmp || 0) + (by.quicktime || 0) + (by.userdata || 0) + (by.mvhd || 0)) +
      chip('파일 이름', 'name', by.name || 0) +
      chip('수정한 시각', 'guess', by.modified || 0) +
      chip('날짜 없음', 'guess', by.none || 0);
    renderRows();
    renderGroups();
    const dupNum = P.identical.length || P.near.length;
    $('step-dups').hidden = !dupNum;
    $('save-num').textContent = dupNum ? '4' : '3';
    $('save-summary').innerHTML = `사진·동영상 <b>${n.photo + n.video}개</b>, ${fmtBytes(bytes)}를 zip 하나로 받아요. 원본 파일은 그대로 있어요.`;
    if (!$('zipname').value) {
      const d = new Date();
      $('zipname').value = `사진 정리 ${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, '0')}-${String(d.getDate()).padStart(2, '0')}.zip`;
    }
    $('to-folder').hidden = !(typeof window.showDirectoryPicker === 'function' && window.top === window);
  }

  function visibleRows() {
    const f = $('filter').value;
    const out = [];
    S.plan.items.forEach((p, i) => {
      const w = S.items[i].info.when;
      if (f === 'guess' && !(p.path && (!w || w.source === 'name' || w.source === 'modified'))) return;
      if (f === 'out' && p.path) return;
      out.push(i);
    });
    return out;
  }

  function renderRows() {
    const idx = visibleRows();
    const html = [];
    for (const i of idx.slice(0, S.rows)) {
      const p = S.plan.items[i];
      const it = S.items[i];
      const [label, cls, at] = sourceOf(it);
      const to = p.path ? esc(p.path) : reason(i);
      html.push(`<tr data-i="${i}"${p.path ? '' : ' class="out"'}><td class="from">${esc(dirName(it.path))}<b>${esc(baseName(it.path))}</b></td>` +
        `<td class="arrow" aria-hidden="true">→</td><td class="to">${to}</td>` +
        `<td>${p.path ? `<span class="badge ${cls}" title="${esc(at)}">${label}</span>` : ''}</td></tr>`);
    }
    $('rows').innerHTML = html.join('');
    $('shown').textContent = idx.length > S.rows ? `${idx.length}개 중 ${S.rows}개` : `${idx.length}개`;
    $('more-rows').hidden = idx.length <= S.rows;
  }

  function card(i, group) {
    const it = S.items[i];
    const p = S.plan.items[i];
    const on = !!p.path;
    const [label] = sourceOf(it);
    const at = it.info.when ? it.info.when.at : '';
    const px = it.pixels ? ` · ${Math.round(it.pixels / 1e5) / 10}MP` : '';
    return `<li data-i="${i}"${on ? '' : ' class="off"'}><div class="pic"><span class="ph">${it.info.kind === 'video' ? '동영상' : '미리보기 없음'}</span></div>` +
      `<span class="nm" title="${esc(it.path)}">${esc(baseName(it.path))}</span>` +
      `<span class="sub">${esc(dirName(it.path)) || '&nbsp;'}</span>` +
      `<span class="sub">${esc(at)} (${label})${px} · ${fmtBytes(it.size)}</span>` +
      `<label><input type="checkbox" data-keep="${i}"${on ? ' checked' : ''}> 넣기 ${p.best ? '<span class="badge best">추천</span>' : ''}</label></li>`;
  }

  function renderGroups() {
    const P = S.plan;
    const id = [];
    if (P.identical.length) {
      id.push(`<div class="group"><h3>똑같은 파일 ${P.identical.length}묶음 <span class="muted">내용이 한 바이트도 다르지 않은 사본이에요</span></h3><ul class="idlist">`);
      for (const g of P.identical.slice(0, S.groups * 4)) {
        id.push('<li><span>');
        id.push(g.map((i) => `<label><input type="checkbox" data-keep="${i}"${P.items[i].path ? ' checked' : ''}> ${esc(S.items[i].path)}</label>`).join(' · '));
        id.push('</span></li>');
      }
      id.push('</ul></div>');
    }
    $('identical').innerHTML = id.join('');
    const nr = [];
    P.near.slice(0, S.groups).forEach((g, k) => {
      nr.push(`<div class="group" data-near="${k}"><h3>비슷한 사진 ${k + 1} <span class="muted">${g.length}장</span><span class="spacer"></span>` +
        `<button type="button" data-best="${k}">추천만 넣기</button><button type="button" data-all="${k}">모두 넣기</button></h3><ul class="cards">`);
      nr.push(g.map((i) => card(i)).join(''));
      nr.push('</ul></div>');
    });
    if (P.near.length > S.groups) nr.push(`<button type="button" id="more-groups">비슷한 사진 묶음 더 보기 (${P.near.length - S.groups}개 더)</button>`);
    $('near').innerHTML = nr.join('');
    for (const li of $('near').querySelectorAll('li[data-i]')) thumbInto(li);
  }

  async function thumbInto(li) {
    const i = Number(li.dataset.i);
    const it = S.items[i];
    if (it.info.kind !== 'photo' || !DECODE.has(it.info.format)) return;
    let url = S.thumbs.get(i);
    if (!url) {
      try {
        const bm = await createImageBitmap(it.file, { imageOrientation: 'from-image', resizeHeight: 240, resizeQuality: 'medium' });
        const c = document.createElement('canvas');
        c.width = bm.width;
        c.height = bm.height;
        c.getContext('2d').drawImage(bm, 0, 0);
        if (bm.close) bm.close();
        const blob = await new Promise((res) => c.toBlob(res, 'image/jpeg', 0.8));
        url = URL.createObjectURL(blob);
        S.thumbs.set(i, url);
      } catch (e) {
        return;
      }
    }
    const pic = li.querySelector('.pic');
    if (pic) pic.innerHTML = `<img alt="" src="${url}">`;
  }

  // ---------------------------------------------------------------- save
  const downloadsP = window.claude && typeof window.claude.use === 'function'
    ? Promise.resolve(window.claude.use('downloads')).catch(() => null)
    : Promise.resolve(null);

  function unixOf(when) {
    const m = /^(\d{4})-(\d\d)-(\d\d) (\d\d):(\d\d):(\d\d)$/.exec(when.at);
    const t = Date.UTC(+m[1], +m[2] - 1, +m[3], +m[4], +m[5], +m[6]) / 1000;
    return t - (when.offset !== undefined ? when.offset : ZONE) * 60;
  }

  function order() {
    const o = [];
    S.plan.items.forEach((p, i) => { if (p.path) o.push(i); });
    return o.sort((a, b) => (S.plan.items[a].path < S.plan.items[b].path ? -1 : 1));
  }

  function changed() {
    return S.items.filter((it) => it.file.size !== it.size || it.file.lastModified !== it.mtime).map((it) => it.path);
  }

  async function zipBlob() {
    const idx = order();
    const members = idx.map((i) => {
      const it = S.items[i];
      const m = { name: S.plan.items[i].path, size: it.size, crc32: it.crc32 };
      if (it.info.when) {
        m.at = it.info.when.at;
        m.unix = unixOf(it.info.when);
      }
      return m;
    });
    const r = await engine.call('zip', S.csv, { members });
    if (r.meta.error) throw new Error(r.meta.message);
    const parts = [];
    let at = 0;
    idx.forEach((i, k) => {
      parts.push(r.data.subarray(at, at + r.meta.headers[k]));
      at += r.meta.headers[k];
      parts.push(S.items[i].file);
    });
    parts.push(r.data.subarray(at));
    return new Blob(parts, { type: 'application/zip' });
  }

  async function save() {
    const st = $('dl-status');
    const moved = changed();
    if (moved.length) {
      st.textContent = `읽은 뒤에 바뀐 파일이 있어요(${moved[0]} 등). '다른 폴더로 다시 하기'로 다시 넣어 주세요.`;
      st.className = 'status warn';
      return;
    }
    let name = ($('zipname').value || '사진 정리.zip').trim().replace(/[\\/:*?"<>|]/g, '_');
    if (!/\.zip$/i.test(name)) name += '.zip';
    st.textContent = 'zip을 만드는 중…';
    st.className = 'status';
    const blob = await zipBlob();
    const dl = await Promise.race([downloadsP, new Promise((res) => setTimeout(() => res(null), 1500))]);
    if (dl && typeof dl.save === 'function') {
      try {
        await dl.save({ filename: name, data: blob });
        st.textContent = '저장했어요.';
        st.className = 'status ok';
      } catch (e) {
        const code = e && e.code;
        st.textContent = code === 'declined' ? '저장을 취소했어요.'
          : code === 'rate_limited' ? '저장 창이 이미 열려 있어요. 잠시 뒤 다시 눌러 주세요.'
          : '이 화면에서는 저장하지 못했어요. 단독판(photosort.html)을 내려받아 열면 바로 저장돼요.';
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
    setTimeout(() => URL.revokeObjectURL(url), 60000);
    st.textContent = `${fmtBytes(blob.size)} zip을 내려받았어요.`;
    st.className = 'status ok';
  }

  // Chrome and Edge: write the copies straight into a folder the person picks.
  async function toFolder() {
    const st = $('dl-status');
    const moved = changed();
    if (moved.length) {
      st.textContent = `읽은 뒤에 바뀐 파일이 있어요(${moved[0]} 등). 다시 넣어 주세요.`;
      st.className = 'status warn';
      return;
    }
    let root;
    try {
      root = await window.showDirectoryPicker({ mode: 'readwrite' });
    } catch (e) {
      return;
    }
    let wrote = 0;
    let skipped = 0;
    const idx = order();
    const dirs = new Map([['', root]]);
    async function dirFor(path) {
      const parts = path.split('/').slice(0, -1);
      let key = '';
      let d = root;
      for (const p of parts) {
        key += p + '/';
        if (!dirs.has(key)) dirs.set(key, await d.getDirectoryHandle(p, { create: true }));
        d = dirs.get(key);
      }
      return d;
    }
    async function exists(d, name) {
      try {
        await d.getFileHandle(name);
        return true;
      } catch (e) {
        return false;
      }
    }
    async function write(path, data) {
      const d = await dirFor(path);
      const name = baseName(path);
      if (await exists(d, name)) {
        skipped++;
        return;
      }
      const h = await d.getFileHandle(name, { create: true });
      const w = await h.createWritable();
      await w.write(data);
      await w.close();
      wrote++;
    }
    for (const [k, i] of idx.entries()) {
      st.textContent = `${idx.length}개 중 ${k + 1}개 쓰는 중…`;
      await write(S.plan.items[i].path, S.items[i].file);
    }
    await write('정리 목록.csv', new Blob([S.csv], { type: 'text/csv' }));
    st.textContent = `${wrote}개를 썼어요.` + (skipped ? ` 같은 이름이 이미 있는 ${skipped}개는 덮어쓰지 않고 건너뛰었어요.` : '');
    st.className = skipped ? 'status warn' : 'status ok';
  }

  // ---------------------------------------------------------------- sample
  function rng(seed) {
    let s = seed >>> 0 || 1;
    return () => {
      s ^= s << 13; s >>>= 0;
      s ^= s >>> 17;
      s ^= s << 5; s >>>= 0;
      return s / 4294967296;
    };
  }
  function scene(seed, w, h) {
    const r = rng(seed * 2654435761);
    const c = document.createElement('canvas');
    c.width = w;
    c.height = h;
    const x = c.getContext('2d');
    const col = () => `rgb(${(r() * 256) | 0},${(r() * 256) | 0},${(r() * 256) | 0})`;
    const g = x.createLinearGradient(0, 0, 0, h);
    g.addColorStop(0, col());
    g.addColorStop(1, col());
    x.fillStyle = g;
    x.fillRect(0, 0, w, h);
    for (let k = 0; k < 14; k++) {
      x.fillStyle = col();
      const x0 = r() * w - 40, y0 = r() * h - 40, ww = 30 + r() * w / 2, hh = 30 + r() * h / 2;
      if (r() < 0.5) {
        x.beginPath();
        x.ellipse(x0 + ww / 2, y0 + hh / 2, ww / 2, hh / 2, 0, 0, 2 * Math.PI);
        x.fill();
      } else {
        x.fillRect(x0, y0, ww, hh);
      }
    }
    return c;
  }
  function turned(c) {
    const o = document.createElement('canvas');
    o.width = c.height;
    o.height = c.width;
    const x = o.getContext('2d');
    x.translate(o.width / 2, o.height / 2);
    x.rotate(-Math.PI / 2);
    x.drawImage(c, -c.width / 2, -c.height / 2);
    return o;
  }
  function scaled(c, s) {
    const o = document.createElement('canvas');
    o.width = Math.round(c.width * s);
    o.height = Math.round(c.height * s);
    const x = o.getContext('2d');
    x.imageSmoothingQuality = 'high';
    x.drawImage(c, 0, 0, o.width, o.height);
    return o;
  }
  // a little-endian EXIF block: IFD0 (Make, Model, Orientation) and an Exif IFD
  function exifBlock(t) {
    const ascii = (s) => { const b = new TextEncoder().encode(s + '\0'); return b; };
    const ifd0 = [[0x010F, 2, ascii(t.make)], [0x0110, 2, ascii(t.model)]];
    if (t.orientation) ifd0.push([0x0112, 3, t.orientation]);
    const exif = [[0x9003, 2, ascii(t.dto)], [0x9011, 2, ascii('+09:00')]];
    if (t.subsec) exif.push([0x9291, 2, ascii(t.subsec)]);
    const ifd0Len = 2 + 12 * (ifd0.length + 1) + 4;
    const exifOff = 8 + ifd0Len;
    let dataOff = exifOff + 2 + 12 * exif.length + 4;
    const out = [];
    const data = [];
    const u16 = (v) => [v & 255, v >> 8];
    const u32 = (v) => [v & 255, (v >> 8) & 255, (v >> 16) & 255, v >>> 24];
    const entry = ([tag, type, v]) => {
      if (type === 3) return [...u16(tag), ...u16(3), ...u32(1), ...u16(v), 0, 0];
      const e = [...u16(tag), ...u16(2), ...u32(v.length)];
      if (v.length <= 4) return [...e, ...v, ...new Array(4 - v.length).fill(0)];
      const at = dataOff;
      dataOff += v.length;
      data.push(...v);
      return [...e, ...u32(at)];
    };
    out.push(0x49, 0x49, 42, 0, ...u32(8), ...u16(ifd0.length + 1));
    for (const e of ifd0) out.push(...entry(e));
    out.push(...u16(0x8769), ...u16(4), ...u32(1), ...u32(exifOff), ...u32(0));
    out.push(...u16(exif.length));
    for (const e of exif) out.push(...entry(e));
    out.push(...u32(0), ...data);
    const tiff = new Uint8Array(out);
    const app1 = new Uint8Array(4 + 6 + tiff.length);
    app1.set([0xFF, 0xE1, (tiff.length + 8) >> 8, (tiff.length + 8) & 255]);
    app1.set([0x45, 0x78, 0x69, 0x66, 0, 0], 4);
    app1.set(tiff, 10);
    return app1;
  }
  async function jpegOf(c, q, ex) {
    const b = new Uint8Array(await (await new Promise((res) => c.toBlob(res, 'image/jpeg', q))).arrayBuffer());
    if (!ex) return b;
    const app1 = exifBlock(ex);
    const out = new Uint8Array(b.length + app1.length);
    out.set(b.subarray(0, 2));
    out.set(app1, 2);
    out.set(b.subarray(2), 2 + app1.length);
    return out;
  }
  async function sample() {
    const iphone = { make: 'Apple', model: 'iPhone 15' };
    const A = scene(11, 640, 480), B = scene(12, 640, 480), C = scene(13, 640, 480), D = scene(14, 640, 480);
    const a = await jpegOf(A, 0.9, { ...iphone, dto: '2026:03:02 14:30:15', subsec: '120' });
    const now = Date.now();
    const files = [
      ['예시 앨범/휴대폰/IMG_0101.JPG', a],
      ['예시 앨범/휴대폰/IMG_0102.JPG', await jpegOf(B, 0.9, { ...iphone, dto: '2026:03:02 14:30:15', subsec: '480' })],
      ['예시 앨범/휴대폰/IMG_0103.JPG', await jpegOf(C, 0.9, { ...iphone, dto: '2026:03:02 15:02:44' })],
      ['예시 앨범/휴대폰/IMG_0104.JPG', await jpegOf(turned(D), 0.9, { ...iphone, dto: '2026:03:04 18:20:00', orientation: 6 })],
      ['예시 앨범/편집/IMG_0104 (회전).jpg', await jpegOf(D, 0.85, { ...iphone, dto: '2026:03:04 18:20:00' })],
      ['예시 앨범/백업/IMG_0101.JPG', a],
      ['예시 앨범/카카오톡/KakaoTalk_20260305_091500123.jpg', await jpegOf(scaled(C, 0.5), 0.7, null)],
      ['예시 앨범/캡처/Screenshot_20260306-201530.png', new Uint8Array(await (await new Promise((res) => scene(15, 270, 480).toBlob(res, 'image/png'))).arrayBuffer())],
      ['예시 앨범/휴대폰/IMG_0101.AAE', new TextEncoder().encode('<?xml version="1.0"?><plist version="1.0"><dict/></plist>\n')],
    ];
    await add(files.map(([path, bytes]) => ({ path, file: new File([bytes], baseName(path), { lastModified: now }) })));
  }

  // ---------------------------------------------------------------- wiring
  const drop = $('drop');
  drop.addEventListener('click', (e) => { if (e.target === drop || e.target.closest('.drop-big')) $('folder').click(); });
  drop.addEventListener('keydown', (e) => { if ((e.key === 'Enter' || e.key === ' ') && e.target === drop) { e.preventDefault(); $('folder').click(); } });
  for (const ev of ['dragenter', 'dragover']) drop.addEventListener(ev, (e) => { e.preventDefault(); drop.classList.add('over'); });
  for (const ev of ['dragleave', 'drop']) drop.addEventListener(ev, () => drop.classList.remove('over'));
  drop.addEventListener('drop', async (e) => { e.preventDefault(); await add(await fromDrop(e.dataTransfer)); });
  window.addEventListener('dragover', (e) => e.preventDefault());
  window.addEventListener('drop', (e) => e.preventDefault());
  $('pick-folder').addEventListener('click', (e) => { e.stopPropagation(); $('folder').click(); });
  $('pick-files').addEventListener('click', (e) => { e.stopPropagation(); $('files').click(); });
  $('sample').addEventListener('click', (e) => { e.stopPropagation(); sample(); });
  $('folder').addEventListener('change', async (e) => {
    const list = [...e.target.files].map((f) => ({ file: f, path: f.webkitRelativePath || f.name }));
    e.target.value = '';
    await add(list);
  });
  $('files').addEventListener('change', async (e) => {
    const list = [...e.target.files].map((f) => ({ file: f, path: f.name }));
    e.target.value = '';
    await add(list);
  });
  for (const n of ['folders', 'identical', 'near']) {
    for (const r of document.querySelectorAll(`input[name=${n}]`)) r.addEventListener('change', () => { S.groups = PAGE_GROUPS; replan(); });
  }
  $('filter').addEventListener('change', () => { S.rows = PAGE_ROWS; renderRows(); });
  $('more-rows').addEventListener('click', () => { S.rows += PAGE_ROWS; renderRows(); });
  $('again').addEventListener('click', () => {
    for (const u of S.thumbs.values()) URL.revokeObjectURL(u);
    Object.assign(S, { items: [], keys: new Set(), plan: null, csv: null, rows: PAGE_ROWS, groups: PAGE_GROUPS, thumbs: new Map() });
    for (const id of ['step-plan', 'step-dups', 'step-save', 'reading']) $(id).hidden = true;
    $('dl-status').textContent = '';
    window.scrollTo(0, 0);
  });
  $('step-dups').addEventListener('change', (e) => {
    const k = e.target.dataset && e.target.dataset.keep;
    if (k === undefined) return;
    S.items[Number(k)].keep = e.target.checked;
    replan();
  });
  $('step-dups').addEventListener('click', (e) => {
    const t = e.target;
    if (t.id === 'more-groups') { S.groups += PAGE_GROUPS; renderGroups(); return; }
    const g = t.dataset.best !== undefined ? Number(t.dataset.best) : t.dataset.all !== undefined ? Number(t.dataset.all) : null;
    if (g === null) return;
    for (const i of S.plan.near[g]) S.items[i].keep = t.dataset.all !== undefined || S.plan.items[i].best;
    replan();
  });
  $('download').addEventListener('click', () => save().catch((e) => { $('dl-status').textContent = '만들지 못했어요: ' + e.message; $('dl-status').className = 'status warn'; }));
  $('to-folder').addEventListener('click', () => toFolder().catch((e) => { $('dl-status').textContent = '쓰지 못했어요: ' + e.message; $('dl-status').className = 'status warn'; }));
  window.addEventListener('paste', async (e) => {
    const fs = [...(e.clipboardData && e.clipboardData.files || [])];
    if (fs.length) await add(fs.map((f) => ({ file: f, path: f.name })));
  });
})();
