{
// The engine (crates/seatplan as WebAssembly, base64, filled in by build.py) runs in a Web
// Worker so a long search does not freeze the page; where a worker cannot start, it runs here.
const WASM_B64 = '__WASM_B64__';
const $ = (id) => document.getElementById(id);
const esc = (s) => String(s).replace(/[&<>"']/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' })[c]);
const enc = new TextEncoder();
const num = (n) => Number(n).toLocaleString('ko-KR');

let engine = null;
async function getEngine() {
  if (engine) return engine;
  const bin = Uint8Array.from(atob(WASM_B64), (c) => c.charCodeAt(0));
  const mod = await WebAssembly.compile(bin);
  engine = await startWorker(mod).catch(() => null);
  if (!engine) {
    const inst = await WebAssembly.instantiate(mod, {});
    engine = { call: async (op, bytes, opts) => seatplanCall(inst.exports, op, bytes, opts) };
  }
  return engine;
}
function startWorker(mod) {
  return new Promise((resolve, reject) => {
    const src = seatplanCall.toString() + `
let ex = null;
onmessage = async (e) => {
  const m = e.data;
  if (m.module) {
    try { ex = (await WebAssembly.instantiate(m.module, {})).exports; postMessage({ ready: true }); }
    catch (err) { postMessage({ failed: String(err) }); }
    return;
  }
  try { const r = seatplanCall(ex, m.op, m.bytes, m.opts); postMessage({ id: m.id, meta: r.meta, data: r.data }, [r.data.buffer]); }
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
const SAMPLE = [
  ['김민준', '남', '상'], ['이서연', '여', '중'], ['박지호', '남', '하'], ['최유나', '여', '상'], ['정도윤', '남', '중'], ['강하은', '여', '하'],
  ['조시우', '남', '상'], ['윤지아', '여', '중'], ['장예준', '남', '하'], ['임수아', '여', '상'], ['한주원', '남', '중'], ['오채원', '여', '하'],
  ['서건우', '남', '중'], ['신다은', '여', '상'], ['권현우', '남', '하'], ['황서윤', '여', '중'], ['안우진', '남', '상'], ['송지유', '여', '하'],
  ['류준서', '남', '중'], ['홍하린', '여', '상'], ['전민재', '남', '하'], ['고은서', '여', '중'], ['문태윤', '남', '상'], ['양소율', '여', '하'],
];
const today = () => { const d = new Date(); return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, '0')}-${String(d.getDate()).padStart(2, '0')}`; };
const newSeed = () => crypto.getRandomValues(new Uint32Array(1))[0];
const S = {
  students: [], mode: 'seats', layout: { rows: 5, cols: 6, pair: 2, empty: [] }, desk: 'top',
  gby: 'count', gcount: 6, gsize: 4, rules: [], previous: [], avoid: 'hard',
  gender: true, level: false, fill: true, seed: newSeed(), effort: 0,
  result: null, edited: false, ruleMap: [], picked: null, titleAuto: true,
};
const LEVEL_ORDER = ['상', '중상', '중', '중하', '하'];
const byLevel = (a, b) => { const i = LEVEL_ORDER.indexOf(a[0]), j = LEVEL_ORDER.indexOf(b[0]); return (i < 0 ? 99 : i) - (j < 0 ? 99 : j) || String(a[0]).localeCompare(String(b[0]), 'ko'); };
const RULES = {
  seats: [['apart', '떨어뜨리기'], ['together', '짝으로'], ['front', '앞쪽 줄에'], ['seat', '자리 고정']],
  groups: [['apart', '다른 모둠으로'], ['together', '같은 모둠으로'], ['group', '모둠 고정']],
};
const fits = (r, mode) => RULES[mode].some(([t]) => t === r.type);
const who = (i) => { const s = S.students[i]; return s ? s.name : '?'; };
const whoNo = (i) => { const s = S.students[i]; return s ? (s.number ? `${s.number} ${s.name}` : s.name) : '?'; };
const togetherWord = () => S.mode === 'groups' ? '같은 모둠' : S.layout.pair >= 2 ? '짝' : '옆자리';

function ruleText(r) {
  switch (r.type) {
    case 'apart': return `${who(r.a)}·${who(r.b)} ${S.mode === 'groups' ? '다른 모둠으로' : '떨어뜨리기'}`;
    case 'together': return `${who(r.a)}·${who(r.b)} ${S.mode === 'groups' ? '같은 모둠으로' : S.layout.pair >= 2 ? '짝으로' : '옆자리로'}`;
    case 'front': return `${who(r.student)} 앞쪽 ${r.rows}줄 안`;
    case 'seat': return `${who(r.student)} ${r.row + 1}줄 ${r.col + 1}번째 칸`;
    case 'group': return `${who(r.student)} ${r.group + 1}모둠`;
  }
  return '';
}

function groupSizes() {
  const n = S.students.length;
  const g = S.gby === 'count' ? Math.max(1, Math.min(n, S.gcount | 0)) : Math.max(1, Math.ceil(n / Math.max(1, S.gsize | 0)));
  const q = Math.floor(n / g), r = n % g;
  return Array.from({ length: g }, (_, i) => q + (i < r ? 1 : 0));
}

function problem() {
  S.ruleMap = [];
  const rules = [];
  S.rules.forEach((r, i) => { if (fits(r, S.mode)) { S.ruleMap.push(i); rules.push(r); } });
  const p = {
    mode: S.mode,
    students: S.students,
    rules,
    balance: { gender: S.gender, level: S.level },
    previous: S.previous.map((x) => ({ label: x.label, mode: x.mode, pairs: x.pairs })),
    avoid_previous: S.avoid,
    seed: S.seed,
  };
  if (S.mode === 'seats') { p.layout = { rows: S.layout.rows, cols: S.layout.cols, pair: S.layout.pair, empty: S.layout.empty }; p.fill_front = S.fill; }
  else p.groups = { sizes: groupSizes() };
  if (S.effort) p.effort = S.effort;
  return p;
}

// ---- step 1: the class list
function setStudents(list, note) {
  S.students = list.map((s) => ({ name: String(s.name || '').trim(), number: String(s.number || ''), gender: s.gender || '', level: s.level || '' })).filter((s) => s.name);
  S.rules = [];
  S.result = null;
  const n = S.students.length;
  S.layout.cols = S.layout.pair === 3 ? 6 : 6;
  S.layout.rows = Math.max(1, Math.ceil(n / S.layout.cols));
  S.layout.empty = [];
  $('rows').value = S.layout.rows; $('cols').value = S.layout.cols;
  S.gcount = Math.max(1, Math.round(n / 4)); $('gcount').value = S.gcount;
  $('roster-status').className = 'status';
  $('roster-status').textContent = note || '';
  $('out').hidden = true;
  renderAll();
}
function renderRoster() {
  const n = S.students.length;
  $('roster-box').hidden = n === 0;
  for (const id of ['step-shape', 'step-rules']) $(id).hidden = n === 0;
  if (!n) return;
  const boys = S.students.filter((s) => s.gender === '남').length, girls = S.students.filter((s) => s.gender === '여').length;
  const levels = {};
  for (const s of S.students) if (s.level) levels[s.level] = (levels[s.level] || 0) + 1;
  const lv = Object.entries(levels).sort(byLevel).map(([k, v]) => `${k} ${v}`).join(' · ');
  $('roster-summary').innerHTML = `학생 ${n}명` + (boys + girls ? ` · 남 ${boys} · 여 ${girls}` : '') + (lv ? ` · 수준 ${esc(lv)}` : '') +
    (boys + girls === 0 ? '<span class="w">성별이 없어서 남녀 고르게는 쓰지 않아요 (명단 보기·고치기에서 넣을 수 있어요)</span>' : '');
  $('roster-rows').innerHTML = S.students.map((s, i) => `<tr data-i="${i}">
    <td><input data-k="number" value="${esc(s.number)}" aria-label="번호"></td>
    <td><input data-k="name" value="${esc(s.name)}" aria-label="이름"></td>
    <td><select data-k="gender" aria-label="성별">${['', '남', '여'].map((g) => `<option${g === s.gender ? ' selected' : ''}>${g}</option>`).join('')}${s.gender && s.gender !== '남' && s.gender !== '여' ? `<option selected>${esc(s.gender)}</option>` : ''}</select></td>
    <td><input data-k="level" value="${esc(s.level)}" aria-label="수준"></td>
    <td><button type="button" class="x" data-del="${i}" aria-label="${esc(s.name)} 빼기">✕</button></td></tr>`).join('');
}
function removeStudent(i) {
  S.students.splice(i, 1);
  const fix = (x) => (x > i ? x - 1 : x);
  S.rules = S.rules.filter((r) => r.a !== i && r.b !== i && r.student !== i).map((r) => {
    const q = { ...r };
    for (const k of ['a', 'b', 'student']) if (q[k] !== undefined) q[k] = fix(q[k]);
    return q;
  });
  S.result = null; $('out').hidden = true;
  renderAll();
}

async function takeFile(file) {
  const st = $('roster-status');
  st.className = 'status';
  st.textContent = '읽는 중…';
  try {
    const bytes = new Uint8Array(await file.arrayBuffer());
    const head = new TextDecoder().decode(bytes.subarray(0, 64));
    if (/^\s*\{/.test(head.replace(/^﻿/, ''))) {
      await takeRecord(bytes, true);
      return;
    }
    const { meta } = await call('roster', bytes);
    const notes = meta.warnings || [];
    setStudents(meta.students, `${file.name}에서 ${meta.students.length}명을 읽었어요` + (meta.sheet ? ` (시트 '${meta.sheet}')` : '') + (notes.length ? '. ' + notes.join('. ') : ''));
  } catch (e) {
    st.className = 'status err';
    st.textContent = `읽지 못했어요: ${e.message || e}`;
  }
}

// a record file: as "last time" (and, dropped in step 1, also the class, room and rules)
async function takeRecord(bytes, setup) {
  const { meta } = await call('load', bytes);
  const label = meta.title || meta.saved || '지난번 배치';
  const p = meta.problem || {};
  if (setup) {
    setStudents(p.students || [], '');
    S.mode = p.mode === 'groups' ? 'groups' : 'seats';
    if (p.layout) S.layout = { rows: p.layout.rows || 5, cols: p.layout.cols || 6, pair: p.layout.pair || 2, empty: p.layout.empty || [] };
    if (p.groups && p.groups.sizes) { S.gby = 'count'; S.gcount = p.groups.sizes.length; }
    S.rules = (p.rules || []).slice();
    if (p.balance) { S.gender = !!p.balance.gender; S.level = !!p.balance.level; }
    if (p.fill_front === false) S.fill = false;
    if (p.avoid_previous) S.avoid = p.avoid_previous;
    $('rows').value = S.layout.rows; $('cols').value = S.layout.cols; $('pair').value = String(S.layout.pair); $('gcount').value = S.gcount;
  }
  S.previous = S.previous.filter((x) => x.label !== label);
  S.previous.push({ label, mode: meta.mode, pairs: meta.pairs || [] });
  renderAll();
  if (setup) {
    $('roster-status').textContent = `'${label}' 기록을 불러왔어요: 명단 ${S.students.length}명, 조건 ${S.rules.length}개. 이 배치는 '지난번 배치'에 넣었어요`;
  }
}

// ---- step 2: the room or the groups
function displayOrder() {
  const { rows, cols } = S.layout;
  const top = S.desk === 'top';
  return {
    rows: Array.from({ length: rows }, (_, i) => (top ? i : rows - 1 - i)),
    cols: Array.from({ length: cols }, (_, i) => (top ? i : cols - 1 - i)),
  };
}
const isEmpty = (r, c) => S.layout.empty.some(([a, b]) => a === r && b === c);
// draw the room into `el`: cell(r, c) gives the seat's HTML
function drawRoom(el, cell, editor) {
  const { rows, cols } = displayOrder();
  const pair = S.layout.pair;
  const tracks = ['auto'];
  const colTrack = [];
  cols.forEach((c, k) => {
    colTrack.push(tracks.length + 1);
    tracks.push('auto');
    if (k < cols.length - 1 && Math.floor(c / pair) !== Math.floor(cols[k + 1] / pair)) tracks.push('18px');
  });
  el.style.gridTemplateColumns = tracks.join(' ');
  let h = '';
  const desk = `<div class="deskbar" style="grid-row:${S.desk === 'top' ? 1 : rows.length + 2}">교탁</div>`;
  const head = editor ? cols.map((c, k) => `<div class="colno" style="grid-row:${S.desk === 'top' ? 2 : rows.length + 1};grid-column:${colTrack[k]}">${c + 1}</div>`).join('') : '';
  rows.forEach((r, i) => {
    const gr = (S.desk === 'top' ? 2 : 1) + i + (editor && S.desk === 'top' ? 1 : 0);
    h += `<div class="rowno" style="grid-row:${gr};grid-column:1">${r + 1}줄</div>`;
    cols.forEach((c, k) => { h += cell(r, c).replace('<button', `<button style="grid-row:${gr};grid-column:${colTrack[k]}"`); });
  });
  el.innerHTML = desk + head + h;
}
function renderShape() {
  for (const b of document.querySelectorAll('[data-mode]')) b.setAttribute('aria-checked', String(b.dataset.mode === S.mode));
  for (const b of document.querySelectorAll('[data-desk]')) b.setAttribute('aria-checked', String(b.dataset.desk === S.desk));
  $('shape-seats').hidden = S.mode !== 'seats';
  $('shape-groups').hidden = S.mode !== 'groups';
  $('go').textContent = S.mode === 'seats' ? '자리 배치하기' : '모둠 나누기';
  const n = S.students.length;
  if (S.mode === 'seats') {
    drawRoom($('room-editor'), (r, c) => `<button type="button" class="seat${isEmpty(r, c) ? ' off' : ''}" data-r="${r}" data-c="${c}" aria-label="${r + 1}줄 ${c + 1}번째 칸${isEmpty(r, c) ? ' (쓰지 않음)' : ''}">${isEmpty(r, c) ? '—' : `${r + 1}-${c + 1}`}</button>`, true);
    const seats = S.layout.rows * S.layout.cols - S.layout.empty.length;
    $('room-count').innerHTML = seats >= n ? `자리 ${seats}개 · 학생 ${n}명${seats > n ? ` · 빈자리 ${seats - n}개` : ''}` : `<b style="color:var(--bad)">자리 ${seats}개로는 학생 ${n}명이 모두 앉을 수 없어요. 줄이나 칸을 늘려 주세요</b>`;
  } else {
    const sizes = groupSizes();
    const lo = Math.min(...sizes), hi = Math.max(...sizes);
    $('group-count').textContent = `${lo === hi ? lo : `${lo}~${hi}`}명씩 ${sizes.length}모둠 (학생 ${n}명)`;
  }
}

// ---- step 3: rules and options
function studentOptions() {
  return S.students.map((s, i) => `<option value="${i}">${esc(s.number ? `${s.number} ${s.name}` : s.name)}</option>`).join('');
}
function renderRuleForm() {
  const t = $('r-type');
  const cur = t.value;
  t.innerHTML = RULES[S.mode].map(([k, v]) => `<option value="${k}">${k === 'together' && S.mode === 'seats' && S.layout.pair < 2 ? '옆자리로' : v}</option>`).join('');
  if (RULES[S.mode].some(([k]) => k === cur)) t.value = cur;
  const keepA = $('r-a').value, keepB = $('r-b').value;
  $('r-a').innerHTML = studentOptions();
  $('r-b').innerHTML = studentOptions();
  if (keepA) $('r-a').value = keepA;
  $('r-b').value = keepB || (S.students.length > 1 ? '1' : '0');
  $('r-rows').innerHTML = Array.from({ length: S.layout.rows }, (_, i) => `<option value="${i + 1}">${i + 1}</option>`).join('');
  $('r-row').innerHTML = Array.from({ length: S.layout.rows }, (_, i) => `<option value="${i}">${i + 1}</option>`).join('');
  $('r-col').innerHTML = Array.from({ length: S.layout.cols }, (_, i) => `<option value="${i}">${i + 1}</option>`).join('');
  $('r-group').innerHTML = groupSizes().map((_, i) => `<option value="${i}">${i + 1}</option>`).join('');
  const ty = t.value;
  $('r-b-wrap').hidden = !(ty === 'apart' || ty === 'together');
  $('r-rows-wrap').hidden = ty !== 'front';
  $('r-seat-wrap').hidden = ty !== 'seat';
  $('r-group-wrap').hidden = ty !== 'group';
}
function renderRules(clash) {
  const items = [];
  S.rules.forEach((r, i) => {
    if (!fits(r, S.mode)) return;
    items.push(`<li class="${clash && clash.has(i) ? 'clash' : ''}">${esc(ruleText(r))}<button type="button" class="x" data-rule="${i}" aria-label="${esc(ruleText(r))} 지우기">✕</button></li>`);
  });
  $('rules').innerHTML = items.join('');
  $('o-gender-t').textContent = S.mode === 'seats' ? (S.layout.pair >= 2 ? '짝은 남녀로' : '옆자리는 남녀로') : '모둠마다 남녀 고르게';
  $('o-level-t').textContent = S.mode === 'seats' ? (S.layout.pair >= 2 ? '짝은 수준이 다르게' : '옆자리는 수준이 다르게') : '모둠마다 수준 고르게';
  $('o-gender').checked = S.gender; $('o-level').checked = S.level; $('o-fill').checked = S.fill;
  for (const el of document.querySelectorAll('.seats-only')) el.hidden = S.mode !== 'seats';
  for (const el of document.querySelectorAll('.pair-word')) el.textContent = togetherWord();
  $('prev-list').innerHTML = S.previous.map((p, i) => `<li><span>${esc(p.label)} · ${p.mode === 'groups' ? '모둠' : '자리'} · 함께였던 ${p.pairs.length}쌍${p.mode && p.mode !== S.mode ? ' <span class="hint">(다른 종류라 이번엔 안 써요)</span>' : ''}</span><button type="button" class="x" data-prev="${i}" aria-label="${esc(p.label)} 빼기">✕</button></li>`).join('');
  for (const b of document.querySelectorAll('[data-avoid]')) b.setAttribute('aria-checked', String(b.dataset.avoid === S.avoid));
}
function renderAll(clash) {
  renderRoster();
  if (!S.students.length) return;
  renderShape();
  renderRuleForm();
  renderRules(clash);
}

// ---- solving
let lastMs = 0;
async function solve() {
  const st = $('status'), go = $('go');
  st.className = 'status';
  st.textContent = '찾는 중…';
  go.disabled = true; $('shuffle').disabled = true;
  try {
    const t = performance.now();
    const { meta } = await call('solve', problem());
    lastMs = performance.now() - t;
    S.result = meta;
    $('out').dataset.runs = String((+$('out').dataset.runs || 0) + 1);
    S.edited = false;
    S.picked = null;
    st.textContent = '';
    renderResult();
    $('out').scrollIntoView({ behavior: 'smooth', block: 'start' });
  } catch (e) {
    st.className = 'status err';
    st.textContent = `찾지 못했어요: ${e.message || e}`;
  } finally { go.disabled = false; $('shuffle').disabled = false; }
}

function hardCount(m) { return (m.checks || []).filter((c) => c.kind !== 'previous' || S.avoid === 'hard').length; }
function renderResult() {
  const m = S.result;
  if (!m) return;
  $('out').hidden = false;
  const facts = [];
  let clash = null;
  $('more').hidden = true;
  $('actions').hidden = m.status !== 'placed';
  $('chart').hidden = true; $('cards').hidden = true;
  $('swap-hint').textContent = '';
  if (m.status === 'placed' || m.status === 'error') {
    const n = hardCount(m), kept = (m.checks || []).filter((c) => c.ok && (c.kind !== 'previous' || S.avoid === 'hard')).length;
    $('headline').textContent = m.status === 'error' ? m.error
      : S.edited ? (m.hard_ok ? `손으로 바꾼 배치예요. 조건 ${n}개를 모두 지켜요` : `손으로 바꾼 배치예요. 조건 ${n}개 중 ${kept}개를 지켜요`)
      : n ? `조건 ${n}개를 모두 지킨 배치예요` : '골고루 섞은 배치예요';
    for (const c of m.checks || []) {
      const soft = c.kind === 'previous' && S.avoid !== 'hard';
      if (soft && c.ok) continue;
      facts.push(`<li class="${c.ok ? 'ok' : soft ? 'info' : 'bad'}"><span class="mk">${c.ok ? '✓' : soft ? '·' : '✗'}</span><span>${esc(c.label)}${soft ? ' (되도록 — 이번엔 피하지 못했어요)' : ''}</span></li>`);
    }
    if (S.avoid === 'soft' && m.checks) {
      const prev = m.checks.filter((c) => c.kind === 'previous');
      if (prev.length) facts.push(`<li class="${m.repeats ? 'info' : 'ok'}"><span class="mk">${m.repeats ? '·' : '✓'}</span><span>지난번과 같은 ${togetherWord()} ${prev.length}쌍 가운데 ${m.repeats ? `${m.repeats}쌍이 다시 함께예요` : '다시 만난 쌍이 없어요'}</span></li>`);
    }
    facts.push(...balanceFacts(m));
    if (m.optimal === false && !S.edited) {
      facts.push('<li class="info"><span class="mk">·</span><span>되도록 맞추기는 정해 둔 시간 안에 찾은 가장 나은 배치예요 (이보다 나은 배치가 없는지까지는 확인하지 못했어요)</span></li>');
      $('more').hidden = false;
    }
    for (const w of m.warnings || []) facts.push(`<li class="info"><span class="mk">·</span><span>${esc(w)}</span></li>`);
    if (S.mode === 'seats') { $('chart').hidden = false; renderChart(m); } else { $('cards').hidden = false; renderCards(m); }
    $('swap-hint').textContent = S.mode === 'seats' ? '두 자리를 차례로 누르면 서로 바꿔요 (빈자리로 옮길 수도 있어요). 바꾸면 조건을 다시 확인해요.' : '두 학생을 차례로 누르면 모둠을 서로 바꿔요. 바꾸면 조건을 다시 확인해요.';
    if (S.titleAuto || !$('title').value) { $('title').value = `${S.mode === 'seats' ? '자리 배치' : '모둠 편성'} ${today()}`; S.titleAuto = true; }
  } else if (m.status === 'conflict') {
    const c = m.conflict;
    $('headline').textContent = c.rules.length ? '이 조건들은 함께 지킬 수 없어요' : '이대로는 배치할 수 없어요';
    if (c.reason) facts.push(`<li class="bad"><span class="mk">!</span><span>${esc(c.reason)}</span></li>`);
    clash = new Set();
    c.rules.forEach((o, k) => {
      let btn = '';
      if (o.kind === 'rule') { const i = S.ruleMap[o.index]; clash.add(i); btn = `<button type="button" class="secondary small-btn" data-drop-rule="${i}">이 조건 빼기</button>`; }
      else if (o.kind === 'previous') btn = '<button type="button" class="secondary small-btn" data-soften="1">지난번은 되도록만</button>';
      else if (o.kind === 'fill') btn = '<button type="button" class="secondary small-btn" data-nofill="1">빈자리 위치 상관없음</button>';
      facts.push(`<li class="bad"><span class="mk">✗</span><span>${esc(o.label)}</span>${btn}</li>`);
    });
    if (c.rules.length > 1 && c.minimal) facts.push('<li class="info"><span class="mk">·</span><span>이 가운데 어느 하나만 빼도 배치할 수 있어요</span></li>');
    for (const w of m.warnings || []) facts.push(`<li class="info"><span class="mk">·</span><span>${esc(w)}</span></li>`);
  } else {
    $('headline').textContent = '정한 시간 안에 배치를 찾지 못했어요';
    facts.push('<li class="info"><span class="mk">·</span><span>조건이 아주 빡빡하면 오래 걸려요. 더 찾아보거나 조건을 조금 줄여 보세요</span></li>');
    $('more').hidden = false;
    $('actions').hidden = false;
  }
  $('facts').innerHTML = facts.join('');
  renderRules(clash);
  renderTech(m);
}

function balanceFacts(m) {
  const out = [];
  const b = m.balance || {};
  const n = S.students.length;
  const count = (k, v) => S.students.filter((s) => s[k] === v).length;
  for (const [k, word] of [['gender', '남녀'], ['level', '수준']]) {
    const x = b[k];
    if (!x) continue;
    if (S.mode === 'seats') {
      if (!x.total) { out.push(`<li class="info"><span class="mk">·</span><span>${word}: 알려진 값이 없거나 한 가지뿐이라 맞출 것이 없어요</span></li>`); continue; }
      const extra = k === 'gender' ? ` (남 ${count('gender', '남')}명 · 여 ${count('gender', '여')}명)` : '';
      out.push(`<li class="${x.good === x.total ? 'ok' : 'info'}"><span class="mk">${x.good === x.total ? '✓' : '·'}</span><span>${S.layout.pair >= 2 ? '짝' : '옆자리'} ${x.total}쌍 중 ${x.good}쌍이 ${k === 'gender' ? '남녀예요' : '서로 다른 수준이에요'}${extra}</span></li>`);
    } else {
      out.push(`<li class="${x.good === x.total ? 'ok' : 'info'}"><span class="mk">${x.good === x.total ? '✓' : '·'}</span><span>${x.total}모둠 중 ${x.good}모둠이 ${word} 고르게 섞였어요</span></li>`);
    }
  }
  return out;
}

function seatHtml(i, r, c) {
  const s = S.students[i];
  const g = s.gender === '남' ? ' boy' : s.gender === '여' ? ' girl' : '';
  const picked = S.picked && S.picked[0] === r && S.picked[1] === c ? ' picked' : '';
  return `<button type="button" class="seat${g}${picked}" data-r="${r}" data-c="${c}" aria-label="${r + 1}줄 ${c + 1}번째 칸: ${esc(whoNo(i))}">` +
    (s.gender === '남' || s.gender === '여' ? `<span class="g">${s.gender}</span>` : '') + (s.level ? `<span class="lv">${esc(s.level)}</span>` : '') +
    `<span><span class="nm">${esc(s.name)}</span>${s.number ? `<span class="no">${esc(s.number)}번</span>` : ''}</span></button>`;
}
function renderChart(m) {
  const at = new Map();
  (m.seats || []).forEach(([r, c], i) => at.set(r + ',' + c, i));
  drawRoom($('chart'), (r, c) => {
    if (isEmpty(r, c)) return `<button type="button" class="seat off" tabindex="-1" aria-hidden="true" disabled></button>`;
    const i = at.get(r + ',' + c);
    if (i === undefined) {
      const picked = S.picked && S.picked[0] === r && S.picked[1] === c ? ' picked' : '';
      return `<button type="button" class="seat empty${picked}" data-r="${r}" data-c="${c}" aria-label="${r + 1}줄 ${c + 1}번째 칸: 빈자리"></button>`;
    }
    return seatHtml(i, r, c);
  }, false);
  $('print-title').textContent = $('title').value;
}
function renderCards(m) {
  const sizes = m.group_sizes || groupSizes();
  const html = sizes.map((_, g) => {
    const members = (m.groups || []).map((x, i) => [x, i]).filter(([x]) => x === g).map(([, i]) => i);
    const boys = members.filter((i) => S.students[i].gender === '남').length, girls = members.filter((i) => S.students[i].gender === '여').length;
    const lv = {};
    for (const i of members) if (S.students[i].level) lv[S.students[i].level] = (lv[S.students[i].level] || 0) + 1;
    const mix = [boys + girls ? `남 ${boys} · 여 ${girls}` : '', Object.keys(lv).length ? Object.entries(lv).sort(byLevel).map(([k, v]) => `${k} ${v}`).join(' · ') : ''].filter(Boolean).join(' / ');
    return `<div class="card"><h3>${g + 1}모둠 <small>${members.length}명</small></h3><ul>` +
      members.map((i) => {
        const s = S.students[i];
        const cls = s.gender === '남' ? ' boy' : s.gender === '여' ? ' girl' : '';
        const picked = S.picked === i ? ' picked' : '';
        return `<li><button type="button" class="member${cls}${picked}" data-i="${i}"><span>${s.number ? `<span class="tag">${esc(s.number)}</span> ` : ''}${esc(s.name)}</span><span class="tag"><span class="gm">${esc(s.gender)}</span>${s.level ? ' ' + esc(s.level) : ''}</span></button></li>`;
      }).join('') + `</ul>${mix ? `<p class="mix">${esc(mix)}</p>` : ''}</div>`;
  }).join('');
  $('cards').innerHTML = html;
  $('print-title').textContent = $('title').value;
}
function renderTech(m) {
  const s = m.stats || {};
  const parts = [];
  parts.push(`<p>섞기 번호 ${m.seed} — 같은 명단·조건·번호면 언제나 같은 배치가 나와요. 걸린 시간 ${num(Math.round(lastMs))} ms.</p>`);
  if (s.vars) parts.push(`<p>조건을 참·거짓 변수 ${num(s.vars)}개, 절 ${num(s.clauses)}개(되도록 맞추기 ${num(s.soft)}개)로 바꿔 SAT 풀이기(satkit)로 풀었어요. 충돌 ${num(s.conflicts)}번, 풀이 ${num(s.sat_calls)}번.</p>`);
  if (m.status === 'placed') parts.push(`<p>나온 배치는 풀이기와 따로 만든 검사기가 자리·모둠을 하나하나 읽어 모든 조건을 다시 확인했어요.${m.optimal === true ? ' 되도록 맞추기는 더 나은 배치가 없음을 확인했어요.' : ''}</p>`);
  if (m.status === 'conflict' && m.conflict.proof) {
    const p = m.conflict.proof;
    parts.push(`<p>함께 지킬 수 없다는 증명(DRAT, 추론 ${num(p.lemmas)}단계, ${num(p.bytes)}바이트)을 따로 된 검사기로 처음부터 다시 따라가 ${p.verified ? '<b>확인했어요</b>' : '확인하지 못했어요'}. ${m.conflict.minimal ? '조건을 하나씩 빼 보며 모두 꼭 필요한 조건인지도 확인했어요.' : ''}</p>`);
  } else if (m.status === 'conflict' && m.conflict.reason) {
    parts.push('<p>수를 세어 바로 알 수 있는 충돌이라 풀이기 없이 판단했어요 (자리·학생 짝짓기로 확인).</p>');
  }
  $('tech').innerHTML = parts.join('');
}

// hand edits: swap two seats (or move to an empty one), or two students between groups
async function recheck() {
  const m = S.result;
  const result = S.mode === 'seats' ? { seats: m.seats } : { groups: m.groups };
  try {
    const { meta } = await call('check', { problem: problem(), result });
    Object.assign(m, { checks: meta.checks, balance: meta.balance, repeats: meta.repeats, hard_ok: meta.hard_ok, optimal: null });
  } catch (e) { $('save-status').textContent = String(e.message || e); }
  S.edited = true;
  renderResult();
}
$('chart').addEventListener('click', (e) => {
  const b = e.target.closest('.seat[data-r]');
  if (!b || !S.result) return;
  const r = +b.dataset.r, c = +b.dataset.c;
  if (!S.picked) { S.picked = [r, c]; renderChart(S.result); return; }
  const [r0, c0] = S.picked;
  S.picked = null;
  if (r0 === r && c0 === c) { renderChart(S.result); return; }
  const seats = S.result.seats;
  const i = seats.findIndex(([a, d]) => a === r0 && d === c0), j = seats.findIndex(([a, d]) => a === r && d === c);
  if (i < 0 && j < 0) { renderChart(S.result); return; }
  if (i >= 0) seats[i] = [r, c];
  if (j >= 0) seats[j] = [r0, c0];
  recheck();
});
$('cards').addEventListener('click', (e) => {
  const b = e.target.closest('.member');
  if (!b || !S.result) return;
  const i = +b.dataset.i;
  if (S.picked === null) { S.picked = i; renderCards(S.result); return; }
  const j = S.picked;
  S.picked = null;
  const g = S.result.groups;
  if (i === j || g[i] === g[j]) { renderCards(S.result); return; }
  [g[i], g[j]] = [g[j], g[i]];
  recheck();
});

async function saveAs(op) {
  const st = $('save-status');
  st.className = 'status';
  const m = S.result;
  const result = S.mode === 'seats' ? { seats: m.seats } : { groups: m.groups };
  try {
    const { meta, data } = await call(op, { problem: problem(), result, title: $('title').value, desk: S.desk, saved: today() });
    await save(meta.filename, data, meta.mime);
    st.textContent = `저장했어요: ${meta.filename}` + (op === 'record' ? ' — 다음에 이 파일을 넣으면 같은 명단·조건으로 시작하고, 이번 짝과 겹치지 않게 할 수 있어요' : '');
  } catch (e) {
    st.className = 'status err';
    st.textContent = e && e.code === 'declined' ? '저장을 취소했어요' : `저장하지 못했어요: ${e.message || e.code || e}`;
  }
}

// ---- events
const drop = $('drop');
drop.addEventListener('dragover', (e) => { e.preventDefault(); drop.classList.add('over'); });
drop.addEventListener('dragleave', () => drop.classList.remove('over'));
drop.addEventListener('drop', (e) => { e.preventDefault(); drop.classList.remove('over'); if (e.dataTransfer.files[0]) takeFile(e.dataTransfer.files[0]); });
$('in').addEventListener('change', (e) => { if (e.target.files[0]) takeFile(e.target.files[0]); e.target.value = ''; });
$('paste-open').addEventListener('click', () => { $('paste-box').hidden = !$('paste-box').hidden; if (!$('paste-box').hidden) $('paste').focus(); });
$('paste-go').addEventListener('click', async () => {
  const text = $('paste').value;
  if (!text.trim()) return;
  try {
    const { meta } = await call('roster', text);
    setStudents(meta.students, `붙여넣은 명단에서 ${meta.students.length}명을 읽었어요` + ((meta.warnings || []).length ? '. ' + meta.warnings.join('. ') : ''));
  } catch (e) { $('roster-status').className = 'status err'; $('roster-status').textContent = `읽지 못했어요: ${e.message || e}`; }
});
$('sample').addEventListener('click', () => {
  setStudents(SAMPLE.map(([name, gender, level], i) => ({ name, number: String(i + 1), gender, level })), '예시 명단 24명이에요 (이름은 지어낸 것)');
  S.rules = [{ type: 'apart', a: 0, b: 2 }, { type: 'front', student: 4, rows: 2 }, { type: 'together', a: 1, b: 3 }];
  S.gender = true;
  renderAll();
});
$('roster-rows').addEventListener('change', (e) => {
  const tr = e.target.closest('tr[data-i]');
  if (!tr || !e.target.dataset.k) return;
  const i = +tr.dataset.i;
  S.students[i][e.target.dataset.k] = e.target.value.trim();
  if (!S.students[i].name) { removeStudent(i); return; }
  S.result = null; $('out').hidden = true;
  renderRoster(); renderRuleForm(); renderRules();
});
$('roster-rows').addEventListener('click', (e) => { const b = e.target.closest('[data-del]'); if (b) removeStudent(+b.dataset.del); });
$('add-student').addEventListener('click', () => { S.students.push({ name: `학생 ${S.students.length + 1}`, number: '', gender: '', level: '' }); renderAll(); });
for (const b of document.querySelectorAll('[data-mode]')) b.addEventListener('click', () => { S.mode = b.dataset.mode; S.result = null; $('out').hidden = true; renderAll(); });
for (const b of document.querySelectorAll('[data-desk]')) b.addEventListener('click', () => { S.desk = b.dataset.desk; renderShape(); if (S.result && S.result.status === 'placed' && S.mode === 'seats') renderChart(S.result); });
for (const b of document.querySelectorAll('[data-avoid]')) b.addEventListener('click', () => { S.avoid = b.dataset.avoid; renderRules(); });
const clamp = (v, lo, hi) => Math.max(lo, Math.min(hi, v | 0));
$('rows').addEventListener('change', (e) => { S.layout.rows = clamp(e.target.value, 1, 30); e.target.value = S.layout.rows; S.layout.empty = S.layout.empty.filter(([r]) => r < S.layout.rows); renderAll(); });
$('cols').addEventListener('change', (e) => { S.layout.cols = clamp(e.target.value, 1, 30); e.target.value = S.layout.cols; S.layout.empty = S.layout.empty.filter(([, c]) => c < S.layout.cols); renderAll(); });
$('pair').addEventListener('change', (e) => { S.layout.pair = +e.target.value; renderAll(); });
$('room-editor').addEventListener('click', (e) => {
  const b = e.target.closest('.seat[data-r]');
  if (!b) return;
  const r = +b.dataset.r, c = +b.dataset.c;
  S.layout.empty = isEmpty(r, c) ? S.layout.empty.filter(([a, d]) => a !== r || d !== c) : [...S.layout.empty, [r, c]];
  renderShape();
});
for (const el of document.querySelectorAll('input[name=gby]')) el.addEventListener('change', () => { S.gby = document.querySelector('input[name=gby]:checked').value; renderAll(); });
$('gcount').addEventListener('change', (e) => { S.gcount = clamp(e.target.value, 1, 60); e.target.value = S.gcount; S.gby = 'count'; document.querySelector('input[name=gby][value=count]').checked = true; renderAll(); });
$('gsize').addEventListener('change', (e) => { S.gsize = clamp(e.target.value, 1, 60); e.target.value = S.gsize; S.gby = 'size'; document.querySelector('input[name=gby][value=size]').checked = true; renderAll(); });
$('r-type').addEventListener('change', renderRuleForm);
$('r-add').addEventListener('click', () => {
  const t = $('r-type').value, a = +$('r-a').value;
  let r;
  if (t === 'apart' || t === 'together') {
    const b = +$('r-b').value;
    if (a === b) { $('status').className = 'status err'; $('status').textContent = '서로 다른 두 학생을 골라 주세요'; return; }
    r = { type: t, a, b };
  } else if (t === 'front') r = { type: t, student: a, rows: +$('r-rows').value };
  else if (t === 'seat') r = { type: t, student: a, row: +$('r-row').value, col: +$('r-col').value };
  else r = { type: t, student: a, group: +$('r-group').value };
  $('status').textContent = '';
  if (!S.rules.some((x) => JSON.stringify(x) === JSON.stringify(r))) S.rules.push(r);
  renderRules();
});
$('rules').addEventListener('click', (e) => { const b = e.target.closest('[data-rule]'); if (b) { S.rules.splice(+b.dataset.rule, 1); renderRules(); } });
$('prev-list').addEventListener('click', (e) => { const b = e.target.closest('[data-prev]'); if (b) { S.previous.splice(+b.dataset.prev, 1); renderRules(); } });
$('prev-in').addEventListener('change', async (e) => {
  for (const f of e.target.files) {
    try { await takeRecord(new Uint8Array(await f.arrayBuffer()), false); }
    catch (err) { $('status').className = 'status err'; $('status').textContent = `${f.name}: ${err.message || err}`; }
  }
  e.target.value = '';
});
$('o-gender').addEventListener('change', (e) => { S.gender = e.target.checked; });
$('o-level').addEventListener('change', (e) => { S.level = e.target.checked; });
$('o-fill').addEventListener('change', (e) => { S.fill = e.target.checked; });
$('go').addEventListener('click', () => { S.effort = 0; solve(); });
$('shuffle').addEventListener('click', () => { S.seed = newSeed(); S.effort = 0; solve(); });
$('more').addEventListener('click', () => { S.effort = (S.effort || 300000) * 4; solve(); });
$('facts').addEventListener('click', (e) => {
  const d = e.target.closest('[data-drop-rule]'), s = e.target.closest('[data-soften]'), f = e.target.closest('[data-nofill]');
  if (d) S.rules.splice(+d.dataset.dropRule, 1);
  else if (s) S.avoid = 'soft';
  else if (f) S.fill = false;
  else return;
  renderRules();
  solve();
});
$('print').addEventListener('click', () => { $('print-title').textContent = $('title').value; window.print(); });
$('title').addEventListener('input', () => { S.titleAuto = false; $('print-title').textContent = $('title').value; });
$('get-xlsx').addEventListener('click', () => saveAs('xlsx'));
$('get-record').addEventListener('click', () => saveAs('record'));
document.addEventListener('dragover', (e) => e.preventDefault());
document.addEventListener('drop', (e) => e.preventDefault());
getEngine().catch(() => {});
}
