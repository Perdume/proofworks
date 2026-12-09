// 파일 이름 정리 (renamer) web app. The engine is the renamer WebAssembly module
// (Rust crates renamer + fname + xlsxread + jpegmeta + zipkit + hanenc), run in a
// Web Worker. The page lists the files, reads the first bytes of photos for the
// date they were taken, sends one plan request per change of the rules, and
// shows the plan. Chrome and Edge rename the files in the folder the person
// picked (File System Access: FileSystemFileHandle.move) in the plan's step
// order and keep the steps to undo them; other browsers get renamed copies as a
// ZIP whose records the engine writes around the original File objects.
// Nothing leaves the browser: there is no network code in this file.
'use strict';
(function () {
  const $ = (id) => document.getElementById(id);
  const PAGE_ROWS = 300;
  const HEAD = 256 * 1024; // enough of a photo for its EXIF
  const PHOTO = new Set(['jpg', 'jpeg', 'png', 'webp', 'heic', 'heif', 'avif']);
  const MB = 1000000;
  // File System Access with move(): rename in the folder. Not inside the
  // artifact viewer's frame, where the folder picker is not allowed.
  const FSA = typeof window.showDirectoryPicker === 'function' && typeof FileSystemFileHandle === 'function' &&
    typeof FileSystemFileHandle.prototype.move === 'function' && window.top === window;

  // ---------------------------------------------------------------- engine
  function wasmBytes() {
    const s = atob(RENAMER_WASM_B64);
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
          '\nlet call;self.onmessage=async(e)=>{const m=e.data;if(m.wasm){try{const r=await WebAssembly.instantiate(m.wasm,{});call=renamerGlue(r.instance);self.postMessage({ready:true});}catch(err){self.postMessage({ready:false,error:String(err)});}return;}' +
          'try{if(m.crc){const r=await renamerCrc(call,m.crc);self.postMessage({id:m.id,meta:r});return;}if(m.head){const b=new Uint8Array(await m.head.arrayBuffer());const r=call(m.op,b,m.opts);self.postMessage({id:m.id,meta:r.meta});return;}const r=call(m.op,m.bytes,m.opts);self.postMessage({id:m.id,meta:r.meta,data:r.data},[r.data.buffer]);}catch(err){self.postMessage({id:m.id,error:String(err)});}};';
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
        direct = renamerGlue(r.instance);
      }
    })();
    function send(msg) {
      const id = ++seq;
      return new Promise((resolve, reject) => {
        pending.set(id, { resolve, reject });
        worker.postMessage({ ...msg, id });
      });
    }
    const enc = new TextEncoder();
    return {
      ready,
      get mode() { return worker ? 'worker' : direct ? 'page' : 'starting'; },
      async call(op, bytes, opts) {
        await ready;
        if (typeof bytes === 'string') bytes = enc.encode(bytes);
        if (direct) return direct(op, bytes, opts);
        return send({ op, bytes, opts });
      },
      // op on the first `n` bytes of a file, read by the worker
      async head(op, file, n, opts) {
        await ready;
        const blob = file.slice(0, n);
        if (direct) return direct(op, new Uint8Array(await blob.arrayBuffer()), opts);
        return send({ op, head: blob, opts });
      },
      async crc(file) {
        await ready;
        if (direct) return renamerCrc(direct, file);
        return (await send({ crc: file })).meta;
      },
    };
  })();

  // ---------------------------------------------------------------- state
  const S = {
    mode: null,      // 'folder' (rename in place) or 'copy' (renamed copies as a zip)
    root: null,      // the folder (FileSystemDirectoryHandle) in folder mode
    items: [],       // {name, file, handle, taken}
    system: [],      // names left alone: .DS_Store, desktop.ini, Office lock files
    dirs: [],        // folders inside the folder
    rules: [],       // fname rule objects
    roster: null,    // people from the roster table
    rosterInfo: null,
    task: '',
    request: null,   // the last plan request
    planned: [],     // indexes into items, in the plan's file order
    plan: null,      // fname plan
    view: null,      // marks, counts, missing people
    csv: null,       // undo list bytes
    stale: false,    // the folder was renamed since it was read
    last: null,      // {steps, done} of the last run in the folder
    restore: null,   // an undo list put in to restore an earlier rename
    rows: PAGE_ROWS,
    busy: false,
    seq: 0,
  };
  window.renamerState = S; // read by the browser test

  const MARK = {
    fix: '쓸 수 없는 글자 고침', clash: '겹쳐서 번호 붙임', none: '명단에 없음', check: '확인 필요', twice: '두 번 낸 사람',
    nodate: '날짜 없음', long: '경로가 김', mac: '맥 한글 바로잡음', hidden: '숨김 파일',
  };
  const ISSUE_MARKS = ['fix', 'clash', 'none', 'check', 'twice', 'nodate', 'long'];

  const esc = (s) => String(s).replace(/[&<>"]/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' }[c]));
  const p2 = (n) => String(n).padStart(2, '0');
  function localStr(ms) {
    const d = new Date(ms);
    return `${d.getFullYear()}-${p2(d.getMonth() + 1)}-${p2(d.getDate())} ${p2(d.getHours())}:${p2(d.getMinutes())}:${p2(d.getSeconds())}`;
  }
  const extOf = (n) => { const i = n.lastIndexOf('.'); return i > 0 ? n.slice(i + 1).toLowerCase() : ''; };
  const isSystem = (n) => /^\./.test(n) || /^~\$/.test(n) || /^(desktop\.ini|thumbs\.db)$/i.test(n);
  function fmtBytes(n) {
    if (n < 1000) return n + ' B';
    if (n < MB) return (n / 1000).toFixed(0) + ' KB';
    if (n < 1000 * MB) return (n / MB).toFixed(n < 10 * MB ? 1 : 0) + ' MB';
    return (n / 1000 / MB).toFixed(2) + ' GB';
  }
  function stamp() {
    const d = new Date();
    return `${d.getFullYear()}-${p2(d.getMonth() + 1)}-${p2(d.getDate())} ${p2(d.getHours())}${p2(d.getMinutes())}`;
  }
  function setStatus(id, text, cls) {
    const el = $(id);
    el.textContent = text;
    el.className = 'status' + (cls ? ' ' + cls : '');
  }

  // ---------------------------------------------------------------- input
  async function listFolder(root) {
    const files = [];
    const dirs = [];
    for await (const [name, h] of root.entries()) {
      if (h.kind === 'directory') dirs.push(name);
      else files.push({ name, handle: h });
    }
    return { files, dirs };
  }

  // again: the same folder read again after renaming (the last run stays undoable)
  async function useFolder(root, again) {
    const { files, dirs } = await listFolder(root);
    const list = [];
    for (const f of files) list.push({ name: f.name, handle: f.handle, file: await f.handle.getFile() });
    await load('folder', list, dirs, root, again);
  }

  async function load(mode, list, dirs, root, again) {
    S.mode = mode;
    S.root = root || null;
    S.dirs = dirs || [];
    S.system = [];
    S.items = [];
    if (!again) S.last = null;
    S.stale = false;
    const seen = new Set();
    for (const it of list) {
      if (seen.has(it.name)) continue; // the same name dropped twice
      seen.add(it.name);
      if (isSystem(it.name)) S.system.push(it.name);
      else S.items.push({ name: it.name, file: it.file, size: it.file.size, handle: it.handle || null, taken: null });
    }
    S.items.sort((a, b) => (a.name < b.name ? -1 : a.name > b.name ? 1 : 0));
    const photos = S.items.filter((it) => PHOTO.has(extOf(it.name)));
    let n = 0;
    const show = () => setStatus('loaded', `사진 날짜를 읽는 중… ${n} / ${photos.length}`);
    if (photos.length) show();
    let next = 0;
    async function lane() {
      while (next < photos.length) {
        const it = photos[next++];
        try {
          const r = await engine.head('taken', it.file, HEAD, {});
          it.taken = r.meta.taken || null;
        } catch (e) { it.taken = null; }
        n++;
        if (n % 20 === 0) show();
      }
    }
    await Promise.all([lane(), lane(), lane(), lane()]);
    const parts = [`파일 ${S.items.length}개를 넣었어요`];
    if (S.dirs.length) parts.push(`폴더 ${S.dirs.length}개는 그대로 둬요`);
    if (S.system.length) parts.push(`시스템 파일 ${S.system.length}개(${S.system.slice(0, 2).join(', ')}${S.system.length > 2 ? ' 등' : ''})는 건드리지 않아요`);
    setStatus('loaded', parts.join('. ') + '.', 'ok');
    $('step-rules').hidden = false;
    $('step-preview').hidden = false;
    $('step-go').hidden = false;
    $('go-folder').hidden = mode !== 'folder';
    $('go-copy').hidden = mode !== 'copy';
    $('go-title').textContent = mode === 'folder' ? '폴더에서 이름 바꾸기' : '이름 바꾼 사본 받기';
    $('undo').hidden = !S.last;
    if (!again) {
      setStatus('go-status', '');
      $('bar-wrap').hidden = true;
    }
    if (!$('zipname').value) $('zipname').value = `이름 바꾼 파일 ${stamp().slice(0, 10)}.zip`;
    await replan();
  }

  async function fromDrop(dt) {
    // everything from the event first: the items are gone after the first await
    const items = [...(dt.items || [])].filter((i) => i.kind === 'file');
    const handleP = FSA && items.length === 1 && typeof items[0].getAsFileSystemHandle === 'function'
      ? items[0].getAsFileSystemHandle().catch(() => null) : null;
    const entries = items.map((i) => (i.webkitGetAsEntry ? i.webkitGetAsEntry() : null)).filter(Boolean);
    const dropped = [...(dt.files || [])];
    // Chrome and Edge: a dropped folder can be renamed in place
    if (handleP) {
      const h = await handleP;
      if (h && h.kind === 'directory') return useFolder(h);
    }
    const out = [];
    let dirs = [];
    if (entries.length === 1 && entries[0].isDirectory) {
      // one folder dropped: its files (folders inside are left alone)
      const reader = entries[0].createReader();
      for (;;) {
        const batch = await new Promise((res, rej) => reader.readEntries(res, rej));
        if (!batch.length) break;
        for (const e of batch) {
          if (e.isFile) out.push({ name: e.name, file: await new Promise((res, rej) => e.file(res, rej)) });
          else dirs.push(e.name);
        }
      }
    } else {
      for (const f of dropped) out.push({ name: f.name, file: f });
    }
    if (out.length) await load('copy', out, dirs);
  }

  // ---------------------------------------------------------------- rules
  const RULES = {
    strip_copy: { label: '복사본 표시 지우기', make: () => ({ type: 'strip_copy' }) },
    replace: { label: '찾아 바꾸기', make: () => ({ type: 'replace', find: '', with: '', wildcard: false, ignore_case: false }) },
    insert: { label: '글자 붙이기', make: () => ({ type: 'insert', text: '', at: 'prefix' }) },
    number: { label: '번호 붙이기', make: () => ({ type: 'number', start: 1, width: 2, at: 'suffix', sep: '_', sort: 'name' }) },
    date: { label: '날짜 붙이기', make: () => ({ type: 'date', from: 'either', format: 'YYYY-MM-DD', at: 'prefix', sep: '_' }) },
    template: { label: '명단 틀', make: () => ({ type: 'template', pattern: '{학번}_{이름}_{과제}' }) },
    map: { label: '엑셀 대응표', make: () => ({ type: 'map', pairs: [] }) },
    spaces: { label: '띄어쓰기를 바꾸기', make: () => ({ type: 'spaces', to: '_' }) },
    underscores: { label: '_를 띄어쓰기로', make: () => ({ type: 'underscores', to: ' ' }) },
    trim: { label: '공백 정리', make: () => ({ type: 'trim', collapse: true }) },
    ext_case: { label: '확장자 바꾸기', make: () => ({ type: 'ext_case', case: 'lower' }) },
  };
  const AT = (r, k, opts) => `<select data-k="${k}">${opts.map(([v, t]) => `<option value="${v}"${r[k] === v ? ' selected' : ''}>${t}</option>`).join('')}</select>`;
  const TXT = (r, k, ph, cls) => `<input type="text" data-k="${k}" value="${esc(r[k] || '')}" placeholder="${esc(ph || '')}" spellcheck="false"${cls ? ` class="${cls}"` : ''}>`;
  const NUM = (r, k, min, max) => `<input type="number" data-k="${k}" value="${r[k]}" min="${min}" max="${max}">`;
  const CHK = (r, k, t) => `<label><input type="checkbox" data-k="${k}"${r[k] ? ' checked' : ''}> ${t}</label>`;

  function placeholders() {
    const p = ['{학번}', '{이름}', '{과제}'];
    const fields = (S.rosterInfo && S.rosterInfo.fields) || [];
    for (const f of fields) p.push(`{${f}}`);
    // a class list's 번호 column fills {번호}; the file's place in the folder is then {순번}
    p.push(fields.includes('번호') ? '{순번}' : '{번호}', '{날짜}', '{원래이름}');
    return [...new Set(p)];
  }

  function ruleBody(r) {
    switch (r.type) {
      case 'strip_copy': return '<span class="sub">보고서 최종(1) → 보고서 최종, "- 복사본"·"복사본 2"도</span>';
      case 'replace': return `<label>찾을 글자 ${TXT(r, 'find', '예: IMG_')}</label><label>바꿀 글자 ${TXT(r, 'with', '비우면 지우기')}</label>${CHK(r, 'wildcard', '* ? 쓰기')}${CHK(r, 'ignore_case', '대소문자 무시')}`;
      case 'insert': return `${TXT(r, 'text', '붙일 글자')}${AT(r, 'at', [['prefix', '앞에'], ['suffix', '뒤에'], ['replace', '이름 대신']])}`;
      case 'number': return `<label>시작 ${NUM(r, 'start', 0, 1e9)}</label><label>자릿수 ${NUM(r, 'width', 0, 9)}</label>${AT(r, 'at', [['suffix', '뒤에'], ['prefix', '앞에']])}<label>사이 ${TXT(r, 'sep', '')}</label>${AT(r, 'sort', [['name', '이름 순서'], ['taken', '찍은 날짜 순서'], ['modified', '수정한 날짜 순서'], ['input', '넣은 순서']])}`;
      case 'date': return `${AT(r, 'from', [['either', '찍은 날짜 (없으면 수정한 날짜)'], ['taken', '찍은 날짜만'], ['modified', '수정한 날짜']])}${AT(r, 'format', [['YYYY-MM-DD', '2026-03-02'], ['YYYYMMDD', '20260302'], ['YYMMDD', '260302'], ['YYYY-MM-DD_hhmmss', '2026-03-02_143015'], ['YYYY.MM.DD', '2026.03.02']])}${AT(r, 'at', [['prefix', '앞에'], ['suffix', '뒤에'], ['replace', '이름 대신']])}<label>사이 ${TXT(r, 'sep', '')}</label>`;
      case 'template': return `<label>틀 ${TXT(r, 'pattern', '{학번}_{이름}_{과제}', 'wide')}</label><span class="chipset">${placeholders().map((p) => `<button type="button" data-ins="${esc(p)}">${esc(p)}</button>`).join('')}</span>`;
      case 'map': return `<span class="sub">${r.pairs.length ? `대응표 ${r.pairs.length}줄` : '아래에서 대응표를 넣으세요'}</span>`;
      case 'spaces': return `<label>띄어쓰기를 ${TXT(r, 'to', '')}로</label>`;
      case 'underscores': return '<span class="sub">보고서_최종 → 보고서 최종</span>';
      case 'trim': return `<span class="sub">앞뒤 공백 지우기</span>${CHK(r, 'collapse', '공백 여러 칸을 한 칸으로')}`;
      case 'ext_case': return AT(r, 'case', [['lower', '소문자로 (.JPG → .jpg)'], ['upper', '대문자로']]);
      default: return '';
    }
  }

  function renderRules() {
    $('rules').innerHTML = S.rules.map((r, i) => `<li class="rule" data-i="${i}"><span class="rname">${esc(RULES[r.type].label)}</span>${ruleBody(r)}<span class="spacer"></span><span class="tools"><button type="button" data-act="up" aria-label="위로"${i ? '' : ' disabled'}>↑</button><button type="button" data-act="down" aria-label="아래로"${i < S.rules.length - 1 ? '' : ' disabled'}>↓</button><button type="button" data-act="del" aria-label="지우기">✕</button></span></li>`).join('');
    $('roster-box').hidden = !S.rules.some((r) => r.type === 'template');
    $('map-box').hidden = !S.rules.some((r) => r.type === 'map');
  }

  function addRule(type) {
    if (type === 'map' && S.rules.some((r) => r.type === 'map')) return;
    S.rules.push(RULES[type].make());
    renderRules();
    schedule();
  }

  function preset(name) {
    if (name === 'roster') {
      S.rules = [RULES.strip_copy.make(), RULES.template.make()];
      renderRules();
      if (!S.roster) $('roster-status').textContent = '명단을 넣어 주세요.';
      $('var-task').focus();
    } else if (name === 'map') {
      S.rules = [RULES.map.make()];
      renderRules();
    } else if (name === 'photo') {
      S.rules = [RULES.date.make(), RULES.ext_case.make()];
      renderRules();
    } else if (name === 'tidy') {
      S.rules = [RULES.strip_copy.make(), RULES.trim.make()];
      renderRules();
    }
    schedule();
  }

  // ---------------------------------------------------------------- tables
  async function readTable(bytes, as) {
    const opts = { as, preview: 5 };
    if (as === 'map') opts.names = S.items.map((it) => it.name);
    const r = await engine.call('table', bytes, opts);
    if (r.meta.error) throw new Error(r.meta.message);
    return r.meta;
  }

  async function setRoster(bytes, from) {
    try {
      const m = await readTable(bytes, 'roster');
      S.roster = m.people;
      S.rosterInfo = m;
      const cols = ['학번', '이름'].concat(m.fields);
      let t = `${from}: 명단 ${m.people.length}명 (${cols.join(', ')})`;
      for (const w of m.warnings) t += `. ${w}`;
      setStatus('roster-status', t, 'ok');
      renderRules();
    } catch (e) {
      setStatus('roster-status', e.message, 'warn');
    }
    schedule();
  }

  async function setMap(bytes, from) {
    try {
      const m = await readTable(bytes, 'map');
      let r = S.rules.find((x) => x.type === 'map');
      if (!r) { r = RULES.map.make(); S.rules.push(r); }
      r.pairs = m.pairs;
      let t = `${from}: ${m.pairs.length}줄`;
      if (m.header) t += ' (첫 줄은 제목으로 보고 뺐어요)';
      if (m.widened.length) t += `. 확장자 없이 적은 이름 ${m.widened.length}개를 파일과 맞췄어요`;
      if (m.skipped.length) t += `. ${m.skipped.length}줄은 뺐어요: ${m.skipped.slice(0, 2).map((x) => `${x.row + 1}번째 줄 ${x.reason}`).join(', ')}`;
      setStatus('map-status', t, 'ok');
      renderRules();
    } catch (e) {
      setStatus('map-status', e.message, 'warn');
    }
    schedule();
  }

  // ---------------------------------------------------------------- plan
  function onlyExts() {
    const t = $('only-ext').value.trim();
    if (!t) return null;
    return new Set(t.split(/[\s,;]+/).map((x) => x.replace(/^\*?\./, '').toLowerCase()).filter(Boolean));
  }

  function buildRequest() {
    const only = onlyExts();
    const files = [];
    const planned = [];
    const existing = [...S.dirs, ...S.system];
    S.items.forEach((it, i) => {
      if (only && !only.has(extOf(it.name))) { existing.push(it.name); return; }
      const f = { name: it.name };
      if (it.taken) f.taken = it.taken;
      if (it.file && it.file.lastModified) f.modified = localStr(it.file.lastModified);
      files.push(f);
      planned.push(i);
    });
    const vars = {};
    const task = $('var-task').value.trim();
    if (task) vars['과제'] = task;
    const req = {
      target: $('target').value,
      files,
      rules: S.rules.map((r) => ({ ...r })),
      // the roster only goes with a template rule: left over from another job it would
      // list everyone as not handing anything in
      roster: S.rules.some((r) => r.type === 'template') ? S.roster : null,
      vars,
      existing,
      nfc: $('nfc').checked,
      via_temp: true,
    };
    return { req, planned };
  }

  let timer = null;
  function schedule() {
    clearTimeout(timer);
    timer = setTimeout(() => { replan(); }, 120);
  }

  async function replan() {
    if (!S.mode) return;
    if (S.stale && S.root) {
      // the folder was renamed: plan again from what it holds now
      S.stale = false;
      await useFolder(S.root, true);
      return;
    }
    const my = ++S.seq;
    S.busy = true;
    const { req, planned } = buildRequest();
    const r = await engine.call('plan', JSON.stringify(req), {});
    if (my !== S.seq) return;
    S.busy = false;
    if (r.meta.error) {
      setStatus('go-status', '계획을 세우지 못했어요: ' + r.meta.message, 'bad');
      return;
    }
    S.request = req;
    S.planned = planned;
    S.plan = r.meta.plan;
    S.view = r.meta.view;
    S.csv = r.data;
    S.rows = PAGE_ROWS;
    render();
  }

  // ---------------------------------------------------------------- preview
  function render() {
    const p = S.plan;
    const v = S.view;
    const c = v.counts;
    const n = p.files.length;
    let sum = `파일 ${n}개 중 <b>${c.changed}개</b>의 이름이 바뀌어요.`;
    if (c.unchanged) sum += ` ${c.unchanged}개는 그대로예요.`;
    if (c.temp_steps) sum += ' 이름을 서로 맞바꾸는 파일은 잠깐 임시 이름을 거쳐요.';
    $('summary').innerHTML = sum;
    $('chips').innerHTML = Object.keys(MARK).filter((m) => c[m]).map((m) => `<li class="badge ${m}">${MARK[m]} ${c[m]}</li>`).join('') +
      (c.missing ? `<li class="badge none">과제를 안 낸 사람 ${c.missing}</li>` : '');
    $('notes').innerHTML = v.notes.map((x) => `<p>${esc(x.message)}</p>`).join('');
    const miss = $('missing');
    if (v.missing.length) {
      miss.hidden = false;
      miss.innerHTML = `<h3>과제를 안 낸 사람 ${v.missing.length}명 <span class="sub">(명단에 있는데 맞는 파일이 없어요)</span></h3><ul>${v.missing.map((x) => `<li>${esc(x.id)} ${esc(x.name)}</li>`).join('')}</ul>` +
        (v.twice.length ? `<h3>두 번 낸 사람 ${v.twice.length}명</h3><ul>${v.twice.map((x) => `<li>${esc(x.id)} ${esc(x.name)}: ${x.files.map((f) => esc(p.files[f].from)).join(', ')}</li>`).join('')}</ul>` : '');
    } else {
      miss.hidden = true;
      miss.innerHTML = '';
    }
    renderRows();
    const run = $('run');
    const blocked = c.errors > 0;
    run.disabled = S.busy || c.changed === 0 || blocked;
    run.textContent = c.changed ? `${c.changed}개 이름 바꾸기` : '바꿀 이름이 없어요';
    $('download').disabled = n + (S.items.length - S.planned.length) === 0;
  }

  function rowMatches(i, f) {
    const v = S.view.files[i];
    if (f === 'all') return true;
    if (f === 'issues') return v.marks.some((m) => ISSUE_MARKS.includes(m)) || v.notes.some((x) => x.level !== 'info');
    return S.plan.files[i].changed;
  }

  function renderRows() {
    const f = $('filter').value;
    const idx = [];
    S.plan.files.forEach((_, i) => { if (rowMatches(i, f)) idx.push(i); });
    const shown = idx.slice(0, S.rows);
    $('rows').innerHTML = shown.map((i) => {
      const r = S.plan.files[i];
      const v = S.view.files[i];
      const cls = (r.changed ? '' : 'same ') + v.marks.map((m) => 'm-' + m).join(' ');
      const why = (r.reasons.length ? `<span class="r">${esc(r.reasons.join(' · '))}</span> ` : '') +
        v.marks.map((m) => `<span class="badge ${m}">${MARK[m]}</span>`).join('') +
        v.notes.filter((x) => x.level !== 'info').slice(0, 2).map((x) => `<span class="n">${esc(x.message)}</span>`).join('');
      return `<tr class="${cls}" data-i="${i}"><td class="from">${esc(r.from)}</td><td class="arrow" aria-hidden="true">${r.changed ? '→' : ''}</td><td class="to">${r.changed ? esc(r.to) : '그대로'}</td><td class="why">${why}</td></tr>`;
    }).join('');
    $('shown').textContent = idx.length ? `${idx.length}개 중 ${shown.length}개 보임` : (f === 'changed' ? '바뀌는 이름이 없어요' : '보일 것이 없어요');
    $('more-rows').hidden = idx.length <= S.rows;
  }

  // ---------------------------------------------------------------- save
  const downloadsP = window.claude && typeof window.claude.use === 'function'
    ? Promise.resolve(window.claude.use('downloads')).catch(() => null)
    : Promise.resolve(null);

  async function saveBlob(name, blob, statusId) {
    const dl = await Promise.race([downloadsP, new Promise((res) => setTimeout(() => res(null), 1500))]);
    if (dl && typeof dl.save === 'function') {
      try {
        await dl.save({ filename: name, data: blob });
        return true;
      } catch (e) {
        const code = e && e.code;
        setStatus(statusId, code === 'declined' ? '저장을 취소했어요.'
          : code === 'rate_limited' ? '저장 창이 이미 열려 있어요. 잠시 뒤 다시 눌러 주세요.'
          : '이 화면에서는 저장하지 못했어요. 단독판(renamer.html)을 내려받아 열면 바로 저장돼요.', 'warn');
        return false;
      }
    }
    const url = URL.createObjectURL(blob);
    const a = document.createElement('a');
    a.href = url;
    a.download = name;
    document.body.append(a);
    a.click();
    a.remove();
    setTimeout(() => URL.revokeObjectURL(url), 60000);
    return true;
  }

  function saveList(statusId) {
    return saveBlob(`이름 되돌리기 목록 ${stamp()}.csv`, new Blob([S.csv], { type: 'text/csv' }), statusId);
  }

  async function saveZip() {
    const st = 'go-status';
    const changedSince = S.items.filter((it) => it.file && it.size !== undefined && it.file.size !== it.size);
    if (changedSince.length) { setStatus(st, '읽은 뒤에 바뀐 파일이 있어요. 파일을 다시 넣어 주세요.', 'warn'); return; }
    let name = ($('zipname').value || '이름 바꾼 파일.zip').trim().replace(/[\\/:*?"<>|]/g, '_');
    if (!/\.zip$/i.test(name)) name += '.zip';
    // the planned files under their new names, then files the filter left out under their own
    const list = S.planned.map((i, k) => ({ it: S.items[i], name: S.plan.files[k].to }));
    const inPlan = new Set(S.planned);
    S.items.forEach((it, i) => { if (!inPlan.has(i)) list.push({ it, name: it.name }); });
    const bar = $('bar');
    $('bar-wrap').hidden = false;
    const members = [];
    for (let k = 0; k < list.length; k++) {
      const { it, name: nm } = list[k];
      setStatus(st, `zip을 만드는 중… ${k} / ${list.length}`);
      bar.style.width = (100 * k / list.length).toFixed(1) + '%';
      const c = await engine.crc(it.file);
      const m = { name: nm, size: it.file.size, crc32: c.crc32 };
      if (it.file.lastModified) {
        m.local = localStr(it.file.lastModified);
        m.unix = Math.floor(it.file.lastModified / 1000);
      }
      members.push(m);
    }
    const r = await engine.call('zip', new Uint8Array(0), { members });
    if (r.meta.error) throw new Error(r.meta.message);
    const parts = [];
    let at = 0;
    list.forEach((x, k) => {
      parts.push(r.data.subarray(at, at + r.meta.headers[k]));
      at += r.meta.headers[k];
      parts.push(x.it.file);
    });
    parts.push(r.data.subarray(at));
    const blob = new Blob(parts, { type: 'application/zip' });
    bar.style.width = '100%';
    if (await saveBlob(name, blob, st)) setStatus(st, `${list.length}개 파일, ${fmtBytes(blob.size)} zip을 받았어요. 원본은 그대로예요.`, 'ok');
  }

  // ---------------------------------------------------------------- folder
  function folderDir(root, items) {
    const byName = new Map();
    for (const it of items) if (it.handle) byName.set(it.name, it.handle);
    return {
      async get(name) {
        const h = byName.get(name);
        if (h) return h;
        try { return await root.getFileHandle(name); } catch (e) { return null; }
      },
      async taken(name, entry) {
        try {
          const h = await root.getFileHandle(name);
          return !(await h.isSameEntry(entry));
        } catch (e) {
          try { await root.getDirectoryHandle(name); return true; } catch (e2) { return false; }
        }
      },
      async move(h, to) {
        const from = h.name;
        await h.move(to);
        byName.delete(from);
        byName.set(to, h);
      },
    };
  }

  async function permitted(root) {
    if (typeof root.queryPermission !== 'function') return true;
    if ((await root.queryPermission({ mode: 'readwrite' })) === 'granted') return true;
    return (await root.requestPermission({ mode: 'readwrite' })) === 'granted';
  }

  function sameNames(a, b) {
    if (a.length !== b.length) return false;
    const x = [...a].sort();
    const y = [...b].sort();
    return x.every((n, i) => n === y[i]);
  }

  async function runSteps(steps, label) {
    const st = 'go-status';
    const bar = $('bar');
    $('bar-wrap').hidden = false;
    bar.style.width = '0';
    const dir = folderDir(S.root, S.items);
    const r = await renamerRun(dir, steps, (k, n) => {
      bar.style.width = (100 * k / n).toFixed(1) + '%';
      if (k % 10 === 0 || k === n) setStatus(st, `${label} ${k} / ${n}`);
    });
    return r;
  }

  async function runFolder() {
    const st = 'go-status';
    if (!S.root || !S.plan) return;
    if (!(await permitted(S.root))) { setStatus(st, '폴더에 쓸 권한을 받지 못했어요.', 'warn'); return; }
    // the folder must still hold what was planned
    const { files, dirs } = await listFolder(S.root);
    const now = files.map((f) => f.name).concat(dirs);
    const then = S.items.map((it) => it.name).concat(S.system, S.dirs);
    if (!sameNames(now, then)) {
      setStatus(st, '그사이 폴더의 파일이 바뀌어서 다시 읽었어요. 미리 보기를 확인하고 다시 눌러 주세요.', 'warn');
      await useFolder(S.root, true);
      return;
    }
    const steps = S.plan.steps;
    const csv = S.csv;
    // the undo list first, so the names can be found again whatever happens next
    await saveList(st);
    $('run').disabled = true;
    const r = await runSteps(steps, '이름 바꾸는 중…');
    S.last = { steps, done: r.done, csv };
    S.stale = true;
    $('undo').hidden = r.done === 0;
    if (r.error) {
      setStatus(st, `${r.done + 1}번째에서 멈췄어요: ${r.error}. 그때까지 바꾼 ${r.done}개는 '방금 바꾼 것 되돌리기'로 되돌릴 수 있어요.`, 'bad');
    } else {
      const n = S.plan.files.filter((f) => f.changed).length;
      setStatus(st, `${n}개 파일의 이름을 바꿨어요. 되돌리기 목록(.csv)도 받아 두었어요.`, 'ok');
    }
    $('run').textContent = '바꿨어요';
  }

  async function undoLast() {
    const st = 'go-status';
    if (!S.last || !S.root) return;
    if (!(await permitted(S.root))) { setStatus(st, '폴더에 쓸 권한을 받지 못했어요.', 'warn'); return; }
    const back = renamerBack(S.last.steps, S.last.done);
    const r = await runSteps(back, '되돌리는 중…');
    if (r.error) {
      setStatus(st, `되돌리다가 멈췄어요: ${r.error}. 받아 둔 되돌리기 목록으로 '예전에 바꾼 이름 되돌리기'를 해 보세요.`, 'bad');
      S.last = { ...S.last, done: S.last.done - r.done };
      S.stale = true;
      return;
    }
    S.last = null;
    $('undo').hidden = true;
    await useFolder(S.root, true);
    setStatus(st, `원래 이름으로 되돌렸어요 (${back.length}번 바꿈).`, 'ok');
  }

  // ---------------------------------------------------------------- restore
  async function loadRestore(file) {
    const bytes = new Uint8Array(await file.arrayBuffer());
    const r = await engine.call('undo', bytes, { target: 'all' });
    if (r.meta.error) {
      S.restore = null;
      $('restore-run').disabled = true;
      setStatus('restore-status', r.meta.message, 'warn');
      return;
    }
    S.restore = { bytes, name: file.name };
    const n = r.meta.plan.files.filter((f) => f.changed).length;
    $('restore-run').disabled = false;
    setStatus('restore-status', `${file.name}: 파일 ${n}개를 원래 이름으로 돌려요. 그 폴더를 고르세요.`, 'ok');
  }

  async function restore(root) {
    const st = 'restore-status';
    if (!S.restore) return;
    if (!(await permitted(root))) { setStatus(st, '폴더에 쓸 권한을 받지 못했어요.', 'warn'); return; }
    const { files, dirs } = await listFolder(root);
    const names = files.map((f) => f.name).concat(dirs);
    const r = await engine.call('undo', S.restore.bytes, { target: 'all', names });
    if (r.meta.error) { setStatus(st, r.meta.message, 'warn'); return; }
    const c = r.meta.check;
    if (!c.ready) {
      setStatus(st, c.absent.length
        ? `이 폴더에는 목록의 파일 ${c.absent.length}개가 없어요(${c.absent.slice(0, 3).join(', ')}${c.absent.length > 3 ? ' 등' : ''}). 이름을 바꾼 그 폴더가 맞는지 확인해 주세요.`
        : `되돌리면 이름이 겹쳐요: ${c.blocked}`, 'warn');
      return;
    }
    const items = files.map((f) => ({ name: f.name, handle: f.handle }));
    const res = await renamerRun(folderDir(root, items), r.meta.plan.steps, null);
    if (res.error) setStatus(st, `${res.done + 1}번째에서 멈췄어요: ${res.error}`, 'bad');
    else setStatus(st, `파일 ${r.meta.plan.files.filter((f) => f.changed).length}개를 원래 이름으로 되돌렸어요.`, 'ok');
    if (S.root && (await S.root.isSameEntry(root))) S.stale = true;
  }

  // ---------------------------------------------------------------- sample
  async function sample() {
    const enc = new TextEncoder();
    const now = Date.now();
    const names = [
      '이민수_독후감 최종(1).hwp', '독후감_10203_김서연.hwp', '김서연 독후감.hwp', '박지호 - 복사본.hwp',
      '이민수_독후감.hwp', 'KakaoTalk_20260302_1234.jpg', 'yerin-report.docx', '정하은:독후감?.hwp',
    ];
    const list = names.map((n, i) => ({ name: n, file: new File([enc.encode(`예시 파일 ${i + 1}: ${n}\n`)], n, { lastModified: now - i * 60000 }) }));
    await load('copy', list, []);
    S.rules = [RULES.strip_copy.make(), RULES.template.make()];
    $('var-task').value = '독후감';
    renderRules();
    await setRoster(enc.encode('1학년 2반 명렬표\n번호,학번,성명,별명\n1,10201,이민,\n2,10202,이민수,\n3,10203,김서연,\n4,10204,김서연,\n5,10205,박지호,\n6,10206,최예린,Yerin\n7,10207,정하은,\n'), '예시 명단');
  }

  // ---------------------------------------------------------------- wiring
  $('mode-hint').textContent = FSA
    ? '폴더를 고르거나 끌어 놓으면 그 폴더에서 바로 이름을 바꿔요. 파일만 넣으면 이름 바꾼 사본을 zip으로 받아요.'
    : '이름을 바꾼 사본을 zip으로 받아요. 원본은 그대로예요. (크롬·엣지에서 열면 폴더에서 바로 바꿀 수 있어요.)';
  $('pick-folder').hidden = !FSA;
  $('copy-hint').innerHTML = FSA
    ? '파일을 골라 넣었으니 이름을 바꾼 <b>사본</b>을 zip으로 드려요. 원본 파일은 그대로예요. 폴더에서 바로 바꾸려면 위의 \'폴더 고르기\'를 쓰세요.'
    : '이 브라우저는 폴더 안 파일 이름을 바로 바꾸지 못해서, 이름을 바꾼 <b>사본</b>을 zip으로 드려요. 원본 파일은 그대로예요. (크롬·엣지에서는 폴더에서 바로 바꿀 수 있어요.)';
  $('step-restore').hidden = !FSA;
  const drop = $('drop');
  drop.addEventListener('click', (e) => { if (e.target === drop || e.target.closest('.drop-big')) (FSA ? $('pick-folder') : $('pick-files')).click(); });
  drop.addEventListener('keydown', (e) => { if ((e.key === 'Enter' || e.key === ' ') && e.target === drop) { e.preventDefault(); $('pick-files').click(); } });
  for (const ev of ['dragenter', 'dragover']) drop.addEventListener(ev, (e) => { e.preventDefault(); drop.classList.add('over'); });
  for (const ev of ['dragleave', 'drop']) drop.addEventListener(ev, () => drop.classList.remove('over'));
  drop.addEventListener('drop', (e) => { e.preventDefault(); fromDrop(e.dataTransfer).catch((err) => setStatus('loaded', '읽지 못했어요: ' + err.message, 'warn')); });
  window.addEventListener('dragover', (e) => e.preventDefault());
  window.addEventListener('drop', (e) => e.preventDefault());
  $('pick-folder').addEventListener('click', async (e) => {
    e.stopPropagation();
    let root;
    try {
      root = await window.showDirectoryPicker({ mode: 'readwrite', id: 'renamer' });
    } catch (err) {
      return; // closed the picker
    }
    await useFolder(root).catch((err) => setStatus('loaded', '폴더를 읽지 못했어요: ' + err.message, 'warn'));
  });
  $('pick-files').addEventListener('click', (e) => { e.stopPropagation(); $('files').click(); });
  $('sample').addEventListener('click', (e) => { e.stopPropagation(); sample(); });
  $('files').addEventListener('change', async (e) => {
    const list = [...e.target.files].map((f) => ({ name: f.name, file: f }));
    e.target.value = '';
    if (list.length) await load('copy', list, []);
  });
  document.querySelector('.presets').addEventListener('click', (e) => { const p = e.target.dataset && e.target.dataset.preset; if (p) preset(p); });
  $('add-rule').addEventListener('change', (e) => { if (e.target.value) addRule(e.target.value); e.target.value = ''; });
  $('clear-rules').addEventListener('click', () => { S.rules = []; renderRules(); schedule(); });
  const rules = $('rules');
  rules.addEventListener('input', (e) => {
    const li = e.target.closest('.rule');
    const k = e.target.dataset.k;
    if (!li || !k) return;
    const r = S.rules[Number(li.dataset.i)];
    const t = e.target;
    r[k] = t.type === 'checkbox' ? t.checked : t.type === 'number' ? Math.max(0, parseInt(t.value || '0', 10) || 0) : t.value;
    schedule();
  });
  rules.addEventListener('click', (e) => {
    const li = e.target.closest('.rule');
    if (!li) return;
    const i = Number(li.dataset.i);
    const act = e.target.dataset.act;
    const ins = e.target.dataset.ins;
    if (ins) {
      const box = li.querySelector('input[data-k=pattern]');
      const at = box.selectionStart !== null ? box.selectionStart : box.value.length;
      box.value = box.value.slice(0, at) + ins + box.value.slice(box.selectionEnd !== null ? box.selectionEnd : at);
      S.rules[i].pattern = box.value;
      box.focus();
      schedule();
      return;
    }
    if (!act) return;
    if (act === 'del') S.rules.splice(i, 1);
    if (act === 'up' && i > 0) [S.rules[i - 1], S.rules[i]] = [S.rules[i], S.rules[i - 1]];
    if (act === 'down' && i < S.rules.length - 1) [S.rules[i + 1], S.rules[i]] = [S.rules[i], S.rules[i + 1]];
    renderRules();
    schedule();
  });
  $('roster-file').addEventListener('click', () => $('roster-input').click());
  $('roster-input').addEventListener('change', async (e) => {
    const f = e.target.files[0];
    e.target.value = '';
    if (f) await setRoster(new Uint8Array(await f.arrayBuffer()), f.name);
  });
  $('roster-paste').addEventListener('change', (e) => { if (e.target.value.trim()) setRoster(new TextEncoder().encode(e.target.value), '붙여 넣은 명단'); });
  $('map-file').addEventListener('click', () => $('map-input').click());
  $('map-input').addEventListener('change', async (e) => {
    const f = e.target.files[0];
    e.target.value = '';
    if (f) await setMap(new Uint8Array(await f.arrayBuffer()), f.name);
  });
  $('map-paste').addEventListener('change', (e) => { if (e.target.value.trim()) setMap(new TextEncoder().encode(e.target.value), '붙여 넣은 대응표'); });
  for (const id of ['var-task', 'only-ext']) $(id).addEventListener('input', schedule);
  for (const id of ['target', 'nfc']) $(id).addEventListener('change', schedule);
  $('filter').addEventListener('change', () => { S.rows = PAGE_ROWS; renderRows(); });
  $('more-rows').addEventListener('click', () => { S.rows += PAGE_ROWS; renderRows(); });
  const fail = (id) => (e) => setStatus(id, '하지 못했어요: ' + (e && e.message || e), 'bad');
  $('run').addEventListener('click', () => runFolder().catch(fail('go-status')));
  $('undo').addEventListener('click', () => undoLast().catch(fail('go-status')));
  $('download').addEventListener('click', () => saveZip().catch(fail('go-status')));
  for (const id of ['save-list', 'save-list2']) {
    $(id).addEventListener('click', async () => {
      const csv = S.last && S.last.csv || S.csv;
      if (!csv) return;
      if (await saveBlob(`이름 되돌리기 목록 ${stamp()}.csv`, new Blob([csv], { type: 'text/csv' }), 'go-status')) setStatus('go-status', '목록을 받았어요.', 'ok');
    });
  }
  $('restore-list').addEventListener('click', () => $('restore-input').click());
  $('restore-input').addEventListener('change', async (e) => {
    const f = e.target.files[0];
    e.target.value = '';
    if (f) await loadRestore(f).catch(fail('restore-status'));
  });
  $('restore-run').addEventListener('click', async () => {
    let root;
    try {
      root = await window.showDirectoryPicker({ mode: 'readwrite', id: 'renamer' });
    } catch (err) {
      return;
    }
    await restore(root).catch(fail('restore-status'));
  });
  window.addEventListener('paste', async (e) => {
    if (e.target && (e.target.tagName === 'TEXTAREA' || e.target.tagName === 'INPUT')) return;
    const fs = [...(e.clipboardData && e.clipboardData.files || [])];
    if (fs.length) await load('copy', fs.map((f) => ({ name: f.name, file: f })), []);
  });
  renderRules();
})();
