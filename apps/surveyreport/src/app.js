// 설문 결과 보고서 (surveyreport) web app. The engine is the surveyreport
// WebAssembly module (Rust crates surveyreport with the surveystat engine,
// xlsxread, kpii, ooxml, hwpxwrite, docxwrite, zipkit, hanenc, csvguard), run
// in a Web Worker so big files do not freeze the page. Nothing leaves the
// browser: no network code exists in this file.
'use strict';
(function () {
  const $ = (id) => document.getElementById(id);

  // ---------------------------------------------------------------- engine
  function wasmBytes() {
    const s = atob(SURVEYREPORT_WASM_B64);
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
          '\nlet call;self.onmessage=async(e)=>{const m=e.data;if(m.wasm){try{const r=await WebAssembly.instantiate(m.wasm,{});call=surveyreportGlue(r.instance);self.postMessage({ready:true});}catch(err){self.postMessage({ready:false,error:String(err)});}return;}' +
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
        direct = surveyreportGlue(r.instance);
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
    file: null, respondents: 0, period: null,
    sheet: null, header: null,
    cols: [], // inspect questions + the user's choices: kindSet, paste, reverse, include
    order: [],
    group: null,
    analysis: null,
    open: null, // column whose option editor is open
    busy: 0, gen: 0,
  };
  window.__surveyreport = { S, engine };

  const KINDS = [
    ['single', '객관식'], ['check', '체크박스'], ['likert', '말 척도'], ['scale', '숫자 척도'], ['grid', '그리드'],
    ['number', '숫자'], ['text', '자유 응답'], ['date', '날짜'], ['timestamp', '응답 시각'],
  ];
  const CONF = { high: ['확실', 'ok'], medium: ['아마', ''], low: ['확인 필요', 'warn'] };

  function num(n) { return Number(n).toLocaleString('ko-KR'); }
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
  // "3. 만족도" -> "만족도" (the form's own number)
  function bare(t) { const m = /^\s*\d+[.)]\s*(.+)$/.exec(t); return m ? m[1] : t; }
  // the form's file name without the export suffix: "만족도 조사 (응답) - 설문지 응답 시트1.csv" -> "만족도 조사"
  function titleFromName(n) {
    return n.replace(/\.[^.]+$/, '').split(' - ')[0].replace(/\((응답|Responses)\)\s*$/, '').trim();
  }

  // what the engine gets: the settings
  function settings(extra) {
    const texts = document.querySelector('input[name="texts"]:checked').value;
    const o = {
      sheet: S.sheet, header: S.header,
      columns: S.cols.map((c) => {
        const x = { include: !!c.include };
        if (c.kindSet) x.kind = c.kindSet;
        if (c.paste && c.paste.length) x.choices = c.paste;
        if (c.reverse) x.reverse = true;
        return x;
      }),
      order: S.order,
      title: $('title').value.trim(),
      org: $('org').value.trim(),
      texts,
      hide_small: $('hide-small').checked,
      date: today(),
    };
    if (S.group != null) o.group = S.group;
    if ($('period').value.trim()) o.period = $('period').value.trim();
    if ($('longest').checked) o.text_order = 'longest';
    return Object.assign(o, extra || {});
  }

  // ---------------------------------------------------------------- file
  async function setFile(name, bytes, size) {
    S.name = name; S.bytes = bytes; S.size = size == null ? bytes.length : size;
    S.sheet = null; S.header = null; S.cols = []; S.order = []; S.group = null; S.open = null;
    $('title').value = titleFromName(name);
    $('period').value = '';
    await inspect({}, true);
  }

  async function inspect(opts, fresh) {
    const gen = ++S.gen;
    S.busy++;
    try {
      setStatus('file-status', '읽는 중…');
      const r = await engine.call('inspect', S.bytes, opts);
      if (gen !== S.gen) return;
      if (r.meta.error) {
        S.file = null;
        renderFile(r.meta.message);
        ['step-questions', 'step-cross', 'step-settings', 'step-preview', 'step-save'].forEach((id) => show(id, false));
        setStatus('file-status', '');
        return;
      }
      const m = r.meta;
      S.file = m.file;
      S.sheet = m.file.sheet;
      S.header = m.file.header;
      S.respondents = m.respondents;
      S.period = m.period;
      const old = S.cols;
      S.cols = m.questions.map((q, i) => {
        const p = !fresh && old[i] && old[i].title === q.title ? old[i] : {};
        return Object.assign(q, { kindSet: p.kindSet || null, paste: p.paste || null, reverse: !!p.reverse });
      });
      if (fresh || S.order.length === 0) S.order = m.order.slice();
      // keep the user's order, add newly included columns at the end
      S.order = S.order.filter((c) => S.cols[c] && S.cols[c].include);
      for (const c of m.order) if (!S.order.includes(c)) S.order.push(c);
      if (S.group != null && !(S.cols[S.group] && S.cols[S.group].groupable && S.cols[S.group].include)) S.group = null;
      if (fresh && S.group == null) S.group = guessGroup();
      setStatus('file-status', '');
      renderFile();
      renderQuestions();
      renderCross();
      renderSettings();
      await analyze(gen);
    } finally {
      S.busy--;
    }
  }

  // 학년·반·응답자 구분 first, if there is one
  function guessGroup() {
    const ok = S.cols.filter((c) => c.include && c.groupable && c.kind === 'single');
    const pick = ok.find((c) => /학년|응답자\s*구분|구분|소속|학급|반$|부서|직급|연령/.test(c.title));
    return pick ? pick.column : null;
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
    h += ' · ' + kindText(f) + ' · 응답 ' + num(f.rows) + '개</div>';
    if (f.sheets.length > 1) {
      h += '<label>시트<select data-act="sheet">';
      f.sheets.forEach((s, i) => {
        h += '<option value="' + i + '"' + (i === f.sheet ? ' selected' : '') + '>' + esc(s.name) + (s.hidden ? ' (숨김)' : '') + ' · ' + num(s.rows) + '줄</option>';
      });
      h += '</select></label>';
    }
    h += '<label>머리글(문항 제목) 행<select data-act="header">';
    const top = f.top || [];
    for (let i = 0; i < Math.max(top.length, f.header + 1); i++) {
      const cells = top[i];
      const label = (i + 1) + '행' + (cells ? ': ' + cells.join(', ') : ' (응답 줄)');
      h += '<option value="' + i + '"' + (i === f.header ? ' selected' : '') + '>' + esc(label.length > 60 ? label.slice(0, 59) + '…' : label) + '</option>';
    }
    h += '</select></label>';
    box.innerHTML = h;
    box.querySelector('[data-act="header"]').onchange = (e) => { S.header = Number(e.target.value); inspect({ sheet: S.sheet, header: S.header }, true); };
    const sh = box.querySelector('[data-act="sheet"]');
    if (sh) sh.onchange = (e) => { S.sheet = Number(e.target.value); inspect({ sheet: S.sheet }, true); };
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

  // ---------------------------------------------------------------- questions
  function position(c) { return S.order.indexOf(c); }

  function renderQuestions() {
    show('step-questions', true);
    const inc = S.cols.filter((c) => c.include).length;
    const unsure = S.cols.filter((c) => c.include && !c.forced && (c.confidence === 'low' || (c.kind === 'check' && !c.given && c.unsure.length))).length;
    $('q-summary').innerHTML = '응답 <b>' + num(S.respondents) + '명</b>, 열 ' + S.cols.length + '개 가운데 <b>' + inc + '개</b>를 보고서에 넣어요.' +
      (unsure ? ' <span class="warn">확인이 필요한 문항 ' + unsure + '개</span>' : '');
    // included columns in report order, then the rest
    const list = S.order.concat(S.cols.map((c) => c.column).filter((c) => !S.order.includes(c)));
    let h = '';
    for (const ci of list) {
      const c = S.cols[ci];
      const pos = position(ci);
      const [conf, ccls] = CONF[c.forced ? 'high' : c.confidence] || ['', ''];
      h += '<div class="q' + (c.include ? '' : ' off') + '" data-col="' + ci + '">';
      h += '<div class="qhead"><label class="inc"><input type="checkbox" data-act="include"' + (c.include ? ' checked' : '') + ' aria-label="' + esc(c.title) + ' 보고서에 넣기"> 넣기</label>';
      h += '<span class="moves"><button type="button" class="mv" data-act="up" aria-label="위로"' + (pos <= 0 ? ' disabled' : '') + '>↑</button>' +
        '<button type="button" class="mv" data-act="down" aria-label="아래로"' + (pos < 0 || pos >= S.order.length - 1 ? ' disabled' : '') + '>↓</button></span>';
      h += '<span class="qtitle">' + (pos >= 0 ? '<span class="qn">' + (pos + 1) + '</span>' : '') + esc(c.title) + '</span>';
      h += '<select data-act="kind" aria-label="' + esc(c.title) + ' 유형">';
      for (const [k, label] of KINDS) h += '<option value="' + k + '"' + (k === c.kind ? ' selected' : '') + '>' + label + '</option>';
      h += '</select></div>';
      h += '<div class="qwhy"><span class="badge ' + ccls + '">' + (c.forced ? '직접 고름' : conf) + '</span> ' + esc(c.forced ? '유형을 직접 정했어요' : c.reason) + '</div>';
      if (c.personal) h += '<div class="qwhy warn">개인을 알아볼 수 있는 열이에요 (' + esc(c.personal) + '). ' + (c.include ? '보고서에 넣어요.' : '보고서에서 뺐어요.') + '</div>';
      if (['single', 'check', 'likert', 'grid', 'scale'].includes(c.kind) && c.choices.length) {
        h += '<div class="chips">' + (c.given ? '<span class="muted">넣은 보기:</span> ' : '<span class="muted">보기:</span> ');
        h += c.choices.slice(0, 30).map((x) => '<span class="chip' + (c.unsure.includes(x) ? ' unsure' : '') + '"' +
          (c.unsure.includes(x) ? ' title="쉼표가 든 보기 하나로 봤어요. 두 보기가 늘 같이 골렸을 수도 있어요"' : '') + '>' + esc(x) + '</span>').join('');
        if (c.choices.length > 30) h += ' <span class="muted">외 ' + (c.choices.length - 30) + '개</span>';
        h += '</div>';
        if (c.kind === 'check' && !c.given && c.unsure.length) {
          h += '<div class="qwhy warn">노란 보기는 쉼표가 든 보기 하나로 봤어요. 설문지에서 따로인 보기라면 보기 목록을 붙여 넣어 주세요.</div>';
        }
      }
      const scored = (c.kind === 'likert' || c.kind === 'scale' || c.kind === 'grid') && c.scores.some((x) => x != null);
      h += '<div class="qtools">';
      if (['single', 'check', 'likert', 'grid', 'scale'].includes(c.kind)) {
        h += '<button type="button" class="link" data-act="paste">' + (c.given ? '보기 목록 고치기' : '보기 붙여 넣기') + '</button>';
        if (c.given) h += '<button type="button" class="link" data-act="unpaste">배운 보기로 되돌리기</button>';
      }
      if (scored) h += '<label class="check"><input type="checkbox" data-act="reverse"' + (c.reverse ? ' checked' : '') + '> 점수 방향 반대로 (' + esc(c.choices[0]) + ' = 1점)</label>';
      if (c.sample && c.sample.length) h += '<span class="sample">예: ' + c.sample.map(esc).join(' / ') + '</span>';
      h += '</div>';
      if (S.open === ci) {
        h += '<div class="paste"><label for="paste-' + ci + '">보기를 한 줄에 하나씩 붙여 넣으세요 (설문지 편집 화면의 순서대로' + (scored || c.kind === 'likert' ? ', 높은 점수부터' : '') + ')</label>' +
          '<textarea id="paste-' + ci + '" rows="5">' + esc((c.paste || c.choices).join('\n')) + '</textarea>' +
          '<div class="actions"><button type="button" class="primary" data-act="apply">이 목록 쓰기</button><button type="button" data-act="cancel">닫기</button></div></div>';
      }
      h += '</div>';
    }
    $('questions').innerHTML = h;
    $('questions').querySelectorAll('.q').forEach((el) => {
      const ci = Number(el.dataset.col);
      const c = S.cols[ci];
      el.querySelectorAll('[data-act]').forEach((x) => {
        const act = x.dataset.act;
        if (act === 'include') x.onchange = () => { c.include = x.checked; if (!x.checked) S.order = S.order.filter((k) => k !== ci); recheck(); };
        if (act === 'kind') x.onchange = () => { c.kindSet = x.value; c.paste = null; recheck(); };
        if (act === 'reverse') x.onchange = () => { c.reverse = x.checked; recheck(); };
        if (act === 'up' || act === 'down') x.onclick = () => move(ci, act === 'up' ? -1 : 1);
        if (act === 'paste') x.onclick = () => { S.open = ci; renderQuestions(); const t = $('paste-' + ci); if (t) t.focus(); };
        if (act === 'unpaste') x.onclick = () => { c.paste = null; recheck(); };
        if (act === 'cancel') x.onclick = () => { S.open = null; renderQuestions(); };
        if (act === 'apply') x.onclick = () => {
          const list = $('paste-' + ci).value.split('\n').map((s) => s.trim().replace(/^[-•·○□☐]\s*/, '')).filter(Boolean);
          c.paste = list.length ? list : null;
          S.open = null;
          recheck();
        };
      });
    });
  }

  function move(ci, d) {
    const i = S.order.indexOf(ci);
    const j = i + d;
    if (i < 0 || j < 0 || j >= S.order.length) return;
    [S.order[i], S.order[j]] = [S.order[j], S.order[i]];
    renderQuestions();
    refresh();
  }

  // a change that the questions table shows (kinds, options): inspect again, then analyze
  function recheck() { return inspect(settings(), false); }

  // ---------------------------------------------------------------- cross + settings
  function renderCross() {
    show('step-cross', true);
    let h = '<option value="">교차 분석 안 함</option>';
    for (const c of S.cols) {
      if (!c.include || !c.groupable) continue;
      h += '<option value="' + c.column + '"' + (c.column === S.group ? ' selected' : '') + '>' + esc(bare(c.title)) + ' (' + c.choices.length + '개 집단)</option>';
    }
    $('group').innerHTML = h;
  }
  $('group').onchange = () => { S.group = $('group').value === '' ? null : Number($('group').value); refresh(); };
  $('hide-small').onchange = () => refresh();

  function renderSettings() {
    show('step-settings', true);
    const p = S.period;
    $('period').placeholder = p ? (p.from === p.to ? p.from : p.from + ' ~ ' + p.to) : '예: 2026-03-02 ~ 2026-03-16';
    $('settings-note').textContent = '응답자 ' + num(S.respondents) + '명' + (p ? ' · 조사 기간은 비워 두면 응답 시각에서 자동으로 적어요 (' + $('period').placeholder + ')' : '') + '.';
  }
  for (const id of ['title', 'org', 'period']) $(id).oninput = () => refresh();
  document.querySelectorAll('input[name="texts"]').forEach((r) => { r.onchange = () => refresh(); });
  $('longest').onchange = () => refresh();

  // ---------------------------------------------------------------- analyze + preview
  let timer = null;
  let waiting = false;
  function refresh() {
    clearTimeout(timer);
    // counted as busy from now, so nobody reads the page between the change and the run
    if (!waiting) { waiting = true; S.busy++; }
    return new Promise((resolve) => {
      timer = setTimeout(() => { waiting = false; S.busy--; analyze(++S.gen).then(resolve); }, 120);
    });
  }

  async function analyze(gen) {
    S.busy++;
    try {
      const r = await engine.call('analyze', S.bytes, settings());
      if (gen !== S.gen) return;
      if (r.meta.error) {
        $('pv-summary').textContent = r.meta.message;
        show('step-preview', true);
        show('step-save', false);
        return;
      }
      S.analysis = r.meta;
      renderPreview();
    } finally {
      S.busy--;
    }
  }

  function svgBar(p) {
    const w = Math.max(0, Math.min(100, Number(p)));
    return '<svg class="svgbar" viewBox="0 0 100 10" width="120" height="12" aria-hidden="true"><rect x="0" y="0" width="100" height="10" rx="2" class="track"/>' +
      '<rect x="0" y="0" width="' + w.toFixed(1) + '" height="10" rx="2" class="fill"/></svg>';
  }

  function questionTable(q) {
    if (q.kind === 'text') {
      let h = '<p class="hint">의견 ' + num(q.texts_total) + '개 (없음·빈칸 제외)' + (q.texts.length < q.texts_total ? ', 보고서에는 ' + num(q.texts.length) + '개' : '') + '</p>';
      if (q.texts.length) h += '<ol class="texts">' + q.texts.map((t) => '<li>' + esc(t) + '</li>').join('') + '</ol>';
      return h;
    }
    if (q.kind === 'number' && q.stats) {
      const s = q.stats;
      return '<div class="tw"><table class="result small"><tbody><tr><th>응답 수</th><td class="nr">' + num(s.n) + '</td><th>평균</th><td class="nr">' + s.mean + '</td><th>표준편차</th><td class="nr">' + (s.sd || '-') +
        '</td><th>중앙값</th><td class="nr">' + s.median + '</td><th>최소~최대</th><td class="nr">' + s.min + '~' + s.max + '</td></tr></tbody></table></div>';
    }
    if (!q.rows) return '';
    const check = q.kind === 'check';
    let h = '<div class="tw"><table class="result"><thead><tr><th>' + (q.kind === 'date' || q.kind === 'timestamp' ? '월' : '보기') + '</th><th class="nr">' + (check ? '고른 사람' : '응답 수') +
      '</th><th class="nr">' + (check ? '응답자 대비' : '비율') + '</th>' + (check ? '<th class="nr">응답 대비</th>' : '') + '<th>막대</th></tr></thead><tbody>';
    for (const r of q.rows) {
      h += '<tr><td>' + esc(r.label) + '</td><td class="nr">' + num(r.count) + '</td><td class="nr">' + r.pct + '%</td>' + (check ? '<td class="nr">' + r.pct_mentions + '%</td>' : '') + '<td>' + svgBar(r.pct) + '</td></tr>';
    }
    if (q.other_respondents) {
      const p = q.other_pct;
      h += '<tr class="other"><td>기타 응답</td><td class="nr">' + num(q.other_respondents) + '</td><td class="nr">' + p + '%</td>' + (check ? '<td></td>' : '') + '<td>' + svgBar(p) + '</td></tr>';
    }
    h += '</tbody></table></div>';
    if (q.other.length) h += '<p class="hint">기타 응답: ' + q.other.slice(0, 20).map((o) => esc(o.label) + (o.count > 1 ? '(' + o.count + ')' : '')).join(', ') + (q.other.length > 20 ? ' 외 ' + (q.other.length - 20) + '개' : '') + '</p>';
    if (q.stats) h += '<p class="stat">평균 <b>' + q.stats.mean + '</b>' + (q.stats.sd ? ', 표준편차 ' + q.stats.sd : '') + ', 중앙값 ' + q.stats.median + '</p>';
    return h;
  }

  function gridTable(A, item) {
    const qs = item.questions.map((i) => A.questions[i]);
    const labels = (qs[0].rows || []).map((r) => r.label);
    const scored = qs.some((q) => q.stats);
    let h = '<div class="tw"><table class="result"><thead><tr><th>항목</th>' + labels.map((l) => '<th class="nr">' + esc(l) + '</th>').join('') + '<th class="nr">응답 수</th>' + (scored ? '<th class="nr">평균</th>' : '') + '</tr></thead><tbody>';
    for (const q of qs) {
      h += '<tr><td>' + esc(q.grid ? q.grid.row : q.title) + '</td>' + (q.rows || []).map((r) => '<td class="nr">' + num(r.count) + ' <span class="muted">(' + r.pct + '%)</span></td>').join('') +
        '<td class="nr">' + num(q.answered) + '</td>' + (scored ? '<td class="nr"><b>' + (q.stats ? q.stats.mean : '-') + '</b></td>' : '') + '</tr>';
    }
    return h + '</tbody></table></div>';
  }

  function crossTable(C, t) {
    const counted = t.kind !== 'number';
    const scored = t.rows.some((r) => r.stats);
    let h = '<div class="tw"><table class="result"><thead><tr><th>' + esc(bare(C.title)) + '</th>' + (counted ? t.labels.map((l) => '<th class="nr">' + esc(l) + '</th>').join('') : '') +
      '<th class="nr">응답 수</th>' + (scored ? '<th class="nr">평균</th>' : '') + '</tr></thead><tbody>';
    for (const r of t.rows) {
      const hide = r.small && C.hide_small;
      h += '<tr' + (r.small ? ' class="small"' : '') + '><td>' + esc(r.group) + '</td>';
      if (counted) h += r.counts.map((n, i) => '<td class="nr">' + (hide ? '-' : num(n) + ' <span class="muted">(' + r.pcts[i] + '%)</span>') + '</td>').join('');
      h += '<td class="nr">' + num(r.base) + (r.small ? ' <span class="tag">응답 적음</span>' : '') + '</td>';
      if (scored) h += '<td class="nr">' + (hide ? '-' : (r.stats ? '<b>' + r.stats.mean + '</b>' : '-')) + '</td>';
      h += '</tr>';
    }
    return h + '</tbody></table></div>';
  }

  function renderPreview() {
    const A = S.analysis;
    show('step-preview', true);
    show('step-save', true);
    $('pv-summary').innerHTML = '<b>' + esc(A.title) + '</b> · 응답자 ' + num(A.respondents) + '명 · 문항 ' + A.questions.length + '개' + (A.period ? ' · ' + esc(A.period) : '');
    const notes = [];
    if (A.masked) notes.push('<li class="ok">응답에 적힌 개인정보 <b>' + num(A.masked) + '건</b>을 보고서에서 가려요 (예: 010-****-5678).</li>');
    for (const e of A.excluded) notes.push('<li>' + esc(e.title) + ' 열은 보고서에서 뺐어요 (' + esc(e.why) + ').</li>');
    if (A.cross) {
      const small = A.cross.tables.length ? A.cross.tables[0].rows.filter((r) => r.small) : [];
      if (small.length) notes.push('<li class="warn">' + esc(bare(A.cross.title)) + ' 가운데 ' + small.map((r) => esc(r.group)).join(', ') + ' 집단은 응답자가 5명 미만이라 <b>응답 적음</b>으로 표시해요.</li>');
    }
    $('pv-notes').innerHTML = notes.join('');
    let h = '';
    let n = 0;
    for (const it of A.items) {
      n++;
      if (it.grid != null) {
        const q0 = A.questions[it.questions[0]];
        h += '<section class="pq"><h3><span class="qn">' + n + '</span>' + esc(bare(it.grid)) + '</h3><p class="muted">그리드 · 항목 ' + it.questions.length + '개 · 응답 ' + num(q0.answered) + '명</p>' + gridTable(A, it) + '</section>';
        continue;
      }
      const q = A.questions[it.question];
      h += '<section class="pq"><h3><span class="qn">' + n + '</span>' + esc(bare(q.title)) + '</h3><p class="muted">' + esc(q.kind_label) + ' · 응답 ' + num(q.answered) + '명' +
        (q.missing ? ' · 무응답 ' + num(q.missing) + '명' : '') + '</p>' + questionTable(q) + '</section>';
    }
    if (A.cross) {
      h += '<h3 class="cross-h">교차 분석: ' + esc(bare(A.cross.title)) + '별</h3>';
      for (const t of A.cross.tables) h += '<section class="pq"><h4>' + esc(bare(t.title)) + '</h4>' + crossTable(A.cross, t) + '</section>';
    }
    $('preview').innerHTML = h;
  }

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

  // 설문결과_제목_날짜.확장자
  function filename(ext) {
    const t = ($('title').value.trim() || (S.analysis && S.analysis.title) || '설문').replace(/[\\/:*?"<>|\u0000-\u001f]/g, '').replace(/\s+/g, ' ').trim().slice(0, 60);
    return '설문결과_' + t + '_' + today().replace(/-/g, '') + '.' + ext;
  }
  const MIME = {
    hwpx: 'application/hwp+zip',
    docx: 'application/vnd.openxmlformats-officedocument.wordprocessingml.document',
    xlsx: 'application/vnd.openxmlformats-officedocument.spreadsheetml.sheet',
  };
  async function download(format) {
    if (!S.bytes) return;
    setStatus('save-status', '만드는 중…');
    const r = await engine.call('report', S.bytes, settings({ format }));
    if (r.meta.error) { setStatus('save-status', r.meta.message, 'warn'); return; }
    const name = filename(format);
    if (await saveFile(name, r.data, MIME[format])) setStatus('save-status', '받았어요: ' + name, 'ok');
  }
  $('dl-hwpx').onclick = () => download('hwpx');
  $('dl-docx').onclick = () => download('docx');
  $('dl-xlsx').onclick = () => download('xlsx');
})();
