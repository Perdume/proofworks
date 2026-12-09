// 엑셀 비교 (sheetdiff) web app. The engine is the sheetdiff WebAssembly module
// (Rust crates sheetdiff, ooxml, zipkit, hanenc, csvguard), run in a Web Worker
// so big files do not freeze the page. Nothing leaves the browser: no network
// code exists in this file.
'use strict';
(function () {
  const $ = (id) => document.getElementById(id);
  const LIMIT = 2000;

  // ---------------------------------------------------------------- engine
  function wasmBytes() {
    const s = atob(SHEETDIFF_WASM_B64);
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
          '\nlet call;self.onmessage=async(e)=>{const m=e.data;if(m.wasm){try{const r=await WebAssembly.instantiate(m.wasm,{});call=sheetdiffGlue(r.instance);self.postMessage({ready:true});}catch(err){self.postMessage({ready:false,error:String(err)});}return;}' +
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
        direct = sheetdiffGlue(r.instance);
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
  window.__sheetdiffEngine = engine; // for the browser test

  // ---------------------------------------------------------------- state
  const S = {
    a: null, // { name, size, bytes, info, sheet, header, error }
    b: null,
    key: null, // null: automatic; [] row order; ['사번']
    meta: null,
    filter: 'all',
    query: '',
  };

  function pack(a, b) {
    const out = new Uint8Array(4 + a.length + b.length);
    new DataView(out.buffer).setUint32(0, a.length, true);
    out.set(a, 4);
    out.set(b, 4 + a.length);
    return out;
  }

  function sizeText(n) {
    if (n < 1024) return n + ' B';
    if (n < 1048576) return (n / 1024).toFixed(1) + ' KB';
    return (n / 1048576).toFixed(1) + ' MB';
  }
  function num(n) { return Number(n).toLocaleString('ko-KR'); }
  function esc(s) {
    return String(s).replace(/[&<>"]/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' }[c]));
  }
  function setStatus(id, text, cls) { const el = $(id); el.textContent = text; el.className = 'status' + (cls ? ' ' + cls : ''); }
  function show(id, on) { $(id).hidden = !on; }

  // ---------------------------------------------------------------- files
  async function setFile(side, name, bytes, size) {
    S[side] = { name, size: size == null ? bytes.length : size, bytes, info: null, sheet: null, header: null, error: null };
    S.key = null;
    await inspectSide(side, {});
    renderSlot(side);
    // the new version: the sheet named like the old version's, when there is one
    if (S.a && S.b && S.a.info && S.b.info) {
      const want = S.a.info.sheets[S.a.sheet] && S.a.info.sheets[S.a.sheet].name;
      const j = S.b.info.sheets.findIndex((s) => s.name === want);
      if (side === 'b' && j >= 0 && j !== S.b.sheet) {
        await inspectSide('b', { sheet: j });
        renderSlot('b');
      }
    }
    await compare();
  }

  async function inspectSide(side, opts) {
    const f = S[side];
    const r = await engine.call('inspect', f.bytes, opts);
    if (r.meta.error) {
      f.error = r.meta.message;
      f.info = null;
      return;
    }
    f.error = null;
    f.info = r.meta.file;
    f.top = r.meta.top;
    f.guess = r.meta.guess;
    f.sheet = r.meta.file.sheet;
    f.header = r.meta.file.header;
  }

  function kindText(info) {
    if (info.kind === 'xlsx') return '엑셀 파일';
    const enc = info.encoding === 'cp949' ? ' (옛 한글 형식)' : '';
    return (info.kind === 'tsv' ? '탭으로 나눈 글 파일' : 'CSV 파일') + enc;
  }

  function rowLabel(cells, i) {
    const t = (cells || []).filter((c) => c !== '').slice(0, 4).join(', ');
    return (i + 1) + '행: ' + (t.length > 46 ? t.slice(0, 45) + '…' : t || '(빈 줄)');
  }

  function renderSlot(side) {
    const f = S[side];
    const box = $('info-' + side);
    const slot = $('slot-' + side);
    if (!f) {
      slot.classList.remove('loaded');
      box.hidden = true;
      return;
    }
    slot.classList.add('loaded');
    slot.querySelector('.drop-text').textContent = '다른 파일로 바꾸기';
    box.hidden = false;
    let h = '<div class="fname">' + esc(f.name) + '</div><div class="muted">' + sizeText(f.size);
    if (f.error) {
      box.innerHTML = h + '</div><div class="err">' + esc(f.error) + '</div>';
      return;
    }
    const info = f.info;
    h += ' · ' + kindText(info) + '</div>';
    if (info.sheets.length > 1) {
      h += '<label>시트<select data-act="sheet">';
      info.sheets.forEach((s, i) => {
        h += '<option value="' + i + '"' + (i === f.sheet ? ' selected' : '') + '>' + esc(s.name) +
          (s.hidden ? ' (숨김)' : '') + ' · ' + num(s.rows) + '줄</option>';
      });
      h += '</select></label>';
    }
    h += '<label>머리글(열 이름) 행<select data-act="header">';
    const top = f.top || [];
    const n = Math.max(top.length, f.header + 1);
    for (let i = 0; i < n; i++) {
      h += '<option value="' + i + '"' + (i === f.header ? ' selected' : '') + '>' + esc(rowLabel(top[i], i)) +
        (i === f.guess ? ' (찾은 행)' : '') + '</option>';
    }
    h += '</select></label><div class="muted">자료 ' + num(info.rows) + '줄 · 열 ' + info.columns.length + '개</div>';
    box.innerHTML = h;
    box.querySelector('[data-act="header"]').onchange = async (e) => {
      f.header = Number(e.target.value);
      S.key = null;
      await inspectSide(side, { sheet: f.sheet, header: f.header });
      renderSlot(side);
      await compare();
    };
    const sh = box.querySelector('[data-act="sheet"]');
    if (sh) {
      sh.onchange = async (e) => {
        S.key = null;
        await inspectSide(side, { sheet: Number(e.target.value) });
        renderSlot(side);
        await compare();
      };
    }
  }

  async function readFile(side, file) {
    setStatus('file-status', '읽는 중…');
    const bytes = new Uint8Array(await file.arrayBuffer());
    setStatus('file-status', '');
    await setFile(side, file.name, bytes, file.size);
  }

  async function dropped(side, files) {
    const list = Array.from(files || []).filter((f) => f.size >= 0);
    if (list.length === 0) return;
    if (list.length >= 2) {
      // two at once: the older file is the old version
      list.sort((x, y) => x.lastModified - y.lastModified);
      await readFile('a', list[0]);
      await readFile('b', list[1]);
      return;
    }
    await readFile(side, list[0]);
  }

  for (const side of ['a', 'b']) {
    const drop = $('drop-' + side);
    const input = $('file-' + side);
    drop.onclick = () => input.click();
    drop.onkeydown = (e) => { if (e.key === 'Enter' || e.key === ' ') { e.preventDefault(); input.click(); } };
    input.onchange = () => { dropped(side, input.files); input.value = ''; };
    const slot = $('slot-' + side);
    slot.addEventListener('dragover', (e) => { e.preventDefault(); drop.classList.add('over'); });
    slot.addEventListener('dragleave', () => drop.classList.remove('over'));
    slot.addEventListener('drop', (e) => {
      e.preventDefault();
      drop.classList.remove('over');
      dropped(side, e.dataTransfer && e.dataTransfer.files);
    });
  }
  // a drop elsewhere on the page must not open the file in the tab
  window.addEventListener('dragover', (e) => e.preventDefault());
  window.addEventListener('drop', (e) => e.preventDefault());

  $('swap').onclick = async () => {
    [S.a, S.b] = [S.b, S.a];
    S.key = null;
    renderSlot('a');
    renderSlot('b');
    await compare();
  };

  const enc = new TextEncoder();
  const SAMPLE_A = '사번,이름,부서,직급,내선\r\n00101,김민준,영업팀,과장,2101\r\n00102,이서연,총무팀,대리,2102\r\n00105,박지호,개발팀,차장,3105\r\n00108,최수아,개발팀,대리,3108\r\n00110,정우진,기획팀,사원,2110\r\n00117,조도윤,인사팀,과장,2117\r\n';
  const SAMPLE_B = '사번,이름,부서,직급,내선\r\n00101,김민준,영업팀,과장,2101\r\n00102,이서연,총무팀,과장,2102\r\n00105,박지호,플랫폼팀,차장,3105\r\n00108,최수아,개발팀,대리,3108\r\n00110,정우진,기획팀,사원,2111\r\n00131,한지민,개발팀,사원,3131\r\n';
  $('sample').onclick = async () => {
    S.a = null;
    await setFile('a', '예시_11월_명단.csv', enc.encode(SAMPLE_A));
    await setFile('b', '예시_12월_명단.csv', enc.encode(SAMPLE_B));
  };

  // ---------------------------------------------------------------- compare
  function options() {
    return {
      sheet_a: S.a.sheet, header_a: S.a.header, sheet_b: S.b.sheet, header_b: S.b.header,
      key: S.key, trim: $('opt-trim').checked, commas: $('opt-commas').checked,
      case: $('opt-case').checked, order: $('opt-order').checked,
      name_a: S.a.name, name_b: S.b.name,
    };
  }

  let cmpSeq = 0;
  async function compare() {
    const ready = S.a && S.b && S.a.info && S.b.info;
    show('step-how', !!ready);
    show('step-result', !!ready);
    show('step-save', !!ready);
    if (!ready) return;
    const my = ++cmpSeq;
    $('summary').textContent = '비교하는 중…';
    const r = await engine.call('compare', pack(S.a.bytes, S.b.bytes), Object.assign(options(), { limit: LIMIT }));
    if (my !== cmpSeq) return;
    if (r.meta.error) {
      S.meta = null;
      $('summary').textContent = r.meta.message;
      $('tiles').innerHTML = '';
      $('notes').innerHTML = '';
      $('result').innerHTML = '';
      show('step-save', false);
      return;
    }
    S.meta = r.meta;
    renderKey();
    renderResult();
  }

  function keyValue(names) { return JSON.stringify(names); }

  function renderKey() {
    const m = S.meta;
    const sel = $('key');
    let h = '';
    const seen = new Set();
    const rec = m.recommended ? keyValue(m.recommended) : null;
    for (const k of m.keys) {
      const v = keyValue(k.names);
      seen.add(v);
      const pct = Math.round(k.unique * 100);
      const extra = v === rec ? ' (추천)'
        : k.row_number ? ' (순번: 줄이 빠지면 번호가 밀려요)'
        : k.unique < 1 ? ' (겹치는 값 있음, ' + pct + '% 다름)' : '';
      h += '<option value="' + esc(v) + '">' + esc(k.names.join(' + ')) + extra + '</option>';
    }
    const cur = keyValue(m.key);
    if (m.key.length && !seen.has(cur)) h += '<option value="' + esc(cur) + '">' + esc(m.key.join(' + ')) + '</option>';
    for (const c of m.a.columns) {
      const v = keyValue([c]);
      if (!seen.has(v) && v !== cur) h += '<option value="' + esc(v) + '">' + esc(c) + '</option>';
    }
    h += '<option value="[]">키 열 없이 줄 순서대로 비교</option>';
    sel.innerHTML = h;
    sel.value = m.key.length ? cur : '[]';
    $('key-note').textContent = m.key.length
      ? "'" + m.key.join(' + ') + "' 값이 같은 줄끼리 짝지어 비교했어요."
      : (m.keys.some((k) => k.unique >= 1) ? '줄 순서대로 비교했어요.' : '줄마다 다른 값을 가진 열이 없어 줄 순서대로 비교했어요.');
    $('opt-order-box').hidden = m.key.length > 0;
  }

  $('key').onchange = async () => {
    S.key = JSON.parse($('key').value);
    await compare();
  };
  for (const id of ['opt-trim', 'opt-commas', 'opt-case', 'opt-order']) $(id).onchange = () => compare();

  function renderResult() {
    const m = S.meta;
    const s = m.summary;
    const same = s.added + s.removed + s.changed_rows === 0;
    $('summary').innerHTML = same
      ? '<b>두 파일의 내용이 같아요.</b> (' + num(s.rows_b) + '줄)'
      : '옛 판 ' + num(s.rows_a) + '줄 → 새 판 ' + num(s.rows_b) + '줄. 그대로인 줄은 ' + num(s.same) + '줄이에요.';
    const tiles = [
      ['all', '전체 차이', s.added + s.removed + s.changed_rows],
      ['add', '추가된 줄', s.added],
      ['del', '삭제된 줄', s.removed],
      ['chg', '바뀐 줄', s.changed_rows],
    ];
    $('tiles').innerHTML = tiles.map(([k, l, n]) =>
      '<button type="button" class="tile ' + k + '" data-f="' + k + '" aria-pressed="' + (S.filter === k) + '"><span class="n">' + num(n) +
      '</span><span class="l">' + l + (k === 'chg' ? ' · 칸 ' + num(s.changed_cells) + '개' : '') + '</span></button>').join('');
    for (const b of $('tiles').querySelectorAll('.tile')) {
      b.onclick = () => { S.filter = b.dataset.f; renderResult(); };
    }
    const notes = [];
    if (m.columns_added.length) notes.push(['', '새 판에 생긴 열: ' + m.columns_added.join(', ')]);
    if (m.columns_removed.length) notes.push(['', '새 판에서 없어진 열: ' + m.columns_removed.join(', ') + ' (표 오른쪽에 옛 값으로 보여요)']);
    if (m.columns_renamed.length) notes.push(['', '이름이 조금 달라 같은 열로 맞췄어요: ' + m.columns_renamed.map((p) => p[0] + ' → ' + p[1]).join(', ')]);
    for (const d of m.dup_keys.slice(0, 5)) {
      notes.push(['warn', (d.side === 'a' ? '옛 판' : '새 판') + "에 '" + d.key + "'가 " + d.rows.length + '번 있어요 (' + d.rows.join(', ') + '행). 위에서부터 차례로 짝지었어요.']);
    }
    if (m.dup_keys.length > 5) notes.push(['warn', '겹치는 키가 ' + (m.dup_keys.length - 5) + '개 더 있어요. 보고서 요약 시트에서 볼 수 있어요.']);
    if (s.blank_keys) notes.push(['warn', "'" + m.key.join(' + ') + "' 칸이 빈 줄이 " + num(s.blank_keys) + '줄 있어요. 다른 칸이 모두 같은 줄끼리만 짝지었어요.']);
    if (s.moved && m.mode === 'key') notes.push(['', '자리만 옮긴 줄이 ' + num(s.moved) + '줄 있어요 (차이로 세지 않았어요).']);
    $('notes').innerHTML = notes.map(([c, t]) => '<li' + (c ? ' class="' + c + '"' : '') + '>' + esc(t) + '</li>').join('');
    renderTable();
  }

  function renderTable() {
    const m = S.meta;
    const q = S.query.trim().toLowerCase();
    const rows = m.rows.filter((r) => (S.filter === 'all' || r.t === S.filter) &&
      (!q || r.v.some((v) => v.toLowerCase().includes(q)) || (r.c || []).some((c) => c[1].toLowerCase().includes(q))));
    const gone = new Set(m.columns_removed);
    let h = '<thead><tr><th>구분</th><th>행 (옛→새)</th>';
    m.columns.forEach((c, i) => {
      const isGone = i >= m.b.columns.length && gone.has(c);
      h += '<th' + (isGone ? ' class="gone" title="새 판에 없는 열"' : '') + '>' + esc(c) + '</th>';
    });
    h += '</tr></thead><tbody>';
    const KIND = { add: '추가', del: '삭제', chg: '바뀜' };
    for (const r of rows) {
      const changed = new Map((r.c || []).map((c) => [c[0], c[1]]));
      const line = r.t === 'add' ? '→ ' + r.b : r.t === 'del' ? r.a + ' →' : r.a === r.b ? String(r.a) : r.a + ' → ' + r.b;
      h += '<tr class="' + r.t + '"><td class="kind">' + KIND[r.t] + '</td><td class="line">' + line + '</td>';
      r.v.forEach((v, i) => {
        if (changed.has(i)) {
          const old = changed.get(i);
          h += '<td class="changed"><span class="old">' + (old === '' ? '(빈칸)' : esc(old)) + '</span>' + (v === '' ? '(빈칸)' : esc(v)) + '</td>';
        } else {
          h += v === '' ? '<td class="empty"></td>' : '<td>' + esc(v) + '</td>';
        }
      });
      h += '</tr>';
    }
    if (rows.length === 0) {
      h += '<tr><td colspan="' + (m.columns.length + 2) + '" class="empty">' +
        (m.rows.length === 0 ? '차이가 없어요.' : '조건에 맞는 줄이 없어요.') + '</td></tr>';
    }
    h += '</tbody>';
    $('result').innerHTML = h;
    $('shown').textContent = num(rows.length) + '줄 보임';
    const cut = $('cut');
    cut.hidden = !m.truncated;
    cut.textContent = m.truncated ? '화면에는 차이 ' + num(LIMIT) + '줄까지만 보여요. 보고서와 CSV에는 모두 들어 있어요.' : '';
  }

  let qTimer = 0;
  $('search').oninput = () => {
    clearTimeout(qTimer);
    qTimer = setTimeout(() => { S.query = $('search').value; if (S.meta) renderTable(); }, 120);
  };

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

  async function download(op, ext, mime) {
    if (!S.meta) return;
    setStatus('save-status', '만드는 중…');
    const r = await engine.call(op, pack(S.a.bytes, S.b.bytes), options());
    if (r.meta.error) {
      setStatus('save-status', r.meta.message, 'warn');
      return;
    }
    const name = '비교_' + baseName(S.a.name) + '_' + baseName(S.b.name) + ext;
    if (await saveFile(name, r.data, mime)) setStatus('save-status', name + ' 저장했어요.', 'ok');
  }
  $('dl-xlsx').onclick = () => download('report', '.xlsx', 'application/vnd.openxmlformats-officedocument.spreadsheetml.sheet');
  $('dl-csv').onclick = () => download('csv', '.csv', 'text/csv');

  engine.ready.catch((e) => setStatus('file-status', '비교 엔진을 시작하지 못했어요: ' + e, 'warn'));
})();
