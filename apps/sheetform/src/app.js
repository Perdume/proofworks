{
// The WASM module (base64, filled in by build.py) runs in a Web Worker so a big sheet
// does not freeze the page; where a worker cannot start, it runs here.
const WASM_B64 = '__WASM_B64__';
const $ = (id) => document.getElementById(id);
const esc = (s) => String(s ?? '').replace(/[&<>"']/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' })[c]);
const GLUE = sheetformCall.toString();

let engine = null;
async function getEngine() {
  if (engine) return engine;
  const bin = Uint8Array.from(atob(WASM_B64), (c) => c.charCodeAt(0));
  const mod = await WebAssembly.compile(bin);
  engine = await startWorker(mod).catch(() => null);
  if (!engine) {
    let inst = await WebAssembly.instantiate(mod, {});
    engine = {
      call: async (op, bytes, opts) => {
        try { return sheetformCall(inst.exports, op, bytes, opts); }
        catch (e) { inst = await WebAssembly.instantiate(mod, {}); throw e; }
      },
    };
  }
  return engine;
}
function startWorker(mod) {
  return new Promise((resolve, reject) => {
    const src = GLUE + `
let ex = null, mod = null;
onmessage = async (e) => {
  const m = e.data;
  if (m.module) {
    try { mod = m.module; ex = (await WebAssembly.instantiate(mod, {})).exports; postMessage({ ready: true }); }
    catch (err) { postMessage({ failed: String(err) }); }
    return;
  }
  try { const r = sheetformCall(ex, m.op, m.bytes, m.opts); postMessage({ id: m.id, meta: r.meta, data: r.data }, [r.data.buffer]); }
  catch (err) { ex = (await WebAssembly.instantiate(mod, {})).exports; postMessage({ id: m.id, error: String(err) }); }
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
      if (m.error) p.bad(new Error(m.error)); else p.ok({ meta: m.meta, data: m.data });
    };
    w.postMessage({ module: mod });
  });
}
async function call(op, bytes, opts) {
  const eng = await getEngine();
  const { meta, data } = await eng.call(op, bytes ? bytes.slice() : new Uint8Array(0), opts || {});
  if (meta.error) throw new Error(meta.error);
  return { meta, data };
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
const XLSX_TYPE = 'application/vnd.openxmlformats-officedocument.spreadsheetml.sheet';

// ---- saved recipes (this browser)
const STORE = 'anollim.sheetform.recipes.v1';
function loadStore() { try { const v = JSON.parse(localStorage.getItem(STORE) || '[]'); return Array.isArray(v) ? v : []; } catch { return []; } }
function saveStore(list) { try { localStorage.setItem(STORE, JSON.stringify(list)); return true; } catch { return false; } }

// ---- state
let src = null;   // { name, bytes, meta }
let form = null;  // { name, kind, sheet, headers }
let plan = null;  // the recipe file object ({sheetform, title, source, target, map})
let last = null;  // the last preview report
const stem = (n) => String(n || '').replace(/\.[^.]+$/, '');
const SRC_OPS = new Set(['col', 'join', 'const']);

function setStatus(id, text, err) { const el = $(id); el.textContent = text; el.className = 'status' + (err ? ' err' : ''); }

function refreshSaved(selectTitle) {
  const list = loadStore();
  const sel = $('saved');
  sel.innerHTML = '<option value="">새로 만들기</option>' + list.map((p, i) => `<option value="${i}">${esc(p.title || '이름 없는 레시피')}</option>`).join('');
  if (selectTitle != null) {
    const i = list.findIndex((p) => p.title === selectTitle);
    sel.value = i >= 0 ? String(i) : '';
  }
  $('del-recipe').hidden = sel.value === '';
}

// ---- files in
async function readFile(f) { return new Uint8Array(await f.arrayBuffer()); }

async function onSource(f) {
  setStatus('status', '');
  const bytes = await readFile(f);
  src = { name: f.name, bytes, meta: null };
  await openSource();
}

async function openSource() {
  if (!src) return;
  const opts = plan ? { sheet: plan.source.sheet, header_row: plan.source.header_row } : {};
  try {
    src.meta = (await call('open', src.bytes, opts)).meta;
  } catch (e) {
    src.meta = null;
    $('src-out').hidden = false;
    $('src-file').textContent = src.name;
    $('diag-title').textContent = '이 파일은 표로 읽을 수 없어요';
    $('diag-facts').innerHTML = `<li>${esc(e.message)}</li>`;
    $('src-opts').hidden = true;
    $('map').hidden = $('result').hidden = true;
    return;
  }
  renderSource();
  if (!plan && form) await suggest();
  else if (plan) { renderMap(); schedulePreview(0); }
}

function renderSource() {
  const m = src.meta;
  $('src-out').hidden = false;
  $('src-opts').hidden = false;
  $('src-file').textContent = src.name;
  $('src-hint').textContent = `${src.name} · 다른 파일을 놓으면 바꿔요`;
  $('drop-src').classList.add('done');
  const kind = m.kind === 'xlsx' ? '엑셀 파일' : m.kind === 'tsv' ? '탭으로 나눈 글' : 'CSV';
  $('diag-title').textContent = `${m.rows.toLocaleString()}줄, ${m.headers.length}열을 읽었어요`;
  const facts = [`<li>${kind}${m.encoding ? ` · 글자 방식 <b>${esc(m.encoding === 'cp949' ? '옛 한글(CP949)' : m.encoding.toUpperCase())}</b>` : ''}</li>`];
  if (m.sheets.length) facts.push(`<li>시트 <b>${esc(m.sheets[m.sheet].name)}</b>${m.sheets.length > 1 ? ` (전체 ${m.sheets.length}개)` : ''}</li>`);
  facts.push(`<li>머리글 <b>${m.header_row}번째 줄</b></li>`);
  for (const n of m.notes) facts.push(`<li>${esc(n)}</li>`);
  $('diag-facts').innerHTML = facts.join('');
  $('sheet-wrap').hidden = m.sheets.length < 2;
  $('src-sheet').innerHTML = m.sheets.map((s, i) => `<option value="${esc(s.name)}"${i === m.sheet ? ' selected' : ''}>${esc(s.name)}${s.hidden ? ' (숨김)' : ''}</option>`).join('');
  $('src-header').value = m.header_row;
}

async function onForm(f) {
  const bytes = await readFile(f);
  try {
    const { meta } = await call('form', bytes, {});
    form = { name: f.name, kind: meta.kind, sheet: meta.sheet, headers: meta.headers };
    $('form-hint').textContent = `${f.name} · ${meta.headers.length}열 · 다른 파일을 놓으면 바꿔요`;
    $('drop-form').classList.add('done');
    setStatus('recipe-status', '');
  } catch (e) {
    setStatus('recipe-status', '양식 파일을 읽을 수 없어요: ' + e.message, true);
    return;
  }
  await suggest();
}

function onHeaders() {
  const headers = $('headers-in').value.split(/[,\t\n]/).map((s) => s.trim()).filter(Boolean);
  if (!headers.length) { setStatus('recipe-status', '머리글을 하나 이상 적어 주세요.', true); return; }
  form = { name: '직접 적은 머리글', kind: 'typed', sheet: 'Sheet1', headers };
  $('form-hint').textContent = `직접 적은 머리글 ${headers.length}개`;
  $('drop-form').classList.add('done');
  suggest();
}

async function suggest() {
  if (!form) return;
  const { meta } = await call('suggest', null, { source: src?.meta?.headers || [], target: form.headers, sheet: form.sheet });
  plan = meta.plan;
  if (form.kind === 'csv' || form.kind === 'tsv') plan.target.format = 'csv';
  plan.title = src ? `${stem(src.name)} → ${form.kind === 'typed' ? '새 양식' : stem(form.name)}` : '';
  $('saved').value = '';
  $('del-recipe').hidden = true;
  renderTarget();
  if (src?.meta) { renderMap(); schedulePreview(0); }
}

async function applyRecipe(p, how) {
  plan = JSON.parse(JSON.stringify(p));
  form = { name: p.title, kind: p.target.format, sheet: p.target.sheet, headers: p.map.columns.map((c) => c.name) };
  $('form-hint').textContent = `레시피 "${p.title || '이름 없음'}"의 ${form.headers.length}열`;
  $('drop-form').classList.add('done');
  renderTarget();
  setStatus('recipe-status', src ? `${how}: "${p.title}" 레시피로 바꿨어요.` : `${how}: "${p.title}" 레시피를 골랐어요. 이제 원본 파일만 놓으면 바로 변환돼요.`);
  if (src) await openSource();
}

// ---- the target settings (format, sheet, title)
function renderTarget() {
  const f = plan.target.format === 'xlsx' ? 'xlsx' : plan.target.csv === 'cp949' ? 'csv-cp949' : 'csv-utf8';
  document.querySelector(`input[name=fmt][value=${f}]`).checked = true;
  $('out-sheet').value = plan.target.sheet;
  $('out-sheet').disabled = f !== 'xlsx';
  $('recipe-title').value = plan.title || '';
}

// ---- mapping
const STEP_ADD = [
  ['phone', '전화번호 정리'], ['zip5', '우편번호 5자리로'], ['date', '날짜 모양 바꾸기'], ['number', '숫자만 남기기 (쉼표·원 지움)'],
  ['trim', '앞뒤 빈칸 지우기'], ['replace', '글자 바꾸기'], ['split', '나눠서 한 조각만'], ['substr', '앞에서 몇 글자만'],
  ['if_empty', '비어 있으면 채우기'], ['lookup', '대응표로 바꾸기'], ['upper', '영문 대문자로'], ['lower', '영문 소문자로'],
];
const STEP_DEFAULT = {
  phone: { op: 'phone', style: 'hyphen' }, zip5: { op: 'zip5' }, date: { op: 'date', from: [], to: 'YYYY-MM-DD' }, number: { op: 'number' },
  trim: { op: 'trim' }, replace: { op: 'replace', find: '', with: '' }, split: { op: 'split', sep: '/', n: 0 }, substr: { op: 'substr', start: 0, len: 10 },
  if_empty: { op: 'if_empty', value: '' }, lookup: { op: 'lookup', map: {} }, upper: { op: 'upper' }, lower: { op: 'lower' },
};
const DATE_TO = ['YYYY-MM-DD', 'YYYYMMDD', 'YYYY.MM.DD', 'YYYY/MM/DD', 'YY-MM-DD', 'YYYY-MM-DD hh:mm', 'YYYY-MM-DD hh:mm:ss'];
const headers = () => src?.meta?.headers || [];
const colOptions = (sel, blank) => (blank ? `<option value="">${blank}</option>` : '') +
  headers().map((h) => `<option value="${esc(h)}"${h === sel ? ' selected' : ''}>${esc(h)}</option>`).join('') +
  (sel && typeof sel === 'string' && !headers().includes(sel) ? `<option value="${esc(sel)}" selected>${esc(sel)} (원본에 없음)</option>` : '');
const colName = (c) => (typeof c === 'number' ? (headers()[c] ?? `${c + 1}번째 열`) : c);

function stepHtml(st, i, s) {
  const inp = (k, v, attrs = '') => `<input type="text" data-i="${i}" data-s="${s}" data-p="${k}" value="${esc(v)}" ${attrs}>`;
  let body;
  switch (st.op) {
    case 'phone': body = `전화번호 정리 <select data-i="${i}" data-s="${s}" data-p="style"><option value="hyphen"${st.style !== 'digits' ? ' selected' : ''}>010-1234-5678</option><option value="digits"${st.style === 'digits' ? ' selected' : ''}>01012345678</option></select>`; break;
    case 'zip5': body = '우편번호 5자리로'; break;
    case 'date': body = `날짜를 <select data-i="${i}" data-s="${s}" data-p="to">${[...new Set([...DATE_TO, st.to])].map((d) => `<option${d === st.to ? ' selected' : ''}>${esc(d)}</option>`).join('')}</select> 모양으로`; break;
    case 'number': body = '숫자만 남기기'; break;
    case 'trim': body = '앞뒤 빈칸 지우기'; break;
    case 'upper': body = '영문 대문자로'; break;
    case 'lower': body = '영문 소문자로'; break;
    case 'replace': body = `${inp('find', st.find, 'size="6" aria-label="찾을 글자"')} 를 ${inp('with', st.with, 'size="6" aria-label="바꿀 글자"')} 로`; break;
    case 'split': body = `${inp('sep', st.sep, 'size="3" aria-label="나눌 기준 글자"')} 로 나눈 <input type="number" min="1" data-i="${i}" data-s="${s}" data-p="n1" value="${st.n >= 0 ? st.n + 1 : 1}" aria-label="몇 번째 조각"> 번째`; break;
    case 'substr': body = `<input type="number" min="1" data-i="${i}" data-s="${s}" data-p="start1" value="${st.start + 1}" aria-label="시작 글자"> 번째 글자부터 <input type="number" min="1" data-i="${i}" data-s="${s}" data-p="len" value="${st.len ?? ''}" aria-label="글자 수"> 글자`; break;
    case 'if_empty': body = `비어 있으면 ${inp('value', st.value, 'size="8" aria-label="채울 값"')}`; break;
    case 'lookup': body = `대응표 <textarea rows="2" data-i="${i}" data-s="${s}" data-p="map" aria-label="찾을 값=바꿀 값, 한 줄에 하나" placeholder="찾을 값=바꿀 값">${esc(Object.entries(st.map || {}).map(([k, v]) => `${k}=${v}`).join('\n'))}</textarea>`; break;
    case 'col': body = `원본 ${esc(colName(st.col))} 값으로`; break;
    case 'const': body = `고정값 ${inp('value', st.value, 'size="8"')}`; break;
    case 'join': body = `${esc(st.cols.map(colName).join(' + '))} 이어 붙이기`; break;
    default: body = esc(st.op);
  }
  return `<span class="chip" data-op="${esc(st.op)}">${body}<button type="button" class="x" data-act="del-step" data-i="${i}" data-s="${s}" aria-label="이 단계 빼기">×</button></span>`;
}

function rowHtml(c, i) {
  const steps = c.steps;
  const first = steps[0] && SRC_OPS.has(steps[0].op) ? steps[0] : null;
  const req = plan.target.required.includes(c.name);
  let source;
  const selected = !first ? '' : first.op === 'const' ? '=const' : first.op === 'col' ? colName(first.col) : colName(first.cols[0]);
  source = `<select data-i="${i}" data-k="src" aria-label="${esc(c.name)}에 넣을 원본 열">
    <option value=""${selected === '' ? ' selected' : ''}>(비워 두기)</option>
    <option value="=const"${selected === '=const' ? ' selected' : ''}>(항상 같은 값)</option>
    ${headers().map((h) => `<option value="${esc(h)}"${h === selected ? ' selected' : ''}>${esc(h)}</option>`).join('')}
    ${selected && selected !== '=const' && !headers().includes(selected) ? `<option value="${esc(selected)}" selected>${esc(selected)} (원본에 없음)</option>` : ''}
  </select>`;
  if (first?.op === 'const') source += `<input type="text" class="const" data-i="${i}" data-k="const" value="${esc(first.value)}" aria-label="${esc(c.name)}에 넣을 값" placeholder="넣을 값">`;
  if (first?.op === 'join') {
    source += first.cols.slice(1).map((col, j) => `<span class="join">+ <select data-i="${i}" data-k="join" data-j="${j + 1}" aria-label="이어 붙일 열">${colOptions(colName(col), '(빼기)')}</select></span>`).join('');
    source += `<label class="sep">사이에 <input type="text" size="3" data-i="${i}" data-k="sep" value="${esc(first.sep)}" aria-label="사이에 넣을 글자" title="빈칸 하나면 비어 보여요"></label>`;
  }
  if (first && first.op !== 'const') source += `<button type="button" class="link small" data-act="add-join" data-i="${i}">+ 열 이어 붙이기</button>`;
  const rest = steps.map((st, s) => [st, s]).filter(([, s]) => !(first && s === 0));
  const chips = rest.map(([st, s]) => stepHtml(st, i, s)).join('');
  const add = `<select data-i="${i}" data-k="add-step" class="add" aria-label="${esc(c.name)} 다듬기 단계 더하기"><option value="">+ 단계 더하기</option>${STEP_ADD.map(([v, l]) => `<option value="${v}">${l}</option>`).join('')}</select>`;
  return `<tr data-i="${i}"><th scope="row"><span class="tname">${esc(c.name)}</span><label class="req"><input type="checkbox" data-i="${i}" data-k="req"${req ? ' checked' : ''}> 꼭 채움</label></th>
    <td class="srccell" data-l="가져올 곳">${source}</td><td data-l="다듬기"><div class="chips">${chips}</div>${add}</td><td class="first" data-l="첫 줄 결과" id="first-${i}"></td></tr>`;
}

const ROW_TESTS = [['ne', '이(가) 이 값이면 빼기'], ['eq', '이(가) 이 값인 줄만'], ['not_contains', '에 이 글자가 있으면 빼기'], ['contains', '에 이 글자가 있는 줄만'], ['not_empty', '이(가) 빈 줄은 빼기'], ['empty', '이(가) 빈 줄만']];
function rowStepHtml(r, k) {
  const sel = (c, extra = '') => `<select data-r="${k}" data-p="col"${extra}>${colOptions(colName(c), '')}</select>`;
  let body;
  switch (r.op) {
    case 'filter': body = `${sel(r.col)} <select data-r="${k}" data-p="test">${ROW_TESTS.map(([v, l]) => `<option value="${v}"${v === r.test ? ' selected' : ''}>${l}</option>`).join('')}</select>${r.test === 'empty' || r.test === 'not_empty' ? '' : ` <input type="text" size="8" data-r="${k}" data-p="value" value="${esc(r.value)}" aria-label="비교할 값">`}`; break;
    case 'explode': body = `${sel(r.col)} 칸을 <input type="text" size="3" data-r="${k}" data-p="sep" value="${esc(r.sep)}" aria-label="나눌 기준 글자"> 로 나눠 여러 줄로`; break;
    case 'dedupe': body = r.cols.map((c, j) => `<select data-r="${k}" data-p="cols" data-j="${j}">${colOptions(colName(c), '(빼기)')}</select>`).join(' + ') + ` <button type="button" class="link small" data-act="dedupe-add" data-r="${k}">+ 열</button> 이(가) 같은 줄은 하나만`; break;
    case 'sort': body = `${sel(r.col)} 기준 <select data-r="${k}" data-p="desc"><option value="0"${!r.desc ? ' selected' : ''}>작은 것부터</option><option value="1"${r.desc ? ' selected' : ''}>큰 것부터</option></select>`; break;
    default: body = esc(r.op);
  }
  return `<li>${body}<button type="button" class="x" data-act="del-row" data-r="${k}" aria-label="이 줄 단계 빼기">×</button></li>`;
}

function renderMap() {
  if (!plan || !src?.meta) return;
  $('map').hidden = false;
  const sample = src.meta.preview[0] || [];
  $('src-cols').innerHTML = headers().map((h, i) => `<li draggable="true" data-col="${esc(h)}" title="끌어서 오른쪽 칸에 놓기"><b>${esc(h)}</b><span>${esc(sample[i] ?? '')}</span></li>`).join('');
  $('map-rows').innerHTML = plan.map.columns.map(rowHtml).join('');
  $('row-steps').innerHTML = plan.map.rows.map(rowStepHtml).join('');
  fillFirst();
}

function setSource(i, v) {
  const c = plan.map.columns[i];
  const first = c.steps[0] && SRC_OPS.has(c.steps[0].op) ? c.steps[0] : null;
  const rest = first ? c.steps.slice(1) : c.steps;
  if (v === '') c.steps = rest;
  else if (v === '=const') c.steps = [{ op: 'const', value: first?.op === 'const' ? first.value : '' }, ...rest];
  else if (first?.op === 'join') { first.cols[0] = v; }
  else c.steps = [{ op: 'col', col: v }, ...rest];
}

function onMapChange(e) {
  const t = e.target, i = +t.dataset.i;
  if (!plan || Number.isNaN(i)) return;
  const c = plan.map.columns[i];
  const k = t.dataset.k, s = t.dataset.s != null ? +t.dataset.s : null, p = t.dataset.p;
  let rerender = e.type === 'change' && t.tagName === 'SELECT';
  if (k === 'src') setSource(i, t.value);
  else if (k === 'const') c.steps[0].value = t.value;
  else if (k === 'sep') c.steps[0].sep = t.value;
  else if (k === 'join') {
    const j = +t.dataset.j, first = c.steps[0];
    if (t.value === '') first.cols.splice(j, 1); else first.cols[j] = t.value;
    if (first.cols.length < 2) c.steps[0] = { op: 'col', col: first.cols[0] };
  } else if (k === 'req') {
    const req = plan.target.required.filter((n) => n !== c.name);
    if (t.checked) req.push(c.name);
    plan.target.required = plan.map.columns.map((x) => x.name).filter((n) => req.includes(n));
  } else if (k === 'add-step') {
    if (!t.value) return;
    c.steps.push(JSON.parse(JSON.stringify(STEP_DEFAULT[t.value])));
    rerender = true;
  } else if (s != null && p) {
    const st = c.steps[s];
    if (p === 'n1') st.n = Math.max(0, (parseInt(t.value, 10) || 1) - 1);
    else if (p === 'start1') st.start = Math.max(0, (parseInt(t.value, 10) || 1) - 1);
    else if (p === 'len') { const n = parseInt(t.value, 10); if (n >= 0) st.len = n; else delete st.len; }
    else if (p === 'map') {
      const m = {};
      for (const line of t.value.split('\n')) { const at = line.indexOf('='); if (at > 0) m[line.slice(0, at).trim()] = line.slice(at + 1).trim(); }
      st.map = m;
    } else st[p] = t.value;
  } else return;
  if (rerender) renderMap();
  schedulePreview();
}

function onMapClick(e) {
  const b = e.target.closest('button[data-act]');
  if (!b || !plan) return;
  const i = +b.dataset.i, r = +b.dataset.r;
  if (b.dataset.act === 'del-step') plan.map.columns[i].steps.splice(+b.dataset.s, 1);
  else if (b.dataset.act === 'add-join') {
    const c = plan.map.columns[i], first = c.steps[0];
    const cur = first.op === 'col' ? [colName(first.col)] : first.cols.map(colName);
    const next = headers().find((h) => !cur.includes(h)) || headers()[0];
    c.steps[0] = { op: 'join', cols: [...cur, next], sep: first.op === 'join' ? first.sep : ' ' };
  } else if (b.dataset.act === 'del-row') plan.map.rows.splice(r, 1);
  else if (b.dataset.act === 'dedupe-add') plan.map.rows[r].cols.push(headers()[0]);
  else return;
  renderMap();
  schedulePreview();
}

function onRowStepChange(e) {
  const t = e.target, k = +t.dataset.r, p = t.dataset.p;
  if (!plan || Number.isNaN(k) || !p) return;
  const r = plan.map.rows[k];
  if (p === 'cols') { const j = +t.dataset.j; if (t.value === '') r.cols.splice(j, 1); else r.cols[j] = t.value; if (!r.cols.length) plan.map.rows.splice(k, 1); }
  else if (p === 'desc') r.desc = t.value === '1';
  else if (p === 'test') { r.test = t.value; }
  else r[p] = t.value;
  if (e.type === 'change' && t.tagName === 'SELECT') renderMap();
  schedulePreview();
}

function addRowStep(op) {
  const c = headers()[0] || '';
  const def = { filter: { op: 'filter', col: c, test: 'ne', value: '' }, explode: { op: 'explode', col: c, sep: '/' }, dedupe: { op: 'dedupe', cols: [c] }, sort: { op: 'sort', col: c, desc: false } }[op];
  if (!def) return;
  plan.map.rows.push(def);
  renderMap();
  schedulePreview();
}

// ---- preview
let timer = 0, seq = 0;
function schedulePreview(delay = 150) {
  clearTimeout(timer);
  timer = setTimeout(preview, delay);
}
const KIND = { required: '꼭 채울 칸이 빔', phone: '전화번호 확인', zip5: '우편번호 확인', date: '날짜 확인', number: '숫자 확인', cp949: '옛 한글에 없는 글자' };

async function preview() {
  if (!plan || !src?.meta) return;
  const my = ++seq;
  $('result').hidden = false;
  let meta;
  try {
    meta = (await call('convert', src.bytes, { plan, write: false })).meta;
  } catch (e) {
    if (my !== seq) return;
    last = null;
    $('checks').innerHTML = `<p class="bad">${esc(e.message)}</p><p class="hint flat">레시피가 찾는 열이 이 원본에 없으면 위 짝 맞추기에서 다른 열을 고르세요.</p>`;
    $('preview').innerHTML = '';
    $('preview-more').textContent = '';
    $('warn-details').hidden = true;
    $('get').disabled = true;
    fillFirst();
    return;
  }
  if (my !== seq) return;
  last = meta;
  $('get').disabled = false;
  const counts = Object.entries(meta.counts);
  $('checks').innerHTML = `<p class="sum"><b>${meta.rows.toLocaleString()}줄</b>로 바뀌어요${counts.length ? '. 확인할 것:' : '. 확인할 것이 없어요.'}</p>` +
    (counts.length ? `<ul class="facts">${counts.map(([k, n]) => `<li class="w-${k}">${KIND[k] || k} <b>${n}</b></li>`).join('')}</ul>` : '');
  const warnAt = new Map(meta.warnings.filter((w) => w.row < 10).map((w) => [`${w.row}:${w.col}`, w]));
  $('preview').innerHTML = `<thead><tr><th class="rn">#</th>${meta.columns.map((h) => `<th>${esc(h)}</th>`).join('')}</tr></thead><tbody>` +
    meta.preview.map((r, ri) => `<tr><td class="rn">${ri + 1}</td>${meta.columns.map((_, ci) => {
      const w = warnAt.get(`${ri}:${ci}`);
      return `<td${w ? ` class="warn" title="${esc(w.message)}"` : ''}>${esc(r[ci] ?? '')}</td>`;
    }).join('')}</tr>`).join('') + '</tbody>';
  $('preview-more').textContent = meta.rows > meta.preview.length ? `처음 ${meta.preview.length}줄만 보여요. 받은 파일에는 ${meta.rows.toLocaleString()}줄이 모두 들어가요.` : '';
  $('warn-details').hidden = !meta.warnings.length;
  $('warn-summary').textContent = `확인할 칸 ${meta.warning_count.toLocaleString()}개 보기`;
  $('warn-list').innerHTML = meta.warnings.map((w) => `<li>${esc(w.message)}</li>`).join('') + (meta.warning_count > meta.warnings.length ? `<li>…그리고 ${(meta.warning_count - meta.warnings.length).toLocaleString()}개 더</li>` : '');
  $('explain').textContent = meta.explain;
  $('get-name').textContent = '받을 파일: ' + outName();
  fillFirst();
}

function fillFirst() {
  if (!plan) return;
  plan.map.columns.forEach((_, i) => {
    const el = $('first-' + i);
    if (!el) return;
    const v = last?.preview?.[0]?.[i];
    const w = last?.warnings?.find((x) => x.row === 0 && x.col === i);
    el.textContent = v ?? '';
    el.className = 'first' + (w ? ' warn' : '');
    el.title = w ? w.message : '';
  });
}

const outExt = () => (plan.target.format === 'xlsx' ? 'xlsx' : 'csv');
const outName = () => `${stem(src.name)} (변환).${outExt()}`;

async function download() {
  if (!plan || !src) return;
  const b = $('get');
  b.disabled = true;
  setStatus('status', '만드는 중…');
  try {
    const { meta, data } = await call('convert', src.bytes, { plan, write: true });
    const name = outName();
    await save(name, data, meta.ext === 'xlsx' ? XLSX_TYPE : 'text/csv');
    setStatus('status', `받았어요: ${name} (${meta.rows.toLocaleString()}줄)`);
  } catch (e) {
    setStatus('status', '만들 수 없어요: ' + e.message, true);
  } finally {
    b.disabled = false;
  }
}

// ---- recipes
async function canonical() {
  plan.title = $('recipe-title').value.trim() || plan.title || `${stem(src?.name || '원본')} 변환`;
  $('recipe-title').value = plan.title;
  const { meta } = await call('check', null, { plan });
  return meta;
}
async function saveRecipe() {
  if (!plan) return;
  try {
    const meta = await canonical();
    const list = loadStore().filter((p) => p.title !== meta.plan.title);
    list.push(meta.plan);
    list.sort((a, b) => a.title.localeCompare(b.title, 'ko'));
    if (!saveStore(list)) { setStatus('recipe-status', '이 브라우저에는 저장할 수 없어요. "레시피 파일로 내보내기"로 파일로 보관하세요.', true); return; }
    refreshSaved(meta.plan.title);
    setStatus('recipe-status', `저장했어요: "${meta.plan.title}". 다음에는 위에서 고르고 원본만 놓으세요.`);
  } catch (e) { setStatus('recipe-status', '저장할 수 없어요: ' + e.message, true); }
}
async function exportRecipe() {
  if (!plan) return;
  try {
    const meta = await canonical();
    const name = `${meta.plan.title.replace(/[\\/:*?"<>|]/g, '_')}.레시피.json`;
    await save(name, new TextEncoder().encode(meta.text + '\n'), 'application/json');
    setStatus('recipe-status', `내보냈어요: ${name}`);
  } catch (e) { setStatus('recipe-status', '내보낼 수 없어요: ' + e.message, true); }
}
async function importRecipe(f) {
  try {
    const text = await f.text();
    const { meta } = await call('check', null, { text });
    const list = loadStore().filter((p) => p.title !== meta.plan.title);
    list.push(meta.plan);
    list.sort((a, b) => a.title.localeCompare(b.title, 'ko'));
    saveStore(list);
    refreshSaved(meta.plan.title);
    await applyRecipe(meta.plan, '가져옴');
  } catch (e) { setStatus('recipe-status', '레시피 파일을 읽을 수 없어요: ' + e.message, true); }
}

// ---- wiring
function dropZone(zone, input, handler) {
  input.addEventListener('change', () => { if (input.files[0]) handler(input.files[0]); input.value = ''; });
  zone.addEventListener('dragover', (e) => { if (e.dataTransfer?.types?.includes('Files')) { e.preventDefault(); zone.classList.add('over'); } });
  zone.addEventListener('dragleave', () => zone.classList.remove('over'));
  zone.addEventListener('drop', (e) => {
    zone.classList.remove('over');
    if (!e.dataTransfer?.files?.length) return;
    e.preventDefault();
    handler(e.dataTransfer.files[0]);
  });
}
dropZone($('drop-src'), $('in-src'), onSource);
dropZone($('drop-form'), $('in-form'), onForm);
$('type-headers').addEventListener('click', () => { $('headers-box').hidden = !$('headers-box').hidden; if (!$('headers-box').hidden) $('headers-in').focus(); });
$('headers-ok').addEventListener('click', onHeaders);
$('in-recipe').addEventListener('change', (e) => { const f = e.target.files[0]; e.target.value = ''; if (f) importRecipe(f); });
$('use-example').addEventListener('click', async () => { const { meta } = await call('example', null, {}); $('saved').value = ''; await applyRecipe(meta.plan, '예시'); });
$('saved').addEventListener('change', async () => {
  const v = $('saved').value;
  $('del-recipe').hidden = v === '';
  if (v === '') { plan = null; setStatus('recipe-status', ''); if (form && src) await suggest(); return; }
  const p = loadStore()[+v];
  if (p) await applyRecipe(p, '저장한 레시피');
});
$('del-recipe').addEventListener('click', () => {
  const v = $('saved').value;
  if (v === '') return;
  const list = loadStore();
  const [gone] = list.splice(+v, 1);
  saveStore(list);
  refreshSaved('');
  setStatus('recipe-status', `지웠어요: "${gone?.title}"`);
});
const mapRows = $('map-rows');
mapRows.addEventListener('change', onMapChange);
mapRows.addEventListener('input', (e) => { if (e.target.tagName !== 'SELECT' && e.target.type !== 'checkbox') onMapChange(e); });
mapRows.addEventListener('click', onMapClick);
$('row-steps').addEventListener('change', onRowStepChange);
$('row-steps').addEventListener('input', (e) => { if (e.target.tagName === 'INPUT') onRowStepChange(e); });
$('row-steps').addEventListener('click', onMapClick);
$('add-row-step').addEventListener('change', (e) => { const v = e.target.value; e.target.value = ''; if (plan) addRowStep(v); });
// drag a source column onto a target row
$('src-cols').addEventListener('dragstart', (e) => { const li = e.target.closest('li'); if (li) { e.dataTransfer.setData('text/x-sheetform-col', li.dataset.col); e.dataTransfer.effectAllowed = 'copy'; } });
mapRows.addEventListener('dragover', (e) => { if (e.dataTransfer.types.includes('text/x-sheetform-col')) { e.preventDefault(); e.target.closest('tr')?.classList.add('over'); } });
mapRows.addEventListener('dragleave', (e) => e.target.closest('tr')?.classList.remove('over'));
mapRows.addEventListener('drop', (e) => {
  const col = e.dataTransfer.getData('text/x-sheetform-col');
  const tr = e.target.closest('tr');
  if (!col || !tr) return;
  e.preventDefault();
  tr.classList.remove('over');
  setSource(+tr.dataset.i, col);
  renderMap();
  schedulePreview(0);
});
$('src-sheet').addEventListener('change', async (e) => { if (!plan) return; plan.source.sheet = e.target.value; plan.source.header_row = null; await openSource(); });
$('src-header').addEventListener('change', async (e) => {
  const n = parseInt(e.target.value, 10);
  if (!(n >= 1)) return;
  if (plan) plan.source.header_row = n;
  else { const keep = { sheet: null, header_row: n }; src.meta = (await call('open', src.bytes, keep)).meta; renderSource(); return; }
  await openSource();
});
document.querySelectorAll('input[name=fmt]').forEach((r) => r.addEventListener('change', () => {
  if (!plan) return;
  plan.target.format = r.value === 'xlsx' ? 'xlsx' : 'csv';
  if (r.value !== 'xlsx') plan.target.csv = r.value === 'csv-cp949' ? 'cp949' : 'utf-8-bom';
  $('out-sheet').disabled = r.value !== 'xlsx';
  schedulePreview(0);
}));
$('out-sheet').addEventListener('input', (e) => { if (plan) plan.target.sheet = e.target.value || 'Sheet1'; });
$('recipe-title').addEventListener('input', (e) => { if (plan) plan.title = e.target.value; });
$('save-recipe').addEventListener('click', saveRecipe);
$('export-recipe').addEventListener('click', exportRecipe);
$('get').addEventListener('click', download);
refreshSaved(null);
getEngine();
}
