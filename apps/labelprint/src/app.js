{
// The engine (crates/labelprint as WebAssembly, base64, filled in by build.py) runs in a Web
// Worker so a long address list does not freeze the page; where a worker cannot start, it
// runs here. Nothing leaves the browser: no request is ever made.
const WASM_B64 = '__WASM_B64__';
const $ = (id) => document.getElementById(id);
const enc = new TextEncoder();
const dec = new TextDecoder();
const num = (n) => Number(n).toLocaleString('ko-KR');

let engine = null;
async function getEngine() {
  if (engine) return engine;
  const bin = Uint8Array.from(atob(WASM_B64), (c) => c.charCodeAt(0));
  const mod = await WebAssembly.compile(bin);
  engine = await startWorker(mod).catch(() => null);
  if (!engine) {
    const inst = await WebAssembly.instantiate(mod, {});
    engine = { call: async (op, bytes, opts) => labelprintCall(inst.exports, op, bytes, opts) };
  }
  return engine;
}
function startWorker(mod) {
  return new Promise((resolve, reject) => {
    const src = labelprintCall.toString() + `
let ex = null;
onmessage = async (e) => {
  const m = e.data;
  if (m.module) {
    try { ex = (await WebAssembly.instantiate(m.module, {})).exports; postMessage({ ready: true }); }
    catch (err) { postMessage({ failed: String(err) }); }
    return;
  }
  try { const r = labelprintCall(ex, m.op, m.bytes, m.opts); postMessage({ id: m.id, meta: r.meta, data: r.data }, [r.data.buffer]); }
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
async function call(op, input, opts) {
  const eng = await getEngine();
  const bytes = input instanceof Uint8Array ? input.slice() : enc.encode(String(input || ''));
  const r = await eng.call(op, bytes, opts || {});
  if (r.meta && r.meta.error) throw new Error(r.meta.error);
  return r;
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
function say(el, text, cls) { el.textContent = text || ''; el.className = 'status' + (cls ? ' ' + cls : ''); }

// the artifact viewer does not print (window.print does nothing there): it offers the printout
function edition() {
  const viewer = !!window.claude?.use;
  $('print').hidden = viewer;
  $('artifact-note').hidden = !viewer;
}
edition();
dlReady.then(edition);

// ---- state
const FIELDS = ['postcode', 'address', 'address2', 'org', 'name', 'title'];
const FORMAT = { xlsx: '엑셀 파일(.xlsx)', xls: '엑셀 파일(.xls)', csv: 'CSV 파일', tsv: '탭으로 나눈 표', lines: '한 줄에 주소 하나씩 쓴 글' };
const ENCODING = { cp949: '한글 완성형(CP949)', 'utf-16le': 'UTF-16', 'utf-16be': 'UTF-16' };
const TAG = { high: '꼭', medium: '확인', low: '참고' };
// sheets sold with the same number of cells in another size (research/labelprint)
const SIZE_NOTE = { 'a4-18': ' 폼텍 카탈로그에는 18칸의 칸 높이가 45 mm로 적혀 있어요(실물로는 확인하지 못했어요). 자로 재 보고 다르면 ‘자로 재서 직접 넣기’를 고르세요.' };
const PRINT_RULES = new Set(['labelprint/overflow', 'labelprint/small-text']);
const HEADER_TEXT = $('header-text').textContent;
// made-up names at the addresses of public offices; 윤지우's code lost its leading 0 in Excel
const SAMPLE = [
  '받는 분\t직함\t소속\t우편번호\t주소\t상세주소',
  '김민준\t주무관\t서울시청\t04524\t서울특별시 중구 세종대로 110\t2층 민원실',
  '윤지우\t\t정부서울청사\t3171\t서울특별시 종로구 세종대로 209\t3층 민원실',
  '박서연\t팀장\t부산시청\t47545\t부산광역시 연제구 중앙대로 1001\t',
  '최도윤\t\t대전시청\t35242\t대전광역시 서구 둔산로 100\t',
  '정하은\t과장\t세종시청\t30151\t세종특별자치시 한누리대로 2130\t',
  '강시우\t\t경기도청\t16508\t경기도 수원시 영통구 도청로 30\t',
  '조수아\t\t강원도청\t24266\t강원특별자치도 춘천시 중앙로 1\t',
  '임주원\t주무관\t제주도청\t63122\t제주특별자치도 제주시 문연로 6\t',
].join('\n') + '\n';

let src = null;            // { bytes, name, base }: the list as given
let pick = {};             // the person's choices: sheet, header, map
let list = null;           // the last read (the engine's metadata)
let lastLayout = null;     // the last layout's metadata
const byId = new Map();    // templates by id
let lastSheet = null;      // the last A4 sheet chosen (fills the measured-sheet fields)
let readSeq = 0, laySeq = 0, layTimer = 0, pending = 0;

// work in flight, for the eye (and the end-to-end test): #preview[data-busy]
function busy(d) { pending += d; $('preview').dataset.busy = pending > 0 ? '1' : '0'; }

// ---- reading the list
async function openFile(f) {
  if (f.size > 64 * 1024 * 1024) { say($('list-status'), '파일이 너무 커요. 64MB보다 작은 주소록을 넣어 주세요.', 'err'); return; }
  busy(1);
  try { await load(new Uint8Array(await f.arrayBuffer()), f.name); } finally { busy(-1); }
}
async function load(bytes, name) {
  src = { bytes, name, base: name.replace(/\.[^.]*$/, '').trim() || '주소록' };
  pick = {};
  await readList();
}
function readOpts() {
  const o = { name: src.name };
  if (pick.sheet !== undefined) o.sheet = pick.sheet;
  if (pick.header !== undefined) o.header = pick.header;
  if (pick.map) o.map = pick.map;
  return o;
}
async function readList() {
  const seq = ++readSeq;
  busy(1);
  try {
    say($('list-status'), '주소록을 읽는 중이에요…');
    let r;
    try { r = await call('read', src.bytes, readOpts()); }
    catch (e) {
      if (seq !== readSeq) return;
      list = null; lastLayout = null;
      say($('list-status'), e.message, 'err');
      for (const id of ['step-check', 'step-paper', 'step-print']) $(id).hidden = true;
      return;
    }
    if (seq !== readSeq) return;
    list = r.meta;
    showList();
    await relayout();
  } finally { busy(-1); }
}

function colName(i) {
  let s = '';
  for (let k = i + 1; k > 0; k = Math.floor((k - 1) / 26)) s = String.fromCharCode(65 + ((k - 1) % 26)) + s;
  return s;
}
function showList() {
  const m = list;
  let what = FORMAT[m.format] || '파일';
  if (ENCODING[m.encoding]) what += ` · ${ENCODING[m.encoding]}`;
  if (m.sheets.length > 1) what += ` · 시트 '${m.sheets[m.sheet]}'`;
  say($('list-status'), `${src.name}: ${what}`, 'ok');
  const c = m.counts;
  const parts = [`주소 ${num(m.records)}곳을 읽었어요` + (m.skipped ? ` (주소가 없는 줄 ${num(m.skipped)}개는 뺐어요)` : '')];
  if (c.high) parts.push(`꼭 고칠 것 ${num(c.high)}개`);
  if (c.medium) parts.push(`확인할 것 ${num(c.medium)}개`);
  if (c.low) parts.push(`참고 ${num(c.low)}개`);
  $('list-summary').textContent = parts.join(' · ');
  $('sheet-row').hidden = m.sheets.length < 2;
  $('sheet').replaceChildren(...m.sheets.map((n, i) => new Option(n, String(i))));
  $('sheet').value = String(m.sheet);
  $('header').checked = m.header;
  $('header-text').textContent = m.header_row > 1 ? `${m.header_row}행이 제목줄이에요 (받는 분, 주소 같은 열 이름). 그 위 줄은 인쇄하지 않아요` : HEADER_TEXT;
  for (const f of FIELDS) {
    const opts = [new Option('(없음)', '-1')];
    for (const col of m.columns) {
      const head = `${colName(col.index)}열` + (col.heading ? ` ${col.heading}` : '');
      const sample = (col.samples.find((x) => x) || '').slice(0, 24);
      opts.push(new Option(sample && sample !== col.heading ? `${head} · 예: ${sample}` : head, String(col.index)));
    }
    $('map-' + f).replaceChildren(...opts);
    $('map-' + f).value = String(m.map[f]);
  }
  showNotes($('notes'), m.findings, m.records ? '주소록에서 고칠 곳을 찾지 못했어요.' : '');
  const head = ['행', '우편번호', '주소', '상세주소', '소속·회사', '받는 분', '직함'];
  const tr = (cells, tag) => {
    const row = document.createElement('tr');
    cells.forEach((v, i) => { const td = document.createElement(tag); td.textContent = v; if (tag === 'td' && i === 0) td.className = 'n'; row.append(td); });
    return row;
  };
  $('records').replaceChildren(tr(head, 'th'), ...m.preview.map((r) => tr([`${r.row}행`, r.postcode, r.address, r.address2, r.org, r.name, r.title], 'td')));
  $('step-check').hidden = false;
  $('step-paper').hidden = false;
}
function showNotes(ul, fs, good) {
  const LIMIT = 60;
  const items = fs.slice(0, LIMIT).map((f) => {
    const li = document.createElement('li');
    li.className = f.severity;
    li.dataset.rule = f.rule.replace('labelprint/', '');
    const tag = document.createElement('span');
    tag.className = 'tag';
    tag.textContent = TAG[f.severity] || '참고';
    const t = document.createElement('span');
    t.textContent = f.message;
    li.append(tag, t);
    return li;
  });
  if (fs.length > LIMIT) {
    const li = document.createElement('li');
    li.className = 'more';
    li.textContent = `그 밖에 ${num(fs.length - LIMIT)}개가 더 있어요. 위의 것부터 고쳐 보세요.`;
    items.push(li);
  }
  if (!fs.length && good) {
    const li = document.createElement('li');
    li.className = 'good';
    li.textContent = good;
    items.push(li);
  }
  ul.replaceChildren(...items);
}

// ---- paper and look
function int(v, lo, hi, dflt) { const n = Math.floor(Number(v)); return Number.isFinite(n) ? Math.min(hi, Math.max(lo, n)) : dflt; }
function layoutOpts() {
  const o = readOpts();
  const id = $('template').value || 'a4-14';
  const t = byId.get(id);
  const env = !!(t && t.envelope);
  o.template = id;
  if (id === 'custom') {
    const v = (k) => Number($(k).value || 0);
    o.custom = { cols: v('c-cols'), rows: v('c-rows'), cell_w: v('c-w'), cell_h: v('c-h'), top: v('c-top'), left: v('c-left'), pitch_x: v('c-px'), pitch_y: v('c-py') };
  }
  if (!env) o.start = int($('start').value, 1, 10000, 1) - 1;
  o.copies = int($('copies').value, 1, 100, 1);
  o.honorific = $('honorific').value;
  o.postcode = $('postcode').value;
  o.sort = $('sort').value;
  o.skip_duplicates = $('skip-dup').checked;
  o.guides = $('guides').checked;
  o.offset_x = Number($('off-x').value) || 0;
  o.offset_y = Number($('off-y').value) || 0;
  if ($('max-pt').value) o.max_pt = Number($('max-pt').value);
  if (env && $('sender').value.trim()) o.sender = $('sender').value;
  o.title = `${src.base} ${env ? '봉투' : '라벨'}`;
  return o;
}
function cells() {
  if ($('template').value === 'custom') return int($('c-cols').value, 0, 10, 0) * int($('c-rows').value, 0, 30, 0);
  const t = byId.get($('template').value);
  return t ? t.cols * t.rows : 0;
}
function templateChanged() {
  const id = $('template').value, t = byId.get(id);
  const env = !!(t && t.envelope);
  $('custom').hidden = id !== 'custom';
  if (id === 'custom' && !$('c-cols').value) {
    const s = lastSheet || byId.get('a4-14');
    const put = { 'c-cols': s.cols, 'c-rows': s.rows, 'c-w': s.cell_w, 'c-h': s.cell_h, 'c-top': s.top, 'c-left': s.left, 'c-px': s.pitch_x, 'c-py': s.pitch_y };
    for (const [k, v] of Object.entries(put)) $(k).value = String(v);
  }
  if (t && !env) lastSheet = t;
  $('sender-box').hidden = !env;
  $('start-box').hidden = env;
  $('template-hint').textContent = id === 'custom' ? '라벨지를 자로 재서 아래에 넣으세요. 칸이 A4 용지 밖으로 나가면 알려 드려요.'
    : env ? `봉투를 프린터의 봉투 넣는 곳에 넣고, 인쇄 창에서 용지 크기를 ${t.page_w} × ${t.page_h} mm로 고르세요.`
    : t ? `한 장에 ${t.cols * t.rows}칸, 칸 하나 ${t.cell_w} × ${t.cell_h} mm. 라벨지 포장에 적힌 칸 수와 크기를 보고 고르세요.${SIZE_NOTE[id] || ''}` : '';
  $('howto-paper').textContent = env ? `, 용지 크기 ${t.page_w} × ${t.page_h} mm` : ', 용지 A4';
  startHint();
  relayout();
}
function startHint() {
  const n = cells();
  $('start-hint').textContent = n ? `1부터 ${n}까지 (왼쪽 위 칸이 1, 오른쪽으로 셉니다). 쓰다 남은 라벨지는 첫 빈 칸 번호를 넣으세요.` : '';
}
function relayoutSoon() {
  if (!layTimer) busy(1);
  clearTimeout(layTimer);
  layTimer = setTimeout(() => { layTimer = 0; busy(-1); relayout(); }, 250);
}

// ---- the preview: the engine's own markup (every text from the list escaped), in mm
async function relayout() {
  if (!src || !list) return;
  if (!list.records) { lastLayout = null; $('step-print').hidden = true; say($('paper-status'), ''); return; }
  const seq = ++laySeq;
  busy(1);
  try {
    let r;
    try { r = await call('layout', src.bytes, layoutOpts()); }
    catch (e) {
      if (seq !== laySeq) return;
      lastLayout = null;
      say($('paper-status'), e.message, 'err');
      $('step-print').hidden = true;
      return;
    }
    if (seq !== laySeq) return;
    say($('paper-status'), '');
    lastLayout = r.meta;
    const pv = $('preview');
    pv.innerHTML = dec.decode(r.data);
    ghosts(r.meta.template);
    for (const f of r.meta.findings) {
      if (f.rule !== 'labelprint/overflow') continue;
      for (const el of pv.querySelectorAll(`.lp-box[data-row="${Number(f.row)}"]`)) el.classList.add('lp-over');
    }
    const t = r.meta.template;
    $('print-summary').textContent = `${t.title} · ${num(r.meta.pages)}쪽 · 주소 ${num(r.meta.printed)}곳, ${t.envelope ? '봉투' : '라벨'} ${num(r.meta.labels)}개`;
    showNotes($('print-notes'), r.meta.findings.filter((f) => PRINT_RULES.has(f.rule)), '');
    $('step-print').hidden = false;
    fit();
  } finally {
    busy(-1);
    pvRuns();
  }
}
function pvRuns() { const pv = $('preview'); pv.dataset.runs = String((Number(pv.dataset.runs) || 0) + 1); }
// the cells of the sheet, dashed, on screen only: where the labels will land
function ghosts(t) {
  if (t.envelope) return;
  const g = [];
  for (let r = 0; r < t.rows; r++) {
    for (let c = 0; c < t.cols; c++) {
      g.push(`<div class="lp-ghost" style="left:${(t.left + c * t.pitch_x).toFixed(2)}mm;top:${(t.top + r * t.pitch_y).toFixed(2)}mm;width:${Number(t.cell_w)}mm;height:${Number(t.cell_h)}mm"></div>`);
    }
  }
  const html = g.join('');
  for (const p of $('preview').querySelectorAll('.lp-page')) p.insertAdjacentHTML('afterbegin', html);
}
function fit() {
  const pv = $('preview'), t = lastLayout && lastLayout.template;
  if (!t) return;
  const z = $('zoom').value;
  let k = z === 'fit' ? Math.min(1, (pv.clientWidth - 40) / (t.page_w * 96 / 25.4)) : Number(z);
  if (!(k > 0)) k = 1;
  pv.style.setProperty('--z', String(Math.max(0.2, Math.round(k * 1000) / 1000)));
}

// ---- wiring
const drop = $('drop');
drop.addEventListener('dragover', (e) => { e.preventDefault(); drop.classList.add('over'); });
drop.addEventListener('dragleave', () => drop.classList.remove('over'));
drop.addEventListener('drop', (e) => { e.preventDefault(); drop.classList.remove('over'); const f = e.dataTransfer.files[0]; if (f) openFile(f); });
// emptied each time: a browser says nothing when the same file is chosen again after correcting it
$('in').addEventListener('change', () => { const f = $('in').files[0]; $('in').value = ''; if (f) openFile(f); });
$('paste-open').addEventListener('click', () => { $('paste-box').hidden = !$('paste-box').hidden; if (!$('paste-box').hidden) $('paste').focus(); });
$('paste-go').addEventListener('click', () => {
  const t = $('paste').value;
  if (!t.trim()) { say($('list-status'), '붙여 넣은 주소가 없어요.', 'err'); return; }
  load(enc.encode(t), '붙여넣은 주소.txt');
});
$('sample').addEventListener('click', () => load(enc.encode(SAMPLE), '예시 주소록.txt'));
$('sheet').addEventListener('change', () => { pick = { sheet: Number($('sheet').value) }; readList(); });
$('header').addEventListener('change', () => { pick.header = $('header').checked; delete pick.map; readList(); });
for (const f of FIELDS) {
  $('map-' + f).addEventListener('change', () => { pick.map = Object.fromEntries(FIELDS.map((k) => [k, Number($('map-' + k).value)])); readList(); });
}
$('template').addEventListener('change', templateChanged);
for (const id of ['honorific', 'postcode', 'sort', 'max-pt', 'skip-dup', 'guides']) $(id).addEventListener('change', relayout);
for (const id of ['start', 'copies', 'off-x', 'off-y', 'sender', 'c-cols', 'c-rows', 'c-w', 'c-h', 'c-top', 'c-left', 'c-px', 'c-py']) {
  $(id).addEventListener('input', () => { if (id === 'c-cols' || id === 'c-rows') startHint(); relayoutSoon(); });
}
$('zoom').addEventListener('change', fit);
window.addEventListener('resize', () => { if ($('zoom').value === 'fit') fit(); });
$('print').addEventListener('click', () => window.print());
$('download').addEventListener('click', async () => {
  if (!src || !lastLayout) return;
  const b = $('download');
  b.disabled = true;
  try {
    const r = await call('document', src.bytes, layoutOpts());
    await save(r.meta.filename, r.data, 'text/html;charset=utf-8');
    say($('print-status'), `'${r.meta.filename}' 파일을 받았어요. 브라우저로 열고 Ctrl+P(맥은 ⌘+P)로 인쇄하세요.`, 'ok');
  } catch (e) {
    say($('print-status'), '인쇄용 파일을 만들지 못했어요: ' + e.message, 'err');
  } finally { b.disabled = false; }
});

// the paper list comes from the engine (the sheets, the envelopes)
(async () => {
  busy(1);
  try {
    const r = await call('templates', new Uint8Array(0), {});
    const sheets = document.createElement('optgroup'), envs = document.createElement('optgroup'), own = document.createElement('optgroup');
    sheets.label = 'A4 라벨지'; envs.label = '봉투'; own.label = '그 밖의 라벨지';
    for (const t of r.meta.templates) { byId.set(t.id, t); (t.envelope ? envs : sheets).append(new Option(t.title, t.id)); }
    own.append(new Option('자로 재서 직접 넣기', 'custom'));
    $('template').replaceChildren(sheets, envs, own);
    $('template').value = r.meta.default;
    lastSheet = byId.get(r.meta.default);
    templateChanged();
  } catch (e) {
    say($('list-status'), '이 브라우저에서 도구를 시작하지 못했어요. 최신 크롬, 엣지, 사파리, 파이어폭스에서 열어 주세요. (' + e.message + ')', 'err');
  } finally { busy(-1); }
})();
}
