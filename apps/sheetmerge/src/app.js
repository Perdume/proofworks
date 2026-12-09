{
// The WASM engine (base64, filled in by build.py) runs in a Web Worker so twenty big files do
// not freeze the page; where a worker cannot start, it runs here. The files are sent once
// (op_load) and kept inside the engine; every later step sends only options.
const WASM_B64 = '__WASM_B64__';
const $ = (id) => document.getElementById(id);
const esc = (s) => String(s).replace(/[&<>"']/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' })[c]);
const GLUE = smCall.toString() + '\n' + smPack.toString();

let engine = null;
async function getEngine() {
  if (engine) return engine;
  const bin = Uint8Array.from(atob(WASM_B64), (c) => c.charCodeAt(0));
  const mod = await WebAssembly.compile(bin);
  engine = await startWorker(mod).catch(() => null);
  if (!engine) {
    const inst = await WebAssembly.instantiate(mod, {});
    engine = { call: async (op, bytes, opts) => smCall(inst.exports, op, bytes, opts) };
  }
  return engine;
}
function startWorker(mod) {
  return new Promise((resolve, reject) => {
    const src = GLUE + `
let ex = null;
onmessage = async (e) => {
  const m = e.data;
  if (m.module) {
    try { ex = (await WebAssembly.instantiate(m.module, {})).exports; postMessage({ ready: true }); }
    catch (err) { postMessage({ failed: String(err) }); }
    return;
  }
  try { const r = smCall(ex, m.op, m.bytes, m.opts); postMessage({ id: m.id, meta: r.meta, data: r.data }, [r.data.buffer]); }
  catch (err) { postMessage({ id: m.id, error: String(err) }); }
};`;
    let w;
    try { w = new Worker(URL.createObjectURL(new Blob([src], { type: 'text/javascript' }))); } catch (e) { reject(e); return; }
    const waiting = new Map();
    let n = 0;
    const timer = setTimeout(() => reject(new Error('worker timeout')), 8000);
    w.onerror = (e) => { clearTimeout(timer); reject(e); };
    w.onmessage = (e) => {
      const m = e.data;
      if (m.ready) {
        clearTimeout(timer);
        resolve({ call: (op, bytes, opts) => new Promise((ok, bad) => { const id = ++n; waiting.set(id, { ok, bad }); w.postMessage({ id, op, bytes, opts }, [bytes.buffer]); }) });
        return;
      }
      if (m.failed) { clearTimeout(timer); reject(new Error(m.failed)); return; }
      const p = waiting.get(m.id); waiting.delete(m.id);
      if (!p) return;
      // a trap (out of memory) leaves the instance unusable: start a fresh one next time
      if (m.error) { p.bad(new Error(m.error)); engine = null; w.terminate(); } else p.ok({ meta: m.meta, data: m.data });
    };
    w.postMessage({ module: mod });
  });
}

// ---- saving: the artifact viewer's downloads capability, else a plain download link
let downloads;
const dlReady = (async () => { try { downloads = await window.claude?.use?.('downloads'); } catch { downloads = null; } })();
async function save(name, bytes, mime) {
  const blob = new Blob([bytes], { type: mime || 'application/octet-stream' });
  if (window.claude?.use) {
    await Promise.race([dlReady, new Promise((r) => setTimeout(r, 1500))]);
    if (downloads) { await downloads.save({ filename: name, data: blob }); return; }
  }
  const a = document.createElement('a');
  a.href = URL.createObjectURL(blob);
  a.download = name;
  document.body.append(a);
  a.click();
  setTimeout(() => { URL.revokeObjectURL(a.href); a.remove(); }, 4000);
}

// ---- state
const files = [];           // { name, data } in name order
let books = [];             // what the engine read (op_load)
let plan = null;            // tables, header rows, column line-up (op_plan)
let loadedOn = null;        // the engine instance holding the files
const popts = { sheets: 'first', same_name: null, include_hidden: false, header_rows: [], exclude: [] };
// the person's column changes, by the plan's column names (they survive a new plan)
let joins = [];             // [keep, other]
const drops = new Set();
const renames = new Map();  // name -> new name
const dismissed = new Set();
let result = null;          // last merge summary (preview)

const num = (n) => n.toLocaleString('ko-KR');
const bytesStr = (n) => n < 1024 ? `${n} B` : n < 1048576 ? `${(n / 1024).toFixed(1)} KB` : `${(n / 1048576).toFixed(1)} MB`;
const settings = () => ({
  source_col: $('opt-source').checked ? ($('opt-source-name').value.trim() || '출처') : false,
  skip_blank: $('opt-blank').checked,
  skip_total: $('opt-total').checked,
  dedupe: $('opt-dedupe').checked,
  target: document.querySelector('input[name=target]:checked').value,
});
const allOpts = (extra) => ({ ...popts, joins, drops: [...drops], renames: [...renames], ...settings(), ...extra });

async function ensureLoaded(eng) {
  if (loadedOn === eng) return false;
  const { meta } = await eng.call('load', smPack(files), popts);
  if (meta.error) throw new Error(meta.error);
  books = meta.books;
  plan = meta.plan;
  loadedOn = eng;
  return true;
}
async function call(op, opts) {
  for (let attempt = 0; ; attempt++) {
    const eng = await getEngine();
    try {
      await ensureLoaded(eng);
      const r = await eng.call(op, new Uint8Array(0), opts);
      if (r.meta.error) throw new Error(r.meta.error);
      return r;
    } catch (e) {
      // the engine was restarted after a failure: send the files again once
      if (attempt === 0 && loadedOn !== engine) { loadedOn = null; continue; }
      throw e;
    }
  }
}

function status(text, bad) {
  const st = $('status');
  st.className = bad ? 'status err' : 'status';
  st.textContent = text;
}

async function take(list) {
  if (!list.length) return;
  status('파일 읽는 중…');
  for (const x of list) files.push({ name: x.name, data: x.data || new Uint8Array(await x.arrayBuffer()) });
  files.sort((a, b) => a.name.localeCompare(b.name, 'ko', { numeric: true }));
  popts.header_rows = [];
  popts.exclude = [];
  loadedOn = null;
  $('out').hidden = false;
  $('drop').classList.add('compact');
  try {
    const eng = await getEngine();
    await ensureLoaded(eng);
    status('');
    render();
    await preview();
  } catch (e) { status(`읽지 못했어요: ${e.message || e}`, true); }
}

async function replan() {
  try {
    const { meta } = await call('plan', popts);
    plan = meta;
    render();
    await preview();
  } catch (e) { status(`읽지 못했어요: ${e.message || e}`, true); }
}

let previewTimer = null, previewSeq = 0;
function schedulePreview() { clearTimeout(previewTimer); previewTimer = setTimeout(preview, 200); }
async function preview() {
  const seq = ++previewSeq;
  if (!plan || !plan.picks.length) { result = null; renderResult(); return; }
  try {
    const { meta } = await call('merge', allOpts({ dry: true, preview_rows: 50 }));
    if (seq !== previewSeq) return;
    result = meta;
    status('');
  } catch (e) {
    if (seq !== previewSeq) return;
    result = null;
    status(`${e.message || e}`, true);
  }
  renderResult();
}

async function getOutput() {
  const btn = $('get');
  btn.disabled = true;
  status('합치는 중…');
  try {
    const { meta, data } = await call('merge', allOpts({ preview_rows: 50 }));
    await save(meta.filename, data, meta.mime);
    const notes = [];
    if (meta.replaced_count) notes.push(`옛 방식에 없는 글자 ${num(meta.replaced_count)}개를 비슷한 글자로 바꿈`);
    if (meta.xlsx && meta.xlsx.split_sheets) notes.push('줄이 많아 시트를 나눔');
    if (meta.xlsx && meta.xlsx.truncated_cells) notes.push(`32,767자 넘는 칸 ${num(meta.xlsx.truncated_cells)}개 자름`);
    status(`저장했어요: ${meta.filename} (${num(meta.rows)}줄, ${bytesStr(data.length)})${notes.length ? ' · ' + notes.join(', ') : ''}`);
  } catch (e) {
    status(e && e.code === 'declined' ? '저장을 취소했어요' : `만들지 못했어요: ${e.message || e.code || e}`, true);
  } finally { btn.disabled = false; }
}

// ---- columns: groups after the person's joins, by the plan's column numbers
function groups() {
  const U = plan.union;
  const idx = (name) => U.findIndex((u) => u.name === name);
  const parent = U.map((_, i) => i);
  const find = (x) => { while (parent[x] !== x) x = parent[x]; return x; };
  const tablesOf = (r) => new Set(U.filter((_, i) => find(i) === r).flatMap((u) => u.tables));
  const kept = [];
  for (const [k, o] of joins) {
    const a = idx(k), b = idx(o);
    if (a < 0 || b < 0) continue;
    const ra = find(a), rb = find(b);
    if (ra === rb) continue;
    const ta = tablesOf(ra);
    if ([...tablesOf(rb)].some((t) => ta.has(t))) continue; // the engine would refuse it
    parent[rb] = ra;
    kept.push([k, o]);
  }
  joins = kept;
  const out = [];
  U.forEach((u, i) => {
    if (find(i) !== i) return;
    const members = U.filter((_, j) => find(j) === i);
    out.push({
      root: u, members, tables: tablesOf(i),
      filled: members.reduce((s, m) => s + m.filled, 0),
      name: renames.get(u.name) ?? u.name,
      dropped: drops.has(u.name),
    });
  });
  return { list: out, find, idx };
}
const conflict = (g, h) => [...g.tables].some((t) => h.tables.has(t));
function join(keepName, otherName) {
  joins.push([keepName, otherName]);
  render();
  schedulePreview();
}

// ---- rendering
const WHY = { normalized: '띄어쓰기·단위·대소문자만 달라요', synonym: '뜻이 같아 보여요', manual: '직접 합침' };
function excerpt(row) {
  const s = (row || []).filter((c) => c.trim()).join(' · ');
  return s.length > 46 ? s.slice(0, 45) + '…' : (s || '(빈 줄)');
}
function render() {
  if (!plan) return;
  const readable = books.filter((b) => !b.problem);
  const picks = plan.picks;
  $('file-line').textContent = `파일 ${num(files.length)}개${books.length !== files.length ? ` (압축 풀어 ${num(books.length)}개)` : ''} · 표 ${num(picks.length)}개 · 모두 ${num(plan.input_rows)}줄`;
  const { list } = groups();
  const live = list.filter((g) => !g.dropped);
  $('headline').textContent = picks.length
    ? `표 ${num(picks.length)}개를 열 ${num(live.length)}개짜리 한 표로 합쳐요`
    : '합칠 표를 찾지 못했어요';

  // facts
  const facts = [];
  for (const b of books.filter((b) => b.problem)) facts.push(['bad', `<b>${esc(b.name)}</b>은 넣지 않았어요`, esc(b.problem.message)]);
  const moved = picks.filter((p) => p.header_row > 0 && p.header_sure);
  if (moved.length) facts.push(['', `위에 제목 줄이 있는 표 ${moved.length}개는 그 아래에서 머리글을 찾았어요`, moved.slice(0, 4).map((p) => `${esc(p.label)} → ${p.header_row + 1}행`).join(', ')]);
  const unsure = picks.filter((p) => !p.header_sure);
  if (unsure.length) facts.push(['warn', `머리글 줄을 확신하지 못한 표가 ${unsure.length}개 있어요`, '아래 1단계 표에서 머리글 줄을 확인해 주세요: ' + unsure.slice(0, 4).map((p) => esc(p.label)).join(', ')]);
  const fz = plan.union.flatMap((u) => u.fuzzy.filter((f) => f.why === 'normalized').map((f) => `<code>${esc(f.name)}</code> → <code>${esc(u.name)}</code>`));
  if (fz.length) facts.push(['', '이름이 조금 달라도 같은 열로 맞췄어요', [...new Set(fz)].slice(0, 6).join(', ')]);
  const blankCols = picks.reduce((s, p) => s + p.blank_columns, 0);
  if (blankCols) facts.push(['', `내용이 하나도 없는 빈 열 ${blankCols}개는 뺐어요`, '']);
  if (plan.empty_sheets.length) facts.push(['', `빈 시트 ${plan.empty_sheets.length}개는 건너뛰었어요`, plan.empty_sheets.slice(0, 4).map((e) => esc(e.label)).join(', ')]);
  const encs = new Set(readable.filter((b) => b.encoding).map((b) => b.encoding === 'cp949' ? '옛 윈도우 방식' : b.encoding.startsWith('utf-16') ? '유니코드 텍스트' : '요즘 방식(UTF-8)'));
  if (encs.size > 1) facts.push(['', '글자 저장 방식이 서로 다른 파일도 한글이 깨지지 않게 읽었어요', [...encs].join(', ')]);
  $('facts').innerHTML = facts.map(([k, t, ex]) => `<li class="${k}"><span>${t}</span>${ex ? `<span class="ex">${ex}</span>` : ''}</li>`).join('');

  // step: sheets
  const multi = readable.some((b) => b.kind === 'xlsx' && b.sheets.length > 1);
  $('sheets-step').hidden = !multi;
  $('n-tables').textContent = multi ? '2' : '1';
  $('n-cols').textContent = multi ? '3' : '2';
  $('n-opts').textContent = multi ? '4' : '3';
  document.querySelector(`input[name=sheets][value=${popts.sheets}]`).checked = true;
  const sel = $('same-name');
  sel.innerHTML = plan.sheet_names.map((s) => `<option value="${esc(s.name)}">${esc(s.name)} (파일 ${s.files}개)</option>`).join('');
  sel.value = plan.same_name ?? popts.same_name ?? (plan.sheet_names[0] || {}).name ?? '';
  sel.disabled = popts.sheets !== 'same';
  $('hidden-sheets').checked = popts.include_hidden;

  // step: tables and header rows
  const rows = picks.map((p) => ({ ...p, on: true }));
  for (const [b, s] of popts.exclude) {
    const bk = books[b];
    if (bk && bk.sheets[s]) rows.push({ book: b, sheet: s, label: bk.sheets.length > 1 ? `${bk.name.split('/').pop()} / ${bk.sheets[s].name}` : bk.name.split('/').pop(), on: false });
  }
  $('picks').tBodies[0].innerHTML = rows.map((p) => {
    const sh = books[p.book].sheets[p.sheet];
    let head = '';
    if (p.on) {
      const opts = sh.preview.map((r, i) => `<option value="${i}"${i === p.header_row ? ' selected' : ''}>${i + 1}행: ${esc(excerpt(r))}${i === sh.header_row ? ' (자동)' : ''}</option>`);
      head = `<select data-b="${p.book}" data-s="${p.sheet}" aria-label="${esc(p.label)} 머리글 줄">${opts.join('')}</select>${p.header_sure ? '' : '<span class="sure">확인 필요</span>'}`;
    }
    return `<tr class="${p.on ? '' : 'off'}"><td data-l="넣기"><input type="checkbox" data-b="${p.book}" data-s="${p.sheet}"${p.on ? ' checked' : ''} aria-label="${esc(p.label)} 넣기"></td>`
      + `<td data-l="표" class="lbl">${esc(p.label)}</td><td data-l="머리글 줄">${head}</td><td data-l="줄 수">${p.on ? num(p.rows) + '줄' : '빼 둠'}</td></tr>`;
  }).join('');

  renderColumns();
  $('source-name-box').hidden = !$('opt-source').checked;
  renderTech();
}

function renderColumns() {
  const { list } = groups();
  const n = plan.picks.length;
  const byName = (name) => list.find((g) => g.members.some((m) => m.name === name));
  // suggestions still open
  const sugg = [];
  for (const s of plan.suggestions) {
    const a = plan.union[s.keep], b = plan.union[s.other];
    const ga = byName(a.name), gb = byName(b.name);
    if (!ga || !gb || ga === gb || ga.dropped || gb.dropped || conflict(ga, gb)) continue;
    const key = a.name + '\u0000' + b.name;
    if (dismissed.has(key)) continue;
    sugg.push({ a, b, why: s.why, key });
  }
  $('suggest').innerHTML = sugg.map((s, i) => `<div class="sug"><p>‘${esc(s.a.name)}’와 ‘${esc(s.b.name)}’는 같은 열일까요? <span class="hint" style="display:inline;margin:0">${WHY[s.why] || ''}</span></p>`
    + `<div class="btns"><button type="button" class="mini hot" data-sj="${i}">한 열로 합치기</button><button type="button" class="mini" data-sd="${i}">따로 두기</button></div></div>`).join('');
  $('suggest').onclick = (e) => {
    const j = e.target.closest('[data-sj]'), d = e.target.closest('[data-sd]');
    if (j) { const s = sugg[Number(j.dataset.sj)]; join(byName(s.a.name).root.name, byName(s.b.name).root.name); }
    if (d) { dismissed.add(sugg[Number(d.dataset.sd)].key); renderColumns(); }
  };

  $('cols').innerHTML = list.map((g, gi) => {
    const aliases = [];
    for (const m of g.members) {
      if (m !== g.root) aliases.push(`<span class="chip join" title="직접 합친 열">+ ${esc(m.name || '(이름 없음)')}<button type="button" data-unjoin="${esc(m.name)}" aria-label="${esc(m.name)} 다시 떼기">✕</button></span>`);
      for (const f of m.fuzzy) if (f.why === 'normalized' && f.name !== g.root.name) aliases.push(`<span class="chip" title="${WHY.normalized}">${esc(f.name)}</span>`);
    }
    const others = list.filter((h) => h !== g && !h.dropped && !conflict(g, h));
    const into = g.dropped || !others.length ? '' : `<select data-into="${gi}" aria-label="${esc(g.name)} 열을 다른 열에 합치기"><option value="">합치기…</option>${others.map((h) => `<option value="${esc(h.root.name)}">→ ${esc(h.name || '(이름 없음)')}</option>`).join('')}</select>`;
    const label = g.name || '(이름 없음)';
    return `<li class="col${g.dropped ? ' dropped' : ''}" draggable="${g.dropped ? 'false' : 'true'}" data-g="${gi}">`
      + `<button type="button" class="cname" data-rename="${gi}" title="눌러서 이름 바꾸기">${esc(label)}</button>`
      + `<span class="meta">표 <b>${g.tables.size}</b>/${n}개에 있음 · 값 ${num(g.filled)}칸${g.root.identifier ? ' · <span class="tag">번호라 글자로 지킴</span>' : ''}</span>`
      + (aliases.length ? `<span class="alias">${aliases.join('')}</span>` : '')
      + `<span class="row"><button type="button" class="mini" data-drop="${gi}">${g.dropped ? '되살리기' : '빼기'}</button>${into}</span></li>`;
  }).join('');
  const cols = $('cols');
  cols.onclick = (e) => {
    const t = e.target;
    if (t.dataset.drop !== undefined) {
      const g = list[Number(t.dataset.drop)];
      if (drops.has(g.root.name)) drops.delete(g.root.name); else drops.add(g.root.name);
      render(); schedulePreview();
    } else if (t.dataset.unjoin !== undefined) {
      joins = joins.filter(([k, o]) => o !== t.dataset.unjoin && k !== t.dataset.unjoin);
      render(); schedulePreview();
    } else if (t.dataset.rename !== undefined) {
      const g = list[Number(t.dataset.rename)];
      const inp = document.createElement('input');
      inp.className = 'rename';
      inp.value = g.name;
      inp.setAttribute('aria-label', '새 열 이름');
      t.replaceWith(inp);
      inp.focus(); inp.select();
      const done = (ok) => {
        const v = inp.value.trim();
        if (ok && v && v !== g.root.name) renames.set(g.root.name, v); else if (ok) renames.delete(g.root.name);
        render(); schedulePreview();
      };
      inp.addEventListener('keydown', (ev) => { if (ev.key === 'Enter') done(true); if (ev.key === 'Escape') done(false); });
      inp.addEventListener('blur', () => done(true), { once: true });
    }
  };
  cols.onchange = (e) => {
    const t = e.target;
    if (t.dataset.into === undefined || !t.value) return;
    join(t.value, list[Number(t.dataset.into)].root.name);
  };
  // dragging a column card onto another joins it into that one
  let dragging = null;
  cols.ondragstart = (e) => {
    const li = e.target.closest('.col');
    if (!li) return;
    dragging = list[Number(li.dataset.g)];
    li.classList.add('drag');
    e.dataTransfer.effectAllowed = 'move';
    e.dataTransfer.setData('text/plain', dragging.root.name);
  };
  cols.ondragend = () => { dragging = null; for (const el of cols.querySelectorAll('.col')) el.classList.remove('drag', 'target', 'nope'); };
  cols.ondragover = (e) => {
    const li = e.target.closest('.col');
    if (!li || !dragging) return;
    const g = list[Number(li.dataset.g)];
    if (g === dragging) return;
    const bad = g.dropped || conflict(g, dragging);
    li.classList.toggle('target', !bad);
    li.classList.toggle('nope', bad);
    if (bad) {
      // not a drop target: the browser shows "not allowed" and says why here
      if (!g.dropped) status(`‘${g.name}’와 ‘${dragging.name}’는 같은 표에 둘 다 있어서 한 열로 합칠 수 없어요`, true);
      return;
    }
    e.preventDefault();
    e.dataTransfer.dropEffect = 'move';
  };
  cols.ondragleave = (e) => { const li = e.target.closest('.col'); if (li && !li.contains(e.relatedTarget)) li.classList.remove('target', 'nope'); };
  cols.ondrop = (e) => {
    e.preventDefault();
    const li = e.target.closest('.col');
    if (!li || !dragging) return;
    const g = list[Number(li.dataset.g)];
    if (g === dragging) return;
    if (g.dropped || conflict(g, dragging)) { status(`‘${g.name}’와 ‘${dragging.name}’는 같은 표에 둘 다 있어서 한 열로 합칠 수 없어요`, true); return; }
    join(g.root.name, dragging.root.name);
  };
}

function renderResult() {
  const r = result;
  $('get').disabled = !r;
  if (!r) { $('result-line').textContent = ''; $('sheet').innerHTML = ''; $('more').textContent = ''; $('left-box').hidden = true; $('get-name').textContent = ''; $('legend').textContent = ''; return; }
  $('get-name').textContent = r.filename;
  const out = [];
  if (r.blank_rows) out.push(`빈 줄 ${num(r.blank_rows)}`);
  if (r.total_rows) out.push(`합계 줄 ${num(r.total_rows)}`);
  if (r.duplicates) out.push(`중복 ${num(r.duplicates)}`);
  $('result-line').textContent = `합치면 ${num(r.rows)}줄 × ${num(r.columns.length)}열이에요` + (out.length ? ` (${num(r.input_rows)}줄 중 ${out.join(', ')}줄을 뺐어요)` : '');
  const tc = new Set(r.text_columns);
  $('legend').textContent = tc.size ? '‘글자’ 표시가 붙은 열은 엑셀 파일에서 글자로 지켜요(맨 앞 0, 긴 번호가 그대로).' : '';
  const src = settings().source_col !== false;
  const head = `<thead><tr><th class="rn">1</th>${r.columns.map((c, i) => `<th class="${tc.has(i) ? 'txt' : ''}" scope="col">${esc(c || '(이름 없음)')}</th>`).join('')}</tr></thead>`;
  const body = r.preview.map((row, k) => `<tr><th class="rn">${k + 2}</th>${row.map((c, i) => `<td${src && i === 0 ? ' class="src"' : ''}>${esc(c)}</td>`).join('')}</tr>`).join('');
  $('sheet').innerHTML = head + `<tbody>${body}</tbody>`;
  $('more').textContent = r.rows > r.preview.length ? `처음 ${num(r.preview.length)}줄만 보여요. 받는 파일에는 ${num(r.rows)}줄이 모두 들어가요.` : '';
  $('left-box').hidden = !r.left_out_count;
  $('left-sum').textContent = `뺀 줄 ${num(r.left_out_count)}개 보기 (엑셀 파일에는 ‘빠진 줄’ 시트로 담겨요)`;
  const lhead = ['출처', '원래 행', '이유', ...r.columns.slice(src ? 1 : 0)];
  $('left').innerHTML = `<thead><tr>${lhead.map((h) => `<th scope="col">${esc(h)}</th>`).join('')}</tr></thead><tbody>`
    + r.left_out.map((row) => `<tr>${row.map((c) => `<td>${esc(c)}</td>`).join('')}</tr>`).join('') + '</tbody>';
}

function renderTech() {
  const kind = { xlsx: '엑셀', text: '글자 표', unreadable: '읽지 못함' };
  $('tech').innerHTML = '<thead><tr><th>파일</th><th>종류</th><th>글자 방식</th><th>칸 나눔</th><th>크기</th><th>시트</th></tr></thead><tbody>'
    + books.map((b) => `<tr><td data-l="파일">${esc(b.name)}</td><td data-l="종류">${kind[b.kind]}</td><td data-l="글자 방식">${esc(b.encoding || '')}${b.decode_errors ? ` (깨진 글자 ${b.decode_errors})` : ''}</td>`
      + `<td data-l="칸 나눔">${esc(b.delimiter || '')}</td><td data-l="크기">${bytesStr(b.size)}</td><td data-l="시트">${b.problem ? esc(b.problem.message) : b.sheets.map((s) => esc(s.name) + (s.hidden ? ' (숨김)' : '')).join(', ')}</td></tr>`).join('')
    + '</tbody>';
}

// ---- events
const drop = $('drop');
drop.addEventListener('dragover', (e) => { e.preventDefault(); drop.classList.add('over'); });
drop.addEventListener('dragleave', () => drop.classList.remove('over'));
drop.addEventListener('drop', (e) => { e.preventDefault(); drop.classList.remove('over'); take([...e.dataTransfer.files]); });
$('in').addEventListener('change', (e) => { take([...e.target.files]); e.target.value = ''; });
$('clear').addEventListener('click', () => {
  files.length = 0; books = []; plan = null; result = null; loadedOn = null;
  joins = []; drops.clear(); renames.clear(); dismissed.clear();
  Object.assign(popts, { sheets: 'first', same_name: null, include_hidden: false, header_rows: [], exclude: [] });
  $('out').hidden = true; $('drop').classList.remove('compact'); status('');
});
for (const el of document.querySelectorAll('input[name=sheets]')) el.addEventListener('change', (e) => {
  popts.sheets = e.target.value;
  popts.same_name = popts.sheets === 'same' ? ($('same-name').value || null) : null;
  popts.header_rows = []; popts.exclude = [];
  replan();
});
$('same-name').addEventListener('change', (e) => { popts.same_name = e.target.value; popts.header_rows = []; popts.exclude = []; replan(); });
$('hidden-sheets').addEventListener('change', (e) => { popts.include_hidden = e.target.checked; replan(); });
$('picks').addEventListener('change', (e) => {
  const t = e.target, b = Number(t.dataset.b), s = Number(t.dataset.s);
  if (t.tagName === 'SELECT') {
    popts.header_rows = popts.header_rows.filter((x) => !(x[0] === b && x[1] === s)).concat([[b, s, Number(t.value)]]);
  } else if (t.type === 'checkbox') {
    popts.exclude = popts.exclude.filter((x) => !(x[0] === b && x[1] === s));
    if (!t.checked) popts.exclude.push([b, s]);
  }
  replan();
});
for (const el of document.querySelectorAll('#opt-source, #opt-blank, #opt-total, #opt-dedupe, input[name=target]')) el.addEventListener('change', () => { $('source-name-box').hidden = !$('opt-source').checked; plan && schedulePreview(); });
$('opt-source-name').addEventListener('input', () => plan && schedulePreview());
$('get').addEventListener('click', getOutput);
document.addEventListener('dragover', (e) => { if (!e.target.closest || !e.target.closest('.cols')) e.preventDefault(); });
document.addEventListener('drop', (e) => { if (!e.target.closest || !e.target.closest('.cols')) e.preventDefault(); });
getEngine().catch(() => {});
}
