// 가명처리 적정성 검사 (pseudocheck) web app. The engine is the pseudocheck
// WebAssembly module (Rust crates pseudocheck with the kanon risk engine,
// xlsxread, kpii, ooxml, hwpxwrite, docxwrite, zipkit, hanenc, csvguard), run
// in a Web Worker so big files do not freeze the page. Nothing leaves the
// browser: no network code exists in this file.
'use strict';
(function () {
  const $ = (id) => document.getElementById(id);

  // ---------------------------------------------------------------- engine
  function wasmBytes() {
    const s = atob(PSEUDOCHECK_WASM_B64);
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
          '\nlet call;self.onmessage=async(e)=>{const m=e.data;if(m.wasm){try{const r=await WebAssembly.instantiate(m.wasm,{});call=pseudocheckGlue(r.instance);self.postMessage({ready:true});}catch(err){self.postMessage({ready:false,error:String(err)});}return;}' +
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
        direct = pseudocheckGlue(r.instance);
      }
    })();
    return {
      ready,
      get mode() { return worker ? 'worker' : direct ? 'page' : 'starting'; },
      async call(op, bytes, opts) {
        await ready;
        if (direct) return direct(op, bytes, opts);
        const id = ++seq;
        // the worker gets a copy: the page keeps the file for the next call
        const copy = bytes.slice();
        return new Promise((resolve, reject) => {
          pending.set(id, { resolve, reject });
          worker.postMessage({ id, op, bytes: copy, opts }, [copy.buffer]);
        });
      },
    };
  })();

  // ---------------------------------------------------------------- state
  const S = {
    name: '', bytes: null, size: 0,
    file: null, // inspect: file info
    sheet: null, header: null,
    cols: [], // [{ name, role, hier, mask, why, sample, max, weight }]
    risk: null, search: null, sort: null,
    node: null, mode: 'delete', preview: null,
    busy: 0, gen: 0,
  };
  window.__pseudocheck = { S, engine };

  function num(n) { return Number(n).toLocaleString('ko-KR'); }
  function pct(n, d) { return d ? (n * 100 / d).toFixed(1) + '%' : '0%'; }
  function esc(s) {
    return String(s).replace(/[&<>"]/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' }[c]));
  }
  function setStatus(id, text, cls) { const el = $(id); el.textContent = text; el.className = 'status' + (cls ? ' ' + cls : ''); }
  function show(id, on) { $(id).hidden = !on; }
  function sizeText(n) {
    if (n < 1024) return n + ' B';
    if (n < 1048576) return (n / 1024).toFixed(1) + ' KB';
    return (n / 1048576).toFixed(1) + ' MB';
  }
  function today() {
    const d = new Date();
    return d.getFullYear() + '-' + String(d.getMonth() + 1).padStart(2, '0') + '-' + String(d.getDate()).padStart(2, '0');
  }
  $('ref-date').value = today();

  // what the engine gets: the plan
  function plan(extra) {
    const o = {
      sheet: S.sheet, header: S.header,
      columns: S.cols.map((c) => {
        const x = { role: c.role };
        if (c.role === 'qi') { x.hier = c.hier; if (c.hier === 'mask') x.mask = c.mask || 3; }
        if (c.max != null) x.max = c.max;
        if (c.weight != null && c.weight !== 1) x.weight = c.weight;
        return x;
      }),
      k: Math.max(2, Number($('k').value) || 5),
      suppress: Number($('suppress').value),
      mode: S.mode,
    };
    if ($('l').value && hasSensitive()) o.l = Number($('l').value);
    if (S.cols.some((c) => c.role === 'qi' && c.hier === 'birth')) o.ref_date = $('ref-date').value || today();
    return Object.assign(o, extra || {});
  }
  function hasSensitive() { return S.cols.some((c) => c.role === 'sensitive'); }

  // ---------------------------------------------------------------- file
  async function setFile(name, bytes, size) {
    S.name = name; S.bytes = bytes; S.size = size == null ? bytes.length : size;
    S.sheet = null; S.header = null; S.node = null; S.sort = null;
    await inspect({});
  }

  async function inspect(opts) {
    const gen = ++S.gen;
    setStatus('file-status', '읽는 중…');
    const r = await engine.call('inspect', S.bytes, opts);
    if (gen !== S.gen) return;
    if (r.meta.error) {
      S.file = null;
      renderFile(r.meta.message);
      ['step-roles', 'step-risk', 'step-goal', 'step-cands', 'step-preview', 'step-save'].forEach((id) => show(id, false));
      setStatus('file-status', '');
      return;
    }
    S.file = r.meta.file;
    S.sheet = r.meta.file.sheet;
    S.header = r.meta.file.header;
    S.cols = r.meta.columns.map((c) => ({ name: c.name, role: c.role, hier: c.hier, mask: c.mask, why: c.why, sample: c.sample, levels: c.levels, max: null, weight: 1 }));
    setStatus('file-status', '');
    renderFile();
    renderRoles();
    await refresh();
  }

  function kindText(info) {
    if (info.kind === 'xlsx') return '엑셀 파일';
    const enc = info.encoding === 'cp949' ? ' (옛 한글 형식)' : '';
    return (info.kind === 'tsv' ? '탭으로 나눈 글 파일' : 'CSV 파일') + enc;
  }

  function renderFile(error) {
    const box = $('fileinfo');
    $('drop').classList.add('loaded');
    $('drop').querySelector('.drop-text').textContent = '다른 파일로 바꾸기';
    box.hidden = false;
    let h = '<div class="fname">' + esc(S.name) + '</div><div class="muted">' + sizeText(S.size);
    if (error) { box.innerHTML = h + '</div><div class="err">' + esc(error) + '</div>'; return; }
    const f = S.file;
    h += ' · ' + kindText(f) + ' · 자료 ' + num(f.rows) + '줄</div>';
    if (f.sheets.length > 1) {
      h += '<label>시트<select data-act="sheet">';
      f.sheets.forEach((s, i) => {
        h += '<option value="' + i + '"' + (i === f.sheet ? ' selected' : '') + '>' + esc(s.name) + (s.hidden ? ' (숨김)' : '') + ' · ' + num(s.rows) + '줄</option>';
      });
      h += '</select></label>';
    }
    h += '<label>머리글(열 이름) 행<select data-act="header">';
    const top = f.top || [];
    for (let i = 0; i < Math.max(top.length, f.header + 1); i++) {
      const cells = top[i];
      const label = (i + 1) + '행' + (cells ? ': ' + cells.join(', ') : ' (자료 줄)');
      h += '<option value="' + i + '"' + (i === f.header ? ' selected' : '') + '>' + esc(label.length > 60 ? label.slice(0, 59) + '…' : label) + '</option>';
    }
    h += '</select></label>';
    box.innerHTML = h;
    box.querySelector('[data-act="header"]').onchange = (e) => inspect({ sheet: S.sheet, header: Number(e.target.value) });
    const sh = box.querySelector('[data-act="sheet"]');
    if (sh) sh.onchange = (e) => inspect({ sheet: Number(e.target.value) });
  }

  async function readFile(file) {
    if (!file) return;
    setStatus('file-status', '읽는 중…');
    const bytes = new Uint8Array(await file.arrayBuffer());
    await setFile(file.name, bytes, file.size);
  }
  const drop = $('drop');
  const input = $('file');
  drop.onclick = () => input.click();
  drop.onkeydown = (e) => { if (e.key === 'Enter' || e.key === ' ') { e.preventDefault(); input.click(); } };
  input.onchange = () => { readFile(input.files[0]); input.value = ''; };
  const card = $('step-file');
  card.addEventListener('dragover', (e) => { e.preventDefault(); drop.classList.add('over'); });
  card.addEventListener('dragleave', () => drop.classList.remove('over'));
  card.addEventListener('drop', (e) => { e.preventDefault(); drop.classList.remove('over'); readFile(e.dataTransfer && e.dataTransfer.files[0]); });
  window.addEventListener('dragover', (e) => e.preventDefault());
  window.addEventListener('drop', (e) => e.preventDefault());

  // ---------------------------------------------------------------- roles
  const ROLES = [
    ['id', '', '지움 (이름·번호 같은 식별자)'],
    ['qi', 'age', '준식별자: 나이'],
    ['qi', 'birth', '준식별자: 생년월일 → 나이'],
    ['qi', 'date', '준식별자: 날짜'],
    ['qi', 'region', '준식별자: 지역 (주소)'],
    ['qi', 'postcode', '준식별자: 우편번호'],
    ['qi', 'occupation', '준식별자: 직업 분류 코드'],
    ['qi', 'keep', '준식별자: 그대로 또는 *'],
    ['qi', 'mask', '준식별자: 뒤 3자 가림'],
    ['sensitive', '', '민감 정보 (진단·소득 등)'],
    ['other', '', '그대로 둠'],
  ];
  function roleKey(c) { return c.role === 'qi' ? 'qi:' + c.hier : c.role; }

  function renderRoles() {
    show('step-roles', true);
    let h = '<thead><tr><th>열</th><th>예시 값</th><th>역할</th><th>이유</th></tr></thead><tbody>';
    S.cols.forEach((c, i) => {
      h += '<tr class="' + (c.role === 'id' ? 'id' : '') + '"><td>' + esc(c.name) + '</td><td class="sample">' + esc((c.sample || []).join(', ')) +
        '</td><td><select data-col="' + i + '" aria-label="' + esc(c.name) + ' 열 역할">';
      for (const [r, hr, label] of ROLES) {
        const key = r === 'qi' ? 'qi:' + hr : r;
        h += '<option value="' + key + '"' + (key === roleKey(c) ? ' selected' : '') + '>' + label + '</option>';
      }
      h += '</select></td><td class="why">' + esc(c.why || '') + '</td></tr>';
    });
    $('roles').innerHTML = h + '</tbody>';
    $('roles').querySelectorAll('select').forEach((sel) => {
      sel.onchange = () => {
        const c = S.cols[Number(sel.dataset.col)];
        const [r, hr] = sel.value.split(':');
        c.role = r; c.hier = hr || null; c.why = '직접 고름'; c.max = null; c.levels = null;
        S.node = null;
        renderRoles();
        refresh();
      };
    });
    show('refbox', S.cols.some((c) => c.role === 'qi' && c.hier === 'birth'));
    $('l').disabled = !hasSensitive();
  }
  $('ref-date').onchange = () => { S.node = null; refresh(); };

  // ---------------------------------------------------------------- risk + search
  let timer = null;
  let waiting = false;
  function refresh() {
    clearTimeout(timer);
    // counted as busy from now, so nobody reads the page between the change and the run
    if (!waiting) { waiting = true; S.busy++; }
    return new Promise((resolve) => {
      timer = setTimeout(() => { waiting = false; S.busy--; run().then(resolve); }, 30);
    });
  }

  async function run() {
    const gen = ++S.gen;
    S.busy++;
    setStatus('file-status', '계산 중…');
    try {
      const o = plan();
      const r = await engine.call('risk', S.bytes, o);
      if (gen !== S.gen) return;
      if (r.meta.error) {
        $('risk-summary').textContent = r.meta.message;
        show('step-risk', true);
        ['step-goal', 'step-cands', 'step-preview', 'step-save'].forEach((id) => show(id, false));
        return;
      }
      S.risk = r.meta;
      // the levels of the quasi columns, for the limits table
      for (const q of r.meta.qi) S.cols[q.column].levels = q.levels;
      renderRisk();
      renderLimits();
      const s = await engine.call('search', S.bytes, o);
      if (gen !== S.gen) return;
      S.search = s.meta.error ? null : s.meta;
      const keep = S.node && S.search && S.search.candidates.some((c) => same(c.node, S.node));
      if (!keep) S.node = S.search && S.search.candidates.length ? S.search.candidates[0].node : null;
      renderCands();
      await preview(gen);
    } finally {
      S.busy--;
      if (gen === S.gen) setStatus('file-status', '');
    }
  }
  function same(a, b) { return a && b && a.length === b.length && a.every((x, i) => x === b[i]); }

  function renderRisk() {
    const R = S.risk;
    const r = R.risk;
    show('step-risk', true);
    if (!R.qi.length) {
      $('risk-summary').textContent = '준식별자 열이 없어요. 2단계에서 나이·성별·지역·날짜 같은 열을 준식별자로 정해 주세요.';
      $('risk-tiles').innerHTML = '';
      $('risk-notes').innerHTML = '';
      $('risky').innerHTML = '';
      ['step-goal', 'step-cands', 'step-preview', 'step-save'].forEach((id) => show(id, false));
      return;
    }
    const k = R.k;
    $('risk-summary').innerHTML = '지금 그대로 내보내면 <b>' + num(r.rows) + '명 중 ' + num(r.unique) + '명(' + pct(r.unique, r.rows) +
      ')</b>이 준식별자 조합만으로 혼자 드러나요.';
    const tile = (cls, n, l) => '<div class="tile ' + cls + '"><span class="n">' + n + '</span><span class="l">' + l + '</span></div>';
    $('risk-tiles').innerHTML =
      tile(r.unique ? 'risk' : 'good', num(r.unique), '혼자인 사람') +
      tile(r.below_k_rows ? 'mid' : 'good', num(r.below_k_rows), k + '명 미만 무리에 든 사람') +
      tile('', num(r.classes), '무리 수') +
      (R.l ? tile(r.below_l_classes ? 'mid' : 'good', num(r.below_l_classes), '민감 정보 ' + R.l + '종 미만 무리') : '');
    const notes = [];
    for (const u of R.unknown) {
      notes.push('<li class="warn">' + esc(u.name) + ': 알 수 없는 ' + esc(u.what) + ' ' + num(u.count) + '개' +
        (u.examples.length ? ' (예: ' + u.examples.map(esc).join(', ') + ')' : '') + '. 그대로 남아 혼자인 사람이 되기 쉬워요.</li>');
    }
    for (const b of R.bad_birth) {
      notes.push('<li class="warn">' + esc(S.cols[b.column].name) + ': 나이로 바꾸지 못한 날짜 ' + num(b.count) + '개</li>');
    }
    if (R.common) {
      const c = R.common.risk;
      notes.push('<li>흔히 쓰는 방법(' + esc(R.common.text) + ')으로 뭉개도 혼자인 사람 ' + num(c.unique) + '명(' + pct(c.unique, c.rows) + '), ' +
        k + '명 미만 무리에 든 사람 ' + num(c.below_k_rows) + '명이 남아요.</li>');
    }
    $('risk-notes').innerHTML = notes.join('');
    const top = R.risky.top;
    let h = '<thead><tr>';
    R.qi.forEach((q, i) => { h += '<th>' + esc(q.name) + ' <span class="muted">(' + esc(R.risky.levels[i]) + ')</span></th>'; });
    h += '<th class="nr">혼자인 사람</th><th class="nr">' + k + '명 미만 무리에 든 사람</th></tr></thead><tbody>';
    for (const g of top) {
      h += '<tr>' + g.key.map((v) => '<td>' + esc(v === '' ? '(빈칸)' : v) + '</td>').join('') + '<td class="nr">' + num(g.unique) + '</td><td class="nr">' + num(g.below_k) + '</td></tr>';
    }
    if (!top.length) h += '<tr><td colspan="' + (R.qi.length + 2) + '" class="empty">' + k + '명 미만 무리가 없어요.</td></tr>';
    $('risky').innerHTML = h + '</tbody>';
    show('step-goal', true);
  }

  const WEIGHTS = [[1, '보통'], [2, '높음'], [4, '매우 높음']];
  function renderLimits() {
    const R = S.risk;
    let h = '<thead><tr><th>열</th><th>여기까지만 뭉개기</th><th>중요도</th></tr></thead><tbody>';
    for (const q of R.qi) {
      const c = S.cols[q.column];
      h += '<tr><td>' + esc(q.name) + '</td><td><select data-max="' + q.column + '" aria-label="' + esc(q.name) + ' 최대 단계"><option value="">제한 없음 (* 까지)</option>';
      q.levels.slice(0, -1).forEach((lv, i) => {
        h += '<option value="' + i + '"' + (c.max === i ? ' selected' : '') + '>' + esc(lv) + (i === 0 ? ' (뭉개지 않음)' : '까지') + '</option>';
      });
      h += '</select></td><td><select data-weight="' + q.column + '" aria-label="' + esc(q.name) + ' 중요도">';
      for (const [w, l] of WEIGHTS) h += '<option value="' + w + '"' + (c.weight === w ? ' selected' : '') + '>' + l + '</option>';
      h += '</select></td></tr>';
    }
    $('limits').innerHTML = h + '</tbody>';
    $('limits').querySelectorAll('[data-max]').forEach((s) => {
      s.onchange = () => { S.cols[Number(s.dataset.max)].max = s.value === '' ? null : Number(s.value); refresh(); };
    });
    $('limits').querySelectorAll('[data-weight]').forEach((s) => {
      s.onchange = () => { S.cols[Number(s.dataset.weight)].weight = Number(s.value); refresh(); };
    });
  }
  for (const id of ['k', 'l', 'suppress']) $(id).onchange = () => refresh();

  // ---------------------------------------------------------------- candidates
  const COLS = [
    ['n', '번호', (c, i) => i + 1],
    ['suppressed', '지우는 행', (c) => c.suppressed],
    ['classes', '무리 수', (c) => c.classes],
    ['avg_class', '평균 무리 크기', (c) => c.avg_class],
    ['below_l_classes', 'l 미만 무리', (c) => c.below_l_classes],
    ['weighted_loss', '손실', (c) => c.weighted_loss],
  ];
  function renderCands() {
    const R = S.search;
    show('step-cands', true);
    if (!R || !R.candidates.length) {
      $('cand-summary').textContent = R && R.refused ? R.refused :
        '목표를 맞추는 방법이 없어요. 지울 수 있는 행을 늘리거나, 열마다 둔 제한을 풀거나, k를 줄여 보세요.';
      $('cands').innerHTML = '';
      show('step-preview', false);
      show('step-save', false);
      return;
    }
    $('cand-summary').innerHTML = '모든 무리를 <b>' + R.k + '명 이상</b>' + (R.l ? '(민감 정보 ' + R.l + '종 이상)' : '') + '으로 만드는 방법 <b>' +
      R.candidates.length + '가지</b>를 찾았어요. 지우는 행은 ' + num(R.limit_rows) + '행까지예요.';
    const list = R.candidates.map((c, i) => ({ c, i }));
    if (S.sort) {
      const [key, dir] = S.sort;
      const qi = key.startsWith('q') ? Number(key.slice(1)) : -1;
      const val = (x) => qi >= 0 ? x.c.node[qi] : COLS.find((k) => k[0] === key)[2](x.c, x.i);
      list.sort((a, b) => (val(a) - val(b)) * dir || a.i - b.i);
    }
    let h = '<thead><tr><th class="sortable nr" data-sort="n">번호</th>';
    R.qi.forEach((q, i) => { h += '<th class="sortable" data-sort="q' + i + '">' + esc(q.name) + '</th>'; });
    for (const [key, label] of COLS.slice(1)) {
      if (key === 'below_l_classes' && !R.l) continue;
      h += '<th class="sortable nr" data-sort="' + key + '">' + label + '</th>';
    }
    h += '</tr></thead><tbody>';
    for (const { c, i } of list) {
      const sel = same(c.node, S.node);
      h += '<tr data-i="' + i + '" tabindex="0" aria-selected="' + sel + '"><td class="nr">' + (i + 1) + '</td>' +
        c.levels.map((l) => '<td>' + esc(l) + '</td>').join('') +
        '<td class="nr">' + num(c.suppressed) + '</td><td class="nr">' + num(c.classes) + '</td><td class="nr">' + c.avg_class.toFixed(1) + '</td>' +
        (R.l ? '<td class="nr">' + num(c.below_l_classes) + '</td>' : '') + '<td class="nr">' + c.weighted_loss.toFixed(3) + '</td></tr>';
    }
    $('cands').innerHTML = h + '</tbody>';
    $('cands').querySelectorAll('th[data-sort]').forEach((th) => {
      const key = th.dataset.sort;
      if (S.sort && S.sort[0] === key) th.setAttribute('aria-sort', S.sort[1] > 0 ? 'ascending' : 'descending');
      th.onclick = () => {
        S.sort = S.sort && S.sort[0] === key ? [key, -S.sort[1]] : [key, 1];
        renderCands();
      };
    });
    $('cands').querySelectorAll('tbody tr').forEach((tr) => {
      const pick = () => { S.node = R.candidates[Number(tr.dataset.i)].node; renderCands(); preview(S.gen); };
      tr.onclick = pick;
      tr.onkeydown = (e) => { if (e.key === 'Enter' || e.key === ' ') { e.preventDefault(); pick(); } };
    });
  }

  // ---------------------------------------------------------------- preview
  async function preview(gen) {
    if (!S.node) { show('step-preview', false); show('step-save', false); return; }
    const r = await engine.call('preview', S.bytes, plan({ node: S.node }));
    if (gen !== S.gen) return;
    if (r.meta.error) { $('pv-summary').textContent = r.meta.message; return; }
    S.preview = r.meta;
    const P = r.meta;
    show('step-preview', true);
    show('step-save', true);
    const rows = P.risk.rows;
    const kept = P.bands.reduce((a, b) => a + b.people, 0);
    $('pv-summary').innerHTML = '<b>' + esc(P.text) + '</b><br>' + (P.mode === 'star' ? '준식별자를 *로 바꾸는 행 ' : '지우는 행 ') + num(P.removed) +
      '행 (' + pct(P.removed, rows) + '), 목표를 맞추는 무리에 든 사람 ' + num(kept) + '명.';
    let h = '<thead><tr>';
    P.names.forEach((n) => { h += '<th>' + esc(n) + '</th>'; });
    h += '<th class="arrow"></th>';
    P.names.forEach((n) => { h += '<th>' + esc(n) + ' (후)</th>'; });
    h += '</tr></thead><tbody>';
    for (const r2 of P.rows) {
      h += '<tr>' + r2.before.map((v) => '<td>' + esc(v) + '</td>').join('') + '<td class="arrow">→</td>' +
        r2.after.map((v) => '<td class="after">' + esc(v) + '</td>').join('') + '</tr>';
    }
    $('pv-rows').innerHTML = h + '</tbody>';
    const max = Math.max(1, ...P.bands.map((b) => b.people));
    $('bands').innerHTML = P.bands.map((b) => '<div class="band"><span>' + esc(b.label) + '</span><span class="bar"><span style="width:' +
      (b.people * 100 / max).toFixed(1) + '%"></span></span><span class="n">' + num(b.people) + '명</span></div>').join('');
  }
  document.querySelectorAll('input[name="mode"]').forEach((r) => {
    r.onchange = () => { S.mode = r.value; preview(S.gen); };
  });

  // ---------------------------------------------------------------- save
  // The Claude artifact viewer blocks <a download>; its downloads capability
  // saves instead. Ask once, early, and never wait on it for long.
  const downloadsP = window.claude && typeof window.claude.use === 'function'
    ? Promise.resolve(window.claude.use('downloads')).catch(() => null)
    : Promise.resolve(null);

  async function saveFile(filename, bytes, mime) {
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

  function base() { return S.name.replace(/\.[^.]+$/, '') || '자료'; }
  async function download(op, extra, suffix, mime) {
    if (!S.node) return;
    setStatus('save-status', '만드는 중…');
    const r = await engine.call(op, S.bytes, plan(Object.assign({ node: S.node }, extra)));
    if (r.meta.error) { setStatus('save-status', r.meta.message, 'warn'); return; }
    if (await saveFile(base() + suffix, r.data, mime)) setStatus('save-status', '받았어요: ' + base() + suffix, 'ok');
  }
  $('dl-xlsx').onclick = () => download('xlsx', {}, '-가명처리.xlsx', 'application/vnd.openxmlformats-officedocument.spreadsheetml.sheet');
  $('dl-hwpx').onclick = () => download('report', { format: 'hwpx' }, '-검토보고서.hwpx', 'application/hwp+zip');
  $('dl-docx').onclick = () => download('report', { format: 'docx' }, '-검토보고서.docx', 'application/vnd.openxmlformats-officedocument.wordprocessingml.document');
})();
