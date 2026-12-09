// 생기부 점검기 (saenggibu) web app. The engine is the saenggibu WebAssembly
// module (Rust crates saenggibu + neiscount), run in a Web Worker so a class
// file does not freeze the page. Nothing leaves the browser: no network code
// exists in this file, and the text is stored only if the teacher turns on
// "임시 저장" (localStorage of this browser).
'use strict';
(function () {
  const $ = (id) => document.getElementById(id);
  const enc = new TextEncoder();
  const KEEP_KEY = 'saenggibu.keep.v1';

  // ---------------------------------------------------------------- engine
  function wasmBytes() {
    const s = atob(SAENGGIBU_WASM_B64);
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
          '\nlet call;self.onmessage=async(e)=>{const m=e.data;if(m.wasm){try{const r=await WebAssembly.instantiate(m.wasm,{});call=saenggibuGlue(r.instance);self.postMessage({ready:true});}catch(err){self.postMessage({ready:false,error:String(err)});}return;}' +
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
        direct = saenggibuGlue(r.instance);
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
    info: null,
    set: null,          // the selected rule set from info
    one: null,          // last check meta
    oneSeq: 0,
    file: null,         // { name, bytes }
    batch: null,        // last batch meta
    report: null,       // report bytes
    batchSeq: 0,
    choice: { sheet: null, header: null, columns: null },
    selected: null,     // [row, col] of the detail view
    lastOpts: null,     // options of the last batch call (the tests repeat it)
  };

  function fmt(n) { return String(n).replace(/\B(?=(\d{3})+(?!\d))/g, ','); }
  function debounce(f, ms) {
    let t = 0;
    return (...a) => { clearTimeout(t); t = setTimeout(() => f(...a), ms); };
  }
  function el(tag, attrs, ...kids) {
    const e = document.createElement(tag);
    for (const [k, v] of Object.entries(attrs || {})) {
      if (k === 'class') e.className = v;
      else if (k === 'text') e.textContent = v;
      else e.setAttribute(k, v);
    }
    for (const k of kids) if (k != null) e.append(k);
    return e;
  }
  function setStatus(id, text, cls) { const e = $(id); e.textContent = text; e.className = 'status' + (cls ? ' ' + cls : ''); }

  // ---------------------------------------------------------------- settings
  function levels() {
    const seen = [];
    for (const r of S.info.rulesets) if (!seen.some((x) => x.level === r.level)) seen.push(r);
    return seen;
  }
  function fillLevels(want) {
    const sel = $('level');
    sel.replaceChildren(...levels().map((r) => el('option', { value: r.level, text: r.level_name })));
    if (want && [...sel.options].some((o) => o.value === want)) sel.value = want;
  }
  function fillYears(want) {
    const sel = $('year');
    const years = S.info.rulesets.filter((r) => r.level === $('level').value);
    sel.replaceChildren(...years.map((r, i) => el('option', { value: String(r.year), text: r.year + '학년도' + (i === 0 ? ' (최신)' : '') })));
    if (want && [...sel.options].some((o) => o.value === String(want))) sel.value = String(want);
  }
  function currentSet() {
    return S.info.rulesets.find((r) => r.level === $('level').value && String(r.year) === $('year').value);
  }
  function areaLabel(a) {
    const lim = a.chars == null ? '한도 없음' : `${fmt(a.chars)}자 = ${fmt(a.bytes)}바이트`;
    return `${a.short} · ${a.name} (${lim}${a.per ? ', ' + a.per : ''})`;
  }
  function fillAreas(want) {
    const sel = $('area');
    sel.replaceChildren(...S.set.areas.map((a) => el('option', { value: a.id, text: areaLabel(a) })));
    if (want && S.set.areas.some((a) => a.id === want)) sel.value = want;
  }
  function settings() {
    const o = { level: $('level').value, year: Number($('year').value), newline: Number(document.querySelector('input[name=newline]:checked').value) };
    const school = $('school').value.trim();
    if (school && S.set && S.set.school_names) o.school = school;
    return o;
  }
  function applySet() {
    S.set = currentSet();
    $('yearnote').replaceChildren(
      '지금 기준: ', el('b', { text: `${S.set.title} (${S.set.level_name})` }),
      '. 규칙은 학년도마다 바뀌니 올해 쓰는 기재요령인지 확인하세요.');
    $('school-field').hidden = !S.set.school_names;
    fillAreas($('area').value);
    renderDetails();
  }

  function renderDetails() {
    const s = S.set;
    $('cat-year').textContent = `(${s.year}학년도 ${s.level_name})`;
    $('lim-year').textContent = `(${s.year}학년도 ${s.level_name})`;
    $('cats').replaceChildren(...s.categories.map((c) => el('tr', {}, el('td', { text: c.name }), el('td', {}, c.rule, el('br'), el('span', { class: 'muted', text: c.source })))));
    $('limits').replaceChildren(...s.areas.map((a) => el('tr', {},
      el('td', { text: a.name }),
      el('td', {}, a.chars == null ? '한도 없음' : `${fmt(a.chars)}자 (${fmt(a.bytes)}바이트)${a.per ? ', ' + a.per : ''}`, ' ', el('span', { class: 'muted', text: a.source })))));
  }

  // ---------------------------------------------------------------- marks
  // Render `text` with findings marked and everything after `cut` struck.
  function marked(text, findings, cut) {
    const frag = document.createDocumentFragment();
    const points = new Set([0, text.length]);
    for (const f of findings) { points.add(f.start); points.add(f.end); }
    if (cut != null) points.add(cut);
    const ps = [...points].filter((p) => p >= 0 && p <= text.length).sort((a, b) => a - b);
    for (let i = 0; i + 1 < ps.length; i++) {
      const a = ps[i];
      const b = ps[i + 1];
      if (cut != null && a === cut) frag.append(el('span', { class: 'cutmark', title: '여기까지 남기면 한도에 맞아요' }));
      const piece = text.slice(a, b);
      const f = findings.find((x) => x.start <= a && b <= x.end);
      let node = f ? el('mark', { title: `${f.category_name}: ${f.message} (${f.source})`, text: piece }) : document.createTextNode(piece);
      if (cut != null && a >= cut) node = el('span', { class: 'cut' }, node);
      frag.append(node);
    }
    return frag;
  }
  function findingItems(findings) {
    return findings.map((f) => el('li', {},
      el('span', { class: 'what', text: `${f.category_name} · ‘${f.text}’` }),
      el('span', { class: 'why', text: f.message }),
      el('span', { class: 'src', text: '근거: ' + f.source })));
  }

  // ---------------------------------------------------------------- one student
  async function checkOne() {
    const text = $('text').value;
    const my = ++S.oneSeq;
    const opts = Object.assign(settings(), { area: $('area').value });
    const r = await engine.call('check', enc.encode(text), opts);
    if (my !== S.oneSeq) return;
    S.one = r.meta;
    renderOne(text, r.meta);
    keepSave();
  }
  const checkOneSoon = debounce(checkOne, 80);

  function renderOne(text, m) {
    if (!m.ok) {
      $('verdict').textContent = m.message;
      $('verdict').className = 'verdict warn';
      return;
    }
    const lim = m.limit;
    $('m-bytes').replaceChildren(fmt(m.bytes) + ' ', el('small', { text: lim == null ? '바이트 (이 영역은 한도 없음)' : `/ ${fmt(lim)}바이트` }));
    $('m-sub').textContent = `${fmt(m.chars)}자 · ${fmt(m.lines)}줄` + (lim == null ? '' : ` · 한도 ${fmt(m.limit_chars)}자 (${m.limit_source})`);
    const bar = $('bar');
    const pct = lim ? Math.min(100, (m.bytes / lim) * 100) : 0;
    bar.firstElementChild.style.width = pct + '%';
    bar.className = 'bar' + (m.over ? ' over' : pct >= 90 ? ' near' : '');
    $('overbox').hidden = !m.over;
    if (m.over && m.trim) {
      const where = m.trim.boundary === 'sentence' ? '들어가는 마지막 문장 끝' : m.trim.boundary === 'word' ? '들어가는 마지막 낱말 뒤' : '한도가 끝나는 글자';
      $('over-text').replaceChildren(
        el('b', { text: `한도를 ${fmt(m.over_by)}바이트 넘었어요.` }),
        ` ${where}에서 자르면 ${fmt(m.trim.kept)}바이트(${fmt(m.trim.kept_chars)}자)예요. 잘릴 부분은 아래에 빨간 줄로 보여요.`);
      setStatus('cut-status', '');
    }
    const u = $('unspecified');
    u.hidden = !m.unspecified;
    if (m.unspecified) u.textContent = `기재요령 각주에 없는 문자(·, ※, 이모지 등)가 ${m.unspecified}개 있어요. 나이스에서 바이트를 조금 다르게 셀 수 있어요.`;
    const v = $('verdict');
    const n = m.findings.length;
    if (!text.trim()) {
      v.textContent = '';
    } else if (n === 0) {
      v.textContent = '✓ 기재 금지 의심 표현이 없어요.';
      v.className = 'verdict ok';
    } else {
      v.textContent = `기재 금지 의심 표현 ${n}곳 (밑줄)`;
      v.className = 'verdict warn';
    }
    const pv = $('preview');
    pv.hidden = !text.trim() || (n === 0 && !m.over);
    if (!pv.hidden) pv.replaceChildren(marked(text, m.findings, m.over && m.trim ? m.trim.cut : null));
    $('findings').replaceChildren(...findingItems(m.findings));
  }

  // ---------------------------------------------------------------- keep
  function storage() { try { return window.localStorage; } catch (e) { return null; } }
  function keepSave() {
    if (!$('keep').checked) return;
    const st = storage();
    if (!st) return;
    try {
      st.setItem(KEEP_KEY, JSON.stringify({ text: $('text').value, area: $('area').value, level: $('level').value, year: $('year').value, newline: settings().newline, school: $('school').value }));
    } catch (e) { /* full or blocked: nothing kept */ }
  }
  function keepLoad() {
    const st = storage();
    if (!st) { $('keep').disabled = true; return null; }
    try { return JSON.parse(st.getItem(KEEP_KEY) || 'null'); } catch (e) { return null; }
  }
  function keepClear() { const st = storage(); if (st) try { st.removeItem(KEEP_KEY); } catch (e) { /* ignore */ } }

  // ---------------------------------------------------------------- class file
  async function runBatch() {
    if (!S.file) return;
    const my = ++S.batchSeq;
    const opts = settings();
    if (S.choice.sheet != null) opts.sheet = S.choice.sheet;
    if (S.choice.header != null) opts.header = S.choice.header;
    if (S.choice.columns) opts.columns = S.choice.columns;
    S.lastOpts = opts;
    setStatus('save-status', '점검하는 중…');
    let r;
    try {
      r = await engine.call('batch', S.file.bytes, opts);
    } catch (e) {
      r = { meta: { ok: false, message: '파일을 점검하지 못했어요: ' + e.message }, data: new Uint8Array(0) };
    }
    if (my !== S.batchSeq) return;
    setStatus('save-status', '');
    const err = $('batch-error');
    if (!r.meta.ok) {
      err.textContent = r.meta.message;
      err.hidden = false;
      $('batch').hidden = true;
      S.batch = null;
      S.report = null;
      return;
    }
    err.hidden = true;
    S.batch = r.meta;
    S.report = r.data;
    renderBatch();
  }

  function colName(c) { return c.name || `${c.letter}열`; }

  function renderBatch() {
    const m = S.batch;
    $('batch').hidden = false;
    const t = m.summary;
    const sum = $('batch-summary');
    if (!t.cells) {
      sum.replaceChildren('점검할 글을 찾지 못했어요. 아래에서 열마다 영역을 골라 주세요.');
    } else {
      sum.replaceChildren(`학생 ${fmt(t.students)}명 · 칸 ${fmt(t.cells)}개 — `,
        el('b', { text: `한도 초과 ${fmt(t.over)}칸` }), ', ',
        el('b', { text: `금지 의심 ${fmt(t.flagged)}칸` }), `(${fmt(t.findings)}곳), 문제 없음 ${fmt(t.clean)}칸`);
    }
    // sheet and header
    $('sheet-field').hidden = m.sheets.length < 2;
    $('sheet').replaceChildren(...m.sheets.map((s, i) => el('option', { value: String(i), text: s.name + (s.hidden ? ' (숨김)' : '') })));
    $('sheet').value = String(m.sheet);
    const rows = m.sheets[m.sheet].rows;
    $('header').replaceChildren(...Array.from({ length: Math.max(1, Math.min(10, rows)) }, (_, i) => el('option', { value: String(i + 1), text: `${i + 1}번째 줄` })));
    $('header').value = String(m.header);
    // columns
    const areaOpts = () => [el('option', { value: '', text: '점검 안 함' }), ...S.set.areas.map((a) => el('option', { value: a.id, text: `${a.short} · ${a.name}` }))];
    $('cols').replaceChildren(...m.columns.filter((c) => c.name || c.filled).map((c) => {
      const sel = el('select', { 'data-col': String(c.col), 'aria-label': `${colName(c)} 영역` }, ...areaOpts());
      sel.value = c.area || '';
      sel.onchange = () => {
        S.choice.columns = [...document.querySelectorAll('#cols select')].map((s) => ({ col: Number(s.dataset.col), area: s.value || null }));
        runBatch();
      };
      const how = c.label ? '번호·이름 열 (학생 표시)' : c.guessed === 'name' ? '머리글로 알아봄' : c.guessed === 'length' ? '글이 길어서 세특으로 짐작' : c.guessed === 'chosen' ? '직접 고름' : '';
      return el('label', {}, el('b', { text: `${c.letter}열 ${c.name || '(머리글 없음)'}` }), sel, how ? el('span', { class: 'how', text: how }) : null);
    }));
    // results table
    const checked = m.columns.filter((c) => c.area);
    const head = el('tr', {}, el('th', { text: '학생' }), ...checked.map((c) => el('th', { text: colName(c) })));
    const body = m.rows.map((r) => el('tr', {}, el('th', { text: r.label }), ...checked.map((c) => {
      const cell = r.cells.find((x) => x.col === c.col);
      if (!cell) return el('td', { class: 'muted', text: '–' });
      const nf = cell.findings.length;
      const b = el('button', { type: 'button', class: cell.over ? 'over' : nf ? 'flag' : '', 'aria-pressed': 'false', 'data-row': String(r.row), 'data-col': String(c.col) },
        cell.limit == null ? fmt(cell.bytes) : `${fmt(cell.bytes)}/${fmt(cell.limit)}`,
        cell.over ? el('span', { class: 'badge b-over', text: '초과' }) : null,
        nf ? el('span', { class: 'badge b-flag', text: `의심 ${nf}` }) : null,
        !cell.over && !nf ? el('span', { class: 'badge b-ok', text: '✓' }) : null);
      b.onclick = () => showDetail(r.row, c.col);
      return el('td', {}, b);
    })));
    $('res').replaceChildren(el('thead', {}, head), el('tbody', {}, ...body));
    // keep the open detail if it still exists
    const sel = S.selected;
    if (sel && m.rows.some((r) => r.row === sel[0] && r.cells.some((x) => x.col === sel[1]))) showDetail(sel[0], sel[1]);
    else { S.selected = null; $('detail').hidden = true; }
  }

  function showDetail(row, col) {
    const m = S.batch;
    const r = m.rows.find((x) => x.row === row);
    const cell = r && r.cells.find((x) => x.col === col);
    if (!cell) return;
    S.selected = [row, col];
    for (const b of document.querySelectorAll('#res td button')) b.setAttribute('aria-pressed', String(Number(b.dataset.row) === row && Number(b.dataset.col) === col));
    const c = m.columns.find((x) => x.col === col);
    const area = S.set.areas.find((a) => a.id === cell.area);
    $('detail').hidden = false;
    $('detail-title').textContent = `${r.label} · ${colName(c)}`;
    const parts = [`${area ? area.name : cell.area}`, cell.limit == null ? `${fmt(cell.bytes)}바이트 (한도 없음)` : `${fmt(cell.bytes)} / ${fmt(cell.limit)}바이트`];
    if (cell.over && cell.trim) parts.push(`${fmt(cell.over_by)}바이트 초과, ${cell.trim.boundary === 'sentence' ? '문장 끝' : '낱말 뒤'}에서 자르면 ${fmt(cell.trim.kept)}바이트`);
    if (!cell.over && !cell.findings.length) parts.push('문제 없음');
    $('detail-sub').textContent = parts.join(' · ');
    $('detail-preview').replaceChildren(marked(cell.text, cell.findings, cell.over && cell.trim ? cell.trim.cut : null));
    $('detail-findings').replaceChildren(...findingItems(cell.findings));
  }

  async function takeFile(name, bytes) {
    S.file = { name, bytes };
    S.choice = { sheet: null, header: null, columns: null };
    S.selected = null;
    $('fname').textContent = name;
    $('fsize').textContent = bytes.length < 1024 ? `${bytes.length} B` : `${fmt(Math.round(bytes.length / 1024))} KB`;
    $('fnote').textContent = '이 브라우저 안에서만 읽어요.';
    $('filebox').hidden = false;
    $('drophint').hidden = true;
    await runBatch();
  }

  const SAMPLE = [
    '번호,이름,국어 세특,행동특성 및 종합의견,진로활동',
    '1,김하늘,시의 화자가 처한 상황을 파악하고 비유적 표현의 효과를 탐구함.,책임감이 강하고 맡은 일을 끝까지 해내는 성실한 학생임.,환경 공학자를 꿈꾸며 미세먼지 저감 기술을 조사하여 발표함.',
    '2,이도윤,TOEIC 900점을 받을 만큼 영어 실력이 뛰어나며 영어 원서를 읽고 감상문을 씀.,아버지가 의사여서 생명 존중의 가치를 일찍 깨달음.,서울대학교 견학 프로그램에 참여한 뒤 의생명 분야로 진로를 구체화함.',
    '3,박서준,"' + '문학 작품 속 인물의 심리 변화를 분석하고 시대적 배경과 연결하여 설득력 있게 발표함. '.repeat(14).trim() + '",교외 대회에서 수상한 경험을 바탕으로 자신감을 얻음.,',
    '4,최유나,한빛고등학교 축제에서 국어 동아리 부스를 운영하며 시 낭송회를 기획함.,친구의 어려움을 먼저 살피는 따뜻한 마음을 지님.,논문을 읽고 인공지능 윤리에 관한 탐구 보고서를 작성함.',
  ].join('\r\n') + '\r\n';

  // ---------------------------------------------------------------- save
  // The Claude artifact viewer blocks <a download>; its downloads capability
  // saves instead. Elsewhere (the standalone page) a blob link does.
  const downloadsP = window.claude && typeof window.claude.use === 'function'
    ? Promise.resolve(window.claude.use('downloads')).catch(() => null)
    : Promise.resolve(null);

  async function saveFile(filename, bytes, mime) {
    // a viewer that never answers resolves null only after a minute: do not wait
    const dl = await Promise.race([downloadsP, new Promise((r) => setTimeout(() => r(null), 1500))]);
    if (dl && typeof dl.save === 'function') {
      try {
        await dl.save({ filename, data: new Blob([bytes], { type: mime }) });
        return true;
      } catch (e) {
        const code = e && e.code;
        setStatus('save-status', code === 'declined' ? '저장을 취소했어요.'
          : code === 'rate_limited' ? '저장 창이 이미 열려 있어요. 잠시 뒤 다시 눌러 주세요.'
          : '이 화면에서는 파일로 저장할 수 없어요.', 'warn');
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
  function baseName(n) { return n.replace(/\.[^.]*$/, ''); }

  async function copy(text, statusId) {
    try {
      await navigator.clipboard.writeText(text);
      setStatus(statusId, '복사했어요.', 'ok');
    } catch (e) {
      setStatus(statusId, '복사하지 못했어요. 글을 직접 선택해 복사해 주세요.', 'warn');
    }
  }

  // ---------------------------------------------------------------- wiring
  function selectTab(which) {
    const one = which === 'one';
    $('tab-one').setAttribute('aria-selected', String(one));
    $('tab-class').setAttribute('aria-selected', String(!one));
    $('panel-one').hidden = !one;
    $('panel-class').hidden = one;
  }

  function onRulesChange(levelChanged) {
    if (levelChanged) fillYears();
    applySet();
    if (levelChanged) S.choice = { sheet: S.choice.sheet, header: S.choice.header, columns: null };
    checkOne();
    runBatch();
    keepSave();
  }

  async function init() {
    await engine.ready;
    S.info = (await engine.call('info', new Uint8Array(0), {})).meta;
    const kept = keepLoad();
    fillLevels(kept && kept.level);
    fillYears(kept && kept.year);
    if (kept) {
      $('keep').checked = true;
      if (kept.newline === 2) document.querySelector('input[name=newline][value="2"]').checked = true;
      $('school').value = kept.school || '';
    }
    applySet();
    if (kept) {
      fillAreas(kept.area);
      $('text').value = kept.text || '';
    }
    $('level').onchange = () => onRulesChange(true);
    $('year').onchange = () => onRulesChange(false);
    for (const r of document.querySelectorAll('input[name=newline]')) r.onchange = () => onRulesChange(false);
    $('school').oninput = debounce(() => onRulesChange(false), 250);
    $('area').onchange = () => checkOne();
    $('text').oninput = checkOneSoon;
    $('keep').onchange = () => { if ($('keep').checked) keepSave(); else keepClear(); };
    $('copy-cut').onclick = () => {
      const m = S.one;
      if (m && m.trim) copy($('text').value.slice(0, m.trim.cut), 'cut-status');
    };
    $('tab-one').onclick = () => selectTab('one');
    $('tab-class').onclick = () => selectTab('class');
    for (const t of ['tab-one', 'tab-class']) {
      $(t).onkeydown = (e) => {
        if (e.key === 'ArrowRight' || e.key === 'ArrowLeft') {
          const next = t === 'tab-one' ? 'class' : 'one';
          selectTab(next);
          $(next === 'one' ? 'tab-one' : 'tab-class').focus();
        }
      };
    }
    // class file
    $('pick').onclick = () => $('file').click();
    $('file').onchange = async () => {
      const f = $('file').files[0];
      if (f) await takeFile(f.name, new Uint8Array(await f.arrayBuffer()));
      $('file').value = '';
    };
    const drop = $('drop');
    drop.ondragover = (e) => { e.preventDefault(); drop.classList.add('over'); };
    drop.ondragleave = () => drop.classList.remove('over');
    drop.ondrop = async (e) => {
      e.preventDefault();
      drop.classList.remove('over');
      const f = e.dataTransfer.files[0];
      if (f) await takeFile(f.name, new Uint8Array(await f.arrayBuffer()));
    };
    $('sample').onclick = () => takeFile('예시_2학년3반.csv', enc.encode(SAMPLE));
    $('clearfile').onclick = () => {
      S.file = null; S.batch = null; S.report = null; S.selected = null;
      $('filebox').hidden = true; $('drophint').hidden = false; $('batch').hidden = true; $('batch-error').hidden = true;
    };
    $('sheet').onchange = () => { S.choice = { sheet: Number($('sheet').value), header: null, columns: null }; runBatch(); };
    $('header').onchange = () => { S.choice.header = Number($('header').value); S.choice.columns = null; runBatch(); };
    $('download').onclick = async () => {
      if (!S.report || !S.file) return;
      const ok = await saveFile(baseName(S.file.name) + '_점검결과.xlsx', S.report, 'application/vnd.openxmlformats-officedocument.spreadsheetml.sheet');
      if (ok) setStatus('save-status', '결과 엑셀을 저장했어요.', 'ok');
    };
    await checkOne();
  }

  const ready = init();
  window.saenggibu = { engine, state: S, ready };
})();
