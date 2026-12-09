// 카톡 대화 정리 (chatlog) web app. The engine is the chatlog WebAssembly module
// (Rust crates chatlog, kakaolog, ooxml, zipkit, hanenc, kpii), run in a Web
// Worker so big chats do not freeze the page. The worker keeps the chat it
// loaded; later calls send no bytes. Nothing leaves the browser: no network
// code exists in this file, and nothing is stored.
'use strict';
(function () {
  const $ = (id) => document.getElementById(id);
  const PAGE = 300;
  const enc = new TextEncoder();
  const NONE = new Uint8Array(0);

  // ---------------------------------------------------------------- engine
  function wasmBytes() {
    const s = atob(CHATLOG_WASM_B64);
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
          '\nlet call;self.onmessage=async(e)=>{const m=e.data;if(m.wasm){try{const r=await WebAssembly.instantiate(m.wasm,{});call=chatlogGlue(r.instance);self.postMessage({ready:true});}catch(err){self.postMessage({ready:false,error:String(err)});}return;}' +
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
        direct = chatlogGlue(r.instance);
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
  window.__chatlogEngine = engine; // for the browser test

  // ---------------------------------------------------------------- state
  const S = {
    file: null, // { name, size }
    info: null, // load metadata
    meta: null, // last query metadata
    rows: [], // shown rows so far
    people: new Set(),
    kinds: new Set(),
    hide: new Set(),
    seq: 0,
  };

  function num(n) { return Number(n).toLocaleString('ko-KR'); }
  function sizeText(n) {
    if (n < 1024) return n + ' 바이트';
    if (n < 1048576) return (n / 1024).toFixed(1) + ' KB';
    return (n / 1048576).toFixed(1) + ' MB';
  }
  function esc(s) {
    return String(s).replace(/[&<>"']/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' }[c]));
  }
  function setStatus(id, text, cls) { const el = $(id); el.textContent = text; el.className = 'status' + (cls ? ' ' + cls : ''); }
  function show(id, on) { $(id).hidden = !on; }
  const WEEK = ['일', '월', '화', '수', '목', '금', '토'];
  function weekday(d) { const [y, m, dd] = d.split('-').map(Number); return WEEK[new Date(Date.UTC(y, m - 1, dd)).getUTCDay()]; }

  // search words exactly as the engine splits them
  function words(q) {
    const out = [];
    let rest = q.trim();
    while (rest) {
      if (rest[0] === '"') {
        const end = rest.indexOf('"', 1);
        const w = (end < 0 ? rest.slice(1) : rest.slice(1, end)).trim();
        if (w) out.push(w.toLowerCase());
        rest = end < 0 ? '' : rest.slice(end + 1).trimStart();
      } else {
        const m = /\s/.exec(rest);
        const end = m ? m.index : rest.length;
        out.push(rest.slice(0, end).toLowerCase());
        rest = rest.slice(end).trimStart();
      }
    }
    return out;
  }

  function options() {
    const o = {
      people: [...S.people],
      kinds: [...S.kinds],
      q: $('q').value,
      from: $('from').value,
      to: $('to').value,
      doubt: $('doubt').checked,
      context: Number($('context').value),
    };
    if (S.hide.size || $('mask-pii').checked) o.mask = { people: [...S.hide], pii: $('mask-pii').checked };
    return o;
  }

  // ---------------------------------------------------------------- file
  async function setFile(name, bytes) {
    S.file = { name, size: bytes.length };
    S.info = null;
    S.people.clear();
    S.kinds.clear();
    S.hide.clear();
    $('step-file').classList.add('loaded');
    setStatus('file-status', '읽는 중…');
    let r;
    try {
      r = await engine.call('load', bytes, { name });
    } catch (e) {
      setStatus('file-status', '정리 엔진이 멈췄어요: ' + e.message, 'warn');
      return;
    }
    if (r.meta.error) {
      setStatus('file-status', r.meta.message, 'warn');
      show('fileinfo', false);
      for (const id of ['step-filter', 'step-result', 'step-save']) show(id, false);
      return;
    }
    S.info = r.meta;
    setStatus('file-status', '');
    resetFilters();
    renderFile();
    renderChoices();
    for (const id of ['step-filter', 'step-result', 'step-save']) show(id, true);
    await query();
  }

  function renderFile() {
    const f = S.info.file;
    const st = S.info.stats;
    const span = st.span ? st.span[0] + ' ~ ' + st.span[1] : '알 수 없음';
    let h = '<div class="fname">' + esc(S.file.name || '대화 파일') + ' <span class="muted">(' + sizeText(f.size) + ')</span></div><dl>';
    h += '<dt>대화방</dt><dd>' + esc(f.room || '(이름 없음)') + '</dd>';
    h += '<dt>내보낸 기기</dt><dd>' + esc(f.format_label) + (f.encoding === 'cp949' || f.encoding === 'mixed' ? ' · 옛 한글 형식' : '') + '</dd>';
    if (f.inner) h += '<dt>압축 안의 파일</dt><dd>' + esc(f.inner.name) + '</dd>';
    h += '<dt>기간</dt><dd>' + esc(span) + '</dd>';
    h += '<dt>메시지</dt><dd>' + num(f.talk) + '건, ' + num(S.info.people.length) + '명' + (f.messages > f.talk ? ' (알림 줄 ' + num(f.messages - f.talk) + '개 따로)' : '') + '</dd>';
    h += '<dt>원본 확인값</dt><dd class="hash" title="SHA-256">' + f.sha256 + '</dd>';
    h += '</dl>';
    if (f.doubtful) h += '<p class="warnline">⚠ 붙여 넣은 대화일 수 있어 확인이 필요한 메시지가 ' + num(f.doubtful) + '건 있어요. 표에서 노랗게 보여요.</p>';
    if (f.unparsed) h += '<p class="warnline">대화로 읽지 못한 줄이 ' + num(f.unparsed) + '줄 있어요 (' + f.unparsed_lines.slice(0, 10).join(', ') + (f.unparsed > 10 ? ' …' : '') + '번째 줄).</p>';
    $('fileinfo').innerHTML = h;
    show('fileinfo', true);
  }

  function chip(group, value, label, count) {
    return '<label class="chip"><input type="checkbox" data-g="' + group + '" value="' + esc(value) + '"> ' + esc(label) +
      (count != null ? ' <span class="muted">' + num(count) + '</span>' : '') + '</label>';
  }

  function renderChoices() {
    const people = S.info.people;
    $('people').innerHTML = people.map(([n, c]) => chip('people', n, n, c)).join('');
    const kinds = S.info.stats.kinds;
    $('kinds').innerHTML = Object.keys(S.info.labels.kinds).filter((k) => kinds[k]).map((k) => chip('kinds', k, S.info.labels.kinds[k], kinds[k])).join('');
    $('mask-people').innerHTML = people.map(([n]) => chip('hide', n, n + ' 이름 가리기')).join('');
    $('doubt-n').textContent = S.info.file.doubtful ? '(' + num(S.info.file.doubtful) + '건)' : '(없음)';
    $('doubt').disabled = !S.info.file.doubtful;
    const st = S.info.stats;
    if (st.span) {
      $('from').min = $('to').min = st.span[0].slice(0, 10);
      $('from').max = $('to').max = st.span[1].slice(0, 10);
    }
    for (const box of document.querySelectorAll('input[data-g]')) {
      box.onchange = () => {
        const set = S[box.dataset.g];
        box.checked ? set.add(box.value) : set.delete(box.value);
        query();
      };
    }
  }

  function resetFilters() {
    $('q').value = '';
    $('from').value = '';
    $('to').value = '';
    $('doubt').checked = false;
    $('context').value = '0';
    $('mask-pii').checked = false;
    S.people.clear();
    S.kinds.clear();
    for (const b of document.querySelectorAll('input[data-g="people"], input[data-g="kinds"]')) b.checked = false;
  }

  // ---------------------------------------------------------------- query
  async function query() {
    if (!S.info) return;
    const my = ++S.seq;
    const r = await engine.call('query', NONE, Object.assign(options(), { offset: 0, limit: PAGE }));
    if (my !== S.seq) return; // a newer query is on its way
    if (r.meta.error) {
      $('summary').textContent = r.meta.message;
      return;
    }
    S.meta = r.meta;
    S.rows = r.meta.shown;
    renderResult();
  }

  async function more() {
    const my = S.seq;
    const r = await engine.call('query', NONE, Object.assign(options(), { offset: S.rows.length, limit: PAGE }));
    if (my !== S.seq || r.meta.error) return;
    S.rows = S.rows.concat(r.meta.shown);
    renderTable();
  }

  function renderResult() {
    const m = S.meta;
    const total = S.info.file.messages;
    const filtered = m.matched !== total;
    let h = filtered
      ? '전체 ' + num(total) + '건 중 <b>' + num(m.matched) + '건</b>을 찾았어요.'
      : '대화 전체 <b>' + num(total) + '건</b>이에요.';
    if (m.context) h += ' 앞뒤 맥락 ' + num(m.context) + '건을 흐리게 함께 보여요.';
    $('summary').innerHTML = h;
    const notes = [];
    if (filtered) notes.push(['', '거른 조건: ' + m.filter]);
    if (m.doubtful) notes.push(['warn', '⚠ 확인이 필요한 메시지 ' + num(m.doubtful) + '건: 메시지 안에 붙여 넣은 다른 대화일 수 있어요. 원본 파일에서 줄 번호를 확인하세요.']);
    if (m.masked) notes.push(['', '가리기를 켰어요. 아래 표와 받는 문서에 가린 모습으로 나와요.']);
    $('notes').innerHTML = notes.map(([c, t]) => '<li' + (c ? ' class="' + c + '"' : '') + '>' + esc(t) + '</li>').join('');
    renderTable();
    renderStats();
  }

  function highlight(text, ws) {
    if (!ws.length) return esc(text);
    const low = text.toLowerCase();
    const marks = [];
    for (const w of ws) {
      let i = 0;
      while (w && (i = low.indexOf(w, i)) >= 0) { marks.push([i, i + w.length]); i += w.length; }
    }
    if (!marks.length || low.length !== text.length) return esc(text);
    marks.sort((a, b) => a[0] - b[0]);
    let out = '';
    let pos = 0;
    for (const [a, b] of marks) {
      if (a < pos) continue;
      out += esc(text.slice(pos, a)) + '<mark>' + esc(text.slice(a, b)) + '</mark>';
      pos = b;
    }
    return out + esc(text.slice(pos));
  }

  function renderTable() {
    const m = S.meta;
    const ws = words($('q').value);
    const reasons = S.info.labels.reasons;
    let h = '<thead><tr><th>원본 줄</th><th>시각</th><th>보낸 사람</th><th>내용</th></tr></thead><tbody>';
    let day = null;
    for (const r of S.rows) {
      if (r.d !== day) {
        h += '<tr class="day"><td colspan="4">' + (r.d ? r.d + ' (' + weekday(r.d) + ')' : '날짜 없음') + '</td></tr>';
        day = r.d;
      }
      const cls = [r.k === 'system' ? 'sys' : '', r.c ? 'ctx' : '', r.w ? 'doubt' : ''].filter(Boolean).join(' ');
      const line = r.e > r.l ? r.l + '–' + r.e : String(r.l);
      h += '<tr' + (cls ? ' class="' + cls + '"' : '') + ' data-line="' + r.l + '"><td class="n">' + line + '</td><td class="t"' +
        (r.u ? '' : ' title="원본에 시각이 없어 앞 메시지의 시각을 붙였어요"') + '>' + (r.u ? '' : '~') + r.t +
        '</td><td class="s" title="' + esc(r.s) + '">' + esc(r.s) + '</td><td class="x">' + highlight(r.x, ws);
      if (r.w) {
        h += '<span class="chk">⚠ 확인 필요: ' + esc(r.w.map((x) => reasons[x]).join('; ')) + '. 원본 ' + r.l + '번째 줄을 확인하세요.</span>';
      }
      h += '</td></tr>';
    }
    if (!S.rows.length) h += '<tr><td colspan="4" class="empty">조건에 맞는 메시지가 없어요.</td></tr>';
    h += '</tbody>';
    $('result').innerHTML = h;
    const left = m.rows - S.rows.length;
    $('more').hidden = left <= 0;
    $('more').textContent = '더 보기 (' + num(Math.min(left, PAGE)) + '건)';
    $('shown').textContent = num(S.rows.length) + ' / ' + num(m.rows) + '건 보임' + (left > 0 ? '. 받는 문서에는 모두 들어가요.' : '');
  }

  function renderStats() {
    const st = S.meta.stats;
    const people = st.people;
    const max = Math.max(1, ...people.map((p) => p[1]));
    const top = people.slice(0, 30);
    let h = top.map(([n, c, ch]) =>
      '<button type="button" class="bar" data-who="' + esc(n) + '" aria-pressed="' + S.people.has(n) + '" title="' + esc(n) + ': ' + num(c) + '건, 글자 ' + num(ch) + '자">' +
      '<span class="who">' + esc(n) + '</span><span class="track"><span class="fill" style="width:' + (100 * c / max).toFixed(2) + '%"></span></span>' +
      '<span class="val">' + num(c) + '건</span></button>').join('');
    if (people.length > top.length) h += '<p class="hint">외 ' + num(people.length - top.length) + '명</p>';
    if (!people.length) h = '<p class="hint">셀 메시지가 없어요.</p>';
    $('by-person').innerHTML = h;
    for (const b of $('by-person').querySelectorAll('.bar')) {
      b.onclick = () => {
        const who = b.dataset.who;
        S.people.has(who) ? S.people.delete(who) : S.people.add(who);
        for (const box of document.querySelectorAll('input[data-g="people"]')) box.checked = S.people.has(box.value);
        query();
      };
    }
    // by day, or by month for long chats
    let cols = st.days.map(([d, n]) => [d, n]);
    let label = (d) => d + ' (' + weekday(d) + ')';
    if (cols.length) {
      const first = new Date(cols[0][0] + 'T00:00:00Z');
      const last = new Date(cols[cols.length - 1][0] + 'T00:00:00Z');
      const span = Math.round((last - first) / 86400000) + 1;
      if (span <= 92) {
        const by = new Map(cols);
        cols = [];
        for (let t = first.getTime(); t <= last.getTime(); t += 86400000) {
          const d = new Date(t).toISOString().slice(0, 10);
          cols.push([d, by.get(d) || 0]);
        }
        $('h-time').textContent = '날짜별 메시지 수';
      } else {
        const by = new Map();
        for (const [d, n] of cols) by.set(d.slice(0, 7), (by.get(d.slice(0, 7)) || 0) + n);
        cols = [];
        let [y, mo] = st.days[0][0].split('-').map(Number);
        const end = st.days[st.days.length - 1][0].slice(0, 7);
        for (;;) {
          const k = y + '-' + String(mo).padStart(2, '0');
          cols.push([k, by.get(k) || 0]);
          if (k >= end || cols.length > 1200) break;
          mo++;
          if (mo > 12) { mo = 1; y++; }
        }
        label = (k) => k.replace('-', '년 ') + '월';
        $('h-time').textContent = '달별 메시지 수';
      }
    }
    const cmax = Math.max(1, ...cols.map((c) => c[1]));
    $('by-time').innerHTML = cols.map(([k, n]) => '<span class="col" title="' + esc(label(k)) + ': ' + num(n) + '건"><span style="height:' +
      (100 * n / cmax).toFixed(2) + '%"></span></span>').join('');
    $('by-time').setAttribute('aria-label', cols.map(([k, n]) => label(k) + ' ' + n + '건').slice(0, 60).join(', '));
    $('time-range').innerHTML = cols.length ? '<span>' + esc(label(cols[0][0])) + '</span><span>' + esc(label(cols[cols.length - 1][0])) + '</span>' : '';
    const hmax = Math.max(1, ...st.hours);
    $('by-hour').innerHTML = st.hours.map((n, h) => '<span class="col" title="' + h + '시: ' + num(n) + '건"><span style="height:' +
      (100 * n / hmax).toFixed(2) + '%"></span></span>').join('');
    $('by-hour').setAttribute('aria-label', st.hours.map((n, h) => h + '시 ' + n + '건').join(', '));
  }

  function tab(which) {
    $('tab-list').setAttribute('aria-selected', String(which === 'list'));
    $('tab-stats').setAttribute('aria-selected', String(which === 'stats'));
    show('view-list', which === 'list');
    show('view-stats', which === 'stats');
  }
  $('tab-list').onclick = () => tab('list');
  $('tab-stats').onclick = () => tab('stats');

  let qTimer = 0;
  $('q').oninput = () => { clearTimeout(qTimer); qTimer = setTimeout(query, 200); };
  for (const id of ['from', 'to', 'doubt', 'context', 'mask-pii']) $(id).onchange = () => query();
  $('more').onclick = () => more();
  $('reset').onclick = () => { resetFilters(); query(); };

  // ---------------------------------------------------------------- files in
  async function readFile(f) {
    if (!f) return;
    if (f.size > 200 * 1048576) {
      setStatus('file-status', '파일이 너무 커요 (200MB까지).', 'warn');
      return;
    }
    const bytes = new Uint8Array(await f.arrayBuffer());
    await setFile(f.name, bytes);
  }
  const drop = $('drop');
  drop.onclick = () => $('file').click();
  drop.onkeydown = (e) => { if (e.key === 'Enter' || e.key === ' ') { e.preventDefault(); $('file').click(); } };
  $('file').onchange = () => { readFile($('file').files[0]); $('file').value = ''; };
  drop.ondragover = (e) => { e.preventDefault(); drop.classList.add('over'); };
  drop.ondragleave = () => drop.classList.remove('over');
  drop.ondrop = (e) => {
    e.preventDefault();
    drop.classList.remove('over');
    const f = e.dataTransfer.files;
    if (f.length > 1) setStatus('file-status', '파일은 하나씩 넣어 주세요. 첫 파일을 읽었어요.', 'warn');
    readFile(f[0]);
  };
  // a file dropped outside the box should not open in the browser
  window.addEventListener('dragover', (e) => e.preventDefault());
  window.addEventListener('drop', (e) => e.preventDefault());
  $('sample').onclick = () => setFile('예시_산악회_대화.txt', enc.encode(CHATLOG_SAMPLE));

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

  function two(n) { return String(n).padStart(2, '0'); }
  function nowText() {
    const d = new Date();
    const off = -d.getTimezoneOffset();
    const a = Math.abs(off);
    return d.getFullYear() + '-' + two(d.getMonth() + 1) + '-' + two(d.getDate()) + ' ' + two(d.getHours()) + ':' + two(d.getMinutes()) + ':' +
      two(d.getSeconds()) + ' (UTC' + (off >= 0 ? '+' : '-') + two(Math.floor(a / 60)) + ':' + two(a % 60) + ')';
  }

  function fileBase() {
    const o = options();
    const d = new Date();
    const stamp = d.getFullYear() + two(d.getMonth() + 1) + two(d.getDate());
    if (o.mask) return '대화기록_가림_' + stamp;
    const room = (S.info.file.room || S.file.name.replace(/\.[^.]*$/, '') || '카톡').replace(/[\\/:*?"<>|\u0000-\u001f]+/g, ' ').trim().slice(0, 40);
    return '대화기록_' + room + '_' + stamp;
  }

  async function download(op, ext, mime) {
    if (!S.info) return;
    setStatus('save-status', '만드는 중…');
    const r = await engine.call(op, NONE, Object.assign(options(), { now: nowText() }));
    if (r.meta.error) {
      setStatus('save-status', r.meta.message, 'warn');
      return;
    }
    const name = fileBase() + ext;
    if (await saveFile(name, r.data, mime)) {
      setStatus('save-status', name + ' 저장했어요 (메시지 ' + num(r.meta.rows) + '건).', 'ok');
    }
  }
  $('dl-html').onclick = () => download('html', '.html', 'text/html');
  $('dl-xlsx').onclick = () => download('xlsx', '.xlsx', 'application/vnd.openxmlformats-officedocument.spreadsheetml.sheet');

  engine.ready.catch((e) => setStatus('file-status', '정리 엔진을 시작하지 못했어요: ' + e, 'warn'));
})();
