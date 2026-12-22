{
// The WASM engine (base64, filled in by build.py) runs in a Web Worker so a list of thousands
// does not freeze the page while typing; where a worker cannot start, it runs here. The list
// is sent once (op_load) and kept inside the engine; every keystroke sends only options
// (op_merge), and the newest answer wins.
const WASM_B64 = '__WASM_B64__';
const $ = (id) => document.getElementById(id);
const esc = (s) => String(s).replace(/[&<>"']/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' })[c]);
const GLUE = mmCall.toString();
const EMPTY = new Uint8Array(0);

let engine = null;
async function getEngine() {
  if (engine) return engine;
  const bin = Uint8Array.from(atob(WASM_B64), (c) => c.charCodeAt(0));
  const mod = await WebAssembly.compile(bin);
  engine = await startWorker(mod).catch(() => null);
  if (!engine) {
    const inst = await WebAssembly.instantiate(mod, {});
    engine = { call: async (op, bytes, opts) => mmCall(inst.exports, op, bytes, opts) };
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
  try { const r = mmCall(ex, m.op, m.bytes, m.opts); postMessage({ id: m.id, meta: r.meta, data: r.data }, [r.data.buffer]); }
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
let source = null;     // { name, data, pasted } as last read
let loadedOn = null;   // the engine instance holding the list
let loaded = null;     // op_load answer: { list, preview, phone_column, email_column }
let sheet = null, headerRow = null;
let channel = 'sms';
let report = null;
let seq = 0;
let timer = null;

const SEV = { high: '꼭 고칠 점', medium: '확인할 점', low: '알아 둘 점' };
const KIND = { sms: '단문(SMS)', lms: '장문(LMS)', 'too-long': '너무 긺' };
const JOSA = ['이/가', '을/를', '은/는', '과/와', '(으)로', '(이)나'];

function status(id, text, err) {
  const el = $(id);
  el.textContent = text;
  el.classList.toggle('err', !!err);
}

async function call(op, bytes, opts) {
  const eng = await getEngine();
  return eng.call(op, bytes, opts);
}
// the list lives in one engine instance; after a restart send it again
async function ensureLoaded() {
  const eng = await getEngine();
  if (eng !== loadedOn && source) {
    const r = await eng.call('load', source.data.slice(), { name: source.name, pasted: source.pasted });
    if (r.meta.error) throw new Error(r.meta.error);
    loadedOn = eng;
  }
  return eng;
}

// no result file is made while a list is being read (the sheet chosen for the old list would
// be applied to the new one) or while another file is being made
let busy = 0;
function hold(by) {
  busy += by;
  for (const b of [$('get-xlsx'), $('get-csv')]) b.disabled = busy > 0;
}

async function readList(name, data, pasted) {
  // without bytes the engine would describe the list it has
  if (!data.length) { status('load-status', '빈 파일이에요.', true); return; }
  status('load-status', '명단을 읽는 중…');
  hold(1);
  try {
    const eng = await getEngine();
    const r = await eng.call('load', data.slice(), { name, pasted });
    // the engine keeps the list it had, so its sheet and header row stay chosen too
    if (r.meta.error) { status('load-status', r.meta.error, true); return; }
    source = { name, data, pasted };
    sheet = null; headerRow = null;
    loadedOn = eng;
    showList(r.meta);
    status('load-status', '');
    $('step-write').hidden = false;
    $('step-check').hidden = false;
    if (!$('tpl').value) $('tpl').focus();
    scheduleMerge(0);
  } catch (e) {
    status('load-status', '명단을 읽지 못했어요: ' + e.message, true);
  } finally {
    hold(-1);
  }
}

async function relist() {
  const opts = {}, of = source;
  if (sheet !== null) opts.sheet = sheet;
  if (headerRow !== null) opts.header_row = headerRow;
  try {
    const eng = await ensureLoaded();
    const r = await eng.call('load', EMPTY.slice(), opts);
    if (of !== source) return; // another list was read meanwhile
    if (r.meta.error) { status('load-status', r.meta.error, true); return; }
    showList(r.meta);
    scheduleMerge(0);
  } catch (e) { status('load-status', e.message, true); }
}

function showList(meta) {
  loaded = meta;
  const l = meta.list;
  document.body.classList.add('loaded');
  $('listbar').hidden = false;
  const sh = l.sheets[l.sheet];
  const where = l.kind === 'text' ? (l.encoding ? ` · ${l.encoding.toUpperCase()}` : '') : ` · 시트 ‘${esc(sh ? sh.name : '')}’`;
  const unsure = l.header_sure ? '' : ' · <span class="hint">열 이름 줄을 확실히 찾지 못했어요. 아래 표를 보고 맞는 줄 번호를 골라 주세요</span>';
  $('file-line').innerHTML = `<b>${esc(source ? source.name : l.name)}</b>${where} · 열 이름 ${l.header_row}행 · <b>${l.rows}명</b>${unsure}`;
  $('sheet-wrap').hidden = l.sheets.length < 2;
  $('sheet').innerHTML = l.sheets.map((s, i) => `<option value="${i}"${i === l.sheet ? ' selected' : ''}>${esc(s.name)}${s.hidden ? ' (숨긴 시트)' : ''} · ${s.rows}줄</option>`).join('');
  $('header-row').value = l.header_row;
  const rows = meta.preview.slice(0, 5);
  $('peek').innerHTML = `<thead><tr><th>${l.header_row}행</th>${l.columns.map((c) => `<th>${esc(c)}</th>`).join('')}</tr></thead><tbody>`
    + rows.map((r) => `<tr><td class="line">${r.line}</td>${r.cells.map((c) => `<td>${esc(c)}</td>`).join('')}</tr>`).join('') + '</tbody>';
  $('chips').innerHTML = l.columns.map((c) => `<button type="button" class="chip" data-insert="${esc('{' + c + '}')}">{${esc(c)}}</button>`).join('')
    + JOSA.map((j) => `<button type="button" class="chip josa" data-insert="${esc(j)}" title="열 이름 바로 뒤에 넣으면 받침에 맞춰 골라요">${esc(j)}</button>`).join('');
  const keep = $('to').value;
  $('to').innerHTML = '<option value="">찾아서 고르기</option>' + l.columns.map((c) => `<option value="${esc(c)}">${esc(c)}</option>`).join('');
  if (l.columns.includes(keep)) $('to').value = keep;
}

function opts() {
  const o = { template: $('tpl').value, subject: $('subject').value, channel, to: $('to').value, fix_josa: $('fix-josa').checked };
  if (sheet !== null) o.sheet = sheet;
  if (headerRow !== null) o.header_row = headerRow;
  return o;
}

function scheduleMerge(ms) {
  clearTimeout(timer);
  timer = setTimeout(runMerge, ms ?? 200);
}
async function runMerge() {
  if (!loaded) return;
  const my = ++seq;
  try {
    const eng = await ensureLoaded();
    const r = await eng.call('merge', EMPTY.slice(), { ...opts(), preview: 60 });
    if (my !== seq) return;
    if (r.meta.error) { status('status', r.meta.error, true); return; }
    report = r.meta;
    render();
  } catch (e) {
    if (my === seq) status('status', '문구를 만들지 못했어요: ' + e.message, true);
  }
}

function linesText(lines, count) {
  if (!lines || !lines.length) return '';
  const more = count > lines.length ? ` 외 ${count - lines.length}명` : '';
  return lines.join(', ') + '행' + more;
}

function render() {
  const r = report, c = r.counts, sms = r.channel === 'sms';
  const high = r.findings.filter((f) => f.severity === 'high');
  let head;
  if (!r.template.fields.length && !$('tpl').value.trim()) head = '문구를 쓰면 사람마다 만들어 보여 드려요';
  else if (high.some((f) => !f.count)) head = '보내기 전에 고칠 점이 있어요'; // for everyone, not some rows
  else if (high.length) head = `${c.messages}명 중 ${c.high}명은 보내기 전에 고쳐야 해요`;
  else if (r.findings.length) head = `${c.messages}명에게 보낼 문구예요 · 확인할 점이 있어요`;
  else head = `${c.messages}명에게 보낼 문구를 다 만들었어요`;
  $('headline-text').textContent = head;
  const facts = sms
    ? [['단문', c.sms], ['장문', c.lms], ['너무 긺', c.too_long]].filter(([, n], i) => n || i === 0).map(([k, n]) => `<li>${k} <b>${n}</b>명</li>`).join('')
      + `<li>가장 긴 문구 <b>${c.max_bytes.toLocaleString('ko-KR')}</b>바이트</li>`
    : `<li>메일 <b>${c.messages}</b>명</li>`;
  $('facts').innerHTML = facts + (r.to.column ? `<li>받는 사람: ${esc(r.to.column)} 열${r.to.guessed ? ' (찾아서 고름)' : ''}</li>` : '');
  $('meter').innerHTML = sms && c.messages
    ? `가장 긴 문구 <b>${c.max_bytes.toLocaleString('ko-KR')}바이트</b> · 90바이트까지 단문, 2,000바이트까지 장문`
    : '';
  // the offered fix
  const fixed = r.template.fixed;
  $('fix').hidden = !fixed;
  if (fixed) {
    const parts = r.template.replaced.map((x) => x.to ? `${x.from} → ${x.to}` : `${x.from} 지움`);
    if (r.template.bare.length && !$('fix-josa').checked) parts.push(...r.template.bare.map((b) => `${b.written} → ${b.both}`));
    $('fix-text').textContent = '문구 고치기: ' + parts.join(', ');
  }
  $('findings').innerHTML = r.findings.map((f) => `<li class="${f.severity}"><span class="sev">${SEV[f.severity]}</span>${esc(f.message)}</li>`).join('');
  const msgs = r.messages || [];
  $('preview-note').textContent = c.messages > msgs.length ? `(처음 ${msgs.length}명, 모두는 받은 파일에)` : '';
  $('msgs').innerHTML = msgs.map((m, i) => {
    const worst = m.notes.some((n) => n.severity === 'high') ? ' high' : '';
    const to = m.to ? esc(m.to) : '받는 사람 없음';
    const size = sms ? `<span class="size"><b>${m.bytes.toLocaleString('ko-KR')}바이트</b> · ${KIND[m.kind]}${m.subject ? ` · 제목 ${m.subject_bytes}바이트` : ''}</span>` : '';
    const subj = m.subject && (!sms || m.kind !== 'sms') ? `<span class="subj">${esc(m.subject)}</span>` : '';
    const notes = m.notes.length ? `<ul class="notes">${m.notes.map((n) => `<li class="${n.severity}">${esc(n.message)}</li>`).join('')}</ul>` : '';
    return `<li class="msg${worst}"><span class="who"><span>${m.line}행</span><span class="${m.to_ok ? '' : 'to-bad'}">${to}</span></span>${subj}<span class="text">${esc(m.text)}</span>${size}${notes}<button type="button" class="copy" data-i="${i}">복사</button></li>`;
  }).join('');
  status('status', '');
}

async function download(target) {
  const o = { ...opts(), target, preview: 0 };
  $('status').dataset.opts = JSON.stringify(o);
  hold(1);
  status('status', '파일을 만드는 중…');
  try {
    const eng = await ensureLoaded();
    const r = await eng.call('merge', EMPTY.slice(), o);
    if (r.meta.error) { status('status', r.meta.error, true); return; }
    await save(r.meta.output.filename, r.data, r.meta.output.mime);
    const high = r.meta.counts.high ? ` · 고칠 점이 있는 ${r.meta.counts.high}명도 들어 있어요(‘확인할 점’ 열)` : '';
    const n = r.meta.output.guarded;
    const marks = n ? ` · 엑셀에서 수식으로 읽힐 ${n}칸은 앞에 작은따옴표(')를 붙였어요. ‘엑셀로 받기’는 붙이지 않아요` : '';
    status('status', `받았어요: ${r.meta.output.filename} (${r.meta.counts.messages}명)${high}${marks}`);
  } catch (e) {
    status('status', '파일을 만들지 못했어요: ' + e.message, true);
  } finally {
    hold(-1);
  }
}

function insertAtCursor(el, text) {
  const s = el.selectionStart ?? el.value.length, e = el.selectionEnd ?? el.value.length;
  el.value = el.value.slice(0, s) + text + el.value.slice(e);
  el.focus();
  el.selectionStart = el.selectionEnd = s + text.length;
}

async function copyText(text) {
  try { await navigator.clipboard.writeText(text); return true; } catch { /* fall back below */ }
  const t = document.createElement('textarea');
  t.value = text;
  document.body.append(t);
  t.select();
  let ok = false;
  try { ok = document.execCommand('copy'); } catch { ok = false; }
  t.remove();
  return ok;
}

// ---- wiring
const input = $('in'), drop = $('drop');
async function takeFile(f) {
  if (!f) return;
  const data = new Uint8Array(await f.arrayBuffer());
  await readList(f.name, data, false);
}
input.addEventListener('change', () => { takeFile(input.files[0]); input.value = ''; });
drop.addEventListener('dragover', (e) => { e.preventDefault(); drop.classList.add('over'); });
drop.addEventListener('dragleave', () => drop.classList.remove('over'));
drop.addEventListener('drop', (e) => { e.preventDefault(); drop.classList.remove('over'); takeFile(e.dataTransfer.files[0]); });
$('paste-go').addEventListener('click', () => {
  const text = $('paste').value;
  if (!text.trim()) { status('load-status', '붙여 넣은 표가 비어 있어요.', true); return; }
  readList('붙여 넣은 표', new TextEncoder().encode(text), true);
});
$('clear').addEventListener('click', () => {
  source = null; loaded = null; loadedOn = null; report = null;
  document.body.classList.remove('loaded');
  $('listbar').hidden = true;
  $('step-write').hidden = true;
  $('step-check').hidden = true;
  input.click();
});
$('sheet').addEventListener('change', () => { sheet = Number($('sheet').value); headerRow = null; relist(); });
$('header-row').addEventListener('change', () => {
  const v = Number($('header-row').value);
  if (Number.isInteger(v) && v >= 1) { headerRow = v; relist(); }
});
document.querySelectorAll('.seg button').forEach((b) => b.addEventListener('click', () => {
  channel = b.dataset.channel;
  document.querySelectorAll('.seg button').forEach((x) => x.setAttribute('aria-checked', String(x === b)));
  $('subject-hint').textContent = channel === 'sms' ? '장문(LMS)일 때만 보여요 · 40바이트까지' : '메일 제목';
  scheduleMerge(0);
}));
$('chips').addEventListener('click', (e) => {
  const b = e.target.closest('[data-insert]');
  if (!b) return;
  insertAtCursor($('tpl'), b.dataset.insert);
  scheduleMerge();
});
for (const id of ['tpl', 'subject']) $(id).addEventListener('input', () => scheduleMerge());
for (const id of ['to', 'fix-josa']) $(id).addEventListener('change', () => scheduleMerge(0));
$('fix-go').addEventListener('click', () => {
  if (!report || !report.template.fixed) return;
  $('tpl').value = report.template.fixed;
  scheduleMerge(0);
});
$('get-xlsx').addEventListener('click', () => download('xlsx'));
$('get-csv').addEventListener('click', () => download('csv'));
$('msgs').addEventListener('click', async (e) => {
  const b = e.target.closest('.copy');
  if (!b || !report) return;
  const m = report.messages[Number(b.dataset.i)];
  b.textContent = (await copyText(m.text)) ? '복사했어요' : '복사하지 못했어요';
  setTimeout(() => { b.textContent = '복사'; }, 1500);
});
getEngine().catch(() => {});
}
