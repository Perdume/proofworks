{
// The engine (crates/clubassign as WebAssembly, base64, filled in by build.py) runs in a
// Web Worker so a large assignment does not freeze the page; where a worker cannot start,
// it runs here.
const WASM_B64 = '__WASM_B64__';
const $ = (id) => document.getElementById(id);
const esc = (s) => String(s).replace(/[&<>"']/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' })[c]);
const enc = new TextEncoder();
const num = (n) => Number(n).toLocaleString('ko-KR');
const pct = (a, b) => (b ? `${Math.round((a / b) * 1000) / 10}%` : '0%');

let engine = null;
async function getEngine() {
  if (engine) return engine;
  const bin = Uint8Array.from(atob(WASM_B64), (c) => c.charCodeAt(0));
  const mod = await WebAssembly.compile(bin);
  engine = await startWorker(mod).catch(() => null);
  if (!engine) {
    const inst = await WebAssembly.instantiate(mod, {});
    engine = { call: async (op, bytes, opts) => clubassignCall(inst.exports, op, bytes, opts) };
  }
  return engine;
}
function startWorker(mod) {
  return new Promise((resolve, reject) => {
    const src = clubassignCall.toString() + `
let ex = null;
onmessage = async (e) => {
  const m = e.data;
  if (m.module) {
    try { ex = (await WebAssembly.instantiate(m.module, {})).exports; postMessage({ ready: true }); }
    catch (err) { postMessage({ failed: String(err) }); }
    return;
  }
  try { const r = clubassignCall(ex, m.op, m.bytes, m.opts); postMessage({ id: m.id, meta: r.meta, data: r.data }, [r.data.buffer]); }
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

function status(id, text, err) {
  const el = $(id);
  el.textContent = text || '';
  el.classList.toggle('err', !!err);
}

// ---- state
const state = { survey: null, columns: null, separate: [], merges: [], caps: {}, extra: [], fixed: null, forbid: null, inspect: null, problem: null, answer: null, xlsx: null };
const STATUS = { survey: 's-status', caps: 'c-status', fixed: 'f-status', forbid: 'l-status' };
const LABEL = { survey: '희망 조사', caps: '정원 표', fixed: '고정 배정', forbid: '작년 명단' };
// the merge key of crates/clubassign/src/names.rs: NFC, no spaces or separators, ASCII width and case
const keyOf = (s) => String(s).normalize('NFC').replace(/[！-～]/g, (c) => String.fromCharCode(c.charCodeAt(0) - 0xFEE0))
  .replace(/[\s　·ㆍ・\-_.‧•]/g, '').replace(/[A-Z]/g, (c) => c.toLowerCase());
const normName = (s) => String(s).normalize('NFC').replace(/[\s　 ]+/g, ' ').trim();

function sourceWords(m, from) {
  if (m.format === 'xlsx') return `엑셀 '${m.sheet}' 시트`;
  if (from === 'paste') return '붙여 넣은 표';
  if (from === 'sample') return '예시 자료';
  const e = m.encoding === 'utf-8' ? 'UTF-8' : m.encoding ? m.encoding.toUpperCase() : '';
  return m.format === 'lines' ? '한 줄에 하나씩 적은 목록' : `${m.format.toUpperCase()} 파일${e ? ` (${e})` : ''}`;
}

async function loadTable(slot, bytes, from) {
  if (slot === 'verify') { await verifyBytes(bytes); return; }
  status(STATUS[slot], '읽는 중…');
  let m;
  try {
    m = (await call('read', bytes)).meta;
  } catch (e) {
    status(STATUS[slot], `${LABEL[slot]}을(를) 읽지 못했어요: ${e.message}`, true);
    return;
  }
  const where = `${sourceWords(m, from)}에서 ${num(m.rows.length)}줄` + (m.warnings.length ? ` · ${m.warnings.join(' · ')}` : '');
  if (slot === 'survey') {
    state.survey = m.rows;
    state.columns = null;
    state.separate = [];
    state.merges = [];
    state.surveyWhere = where;
    await inspect();
  } else if (slot === 'caps') {
    applyCaps(m.rows, where);
  } else {
    state[slot] = m.rows;
    status(STATUS[slot], `${where}`);
    const clear = document.querySelector(`[data-clear="${slot}"]`);
    if (clear) clear.hidden = false;
  }
}

for (const label of document.querySelectorAll('.drop')) {
  const slot = label.dataset.slot;
  const input = label.querySelector('input[type=file]');
  input.addEventListener('change', async () => {
    const f = input.files[0];
    if (f) await loadTable(slot, new Uint8Array(await f.arrayBuffer()), 'file');
    input.value = '';
  });
  label.addEventListener('dragover', (e) => { e.preventDefault(); label.classList.add('over'); });
  label.addEventListener('dragleave', () => label.classList.remove('over'));
  label.addEventListener('drop', async (e) => {
    e.preventDefault();
    label.classList.remove('over');
    const f = e.dataTransfer.files[0];
    if (f) await loadTable(slot, new Uint8Array(await f.arrayBuffer()), 'file');
  });
}
for (const b of document.querySelectorAll('[data-clear]')) {
  b.addEventListener('click', () => {
    const slot = b.dataset.clear;
    state[slot] = null;
    b.hidden = true;
    status(STATUS[slot], '');
  });
}

// paste dialog
const HINTS = {
  survey: '머리글까지 복사해 붙여 넣으세요. 예) 학번 · 이름 · 1지망 · 2지망 · 3지망',
  caps: '한 줄에 동아리와 정원. 예) 코딩반 · 24',
  fixed: '한 줄에 학번(또는 이름)과 동아리. 예) 10203 · 축구부',
  forbid: '작년 명단: 학번(또는 이름)과 동아리. 예) 20311 · 댄스부',
};
let pasteSlot = null;
for (const b of document.querySelectorAll('[data-paste]')) {
  b.addEventListener('click', () => {
    pasteSlot = b.dataset.paste;
    $('paste-title').textContent = `${LABEL[pasteSlot]} 붙여넣기`;
    $('paste-hint').textContent = HINTS[pasteSlot];
    $('paste-text').value = '';
    $('paste-dlg').showModal();
    $('paste-text').focus();
  });
}
$('paste-dlg').addEventListener('close', async () => {
  if ($('paste-dlg').returnValue !== 'ok' || !pasteSlot) return;
  const text = $('paste-text').value;
  if (text.trim()) await loadTable(pasteSlot, enc.encode(text), 'paste');
});

// ---- 1. survey: columns, clubs
const colLetter = (c) => { let s = ''; c += 1; while (c > 0) { const r = (c - 1) % 26; s = String.fromCharCode(65 + r) + s; c = Math.floor((c - 1) / 26); } return s; };
const ROLES = [['id', '학번'], ['name', '이름'], ['grade', '학년'], ['class', '반'], ['number', '번호']];

async function inspect() {
  if (!state.survey) return;
  let m;
  try {
    m = (await call('inspect', { survey: state.survey, columns: state.columns, separate: state.separate, merges: state.merges })).meta;
  } catch (e) {
    status('s-status', `${state.surveyWhere} · ${e.message}`, true);
    $('cols').hidden = false;
    renderColumns(null);
    for (const id of ['step-caps', 'step-cond', 'step-go']) $(id).hidden = true;
    return;
  }
  state.inspect = m;
  status('s-status', `${state.surveyWhere} · 학생 ${num(m.students)}명 · 동아리 ${num(m.clubs.length)}곳 · 지망 ${m.k}개까지`);
  $('cols').hidden = false;
  renderColumns(m);
  renderMerges(m);
  renderCaps();
  for (const id of ['step-caps', 'step-cond', 'step-go']) $(id).hidden = false;
  $('go').disabled = false;
  $('prio-hint').textContent = m.grades.length
    ? `학년: ${m.grades.join(', ')}학년${m.grade_from === '학번 첫 자리' ? ' (학번 첫 자리로 읽음)' : ''}. 앞 학년의 결과를 먼저 가장 좋게 만들고, 그다음 학년을 봐요`
    : '학년 열이 없어 쓸 수 없어요';
  $('prio-on').disabled = !m.grades.length;
}

function renderColumns(m) {
  const header = state.survey ? (m ? m.header : []) : [];
  const width = Math.max(0, ...(state.survey || []).map((r) => r.length));
  const name = (k) => (k == null ? '' : header.length ? `'${header[k] || colLetter(k)}'` : `${colLetter(k)}열`);
  const c = m ? m.columns : (state.columns || { choices: [], layout: 'ranked' });
  if (m) {
    const who = c.id != null ? `학번 ${name(c.id)}` : m.id_from === '학년·반·번호' ? `학번은 학년·반·번호로 만듦` : '학번 없음(이름으로 구분)';
    const choice = c.layout === 'by-club'
      ? `구글 설문지 순위 문항(동아리별 열 ${c.choices.length}개)`
      : header.length && c.choices.length && /\[/.test(header[c.choices[0]] || '') ? `구글 설문지 순위 문항 ${c.choices.map((k) => `[${(header[k].match(/\[([^\]]+)\]\s*$/) || [])[1] || colLetter(k)}]`).join(' ')}` : `지망 ${c.choices.map(name).join(', ')}`;
    $('cols-summary').innerHTML = `<span>${esc(who)} · 이름 ${esc(c.name != null ? name(c.name) : '없음')}${c.grade != null ? ` · 학년 ${esc(name(c.grade))}` : ''}</span><span class="w">${esc(choice)}</span>`;
  } else {
    $('cols-summary').textContent = '열을 직접 골라 주세요';
    $('cols-edit').open = true;
  }
  const opts = (sel) => `<option value="">(없음)</option>` + Array.from({ length: width }, (_, k) => `<option value="${k}"${sel === k ? ' selected' : ''}>${esc(colLetter(k))}: ${esc(header[k] || '')}</option>`).join('');
  $('cols-grid').innerHTML = ROLES.map(([role, label]) => `<label>${label} <select data-role="${role}">${opts(c[role] ?? null)}</select></label>`).join('');
  if (c.layout === 'by-club') {
    $('choice-grid').innerHTML = `<p>동아리별 순위 문항: ${c.choices.map((k) => esc(header[k] || colLetter(k))).join(', ')}</p><button type="button" class="link" id="to-ranked">지망 열로 직접 고르기</button>`;
  } else {
    $('choice-grid').innerHTML = c.choices.map((k, r) => `<label>${r + 1}지망 <select data-choice="${r}">${opts(k)}</select></label>`).join('') +
      `<button type="button" class="link" id="add-choice">지망 열 더하기</button>`;
  }
  $('cols-hint').textContent = '고르면 바로 다시 읽어요.';
  const current = () => {
    const out = { layout: c.layout, choices: c.choices.slice() };
    for (const [role] of ROLES) out[role] = c[role] ?? null;
    return out;
  };
  for (const s of $('cols-grid').querySelectorAll('select')) {
    s.addEventListener('change', async () => { const x = current(); x[s.dataset.role] = s.value === '' ? null : Number(s.value); state.columns = x; await inspect(); });
  }
  for (const s of $('choice-grid').querySelectorAll('select')) {
    s.addEventListener('change', async () => {
      const x = current();
      if (s.value === '') x.choices.splice(Number(s.dataset.choice), 1); else x.choices[Number(s.dataset.choice)] = Number(s.value);
      state.columns = x;
      await inspect();
    });
  }
  const add = $('add-choice');
  if (add) add.addEventListener('click', async () => {
    const x = current();
    const used = new Set([...x.choices, ...ROLES.map(([r]) => x[r]).filter((v) => v != null)]);
    let k = 0;
    while (k < width && used.has(k)) k++;
    if (k >= width) return;
    x.choices.push(k);
    state.columns = x;
    await inspect();
  });
  const tr = $('to-ranked');
  if (tr) tr.addEventListener('click', () => { const x = current(); x.layout = 'ranked'; x.choices = []; state.columns = x; renderColumns(null); });
  const notes = m ? m.notes : [];
  $('s-notes').innerHTML = notes.map((n) => `<li>${esc(n)}</li>`).join('');
}

function renderMerges(m) {
  const items = [];
  for (const g of m.groups) {
    const others = g.spellings.slice(1).map(([w, n]) => `'${esc(w)}'(${num(n)}명)`).join(', ');
    items.push(`<li><label class="check"><input type="checkbox" data-group="${esc(g.name)}"${g.merged ? ' checked' : ''}> ${others} → <b>'${esc(g.name)}'</b>(${num(g.spellings[0][1])}명) 합치기</label></li>`);
  }
  for (const n of m.near) {
    items.push(`<li><label class="check"><input type="checkbox" data-near-from="${esc(n.from)}" data-near-to="${esc(n.to)}"${n.merged ? ' checked' : ''}> '${esc(n.from)}'(${num(n.counts[0])}명) → <b>'${esc(n.to)}'</b>(${num(n.counts[1])}명) <span class="hint">한 글자 다름 · 같은 동아리면 체크</span></label></li>`);
  }
  $('merge').hidden = !items.length;
  $('merge-list').innerHTML = items.join('');
  for (const cb of $('merge-list').querySelectorAll('input')) {
    cb.addEventListener('change', async () => {
      if (cb.dataset.group) {
        const g = cb.dataset.group;
        state.separate = state.separate.filter((x) => x !== g);
        if (!cb.checked) state.separate.push(g);
      } else {
        const pair = [cb.dataset.nearFrom, cb.dataset.nearTo];
        state.merges = state.merges.filter((x) => !(x[0] === pair[0] && x[1] === pair[1]));
        if (cb.checked) state.merges.push(pair);
      }
      await inspect();
    });
  }
}

// ---- 2. capacities
function clubNames() {
  const names = state.inspect ? state.inspect.clubs.map((c) => c.name) : [];
  for (const e of state.extra) if (!names.includes(e)) names.push(e);
  return names;
}
function renderCaps() {
  const m = state.inspect;
  const rows = m.clubs.map((c) => ({ name: c.name, first: c.first, total: c.total }));
  for (const e of state.extra) if (!rows.some((r) => r.name === e)) rows.push({ name: e, first: 0, total: 0 });
  $('caps').innerHTML = rows.map((r, k) => `<tr><td>${esc(r.name)}${r.total ? '' : ' <span class="hint">(지망 없음)</span>'}</td><td class="r">${num(r.first)}</td><td class="r">${num(r.total)}</td>` +
    `<td class="r"><input type="number" min="0" max="100000" data-cap="${k}" aria-label="${esc(r.name)} 정원" value="${esc(state.caps[r.name] ?? '')}"></td></tr>`).join('');
  for (const inp of $('caps').querySelectorAll('input')) {
    inp.addEventListener('input', () => { state.caps[rows[Number(inp.dataset.cap)].name] = inp.value; capSum(); });
  }
  capSum();
}
function capSum() {
  const names = clubNames();
  let sum = 0, blank = 0;
  for (const n of names) { const v = state.caps[n]; if (v === undefined || v === '') blank++; else sum += Number(v) || 0; }
  const students = state.inspect ? state.inspect.students : 0;
  const el = $('cap-sum');
  let t = `정원 합 ${num(sum)}명 · 학생 ${num(students)}명`;
  if (blank) t += ` · 정원을 채우지 않은 동아리 ${blank}곳`;
  el.classList.toggle('err', !blank && sum < students);
  if (!blank && sum < students) t += ` · 정원 합이 학생 수보다 ${num(students - sum)}명 적어요. 적어도 ${num(students - sum)}명은 배정되지 않아요`;
  el.textContent = t;
}
function applyCaps(rows, where) {
  const names = clubNames();
  const byKey = new Map(names.map((n) => [keyOf(n), n]));
  const isNum = (s) => /^\s*\d+(\.0+)?\s*(명)?\s*$/.test(String(s));
  let start = rows.length && !rows[0].slice(1).some(isNum) ? 1 : 0;
  let matched = 0;
  const extra = [];
  for (const r of rows.slice(start)) {
    const nm = normName(r[0] || '');
    const cell = r.slice(1).find(isNum);
    if (!nm || cell === undefined) continue;
    const club = names.includes(nm) ? nm : byKey.get(keyOf(nm));
    const cap = String(parseInt(cell, 10));
    if (club) { state.caps[club] = cap; matched++; } else { state.caps[nm] = cap; extra.push(nm); }
  }
  for (const e of extra) if (!state.extra.includes(e)) state.extra.push(e);
  status('c-status', `${where} · ${matched}곳 정원을 채웠어요${extra.length ? ` · 지망에 없는 동아리 ${extra.length}곳 추가 (${extra.slice(0, 5).join(', ')})` : ''}`);
  renderCaps();
}
$('cap-all-go').addEventListener('click', () => {
  const v = $('cap-all').value;
  for (const n of clubNames()) state.caps[n] = v;
  renderCaps();
});

// ---- 4. solve
function problem() {
  const caps = clubNames().map((n) => [n, String(state.caps[n] ?? '')]);
  return {
    survey: state.survey, columns: state.columns, separate: state.separate, merges: state.merges,
    caps: [['동아리', '정원'], ...caps], fixed: state.fixed || [], forbid: state.forbid || [],
    priority: $('prio-on').checked ? $('prio').value : '',
    policy: document.querySelector('input[name=policy]:checked').value,
    seed: $('seed').value, title: $('title').value,
  };
}
$('go').addEventListener('click', solve);
async function solve() {
  $('go').disabled = true;
  status('go-status', '배정하는 중…');
  const t0 = performance.now();
  try {
    const p = problem();
    const r = await call('solve', p);
    state.problem = p;
    state.answer = r.meta;
    state.xlsx = null;
    render(r.meta);
    status('go-status', `학생 ${num(r.meta.students)}명 배정을 마쳤어요 (${Math.max(1, Math.round(performance.now() - t0))} ms, 증명서 확인)`);
    $('result').hidden = false;
    $('v-self').hidden = false;
  } catch (e) {
    status('go-status', e.message, true);
  }
  $('go').disabled = false;
}

const RANK_CLASS = ['r1', 'r2', 'r3'];
function segments(m, k) {
  const out = [];
  for (let r = 0; r < Math.min(k, 3); r++) {
    const v = r < 2 || k <= 3 ? m.by_rank[r] || 0 : m.by_rank.slice(2).reduce((a, b) => a + b, 0);
    out.push({ cls: RANK_CLASS[r], label: r === 2 && k > 3 ? '3지망 이하' : `${r + 1}지망`, v });
  }
  if (m.fixed) out.push({ cls: 'fx', label: '고정', v: m.fixed });
  out.push({ cls: 'un', label: '미배정', v: m.unassigned });
  return out;
}

function render(a) {
  const chosen = a.methods.find((m) => m.id === a.policy);
  const n = a.students;
  // unassigned first, in red, with the seats still open to them
  const un = a.unassigned;
  $('unassigned').hidden = !un.length;
  if (un.length) {
    $('unassigned').innerHTML = `<h3>배정되지 않은 학생 ${num(un.length)}명</h3><ul>` + un.slice(0, 200).map((u) =>
      `<li><b>${esc(u.label)}</b> · 지망 ${esc(u.choices.join(', ') || '없음')} <span class="why">${esc(u.why)}</span><br><span class="open">남은 자리: ${u.open.length ? u.open.slice(0, 8).map(([c, l]) => `${esc(c)} ${l}자리`).join(', ') : '없음'}</span></li>`).join('') +
      (un.length > 200 ? `<li>외 ${num(un.length - 200)}명 (엑셀 요약 시트에 모두 있어요)</li>` : '') + '</ul>';
  }
  $('v-none').textContent = num(chosen.unassigned);
  $('c-none').className = 'card ' + (chosen.unassigned ? 'bad' : 'good');
  $('v-first').textContent = `${num(chosen.by_rank[0] || 0)}명`;
  const top = chosen.by_rank.reduce((x, y) => x + y, 0);
  $('k-top').textContent = `1~${a.k}지망`;
  $('v-top').textContent = `${num(top)}명`;
  const bo = a.methods.find((m) => m.id === 'boston');
  const rsd = a.methods.find((m) => m.id === 'rsd');
  $('compare').innerHTML = `같은 추첨으로 <b>1지망 추첨 후 남은 자리</b> 방식이었다면 미배정 <b>${num(bo.unassigned)}명</b>, <b>추첨 순서대로 고르기</b>는 미배정 <b>${num(rsd.unassigned)}명</b>이에요.`;
  // the four methods: one 100% bar each, ranks in one blue ramp, unassigned in red with a texture
  $('methods-sub').textContent = `(학생 ${num(n)}명)`;
  $('methods').setAttribute('aria-label', a.methods.map((m) => `${m.label}: ${segments(m, a.k).map((s) => `${s.label} ${s.v}`).join(', ')}`).join('; '));
  $('methods').innerHTML = a.methods.map((m) => {
    const segs = segments(m, a.k).filter((s) => s.v > 0);
    const bar = segs.map((s) => `<span class="seg-${s.cls}" style="flex:${s.v} 1 0" data-tip="${esc(`${m.label} · ${s.label} ${num(s.v)}명 (${pct(s.v, n)})`)}">${s.v / n >= 0.07 ? num(s.v) : ''}</span>`).join('');
    const mine = m.id === a.policy;
    return `<div class="mrow${mine ? ' mine' : ''}"><span class="ml">${esc(m.label)}${mine ? ' <span class="tag">이 결과</span>' : ''}</span><div class="mbar">${bar}</div><span class="mu${m.unassigned ? ' bad' : ''}">미배정 ${num(m.unassigned)}</span></div>`;
  }).join('');
  const legend = segments(chosen, a.k).filter((s) => s.cls !== 'fx' || a.methods.some((m) => m.fixed));
  $('methods-legend').innerHTML = legend.map((s) => `<li><i class="seg-${s.cls}"></i>${esc(s.label)}</li>`).join('');
  const heads = ['방식', ...Array.from({ length: a.k }, (_, r) => `${r + 1}지망`), '고정', '미배정'];
  $('methods-table').innerHTML = `<thead><tr>${heads.map((h) => `<th>${h}</th>`).join('')}</tr></thead><tbody>` + a.methods.map((m) =>
    `<tr><td>${esc(m.label)}</td>${m.by_rank.map((v) => `<td class="r">${num(v)}</td>`).join('')}<td class="r">${num(m.fixed)}</td><td class="r">${num(m.unassigned)}</td></tr>`).join('') + '</tbody>';
  // clubs: seats taken out of the capacity
  const maxCap = Math.max(1, ...a.places.map((p) => p.cap));
  $('loads').innerHTML = a.places.map((p) => {
    const left = p.cap - p.load;
    return `<div class="lrow" data-tip="${esc(`${p.name} · 정원 ${p.cap}, 배정 ${p.load}, 1지망 ${p.first}, 전체 지망 ${p.total}`)}"><span class="nm">${esc(p.name)}</span>` +
      `<span class="lbar" style="width:${(p.cap / maxCap) * 100}%"><b style="width:${p.cap ? (p.load / p.cap) * 100 : 0}%"></b></span>` +
      `<span class="n">${num(p.load)}/${num(p.cap)}${left > 0 ? ` <em>${num(left)} 남음</em>` : ''}</span></div>`;
  }).join('');
  $('notes').innerHTML = a.notes.map((x) => `<li>${esc(x)}</li>`).join('');
  // every student, the unassigned first
  const hasId = a.rows.some((r) => r.id), hasGrade = a.rows.some((r) => r.grade != null);
  $('head').innerHTML = `<tr><th>순번</th>${hasId ? '<th>학번</th>' : ''}<th>이름</th>${hasGrade ? '<th>학년</th>' : ''}<th>지망</th><th>배정</th><th>지망 결과</th><th>추첨 순번</th></tr>`;
  const order = a.rows.slice().sort((x, y) => (x.club === null) === (y.club === null) ? x.seq - y.seq : x.club === null ? -1 : 1);
  $('rows').innerHTML = order.map((r) => {
    const rk = r.rank === null ? '미배정' : r.rank === 0 ? '고정' : `${r.rank}지망`;
    const find = `${r.id} ${r.name} ${r.club || ''} ${r.choices.join(' ')}`.toLowerCase();
    return `<tr class="${r.club === null ? 'miss' : ''}" data-find="${esc(find)}"><td>${r.seq}</td>${hasId ? `<td>${esc(r.id)}</td>` : ''}<td>${esc(r.name)}</td>${hasGrade ? `<td>${r.grade ?? ''}</td>` : ''}` +
      `<td>${esc(r.choices.join(', '))}</td><td>${esc(r.club || '')}</td><td>${rk}</td><td>${r.draw}</td></tr>`;
  }).join('');
  $('tech-body').innerHTML = `<p>공개 시드: '${esc(a.seed)}' · SHA-256 ${esc(a.seed_sha256)}</p>` +
    `<p>추첨: SHA-256('clubassign/1' + 줄바꿈 + 시드)로 학번 순 명단을 섞어요(drawproof Fisher–Yates). 같은 정책값이면 추첨이 앞선 학생에게 더 앞 지망이 가요.</p>` +
    `<p>정책 비용 ${esc(a.cost)} · 증명서(포텐셜)로 확인함${a.fixed ? ` · 고정 ${a.fixed}명` : ''}${a.forbid ? ` · 작년 동아리 제외 ${a.forbid}쌍` : ''}${a.priority ? ` · 학년 우선 ${esc(a.priority)}` : ''}</p>`;
}

$('filter').addEventListener('input', () => {
  const q = $('filter').value.trim().toLowerCase();
  for (const tr of $('rows').children) tr.hidden = !!q && !tr.dataset.find.includes(q);
});

// tooltips on the bars
const tip = $('tip');
document.addEventListener('pointerover', (e) => {
  const t = e.target.closest && e.target.closest('[data-tip]');
  if (!t) { tip.hidden = true; return; }
  tip.textContent = t.dataset.tip;
  tip.hidden = false;
});
document.addEventListener('pointermove', (e) => {
  if (tip.hidden) return;
  const x = Math.min(e.clientX + 14, window.innerWidth - tip.offsetWidth - 8);
  tip.style.left = `${x}px`;
  tip.style.top = `${e.clientY + 16}px`;
});

// ---- downloads
async function download(op) {
  if (!state.problem) return;
  status('dl-status', '파일을 만드는 중…');
  try {
    const r = await call(op, state.problem);
    if (op === 'xlsx') state.xlsx = r.data.slice();
    await save(r.meta.filename, r.data, r.meta.mime);
    status('dl-status', `${r.meta.filename}을(를) 받았어요`);
  } catch (e) {
    status('dl-status', e.message, true);
  }
}
$('xlsx').addEventListener('click', () => download('xlsx'));
$('hwpx').addEventListener('click', () => download('hwpx'));
$('csv').addEventListener('click', () => download('csv'));

// ---- 6. verify
async function verifyBytes(bytes) {
  const box = $('verdict');
  box.hidden = false;
  box.className = 'verdict';
  box.textContent = '확인하는 중…';
  try {
    const v = (await call('verify', bytes)).meta;
    box.className = 'verdict ' + (v.ok ? 'good' : 'bad');
    let html = `<p><span class="mark" aria-hidden="true">${v.ok ? '✓' : '✗'}</span> ${esc(v.message)}</p>`;
    if (v.changed.length) {
      html += '<ul>' + v.changed.slice(0, 30).map((c) => `<li>${esc(c.label || `순번 ${c.seq}`)}: 파일 ${esc(c.now || '미배정')} · 최선 ${esc(c.best || '미배정')}</li>`).join('') +
        (v.changed.length > 30 ? `<li>외 ${num(v.changed.length - 30)}명</li>` : '') + '</ul>';
    }
    if (v.detail) html += `<p class="detail">검사기: ${esc(v.detail)}</p>`;
    box.innerHTML = html;
  } catch (e) {
    box.className = 'verdict bad';
    box.textContent = `확인하지 못했어요: ${e.message}`;
  }
}
$('v-self').addEventListener('click', async () => {
  if (!state.problem) return;
  if (!state.xlsx) state.xlsx = (await call('xlsx', state.problem)).data.slice();
  await verifyBytes(state.xlsx.slice());
});

// ---- sample: 36 students, 6 clubs, a stray space, one double answer
$('sample').addEventListener('click', async () => {
  const clubs = ['코딩반', '댄스부', '밴드부', '요리반', '축구부', '독서토론반'];
  const fam = '김이박최정강조윤장임한오';
  const given = ['민준', '서연', '도윤', '지우', '하준', '서윤', '은우', '지호', '예준', '수아', '시우', '하은'];
  let s = 7;
  const rnd = (n) => { s = (s * 1103515245 + 12345) % 2147483648; return s % n; };
  const lines = ['타임스탬프,학번,이름,희망 동아리 [1지망],희망 동아리 [2지망],희망 동아리 [3지망]'];
  for (let i = 0; i < 36; i++) {
    const g = 1 + Math.floor(i / 12), c = 1 + Math.floor((i % 12) / 6), no = 1 + (i % 6);
    const pick = [];
    while (pick.length < 3) { const x = [0, 0, 0, 1, 1, 2, 2, 3, 4, 5][rnd(10)]; if (!pick.includes(x)) pick.push(x); }
    const names = pick.map((x) => (i % 9 === 4 && x === 0 ? '코딩 반' : clubs[x]));
    lines.push(`2026. 3. 5. 오후 1:${String(i).padStart(2, '0')}:00,${g}${String(c).padStart(2, '0')}${String(no).padStart(2, '0')},${fam[i % 12]}${given[(i * 5) % 12]},${names.join(',')}`);
  }
  await loadTable('survey', enc.encode(lines.join('\n')), 'sample');
  for (const n of clubNames()) state.caps[n] = '6';
  renderCaps();
  $('seed').value = '2026-03-05 예시';
});
}
