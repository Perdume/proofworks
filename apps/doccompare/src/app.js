{
// The engine (WASM, base64, filled in by build.py) runs in a Web Worker so a long document
// does not freeze the page; where a worker cannot start, it runs here.
const WASM_B64 = '__WASM_B64__';
const EXAMPLE = { a: { name: '__EXAMPLE_A_NAME__', b64: '__EXAMPLE_A_B64__' }, b: { name: '__EXAMPLE_B_NAME__', b64: '__EXAMPLE_B_B64__' } };
const $ = (id) => document.getElementById(id);
const esc = (s) => String(s).replace(/[&<>"']/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' })[c]);
const GLUE = dcCall.toString() + '\n' + dcPack.toString();
const b64bytes = (s) => Uint8Array.from(atob(s), (c) => c.charCodeAt(0));

let engine = null;
async function getEngine() {
  if (engine) return engine;
  const mod = await WebAssembly.compile(b64bytes(WASM_B64));
  engine = await startWorker(mod).catch(() => null);
  if (!engine) {
    const inst = await WebAssembly.instantiate(mod, {});
    engine = { call: async (op, bytes, opts) => dcCall(inst.exports, op, bytes, opts) };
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
  try { const r = dcCall(ex, m.op, m.bytes, m.opts); postMessage({ id: m.id, meta: r.meta, data: r.data }, [r.data.buffer]); }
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
      if (m.error) { p.bad(new Error(m.error)); engine = null; w.terminate(); } else p.ok({ meta: m.meta, data: m.data });
    };
    w.postMessage({ module: mod });
  });
}

// ---- saving: the artifact viewer's downloads capability, else a plain download link
let downloads;
const dlReady = (async () => { try { downloads = await window.claude?.use?.('downloads'); } catch { downloads = null; } })();
async function save(name, bytes, type) {
  const blob = new Blob([bytes], { type });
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

// ---- inputs
const sides = { a: { mode: 'file', file: null }, b: { mode: 'file', file: null } };
function setMode(side, mode) {
  sides[side].mode = mode;
  document.querySelectorAll(`.mode button[data-side=${side}]`).forEach((b) => b.setAttribute('aria-selected', String(b.dataset.mode === mode)));
  const hasFile = !!sides[side].file;
  $('drop-' + side).classList.toggle('hidden', mode !== 'file' || hasFile);
  $('chosen-' + side).classList.toggle('hidden', mode !== 'file' || !hasFile);
  $('paste-' + side).classList.toggle('hidden', mode !== 'paste');
  if (mode === 'paste') $('paste-' + side).focus();
  schedule();
}
function setFile(side, name, data) {
  sides[side].file = { name, data };
  sides[side].mode = 'file';
  $('fname-' + side).innerHTML = esc(name) + `<small>${sizeStr(data.length)}</small>`;
  $('slot-' + side).classList.remove('bad');
  setMode(side, 'file');
}
const sizeStr = (n) => n < 1024 ? `${n} B` : n < 1048576 ? `${(n / 1024).toFixed(1)} KB` : `${(n / 1048576).toFixed(1)} MB`;
function input(side) {
  const s = sides[side];
  if (s.mode === 'paste') {
    const t = $('paste-' + side).value;
    return t.trim() ? { name: '', pasted: true, data: new TextEncoder().encode(t) } : null;
  }
  return s.file ? { name: s.file.name, pasted: false, data: s.file.data } : null;
}
for (const side of ['a', 'b']) {
  const drop = $('drop-' + side), file = $('file-' + side);
  file.addEventListener('change', async () => {
    const f = file.files[0];
    if (f) setFile(side, f.name, new Uint8Array(await f.arrayBuffer()));
    file.value = '';
  });
  // a file dropped anywhere on the slot goes to that slot
  const slot = $('slot-' + side);
  slot.addEventListener('dragover', (e) => { e.preventDefault(); drop.classList.add('over'); });
  slot.addEventListener('dragleave', () => drop.classList.remove('over'));
  slot.addEventListener('drop', async (e) => {
    e.preventDefault();
    drop.classList.remove('over');
    const f = e.dataTransfer.files[0];
    if (f) setFile(side, f.name, new Uint8Array(await f.arrayBuffer()));
  });
  $('paste-' + side).addEventListener('input', () => schedule(700));
}
document.querySelectorAll('.mode button').forEach((b) => b.addEventListener('click', () => setMode(b.dataset.side, b.dataset.mode)));
document.querySelectorAll('[data-clear]').forEach((b) => b.addEventListener('click', () => {
  const side = b.dataset.clear;
  sides[side].file = null;
  setMode(side, 'file');
  $('file-' + side).click();
}));
// two files dropped on the page at once: the older-looking one is the old version
document.addEventListener('dragover', (e) => e.preventDefault());
document.addEventListener('drop', async (e) => {
  if (e.target.closest && e.target.closest('.slot')) return;
  e.preventDefault();
  const fs = [...e.dataTransfer.files];
  if (fs.length >= 2) {
    fs.sort((x, y) => x.lastModified - y.lastModified || x.name.localeCompare(y.name, 'ko'));
    setFile('a', fs[0].name, new Uint8Array(await fs[0].arrayBuffer()));
    setFile('b', fs[1].name, new Uint8Array(await fs[1].arrayBuffer()));
  } else if (fs.length === 1) {
    const side = sides.a.file ? 'b' : 'a';
    setFile(side, fs[0].name, new Uint8Array(await fs[0].arrayBuffer()));
  }
});
$('try').addEventListener('click', () => {
  setFile('a', EXAMPLE.a.name, b64bytes(EXAMPLE.a.b64));
  setFile('b', EXAMPLE.b.name, b64bytes(EXAMPLE.b.b64));
  run();
});

// ---- options
const opts = () => ({
  ignore_space: $('o-space').checked,
  ignore_number_format: $('o-num').checked,
  ignore_line_breaks: $('o-lines').checked,
  moves: $('o-moves').checked,
  tracked: document.querySelector('input[name=tracked]:checked').value,
});
['o-space', 'o-num', 'o-lines', 'o-moves'].forEach((id) => $(id).addEventListener('change', () => run()));
document.querySelectorAll('input[name=tracked]').forEach((r) => r.addEventListener('change', () => run()));

let timer = null;
function schedule(ms = 0) {
  clearTimeout(timer);
  if (input('a') && input('b')) timer = setTimeout(run, ms);
}
$('go').addEventListener('click', () => {
  if (!input('a') || !input('b')) {
    showError(!input('a') ? '옛 판 파일을 놓거나 글을 붙여넣어 주세요.' : '새 판 파일을 놓거나 글을 붙여넣어 주세요.');
    return;
  }
  run();
});
function showError(msg, side) {
  const e = $('error');
  e.textContent = msg;
  e.classList.remove('hidden');
  ['a', 'b'].forEach((s) => $('slot-' + s).classList.toggle('bad', s === side));
}

// ---- comparing
let meta = null, cur = -1, seq = 0;
async function call(op, extra) {
  const a = input('a'), b = input('b');
  const eng = await getEngine();
  return eng.call(op, dcPack(a, b), Object.assign(opts(), extra || {}));
}
async function run() {
  clearTimeout(timer);
  if (!input('a') || !input('b')) return;
  const my = ++seq;
  $('busy').textContent = '비교하는 중…';
  $('go').disabled = true;
  try {
    const { meta: m } = await call('compare');
    if (my !== seq) return;
    if (m.error) {
      showError(m.error.replace(/^(옛|새) 판: /, ''), m.side);
      $('result').classList.add('hidden');
      return;
    }
    $('error').classList.add('hidden');
    ['a', 'b'].forEach((s) => $('slot-' + s).classList.remove('bad'));
    render(m);
  } catch (e) {
    showError('비교하지 못했어요: ' + e.message);
  } finally {
    if (my === seq) { $('busy').textContent = ''; $('go').disabled = false; }
  }
}

const KIND_ICON = { insert: '추가', delete: '삭제', replace: '바꿈', move: '이동' };
function item(c) {
  let ov;
  if (c.kind === 'insert') ov = `<ins>${c.new_html}</ins>`;
  else if (c.kind === 'delete') ov = `<del>${c.old_html}</del>`;
  else if (c.kind === 'move') ov = `<ins class="m">${c.new_html}</ins>`;
  else ov = `<del>${c.old_html}</del> → <ins>${c.new_html}</ins>`;
  const from = c.from ? ` · ${esc(c.from)}에서 옮김` : '';
  const ctx = c.context_html && c.kind !== 'move' ? `<span class="ctx">“${c.context_html}”</span>` : '';
  return `<li data-n="${c.n}"><button type="button"><span class="num">${c.n}</span>` +
    `<span class="meta"><span class="cls${c.key ? ' key' : ''}">${esc(c.label)}</span>${KIND_ICON[c.kind]} · ${esc(c.where)}${from}</span>` +
    `<span class="ov">${ov}</span>${ctx}</button></li>`;
}

function render(m) {
  meta = m;
  cur = -1;
  const s = m.stats;
  $('result').classList.remove('hidden');
  const v = $('verdict');
  v.classList.toggle('same', m.same);
  $('headline').textContent = m.same
    ? '두 판의 내용이 같아요'
    : `바뀐 곳 ${s.changes}곳` + (s.key ? `, 그중 꼭 확인할 곳 ${s.key}곳` : '');
  $('files').textContent = `옛 판: ${m.a.title} (${m.a.format_label}) → 새 판: ${m.b.title} (${m.b.format_label})`;
  const facts = [];
  for (const [k, label] of [['amount', '금액'], ['date', '날짜'], ['period', '기간'], ['ratio', '비율'], ['clause', '조항']]) if (s[k]) facts.push(`<li class="key">${label} ${s[k]}</li>`);
  for (const [k, label] of [['number', '숫자'], ['text', '글자'], ['format', '표기'], ['space', '띄어쓰기']]) if (s[k]) facts.push(`<li>${label} ${s[k]}</li>`);
  for (const [k, label] of [['insert', '추가'], ['delete', '삭제'], ['replace', '바꿈'], ['move', '이동']]) if (s[k]) facts.push(`<li>${label} ${s[k]}</li>`);
  if (s.in_tables) facts.push(`<li>표 안 ${s.in_tables}곳</li>`);
  if (s.ignored_space && m.options.ignore_space) facts.push(`<li>띄어쓰기만 다른 곳 ${s.ignored_space}곳은 뺐어요</li>`);
  if (s.ignored_format) facts.push(`<li>숫자 표기만 다른 곳 ${s.ignored_format}곳은 뺐어요</li>`);
  $('facts').innerHTML = facts.join('');
  $('notes').innerHTML = m.notes.map((n) => `<li>${esc(n)}</li>`).join('');
  $('notes').classList.toggle('hidden', !m.notes.length);
  $('tracked').classList.toggle('hidden', !(m.a.tracked + m.b.tracked));
  const key = m.changes.filter((c) => c.key);
  $('key').classList.toggle('hidden', !key.length);
  $('key-list').innerHTML = key.map(item).join('');
  $('all-list').innerHTML = m.changes.length ? m.changes.map(item).join('') : '<li class="small">바뀐 곳이 없어요.</li>';
  $('count').textContent = m.changes.length ? `${m.changes.length}곳` : '';
  $('head-a').textContent = '옛 판 · ' + m.a.title;
  $('head-b').textContent = '새 판 · ' + m.b.title;
  const tech = [
    ['', '옛 판', '새 판'],
    ['파일', m.a.title, m.b.title],
    ['형식', m.a.format_label + (m.a.encoding ? ` (${m.a.encoding})` : ''), m.b.format_label + (m.b.encoding ? ` (${m.b.encoding})` : '')],
    ['문단', m.a.paragraphs, m.b.paragraphs],
    ['표', m.a.tables, m.b.tables],
    ['비교한 단위(문단·칸·주석)', m.a.units, m.b.units],
    ['글자 수(공백 빼고)', m.a.chars.toLocaleString(), m.b.chars.toLocaleString()],
    ['변경 추적 표시', m.a.tracked, m.b.tracked],
    ['숨긴 글자', m.a.hidden, m.b.hidden],
    ['다시 읽을 글자', s.a_changed_chars.toLocaleString(), s.b_changed_chars.toLocaleString()],
  ];
  $('tech').innerHTML = tech.map((r, i) => `<tr>${r.map((x, j) => (i === 0 || j === 0 ? `<th>${esc(x)}</th>` : `<td>${esc(x)}</td>`)).join('')}</tr>`).join('');
  showView();
  $('pos').textContent = m.changes.length ? `– / ${m.changes.length}` : '0 / 0';
  $('prev').disabled = $('next').disabled = !m.changes.length;
  $('get-status').textContent = '';
}

let viewMode = window.matchMedia('(max-width: 600px)').matches ? 'inline' : 'side';
function showView() {
  if (!meta) return;
  document.querySelectorAll('.seg button').forEach((b) => b.setAttribute('aria-selected', String(b.dataset.view === viewMode)));
  const view = $('view');
  view.className = 'view ' + viewMode + ($('only').checked ? ' only' : '');
  view.innerHTML = viewMode === 'side' ? meta.side : meta.inline;
  $('doc').classList.toggle('inline', viewMode === 'inline');
  if (cur >= 0) mark(cur, false);
}
document.querySelectorAll('.seg button').forEach((b) => b.addEventListener('click', () => { viewMode = b.dataset.view; showView(); }));
$('only').addEventListener('change', () => { $('view').classList.toggle('only', $('only').checked); });

function mark(i, scroll) {
  const view = $('view');
  view.querySelectorAll('.cur').forEach((e) => e.classList.remove('cur'));
  view.querySelectorAll('.cur-row').forEach((e) => e.classList.remove('cur-row'));
  document.querySelectorAll('.clist li.cur').forEach((e) => e.classList.remove('cur'));
  const c = meta.changes[i];
  if (!c) return;
  const els = view.querySelectorAll(`[data-c="${c.n}"]`);
  els.forEach((e) => e.classList.add('cur'));
  const row = (els[0] && els[0].closest('.row')) || [...view.querySelectorAll('.row.chg')].find((r) => r.dataset.cs.split(' ').includes(String(c.n)));
  if (row) row.classList.add('cur-row');
  const target = row || els[0];
  if (scroll && target) {
    const doc = $('doc');
    const top = target.getBoundingClientRect().top - doc.getBoundingClientRect().top + doc.scrollTop - doc.clientHeight / 3;
    doc.scrollTo({ top: Math.max(0, top), behavior: 'smooth' });
  }
  document.querySelectorAll(`.clist li[data-n="${c.n}"]`).forEach((e) => e.classList.add('cur'));
  const li = $('all-list').querySelector(`li[data-n="${c.n}"]`);
  if (li && scroll) {
    const list = li.closest('.list');
    list.scrollTo({ top: li.offsetTop - list.offsetTop - list.clientHeight / 3, behavior: 'smooth' });
  }
  $('pos').textContent = `${i + 1} / ${meta.changes.length}`;
}
function go(i) {
  if (!meta || !meta.changes.length) return;
  cur = (i + meta.changes.length) % meta.changes.length;
  mark(cur, true);
}
$('next').addEventListener('click', () => go(cur + 1));
$('prev').addEventListener('click', () => go(cur < 0 ? -1 : cur - 1));
for (const id of ['key-list', 'all-list']) {
  $(id).addEventListener('click', (e) => {
    const li = e.target.closest('li[data-n]');
    if (li) go(Number(li.dataset.n) - 1);
  });
}
document.addEventListener('keydown', (e) => {
  if (!meta || e.ctrlKey || e.metaKey || e.altKey || /^(INPUT|TEXTAREA|SELECT)$/.test(e.target.tagName)) return;
  if (e.key === 'n' || e.key === 'j') { go(cur + 1); e.preventDefault(); }
  if (e.key === 'p' || e.key === 'k') { go(cur < 0 ? -1 : cur - 1); e.preventDefault(); }
});

// ---- downloads
const stem = (m) => (m.b.name ? m.b.name.replace(/\.[^.]+$/, '') : '붙여넣은 글');
function now() {
  const d = new Date();
  const p = (n) => String(n).padStart(2, '0');
  return `${d.getFullYear()}. ${d.getMonth() + 1}. ${d.getDate()}. ${p(d.getHours())}:${p(d.getMinutes())}`;
}
async function get(op, name, type) {
  const st = $('get-status');
  st.className = 'status';
  st.textContent = '만드는 중…';
  try {
    const { meta: m, data } = await call(op, { date: now() });
    if (m.error) throw new Error(m.error);
    await save(name, data, type);
    st.textContent = `${name} 파일을 저장했어요.`;
  } catch (e) {
    st.className = 'status err';
    st.textContent = e && e.code === 'declined' ? '저장을 취소했어요.'
      : e && e.code === 'host_unavailable' ? '이 앱에서는 파일을 저장할 수 없어요. 브라우저나 컴퓨터에서 열어 저장해 주세요.'
      : '만들지 못했어요: ' + (e && e.message ? e.message : e);
  }
}
$('get-report').addEventListener('click', () => meta && get('report', `문서 비교 보고서 - ${stem(meta)}.html`, 'text/html'));
$('get-csv').addEventListener('click', () => meta && get('csv', `바뀐 곳 목록 - ${stem(meta)}.csv`, 'text/csv'));
}
