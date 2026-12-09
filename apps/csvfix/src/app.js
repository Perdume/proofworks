{
// The WASM engine (base64, filled in by build.py) runs in a Web Worker so a big file does
// not freeze the page; where a worker cannot start, it runs here.
const WASM_B64 = '__WASM_B64__';
const $ = (id) => document.getElementById(id);
const esc = (s) => String(s).replace(/[&<>"']/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' })[c]);
const GLUE = csvfixCall.toString() + '\n' + csvfixPack.toString();

let engine = null;
async function getEngine() {
  if (engine) return engine;
  const bin = Uint8Array.from(atob(WASM_B64), (c) => c.charCodeAt(0));
  const mod = await WebAssembly.compile(bin);
  engine = await startWorker(mod).catch(() => null);
  if (!engine) {
    const inst = await WebAssembly.instantiate(mod, {});
    engine = { call: async (op, bytes, opts) => csvfixCall(inst.exports, op, bytes, opts) };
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
  try { const r = csvfixCall(ex, m.op, m.bytes, m.opts); postMessage({ id: m.id, meta: r.meta, data: r.data }, [r.data.buffer]); }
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

// ---- state: the dropped files (each with its own reading options and report) and the output settings
const files = []; // { name, data, opts: {encoding, delimiter, header, text_columns}, meta }
let current = 0;
let view = 'before';
const settings = () => ({
  target: document.querySelector('input[name=target]:checked').value,
  nfc: $('opt-nfc').checked,
  trim: $('opt-trim').checked,
  formula_guard: $('opt-guard').checked,
  fallback: $('opt-fallback').value,
});
const bytesStr = (n) => n < 1024 ? `${n} B` : n < 1048576 ? `${(n / 1024).toFixed(1)} KB` : `${(n / 1048576).toFixed(1)} MB`;
const num = (n) => n.toLocaleString('ko-KR');
const stem = (n) => { const b = n.split(/[\\/]/).pop(); const m = b.match(/^(.+)\.(csv|tsv|txt|tab)$/i); return m ? m[1] : (b || '표'); };
const SUFFIX = { xlsx: '.xlsx', 'excel-csv': ' (엑셀용).csv', 'legacy-csv': ' (옛 프로그램용).csv', 'web-csv': ' (UTF-8).csv' };
function outName() {
  const t = settings().target, first = stem(files[0].name);
  if (files.length === 1) return first + SUFFIX[t];
  const base = `${first} 외 ${files.length - 1}개`;
  return t === 'xlsx' ? base + '.xlsx' : base + SUFFIX[t].replace('.csv', '.zip');
}

async function analyze(i) {
  const f = files[i];
  const eng = await getEngine();
  const { meta } = await eng.call('analyze', f.data.slice(), { ...f.opts, ...settings(), name: f.name, preview_rows: 50 });
  if (meta.error) throw new Error(meta.error);
  f.meta = meta;
}
async function refresh(all) {
  const st = $('status');
  st.className = 'status';
  st.textContent = '살펴보는 중…';
  try {
    if (all) { for (let i = 0; i < files.length; i++) await analyze(i); } else await analyze(current);
    render();
    st.textContent = '';
  } catch (e) {
    st.className = 'status err';
    st.textContent = `읽지 못했어요: ${e.message || e}`;
  }
}

const CODE_WORD = {
  garbled: '한글 깨짐', 'leading-zero': '0 사라짐', 'digits-lost': '15자리 넘어 0으로', exponent: '지수로 보임', rounded: '반올림',
  date: '날짜로', time: '시각으로', number: '숫자 모양 바뀜', formula: '수식 실행', bool: 'TRUE/FALSE', 'too-long': '잘림',
};
const ENC_WORD = { ascii: '영문만(ASCII)', 'utf-8': 'UTF-8', cp949: 'CP949(옛 윈도우)', 'utf-16le': 'UTF-16LE', 'utf-16be': 'UTF-16BE', mixed: 'UTF-8과 CP949 섞임' };

function render() {
  $('out').hidden = false;
  const t = settings().target;
  for (const el of document.querySelectorAll('.csv-only')) el.classList.toggle('off', t === 'xlsx');
  for (const el of document.querySelectorAll('.legacy-only')) el.hidden = t !== 'legacy-csv';
  $('opt-guard').disabled = t === 'xlsx';
  $('files').innerHTML = files.length < 2 ? '' : files.map((f, i) =>
    `<button type="button" data-i="${i}" aria-current="${i === current}"><span class="dot${f.meta && (f.meta.harmful || f.meta.excel_open !== 'fine') ? ' bad' : ''}" aria-hidden="true"></span>${esc(f.name)}</button>`).join('');
  const f = files[current], m = f.meta;
  if (!m) return;
  const fi = m.file;
  $('file-line').textContent = `${f.name} · ${bytesStr(fi.size)} · ${num(m.rows)}행 × ${num(m.max_width)}열` + (m.header_rows ? ' · 첫 줄은 열 이름' : '');
  $('headline').textContent = m.headline;
  const facts = m.facts.map((x) => `<li class="${x.level}"><span>${esc(x.text)}</span>${x.example ? `<span class="ex">예: <code>${esc(x.example)}</code></span>` : ''}</li>`);
  if (t === 'xlsx' && (m.harmful || m.excel_open !== 'fine')) {
    const kept = m.columns.filter((c) => c.text).map((c) => c.label);
    facts.push(`<li class="info"><span>엑셀 파일로 받으면 모든 값이 적힌 그대로 남아요${kept.length ? `. 글자로 지키는 열: ${esc(kept.join(', '))}` : ''}</span></li>`);
  }
  if (files.length > 1) facts.push(`<li class="info"><span>놓은 ${files.length}개 파일을 ${t === 'xlsx' ? '한 엑셀 파일의 시트로' : '한 압축파일로'} 모아 받아요</span></li>`);
  $('facts').innerHTML = facts.join('');
  $('get-name').textContent = `저장될 이름: ${outName()}`;
  renderSheet(m, t);
  $('tech-summary').textContent =
    `글자 저장 방식 ${ENC_WORD[fi.encoding] || fi.encoding}${fi.encoding_forced ? ' (직접 고름)' : ` (자동 판단: ${fi.confidence}, ${fi.reason})`}` +
    `${fi.bom ? ', BOM 있음' : ''}${fi.alternative ? `, 다른 후보 ${fi.alternative}` : ''}` +
    `${fi.errors ? `, 읽을 수 없는 바이트 ${num(fi.errors)}곳(첫 줄 ${fi.first_error_line})` : ''}. ` +
    `칸 나눔 ${fi.delimiter_name}${fi.delimiter_forced ? ' (직접 고름)' : ''}, 줄바꿈 CRLF ${num(fi.line_ends.crlf)} · LF ${num(fi.line_ends.lf)} · CR ${num(fi.line_ends.cr)}. ` +
    `RFC 4180 어긋남: 따옴표 안 아닌 곳의 " ${fi.irregular.quote_in_unquoted}, 닫는 따옴표 뒤 글자 ${fi.irregular.text_after_quote}, 안 닫힌 따옴표 ${fi.irregular.unterminated_quote}. ` +
    `칸 수 ${m.width}(가장 흔함), 최대 ${m.max_width}, 빈 줄 ${m.blank_rows}, 여러 줄 칸 ${m.multiline}.`;
  $('f-encoding').value = f.opts.encoding || '';
  $('f-delimiter').value = f.opts.delimiter || '';
  $('f-header').value = f.opts.header === true ? 'yes' : f.opts.header === false ? 'no' : '';
}

function renderSheet(m, t) {
  const before = view === 'before';
  $('view-before').setAttribute('aria-checked', String(before));
  $('view-after').setAttribute('aria-checked', String(!before));
  $('legend').innerHTML = before
    ? '<i class="lb">빨간 칸</i>은 엑셀이 바꿔서 보여 주는 값이에요. 원래 값은 작은 글씨로 함께 보여요.'
    : '<i class="la">초록 칸 ✓</i>은 받을 파일에서 원래 값이 그대로 지켜지거나 고쳐 적히는 칸이에요.' +
      (t === 'xlsx' ? '' : ' <i class="lm">노란 칸</i>은 CSV라서 엑셀로 열면 여전히 바뀌는 칸이에요 (지키려면 엑셀 파일로 받으세요).');
  const cols = m.max_width;
  let head = '<thead><tr><th class="rn"></th>';
  for (let c = 0; c < cols; c++) {
    const col = m.columns[c];
    const btn = t === 'xlsx' && col && col.filled
      ? `<button type="button" class="colbtn" data-c="${c}" aria-pressed="${col.text}" title="엑셀 파일에서 이 열을 ${col.text ? '숫자로 둘' : '글자로 지킬'}지 바꾸기">${col.text ? '글자로 지킴' : '숫자 허용'}</button>` : '';
    head += `<th>${esc(col ? col.letter : '')}${col && col.name ? `<span class="colname">${esc(col.name)}</span>` : ''}${btn}</th>`;
  }
  head += '</tr></thead>';
  const rows = m.preview.map((p) => {
    let tr = `<tr><th class="rn">${p.row}</th>`;
    for (let c = 0; c < cols; c++) {
      const v = p.cells[c];
      if (v === undefined) { tr += '<td></td>'; continue; }
      const hd = p.row <= m.header_rows ? ' hd' : '';
      if (before && p.codes[c]) {
        const shown = p.before[c];
        tr += `<td class="chg-b${hd}" title="${esc(CODE_WORD[p.codes[c]] || p.codes[c])}">${esc(shown ?? v)}${shown != null ? `<span class="was">${esc(v)}</span>` : ''}</td>`;
      } else if (!before && t !== 'xlsx' && p.codes[c] && p.codes[c] !== 'garbled' && p.after[c] == null) {
        // a CSV still goes through Excel's guessing when opened there
        tr += `<td class="mark-b${hd}" title="CSV라서 엑셀로 열면 여전히 ${esc(CODE_WORD[p.codes[c]] || '')}">${esc(v)}</td>`;
      } else if (!before && (p.codes[c] || p.after[c] != null)) {
        tr += `<td class="chg-a${hd}">${esc(p.after[c] ?? v)}</td>`;
      } else tr += `<td class="${hd.trim()}">${esc(v)}</td>`;
    }
    return tr + '</tr>';
  });
  $('sheet').innerHTML = head + '<tbody>' + rows.join('') + '</tbody>';
  $('more').textContent = m.rows > m.preview.length ? `처음 ${m.preview.length}행만 보여요 (전체 ${num(m.rows)}행 모두 같은 규칙으로 바꿔요)` : '';
}

async function take(list) {
  const st = $('status');
  st.className = 'status';
  st.textContent = '파일 읽는 중…';
  files.length = 0;
  for (const x of list) files.push({ name: x.name, data: x.data || new Uint8Array(await x.arrayBuffer()), opts: {}, meta: null });
  current = 0;
  if (!files.length) return;
  await refresh(true);
}

async function getOutput() {
  const st = $('status'), btn = $('get');
  btn.disabled = true;
  st.className = 'status';
  st.textContent = '바꾸는 중…';
  try {
    const eng = await getEngine();
    const { meta, data } = await eng.call('convert', csvfixPack(files), { ...settings(), files: files.map((f) => f.opts) });
    if (meta.error) throw new Error(meta.error);
    await save(meta.filename, data, meta.mime);
    const notes = [];
    if (meta.guarded) notes.push(`수식 막음 ${num(meta.guarded)}칸`);
    if (meta.composed) notes.push(`한글 합침 ${num(meta.composed)}칸`);
    if (meta.trimmed) notes.push(`빈칸 지움 ${num(meta.trimmed)}칸`);
    if (meta.replaced_count) notes.push(`옛 방식에 없는 글자 ${num(meta.replaced_count)}개 바꿈`);
    if (meta.xlsx && meta.xlsx.split_sheets.length) notes.push('행이 많아 시트를 나눔');
    if (meta.xlsx && meta.xlsx.truncated_cells) notes.push(`32,767자 넘는 칸 ${num(meta.xlsx.truncated_cells)}개 자름`);
    st.textContent = `저장했어요: ${meta.filename} (${bytesStr(data.length)})${notes.length ? ' · ' + notes.join(', ') : ''}`;
  } catch (e) {
    st.className = 'status err';
    st.textContent = e && e.code === 'declined' ? '저장을 취소했어요' : `만들지 못했어요: ${e.message || e.code || e}`;
  } finally { btn.disabled = false; }
}

// ---- events
const drop = $('drop');
drop.addEventListener('dragover', (e) => { e.preventDefault(); drop.classList.add('over'); });
drop.addEventListener('dragleave', () => drop.classList.remove('over'));
drop.addEventListener('drop', (e) => { e.preventDefault(); drop.classList.remove('over'); take([...e.dataTransfer.files]); });
$('in').addEventListener('change', (e) => { take([...e.target.files]); e.target.value = ''; });
$('paste-open').addEventListener('click', () => { $('paste-box').hidden = !$('paste-box').hidden; if (!$('paste-box').hidden) $('paste').focus(); });
$('paste-go').addEventListener('click', () => {
  const text = $('paste').value;
  if (!text.trim()) return;
  // copied from Excel or a web table: tab-separated text
  take([{ name: '붙여넣은 표.csv', data: new TextEncoder().encode(text) }]);
});
for (const el of document.querySelectorAll('input[name=target], #opt-nfc, #opt-trim, #opt-guard, #opt-fallback')) el.addEventListener('change', () => files.length && refresh(true));
$('get').addEventListener('click', getOutput);
$('view-before').addEventListener('click', () => { view = 'before'; render(); });
$('view-after').addEventListener('click', () => { view = 'after'; render(); });
$('files').addEventListener('click', (e) => {
  const b = e.target.closest('button[data-i]');
  if (!b) return;
  current = Number(b.dataset.i);
  render();
});
$('sheet').addEventListener('click', (e) => {
  const b = e.target.closest('.colbtn');
  if (!b) return;
  const f = files[current], c = Number(b.dataset.c);
  const now = f.meta.columns.filter((x) => x.text).map((x) => x.index);
  f.opts.text_columns = now.includes(c) ? now.filter((x) => x !== c) : [...now, c].sort((a, b) => a - b);
  refresh(false);
});
const reread = (key, parse) => (e) => { const f = files[current]; f.opts[key] = parse(e.target.value); if (key !== 'text_columns') delete f.opts.text_columns; refresh(false); };
$('f-encoding').addEventListener('change', reread('encoding', (v) => v || null));
$('f-delimiter').addEventListener('change', reread('delimiter', (v) => v || null));
$('f-header').addEventListener('change', reread('header', (v) => v === 'yes' ? true : v === 'no' ? false : null));
document.addEventListener('dragover', (e) => e.preventDefault());
document.addEventListener('drop', (e) => e.preventDefault());
getEngine().catch(() => {});
}
