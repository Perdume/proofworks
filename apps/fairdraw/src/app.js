{
// The engine (crates/fairdraw as WebAssembly, base64, filled in by build.py) runs in a Web
// Worker so a draw over a big roster does not freeze the page; where a worker cannot start,
// it runs here. Nothing leaves the browser: no request is ever made.
const WASM_B64 = '__WASM_B64__';
const $ = (id) => document.getElementById(id);
const esc = (s) => String(s).replace(/[&<>"']/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' })[c]);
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
    engine = { call: async (op, bytes, opts) => fairdrawCall(inst.exports, op, bytes, opts) };
  }
  return engine;
}
function startWorker(mod) {
  return new Promise((resolve, reject) => {
    const src = fairdrawCall.toString() + `
let ex = null;
onmessage = async (e) => {
  const m = e.data;
  if (m.module) {
    try { ex = (await WebAssembly.instantiate(m.module, {})).exports; postMessage({ ready: true }); }
    catch (err) { postMessage({ failed: String(err) }); }
    return;
  }
  try { const r = fairdrawCall(ex, m.op, m.bytes, m.opts); postMessage({ id: m.id, meta: r.meta, data: r.data }, [r.data.buffer]); }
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
  const bytes = typeof input === 'string' ? enc.encode(input) : input instanceof Uint8Array ? input.slice() : enc.encode(JSON.stringify(input));
  const r = await eng.call(op, bytes, opts || {});
  if (r.meta && r.meta.error) throw new Error(r.meta.error);
  return r;
}

// ---- saving: the artifact viewer's downloads capability, else a plain download link
let downloads;
const dlReady = (async () => { try { downloads = await window.claude?.use?.('downloads'); } catch { downloads = null; } })();
async function save(name, text) {
  const blob = new Blob([typeof text === 'string' ? enc.encode(text) : text], { type: 'text/plain;charset=utf-8' });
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
async function copy(text, statusEl, what) {
  let ok = false;
  try { await navigator.clipboard.writeText(text); ok = true; } catch { /* file:// or a sandbox: fall back */ }
  if (!ok) {
    const t = document.createElement('textarea');
    t.value = text; t.setAttribute('readonly', ''); t.style.position = 'fixed'; t.style.opacity = '0';
    document.body.append(t); t.select();
    try { ok = document.execCommand('copy'); } catch { ok = false; }
    t.remove();
  }
  say(statusEl, ok ? `${what}을(를) 복사했어요. 단체방이나 게시판에 붙여 넣으세요.` : '복사하지 못했어요. 아래 \'전체 보기\'에서 직접 선택해 복사하세요.', ok ? 'ok' : 'err');
}
function say(el, text, cls) { el.textContent = text || ''; el.className = 'status' + (cls ? ' ' + cls : ''); }
const store = {
  get(k) { try { return window.localStorage.getItem(k); } catch { return null; } },
  set(k, v) { try { window.localStorage.setItem(k, v); return true; } catch { return false; } },
  del(k) { try { window.localStorage.removeItem(k); } catch { /* ignore */ } },
};
const KEEP_KEY = 'fairdraw.keep.v1';

// ---- tabs
const TABS = ['prepare', 'draw', 'verify', 'how'];
function show(tab, focus) {
  for (const t of TABS) {
    $('tab-' + t).setAttribute('aria-selected', String(t === tab));
    $('panel-' + t).hidden = t !== tab;
  }
  try { history.replaceState(null, '', '#' + tab); } catch { /* sandboxed */ }
  if (tab === 'draw') enterDraw();
  if (focus) $('tab-' + tab).focus();
  window.scrollTo({ top: 0 });
}
document.querySelectorAll('[role=tab]').forEach((b) => b.addEventListener('click', () => show(b.dataset.tab)));
document.querySelector('[role=tablist]').addEventListener('keydown', (e) => {
  const i = TABS.findIndex((t) => $('tab-' + t).getAttribute('aria-selected') === 'true');
  if (e.key === 'ArrowRight') show(TABS[(i + 1) % TABS.length], true);
  else if (e.key === 'ArrowLeft') show(TABS[(i + TABS.length - 1) % TABS.length], true);
});

// ---- 1. prepare: the roster
let lastFile = null; // { bytes, name } of the last roster file read, to re-read with other columns
let lastRead = null;
function dropZone(label, input, onFile) {
  input.addEventListener('change', () => { if (input.files[0]) onFile(input.files[0]); input.value = ''; });
  label.addEventListener('dragover', (e) => { e.preventDefault(); label.classList.add('over'); });
  label.addEventListener('dragleave', () => label.classList.remove('over'));
  label.addEventListener('drop', (e) => { e.preventDefault(); label.classList.remove('over'); const f = e.dataTransfer.files[0]; if (f) onFile(f); });
}
dropZone($('drop'), $('in'), async (f) => readRoster(new Uint8Array(await f.arrayBuffer()), f.name));

async function readRoster(bytes, name, opts) {
  say($('roster-status'), '명단을 읽는 중…');
  lastFile = { bytes, name };
  try {
    const { meta } = await call('read', bytes, Object.assign({ name, phone: $('phone4').checked ? 'last4' : 'full' }, opts || {}));
    lastRead = meta;
    $('roster').value = meta.text;
    const kinds = { xlsx: '엑셀', csv: 'CSV', tsv: '붙여넣은 표', lines: '텍스트' };
    const where = meta.format === 'xlsx' ? ` · 시트 '${meta.sheets[meta.sheet]}'` : '';
    say($('roster-status'), `${kinds[meta.format] || ''}에서 ${num(meta.list.count || 0)}명을 읽었어요${where}. ${meta.notes.join('. ')}`.trim(), 'ok');
    renderColumns(meta);
    showList(meta.list);
  } catch (e) {
    say($('roster-status'), e.message, 'err');
  }
}
function renderColumns(meta) {
  const multi = meta.columns.length > 1 && meta.format !== 'lines';
  $('columns-box').hidden = !multi && !(meta.sheets.length > 1);
  if (!multi && meta.sheets.length <= 1) return;
  $('columns').innerHTML = meta.columns.map((c) => `<label class="chip"><input type="checkbox" value="${c.index}"${meta.chosen.includes(c.index) ? ' checked' : ''}><span><b>${esc(c.heading)}</b><span class="s">${esc(c.samples.join(', '))}</span></span></label>`).join('');
  $('header').checked = meta.header;
  $('phone-wrap').hidden = !meta.columns.some((c) => c.phone) && !meta.phone_last4;
  $('sheet-wrap').hidden = meta.sheets.length <= 1;
  $('sheet').innerHTML = meta.sheets.map((s, i) => `<option value="${i}"${i === meta.sheet ? ' selected' : ''}>${esc(s)}</option>`).join('');
}
function rereadColumns() {
  if (!lastFile) return;
  const columns = [...$('columns').querySelectorAll('input:checked')].map((i) => +i.value);
  readRoster(lastFile.bytes, lastFile.name, { columns: columns.length ? columns : undefined, header: $('header').checked, sheet: +$('sheet').value || 0 });
}
$('columns').addEventListener('change', rereadColumns);
$('header').addEventListener('change', rereadColumns);
$('phone4').addEventListener('change', rereadColumns);
$('sheet').addEventListener('change', () => { if (lastFile) readRoster(lastFile.bytes, lastFile.name, { sheet: +$('sheet').value }); });
$('paste-open').addEventListener('click', () => { $('roster').focus(); say($('roster-status'), '엑셀에서 복사한 칸이나, 한 줄에 한 명씩 적은 명단을 붙여넣으세요.'); });
$('roster').addEventListener('paste', (e) => {
  const t = e.clipboardData && e.clipboardData.getData('text/plain');
  // a range copied from a spreadsheet (several columns): read it as a table
  if (t && t.includes('\t') && !$('roster').value.trim()) { e.preventDefault(); readRoster(enc.encode(t), '붙여넣기'); }
});
let listTimer = 0;
$('roster').addEventListener('input', () => { clearTimeout(listTimer); listTimer = setTimeout(refreshList, 250); });
async function refreshList() {
  const t = $('roster').value;
  if (!t.trim()) { $('roster-summary').textContent = ''; return; }
  try { showList((await call('list', t)).meta); } catch (e) { $('roster-summary').textContent = e.message; }
}
let listInfo = null;
function showList(l) {
  listInfo = l && !l.error ? l : null;
  const el = $('roster-summary');
  if (!l) { el.textContent = ''; return; }
  if (l.error) { el.innerHTML = `<span class="w">${esc(l.error)}</span>`; return; }
  let h = `참가자 ${num(l.count)}명 · 명단 지문 <span class="mono">${esc(l.short)}</span>`;
  if (l.duplicate_groups) {
    const d = l.duplicates.slice(0, 3).map((x) => `${esc(x.entry)}(${x.numbers.map((n) => '#' + n).join(', ')})`).join(', ');
    h += `<span class="w">같은 이름이 ${num(l.duplicate_groups)}개 있어요: ${d}${l.duplicate_groups > 3 ? ' …' : ''}. 같은 사람이 두 번 들어간 게 아니라면 뒤에 번호나 소속을 붙여 구별하세요.</span>`;
  }
  el.innerHTML = h;
  updateGroupSizes();
}
const SAMPLE = ['김민수', '이서연', '박지훈', '최유진', '정하은', '강도윤', '조서윤', '윤지호', '장하준', '임수아', '한예준', '오지민'];
$('sample').addEventListener('click', () => {
  if (!$('title').value.trim()) $('title').value = '송년회 경품 추첨';
  $('roster').value = SAMPLE.join('\n') + '\n';
  lastFile = null; $('columns-box').hidden = true;
  say($('roster-status'), '예시 명단 12명을 넣었어요. 그대로 고쳐 써도 돼요.', 'ok');
  refreshList();
});

// ---- 1. prepare: the kind
let kind = 'pick';
document.querySelectorAll('[data-kind]').forEach((b) => b.addEventListener('click', () => setKind(b.dataset.kind)));
function setKind(k) {
  kind = k;
  document.querySelectorAll('[data-kind]').forEach((b) => b.setAttribute('aria-checked', String(b.dataset.kind === k)));
  document.querySelectorAll('.kind-opts').forEach((d) => { d.hidden = d.dataset.for !== k; });
  updateGroupSizes();
}
let tiers = [{ label: '1등', size: 1 }, { label: '2등', size: 2 }, { label: '3등', size: 3 }];
function renderTiers() {
  $('tiers').innerHTML = tiers.map((t, i) => `<div class="tier"><input type="text" data-i="${i}" data-f="label" value="${esc(t.label)}" aria-label="${i + 1}번째 등수 이름"><input type="number" min="1" data-i="${i}" data-f="size" value="${t.size}" aria-label="${esc(t.label)} 인원">명<button type="button" class="x" data-del="${i}" aria-label="${esc(t.label)} 빼기"${tiers.length < 2 ? ' disabled' : ''}>×</button></div>`).join('');
}
$('tiers').addEventListener('input', (e) => { const i = +e.target.dataset.i; if (e.target.dataset.f === 'label') tiers[i].label = e.target.value; else tiers[i].size = +e.target.value; });
$('tiers').addEventListener('click', (e) => { if (e.target.dataset.del !== undefined) { tiers.splice(+e.target.dataset.del, 1); renderTiers(); } });
$('tier-add').addEventListener('click', () => { tiers.push({ label: `${tiers.length + 1}등`, size: 1 }); renderTiers(); });
renderTiers();
function updateGroupSizes() {
  const m = listInfo ? listInfo.count : 0, g = +$('group-count').value;
  if (!m || !(g >= 2)) { $('group-sizes').textContent = ''; return; }
  if (g > m) { $('group-sizes').textContent = `명단 ${m}명보다 조가 많아요`; return; }
  const q = Math.floor(m / g), r = m % g;
  $('group-sizes').textContent = r ? `${r}개 조는 ${q + 1}명, ${g - r}개 조는 ${q}명` : `조마다 ${q}명`;
}
$('group-count').addEventListener('input', updateGroupSizes);
let slotsTimer = 0;
$('slots').addEventListener('input', () => { clearTimeout(slotsTimer); slotsTimer = setTimeout(async () => {
  const t = $('slots').value;
  if (!t.trim()) { $('slots-summary').textContent = ''; return; }
  try {
    const l = (await call('list', t)).meta;
    const m = listInfo ? listInfo.count : 0;
    $('slots-summary').textContent = l.error ? l.error : `자리 ${num(l.count)}개` + (m ? (l.count >= m ? ` · ${m}명 모두 자리를 받아요` : ` · ${l.count}명이 자리를 받고 ${m - l.count}명은 대기 순번`) : '');
  } catch (e) { $('slots-summary').textContent = e.message; }
}, 250); });

// ---- 1. prepare: the public value
const DAY = 86400000;
function ymd(d) { return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, '0')}-${String(d.getDate()).padStart(2, '0')}`; }
function nextSaturday() { const d = new Date(); d.setHours(12, 0, 0, 0); do d.setTime(d.getTime() + DAY); while (d.getDay() !== 6); return d; }
// 동행복권 로또 6/45: draw 1 on 2002-12-07, one draw every Saturday since
function lottoRound(dateStr) {
  const d = new Date(dateStr + 'T12:00:00');
  if (isNaN(d) || d.getDay() !== 6) return null;
  const n = Math.round((d - new Date('2002-12-07T12:00:00')) / (7 * DAY)) + 1;
  return n >= 1 ? n : null;
}
let descTouched = false;
$('beacon-desc').addEventListener('input', () => { descTouched = true; });
function beaconChoice() { return document.querySelector('input[name=beacon]:checked').value; }
function updateBeacon() {
  const c = beaconChoice();
  $('beacon-lotto').hidden = c !== 'lotto';
  $('beacon-custom').hidden = c !== 'custom';
  $('beacon-desc-box').hidden = c === 'none';
  $('beacon-none-warn').hidden = c !== 'none';
  if (c === 'lotto') {
    const ds = $('lotto-date').value, r = lottoRound(ds);
    const today = ymd(new Date());
    const notes = [];
    if (ds && ds <= today) notes.push('공개 값은 약속 카드를 공지한 뒤에 나와야 해요. 오늘 이후 날짜를 고르세요.');
    if (ds && !r) notes.push('로또는 토요일에 추첨해요.');
    if (r) notes.push(`제${r}회 추첨이에요. 회차가 동행복권 발표와 같은지 한 번 확인하세요.`);
    $('lotto-note').textContent = notes.join(' ');
    if (!descTouched) $('beacon-desc').value = ds ? `${ds}${r ? '(토)' : ''} 동행복권 로또 6/45${r ? ` 제${r}회` : ''} 당첨번호 6개와 보너스 번호, 발표 순서대로` : '';
  } else if (c === 'custom' && !descTouched) {
    $('beacon-desc').value = '';
    $('beacon-desc').placeholder = $('beacon-format').value === 'numbers' ? '예: 2027-01-08 코스피 종가 (한국거래소 발표)' : '예: 2027-01-02 09:00 KST 이후 첫 비트코인 블록의 해시';
  }
}
document.querySelectorAll('input[name=beacon]').forEach((r) => r.addEventListener('change', () => { descTouched = false; updateBeacon(); }));
$('lotto-date').addEventListener('change', () => { descTouched = false; updateBeacon(); });
$('beacon-format').addEventListener('change', updateBeacon);
$('lotto-date').value = ymd(nextSaturday());
updateBeacon();

// ---- 1. prepare: the commitment card
let current = null; // { keep, meta } of the card made here or the keep file loaded
function randomSecret() { const b = new Uint8Array(16); crypto.getRandomValues(b); return [...b].map((x) => x.toString(16).padStart(2, '0')).join(''); }
function plan() {
  const notes = $('notes').value.split('\n').map((s) => s.trim()).filter(Boolean);
  if ($('void-note').checked) notes.push('주최자가 추첨 비밀을 공개하지 못하면 이 추첨은 무효로 하고 다시 공지합니다');
  const k = { name: kind };
  if (kind === 'pick') k.count = +$('pick-count').value;
  if (kind === 'groups') k.groups = +$('group-count').value;
  if (kind === 'tiers') k.tiers = tiers.map((t) => ({ size: +t.size, label: t.label }));
  const c = beaconChoice();
  const p = { title: $('title').value, notes, kind: k, roster: $('roster').value, secret: randomSecret(),
    beacon_format: c === 'none' ? 'none' : c === 'lotto' ? 'numbers' : $('beacon-format').value, beacon: c === 'none' ? '' : $('beacon-desc').value };
  if (kind === 'assign') p.slots = $('slots').value;
  return p;
}
$('make-card').addEventListener('click', async () => {
  const st = $('make-status');
  if (!$('title').value.trim()) { say(st, '추첨 이름을 적어 주세요.', 'err'); $('title').focus(); return; }
  if (!$('roster').value.trim()) { say(st, '참가자 명단을 넣어 주세요.', 'err'); $('roster').focus(); return; }
  $('make-card').disabled = true;
  say(st, '약속 카드를 만드는 중…');
  try {
    const { meta } = await call('announce', plan());
    useKeep(meta.keep, meta);
    showCard(meta);
    say(st, '');
  } catch (e) {
    say(st, e.message, 'err');
  } finally { $('make-card').disabled = false; }
});
function factsOf(meta) {
  const a = meta.announcement;
  return [...a.notes, `추첨 방법: ${meta.kind_line}`, `공개 값: ${meta.beacon_line}`].concat(a.slots_count ? [`자리 목록: ${a.slots_count}개`] : []);
}
function showCard(meta) {
  $('plan').disabled = true;
  $('make-card').hidden = true;
  $('card-box').hidden = false;
  $('card-title').textContent = meta.announcement.title;
  $('card-facts').innerHTML = factsOf(meta).map((f) => `<li>${esc(f)}</li>`).join('');
  $('card-fp').textContent = meta.short;
  $('card-fp-full').textContent = meta.announcement.sha256;
  $('card-roster').textContent = meta.roster_short;
  $('card-roster-full').textContent = `${num(meta.announcement.roster_count)}명 · ${meta.announcement.roster_sha256}`;
  $('notice').value = meta.notice;
  $('stored-note').textContent = current && current.stored ? '이 브라우저에도 저장해 두었어요.' : '이 브라우저에는 저장되지 않았어요.';
  $('card-box').scrollIntoView({ behavior: 'smooth', block: 'start' });
}
$('copy-notice').addEventListener('click', () => copy(current.meta.notice, $('make-status'), '약속 공지문'));
$('save-notice').addEventListener('click', () => save(`${current.meta.file_stem} 약속 공지.txt`, current.meta.notice));
$('save-roster').addEventListener('click', () => save(`${current.meta.file_stem} 명단.txt`, current.meta.roster_text));
$('save-keep').addEventListener('click', () => save(`${current.meta.file_stem} 보관 파일 (비밀).txt`, current.keep));
$('print-card').addEventListener('click', () => { document.body.classList.remove('print-result'); window.print(); });
$('go-draw').addEventListener('click', () => show('draw'));
let resetArmed = false;
$('reset-plan').addEventListener('click', () => {
  if (!resetArmed) { resetArmed = true; $('reset-plan').textContent = '정말 새로 만들까요? 이미 공지한 약속은 쓸 수 없게 돼요 (한 번 더 누르기)'; return; }
  resetArmed = false;
  $('reset-plan').textContent = '처음부터 새로 만들기';
  $('plan').disabled = false; $('make-card').hidden = false; $('card-box').hidden = true;
  window.scrollTo({ top: 0, behavior: 'smooth' });
});

// ---- 2. draw
function useKeep(keep, meta) {
  const stored = store.set(KEEP_KEY, keep);
  current = { keep, meta, stored };
  drawn = null;
  $('draw-out').hidden = true;
  $('beacon-value').value = '';
  $('beacon-read').textContent = '';
}
let drawn = null;
async function enterDraw() {
  if (!current) {
    const saved = store.get(KEEP_KEY);
    if (saved) { try { const { meta } = await call('load', saved); current = { keep: meta.keep, meta, stored: true }; } catch { store.del(KEEP_KEY); } }
  }
  renderKeep();
}
function renderKeep() {
  const has = !!current;
  $('keep-loaded').hidden = !has;
  $('keep-in').hidden = has;
  $('beacon-step').hidden = !has || current.meta.announcement.beacon_format === 'none';
  $('draw-actions').hidden = !has;
  if (!has) return;
  const a = current.meta.announcement;
  $('keep-summary').innerHTML = `<b>${esc(a.title)}</b><br>${esc(current.meta.kind_line)} · 약속 번호 <span class="mono">${esc(current.meta.short)}</span>`;
  $('beacon-what').textContent = a.beacon ? `약속한 공개 값: ${a.beacon}` : '';
}
$('keep-other').addEventListener('click', () => { current = null; renderKeep(); $('keep-in').hidden = false; $('keep-loaded').hidden = true; $('draw-out').hidden = true; });
async function loadKeep(text) {
  try {
    const { meta } = await call('load', text);
    useKeep(meta.keep, meta);
    say($('keep-status'), '보관 파일을 읽었어요. 약속 번호가 공지한 번호와 같은지 확인하세요.', 'ok');
    renderKeep();
  } catch (e) { say($('keep-status'), e.message, 'err'); }
}
dropZone($('keep-drop'), $('keep-file'), async (f) => loadKeep(dec.decode(await f.arrayBuffer())));
$('keep-paste-open').addEventListener('click', () => { $('keep-paste-box').hidden = false; $('keep-paste').focus(); });
$('keep-paste-go').addEventListener('click', () => loadKeep($('keep-paste').value));
$('beacon-value').addEventListener('input', async () => {
  const v = $('beacon-value').value, el = $('beacon-read');
  if (!v.trim() || !current) { el.textContent = ''; return; }
  const a = current.meta.announcement;
  try {
    const { meta } = await call('beacon', v, { format: a.beacon_format });
    let t = `이렇게 읽었어요: ${meta.canonical}` + (a.beacon_format === 'numbers' ? ` (숫자 ${meta.numbers}개)` : '');
    if (/로또/.test(a.beacon || '') && meta.numbers !== 7) t += ' · 로또는 당첨번호 6개와 보너스 1개, 모두 7개예요.';
    el.textContent = t;
  } catch (e) { el.textContent = e.message; }
});
$('do-draw').addEventListener('click', async () => {
  const st = $('draw-status');
  if (!current) return;
  $('do-draw').disabled = true;
  say(st, '추첨하는 중…');
  try {
    const none = current.meta.announcement.beacon_format === 'none';
    if (!none && !$('beacon-value').value.trim()) { say(st, '약속한 공개 값을 넣어 주세요.', 'err'); $('beacon-value').focus(); return; }
    const { meta, data } = await call('draw', { keep: current.keep, beacon_value: none ? '' : $('beacon-value').value });
    drawn = { meta, record: dec.decode(data) };
    renderDraw();
    say(st, '');
  } catch (e) { say(st, e.message, 'err'); }
  finally { $('do-draw').disabled = false; }
});
function resultItems(lines, head) {
  return lines.map((l, i) => {
    const m = /^(\d+)\. (.*)$/.exec(l);
    const style = head ? ` style="animation-delay:${Math.min(i, 30) * 90}ms"` : '';
    return m ? `<li${style}><span class="rk">${m[1]}</span><span>${esc(m[2])}</span></li>` : `<li${style}><span>${esc(l)}</span></li>`;
  }).join('');
}
function renderDraw() {
  const { meta } = drawn, d = meta.draw;
  $('draw-out').hidden = false;
  $('result-title').textContent = d.announcement.title;
  $('result-kind').textContent = meta.kind_line;
  $('result-list').innerHTML = resultItems(meta.result_lines.slice(0, 2000), true) + (meta.result_lines.length > 2000 ? `<li><span>… 모두 ${num(meta.result_lines.length)}줄 (검증 기록에 전부 있어요)</span></li>` : '');
  $('result-fp').textContent = meta.short;
  $('result-beacon').textContent = d.beacon_value || '없음';
  $('result-notice').value = meta.notice;
  $('draw-out').scrollIntoView({ behavior: 'smooth', block: 'start' });
}
$('copy-result').addEventListener('click', () => copy(drawn.meta.notice, $('draw-status'), '결과 공지문'));
$('save-record').addEventListener('click', () => save(`${drawn.meta.file_stem} 검증 기록.txt`, drawn.record));
$('check-now').addEventListener('click', () => {
  $('record').value = drawn.record;
  $('published').value = current ? current.meta.short : '';
  show('verify');
  verify();
});

// ---- 3. verify
dropZone($('rec-drop'), $('rec-file'), async (f) => { $('record').value = dec.decode(await f.arrayBuffer()); verify(); });
const SAMPLE_RECORD = `drawproof record 1
== announcement ==
drawproof: 1
title: 2026 송년회 경품 추첨
note: 2027-01-09 20:00 3층 회의실, 진행 총무팀
kind: pick
count: 3
roster-count: 12
roster-sha256: d6dadb1d6f306c48ffa30965c42b8ef09e39ad663d1530d8a18aa210d55dd097
commitment: b8e237db65f0dcd863ec282b06fcc9584371e780101af78804d96593bb90547c
beacon-format: numbers
beacon: 2027-01-09 동행복권 로또 6/45 당첨번호 6개와 보너스 번호 (예시 값)
== roster ==
${SAMPLE.join('\n')}
== reveal ==
announcement-sha256: b97d2b001efdc8992d6ce611912df02199e383163707b96592de1b2a17dae65f
secret: 5f0c2a7e9b4d1386e2a0c7f4b9d3e518
beacon-value: 3 11 19 27 35 42 7
seed: 99c63265bde7d53909a6b661bbade1b15cb28a2e9a8295c03204d2c550ce5cf2
== result ==
1. #11 한예준
2. #2 이서연
3. #8 윤지호
`;
$('rec-sample').addEventListener('click', () => { $('record').value = SAMPLE_RECORD; $('published').value = 'b97d 2b00 1efd c899'; verify(); });
$('rec-tamper').addEventListener('click', () => {
  const t = $('record').value || SAMPLE_RECORD;
  const lines = t.split('\n');
  const r = lines.findIndex((l) => l.trim() === '== roster ==');
  if (r < 0 || r + 2 >= lines.length) { say($('verify-status'), '바꿀 명단 줄이 없어요. 먼저 기록을 넣으세요.', 'err'); return; }
  const l = lines[r + 2], last = l.slice(-1);
  lines[r + 2] = l.slice(0, -1) + (last === '훈' ? '헌' : '훈');
  $('record').value = lines.join('\n');
  if (!$('published').value && t === SAMPLE_RECORD) $('published').value = 'b97d 2b00 1efd c899';
  say($('verify-status'), `명단 2번째 줄을 '${l}'에서 '${lines[r + 2]}'(으)로 바꿨어요. 확인해 보세요.`);
  verify();
});
$('do-verify').addEventListener('click', verify);
async function verify() {
  const st = $('verify-status');
  const text = $('record').value;
  if (!text.trim()) { say(st, '검증 기록을 넣어 주세요.', 'err'); return; }
  try {
    const { meta } = await call('verify', text, { published: $('published').value });
    renderVerdict(meta);
    if (!/바꿨어요/.test(st.textContent)) say(st, '');
  } catch (e) { say(st, e.message, 'err'); }
}
function renderVerdict(v) {
  $('verify-out').hidden = false;
  const bad = v.checks.find((c) => !c.ok);
  const partial = v.ok && !v.published_checked;
  $('verdict').className = 'verdict ' + (v.ok ? 'pass' : 'fail');
  $('verdict-mark').textContent = v.ok ? '✓' : '✕';
  $('verdict-head').textContent = v.ok ? '같은 결과가 나왔어요' : '기록이 맞지 않아요';
  $('verdict-sub').textContent = v.ok
    ? (partial ? '처음부터 다시 계산해도 결과가 똑같아요. 단, 추첨 전에 공지된 약속 번호를 넣지 않아 그 약속과 같은 추첨인지는 아직 확인하지 않았어요.' : '처음부터 다시 계산해도 결과가 똑같고, 약속 번호도 추첨 전에 공지된 번호와 같아요.')
    : (bad ? bad.text : '');
  $('v-title').textContent = v.title || '';
  $('v-kind').textContent = v.kind_line ? `${v.kind_line} · 약속 번호 ${v.short}` : '';
  const failedResult = v.checks.some((c) => c.id === 'result' && !c.ok);
  $('v-result').innerHTML = (failedResult ? '<li class="head">다시 계산한 결과 (기록과 달라요)</li>' : '') + resultItems(v.result_lines.slice(0, 2000), false);
  $('v-people').hidden = !v.title;
  $('v-people').innerHTML = v.beacon_value
    ? `<b>사람이 확인할 것:</b> 기록의 공개 값 <b class="mono">${esc(v.beacon_value)}</b>이(가) 약속에 적힌 값 “${esc(v.beacon)}”과 같은지 직접 확인하세요.`
    : '<b>사람이 확인할 것:</b> 공개 값 없이 뽑은 추첨이에요. 주최자를 모두가 믿는 경우에만 받아들이세요.';
  $('v-checks').innerHTML = v.checks.map((c) => `<li class="${c.ok ? 'ok' : 'no'}"><span class="m" aria-hidden="true">${c.ok ? '✓' : '✕'}</span><span><b>${esc(c.label)}</b> ${c.ok ? '' : '<b>맞지 않음:</b> '}${esc(c.text)}</span><details><summary>자세히</summary>${esc(c.detail)}</details></li>`).join('')
    + (v.published_checked ? '' : '<li class="no"><span class="m" aria-hidden="true">?</span><span><b>공지된 약속 번호</b> 넣지 않았어요. 추첨 전 공지의 약속 번호를 넣고 다시 확인하세요.</span></li>');
  $('v-warnings').innerHTML = v.warnings.map((w) => `<li>${esc(w.text)}</li>`).join('') + (v.extracted ? '<li>붙여넣은 글에서 검증 기록 부분을 찾아 읽었어요.</li>' : '');
  $('verify-out').dataset.ok = String(v.ok);
  $('verify-out').dataset.runs = String((+$('verify-out').dataset.runs || 0) + 1);
}

// ---- start
// the artifact viewer ignores window.print: no print button there
if (window.claude?.use) $('print-card').hidden = true;
(async () => {
  const h = (location.hash || '').slice(1);
  show(TABS.includes(h) ? h : 'prepare');
  try { const { meta } = await call('version', ''); $('ver').textContent = meta.fairdraw; } catch (e) { say($('make-status'), '계산 엔진을 시작하지 못했어요: ' + e.message, 'err'); }
})();
}
