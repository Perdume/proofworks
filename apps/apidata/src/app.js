{
// The WASM engine (base64, filled in by build.py) runs in a Web Worker so a big answer does
// not freeze the page; where a worker cannot start, it runs here. The files are sent once
// (op_load) and kept inside the engine; every later step sends only options (op_convert).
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
const files = [];            // { name, data, pasted } in name order (page 1, 2, … 10)
const unread = [];           // names of what the browser could not read, of the last files given
const NO_FILES = { files: [], findings: [], columns: [], dropped: [], preview: [], records: 0, rows: 0 };
let loadedOn = null;         // the engine instance holding the files
let result = null;           // the last summary (a dry run: preview and diagnosis)
let path = '';               // where the records are; '' = found by the engine
const drops = new Set();     // column names left out
const asText = new Set();    // number columns kept as text
const candidates = new Map(); // record lists seen: path -> records (all files)
let hasArrays = false;       // some record holds a list (a column like tags[0])
let prune = false;           // after a new list or array choice, forget columns that are gone
let pasted = 0;

const num = (n) => { const x = Number(n); return Number.isFinite(x) ? x.toLocaleString('ko-KR') : String(n); };
const bytesStr = (n) => n < 1024 ? `${n} B` : n < 1048576 ? `${(n / 1024).toFixed(1)} KB` : `${(n / 1048576).toFixed(1)} MB`;
// an Excel sheet ends at column XFD
const fileColumns = (r) => r.target === 'xlsx' ? Math.min(r.columns.length, 16384) : r.columns.length;
const arraysMode = () => document.querySelector('input[name=arrays]:checked').value;
const opts = (extra) => ({
  path: path || null,
  arrays: arraysMode(),
  join: $('join-sep').value || ';',
  drops: [...drops],
  as_text: [...asText],
  target: document.querySelector('input[name=target]:checked').value,
  ...extra,
});

async function ensureLoaded(eng) {
  if (loadedOn === eng) return false;
  const { meta } = await eng.call('load', smPack(files), opts({ preview_rows: 50 }));
  if (meta.error) throw new Error(meta.error);
  loadedOn = eng;
  result = meta;
  return true;
}
async function call(op, o) {
  for (let attempt = 0; ; attempt++) {
    const eng = await getEngine();
    try {
      await ensureLoaded(eng);
      const r = await eng.call(op, new Uint8Array(0), o);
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
  $('out').hidden = false;
  $('drop').classList.add('compact');
  status('파일 읽는 중…');
  unread.length = 0;
  for (const x of list) {
    // a folder has no bytes, and a file may be gone or locked by now: go on with the others
    try { files.push({ name: x.name, data: x.data || new Uint8Array(await x.arrayBuffer()), pasted: !!x.data }); }
    catch { unread.push(x.name); }
  }
  files.sort((a, b) => a.name.localeCompare(b.name, 'ko', { numeric: true }));
  loadedOn = null;
  try {
    if (files.length) await getEngine().then(ensureLoaded);
    else result = NO_FILES;
    status('');
    render();
  } catch (e) { status(`읽지 못했어요: ${e.message || e}`, true); }
}

let previewTimer = null, previewSeq = 0;
function schedulePreview() { clearTimeout(previewTimer); previewTimer = setTimeout(preview, 150); }
async function preview() {
  if (!files.length) return;
  const seq = ++previewSeq;
  try {
    const { meta } = await call('convert', opts({ dry: true, preview_rows: 50 }));
    if (seq !== previewSeq) return;
    result = meta;
    status('');
    if (prune) {
      prune = false;
      const known = new Set([...meta.columns.map((c) => c.name), ...meta.dropped]);
      const gone = [...drops, ...asText].filter((n) => !known.has(n));
      if (gone.length) {
        for (const n of gone) { drops.delete(n); asText.delete(n); }
        return preview();
      }
    }
  } catch (e) {
    if (seq !== previewSeq) return;
    status(`${e.message || e}`, true);
  }
  render();
}

async function getOutput() {
  const btn = $('get');
  btn.disabled = true;
  status('만드는 중…');
  const seq = previewSeq;
  try {
    const { meta, data } = await call('convert', opts({ preview_rows: 0 }));
    if (!data.length) throw new Error('표로 만들 내용이 없어요');
    await save(meta.filename, data, meta.mime);
    // writing finds more than the preview did: add it to the list above
    if (seq === previewSeq) { result = { ...result, findings: meta.findings }; renderDiagnosis(result); }
    const x = meta.excel || {};
    const lost = x.dropped_cells || x.truncated_cells;
    const notes = meta.findings.filter((f) => f.rule === 'apidata/excel-limit').map((f) => f.message);
    if (meta.numbers_as_text) notes.push(`엑셀이 정확히 담지 못하는 숫자 ${num(meta.numbers_as_text)}개는 글자로 적음`);
    status(`${lost ? '저장했지만 빠지거나 잘린 값이 있어요' : '저장했어요'}: ${meta.filename} (${num(meta.rows)}줄 × ${num(fileColumns(meta))}열, ${bytesStr(data.length)})${notes.length ? ' · ' + notes.join(' · ') : ''}`, lost);
  } catch (e) {
    status(e && e.code === 'declined' ? '저장을 취소했어요' : `만들지 못했어요: ${e.message || e.code || e}`, true);
  } finally { btn.disabled = !(result && result.columns.length); }
}

// ---- drawing
const SEV = { high: 'bad', medium: 'warn', low: '' };
const ENC = { 'utf-8': 'UTF-8', 'utf-8-bom': 'UTF-8 (BOM)', 'utf-16le': 'UTF-16', 'utf-16be': 'UTF-16', cp949: 'EUC-KR', text: '' };

function render() {
  const r = result;
  if (!r) return;
  const names = files.map((f) => f.name);
  $('file-line').textContent = names.length < 2 ? names.join()
    : `파일 ${num(names.length)}개: ${names.slice(0, 4).join(', ')}${names.length > 4 ? ` 외 ${num(names.length - 4)}개` : ''}`;
  // records per list, over all files
  const per = new Map();
  for (const f of r.files) for (const c of f.candidates) per.set(c.path, (per.get(c.path) || 0) + c.length);
  for (const [p, n] of per) candidates.set(p, n);
  if (arraysMode() === 'index' && r.columns.some((c) => /\[\d+\]/.test(c.name))) hasArrays = true;
  renderDiagnosis(r);
  renderPages(r);
  renderPath(r);
  $('arrays-step').hidden = !hasArrays && arraysMode() === 'index';
  renderColumns(r);
  renderResult(r);
  let k = 0;
  for (const n of document.querySelectorAll('#out .step:not([hidden]) > h3 > .n')) n.textContent = String(++k);
}

function renderDiagnosis(r) {
  const bad = r.files.filter((f) => !f.ok);
  let h;
  if (!r.columns.length) {
    h = r.files.some((f) => f.api_error) ? 'API 오류 응답이라 표로 만들 내용이 없어요' : r.files.length ? '표로 만들 내용을 찾지 못했어요' : '읽은 파일이 없어요';
    if (r.dropped.length && !bad.length) h = '모든 열을 뺐어요';
  } else {
    h = `${num(r.records)}건을 찾았어요`;
    if (r.rows !== r.records) h += ` (${num(r.rows)}줄로 펼침)`;
    if (r.files.length > 1) h = `파일 ${num(r.files.length)}개에서 ` + h;
    if (bad.length) h += ` · 읽지 못한 파일 ${num(bad.length)}개`;
  }
  $('headline').textContent = h;
  const items = r.findings.map((f) => {
    const where = f.file != null && r.files.length > 1 && r.files[f.file] ? `<span class="ex">${esc(r.files[f.file].name)}</span>` : '';
    return `<li class="${SEV[f.severity] || ''}"><span>${esc(f.message)}</span>${where}</li>`;
  });
  if (unread.length) items.unshift(`<li class="bad"><span>읽지 못해 뺐어요: ${esc(unread.join(', '))}. 폴더라면 안에 든 파일을 골라 놓아 주세요</span></li>`);
  // a browser shows an answer rearranged, and a copy of that is no JSON or XML any more
  if (r.findings.some((f) => f.rule === 'apidata/not-json-xml' && files[f.file]?.pasted)) {
    items.push('<li><span>브라우저에 뜬 화면을 바로 복사했다면, 보기 좋게 꾸민 모양이라 읽지 못해요. 그 화면에서 Ctrl+U(소스 보기)를 눌러 나온 내용을 복사하거나, Ctrl+S로 저장한 파일을 넣어 주세요</span></li>');
  }
  if (!items.length) items.push('<li class="ok"><span>문제 없이 읽었어요</span></li>');
  $('facts').innerHTML = items.join('');
}

function renderPages(r) {
  const rows = r.files.map((p, i) => {
    const fmt = p.format ? (p.format === 'json' ? 'JSON' : 'XML') + (ENC[p.encoding] ? ` · ${ENC[p.encoding]}` : '') : '읽지 못함';
    const h = p.header;
    // an error's long message is in the state cell and the list above; the code is enough here
    const code = h.resultCode ? `${h.resultCode}${h.resultMsg && !p.api_error ? ' ' + h.resultMsg : ''}` : '';
    const page = [h.totalCount && `전체 ${num(h.totalCount)}건`, h.pageNo && `${h.pageNo}쪽`, h.numOfRows && `쪽당 ${num(h.numOfRows)}건`].filter(Boolean).join(' · ');
    const mine = r.findings.filter((f) => f.file === i);
    const high = mine.find((f) => f.severity === 'high'), mid = mine.find((f) => f.severity === 'medium');
    let state = '읽음', cls = '';
    if (p.api_error) { state = `API 오류 ${p.api_error.code}: ${p.api_error.explain}`; cls = 'bad'; }
    else if (high || !p.ok) { state = high ? high.message : '읽지 못했어요'; cls = 'bad'; }
    else if (mid) { state = `주의: ${mid.message}`; cls = 'warn'; }
    return `<tr><td class="name" data-l="파일">${esc(p.name)}</td><td data-l="형식">${esc(fmt)}</td><td data-l="결과 코드">${esc(code)}</td>`
      + `<td class="num" data-l="건수">${p.record_path ? num(p.records) + '건' : ''}</td><td data-l="전체·쪽">${esc(page)}</td><td class="${cls}" data-l="상태">${esc(state)}</td></tr>`;
  });
  $('pages').tBodies[0].innerHTML = rows.join('');
}

function renderPath(r) {
  const found = r.files.map((f) => f.record_path).find(Boolean);
  const sel = $('path');
  const outside = r.findings.some((f) => f.rule === 'apidata/outside-list');
  $('path-step').hidden = !(candidates.size > 1 || path || outside);
  const opt = (v, t) => `<option value="${esc(v)}"${v === path ? ' selected' : ''}>${esc(t)}</option>`;
  sel.innerHTML = opt('', path ? '자동으로 찾기' : `자동: ${found || '찾지 못함'}`)
    + [...candidates].map(([p, n]) => opt(p, `${p} (${num(n)}건)`)).join('')
    + (candidates.has('$') ? '' : opt('$', '문서 전체 (파일마다 한 줄)'));
}

function renderColumns(r) {
  $('cols-step').hidden = !r.columns.length && !drops.size;
  $('cols').innerHTML = r.columns.map((c) => {
    const kind = c.kind === 'number' ? '<span class="kind k-num">숫자</span>' : '<span class="kind k-txt">글자</span>';
    const about = c.about ? esc(c.about) + ' · ' : '';
    const textBtn = c.kind === 'number' || c.forced
      ? `<button type="button" class="mini" data-act="text" data-name="${esc(c.name)}" aria-pressed="${c.forced}">글자로 두기</button>` : '';
    return `<li class="col"><span class="cname">${esc(c.name)}</span><span class="meta">${kind}${about}값 ${num(c.filled)}칸</span>`
      + `<span class="row"><button type="button" class="mini" data-act="drop" data-name="${esc(c.name)}">빼기</button>${textBtn}</span></li>`;
  }).join('');
  $('dropped').innerHTML = drops.size
    ? '뺀 열 (누르면 되살려요): ' + [...drops].map((n) => `<button type="button" class="mini" data-act="undrop" data-name="${esc(n)}" aria-label="${esc(n)} 되살리기">${esc(n)}</button>`).join('')
    : '';
}

function renderResult(r) {
  const has = r.columns.length > 0;
  $('get').disabled = !has;
  $('get-name').textContent = has ? r.filename : '';
  $('result-line').textContent = has ? `엑셀로 바꾸면 ${num(r.rows)}줄 × ${num(fileColumns(r))}열이에요` : '';
  const anyText = r.columns.some((c) => c.kind === 'text');
  $('legend').textContent = has && anyText ? '‘글자’ 표시가 붙은 열은 엑셀에서 글자로 지켜요(앞의 0, 긴 번호가 그대로).' : '';
  if (!has) { $('sheet').innerHTML = ''; $('more').textContent = ''; return; }
  const isText = r.columns.map((c) => c.kind === 'text');
  const head = `<thead><tr><th class="rn">1</th>${r.columns.map((c, i) => `<th class="${isText[i] ? 'txt' : ''}" scope="col">${esc(c.name)}</th>`).join('')}</tr></thead>`;
  const body = r.preview.map((row, k) => `<tr><th class="rn">${k + 2}</th>${row.map((v, i) => `<td${isText[i] ? '' : ' class="n"'}>${esc(v)}</td>`).join('')}</tr>`).join('');
  $('sheet').innerHTML = head + `<tbody>${body}</tbody>`;
  $('more').textContent = r.rows > r.preview.length ? `처음 ${num(r.preview.length)}줄만 보여요. 받는 파일에는 ${num(r.rows)}줄이 모두 들어가요.` : '';
}

// ---- events
const drop = $('drop');
drop.addEventListener('dragover', (e) => { e.preventDefault(); drop.classList.add('over'); });
drop.addEventListener('dragleave', () => drop.classList.remove('over'));
drop.addEventListener('drop', (e) => { e.preventDefault(); drop.classList.remove('over'); take([...e.dataTransfer.files]); });
$('in').addEventListener('change', (e) => { take([...e.target.files]); e.target.value = ''; });
$('paste-open').addEventListener('click', () => {
  const box = $('paste-box');
  box.hidden = !box.hidden;
  $('paste-open').setAttribute('aria-expanded', String(!box.hidden));
  if (!box.hidden) $('paste').focus();
});
$('paste-go').addEventListener('click', () => {
  const t = $('paste').value;
  if (!t.trim()) { $('paste').focus(); return; }
  pasted += 1;
  const ext = t.trimStart().startsWith('<') ? 'xml' : 'json';
  $('paste').value = '';
  $('paste-box').hidden = true;
  $('paste-open').setAttribute('aria-expanded', 'false');
  take([{ name: `붙여넣기 ${pasted}.${ext}`, data: new TextEncoder().encode(t) }]);
});
$('clear').addEventListener('click', () => {
  files.length = 0; unread.length = 0; result = null; loadedOn = null; path = ''; hasArrays = false; prune = false;
  drops.clear(); asText.clear(); candidates.clear();
  document.querySelector('input[name=arrays][value=index]').checked = true;
  document.querySelector('input[name=target][value=xlsx]').checked = true;
  $('join-sep').value = ', ';
  status('');
  $('out').hidden = true;
  $('drop').classList.remove('compact');
});
for (const el of document.querySelectorAll('input[name=arrays]')) el.addEventListener('change', () => { prune = true; schedulePreview(); });
$('join-sep').addEventListener('input', () => { if (arraysMode() === 'join') schedulePreview(); });
$('join-sep').addEventListener('focus', () => { document.querySelector('input[name=arrays][value=join]').checked = true; prune = true; schedulePreview(); });
$('path').addEventListener('change', (e) => { path = e.target.value; prune = true; schedulePreview(); });
for (const el of document.querySelectorAll('input[name=target]')) el.addEventListener('change', schedulePreview);
document.addEventListener('click', (e) => {
  const b = e.target.closest && e.target.closest('button[data-act]');
  if (!b) return;
  const name = b.dataset.name;
  if (b.dataset.act === 'drop') { drops.add(name); asText.delete(name); }
  else if (b.dataset.act === 'undrop') drops.delete(name);
  else if (b.dataset.act === 'text') { if (asText.has(name)) asText.delete(name); else asText.add(name); }
  preview();
});
$('get').addEventListener('click', getOutput);
document.addEventListener('dragover', (e) => e.preventDefault());
document.addEventListener('drop', (e) => e.preventDefault());
}
