{
// The engine (crates/panelassign as WebAssembly, base64, filled in by build.py) runs in a
// Web Worker so a large assignment does not freeze the page; where a worker cannot start,
// it runs here.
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
    engine = { call: async (op, bytes, opts) => panelassignCall(inst.exports, op, bytes, opts) };
  }
  return engine;
}
function startWorker(mod) {
  return new Promise((resolve, reject) => {
    const src = panelassignCall.toString() + `
let ex = null;
onmessage = async (e) => {
  const m = e.data;
  if (m.module) {
    try { ex = (await WebAssembly.instantiate(m.module, {})).exports; postMessage({ ready: true }); }
    catch (err) { postMessage({ failed: String(err) }); }
    return;
  }
  try { const r = panelassignCall(ex, m.op, m.bytes, m.opts); postMessage({ id: m.id, meta: r.meta, data: r.data }, [r.data.buffer]); }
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

// ---- tables
const state = { applicants: null, reviewers: null, conflicts: null, neighbors: null, requests: null, times: null, panel: null, panelProblem: null, slots: null, slotsProblem: null };
const STATUS = { applicants: 'a-status', reviewers: 'r-status', conflicts: 'c-status', neighbors: 'n-status', requests: 'q-status', times: 't-status' };
const LABEL = { applicants: '지원자 명단', reviewers: '위원 명단', conflicts: '제척 목록', neighbors: '이웃 분야', requests: '신청 표', times: '시간 표' };
const PANEL_SLOTS = ['applicants', 'reviewers', 'conflicts', 'neighbors'];
const source = {};

function sourceWords(m, from) {
  if (m.format === 'xlsx') return `엑셀 '${m.sheet}' 시트`;
  if (from === 'paste') return '붙여 넣은 표';
  if (from === 'sample') return '예시 자료';
  return m.format === 'lines' ? '한 줄에 하나씩 적은 목록' : `${m.format.toUpperCase()} 파일${m.encoding && m.encoding !== 'utf-8' ? ` (${m.encoding})` : ''}`;
}

async function loadTable(slot, bytes, from) {
  status(STATUS[slot], '읽는 중…');
  try {
    const r = await call('read', bytes);
    state[slot] = r.meta.rows;
    source[slot] = `${sourceWords(r.meta, from)}에서 ${num(r.meta.rows.length)}줄` + (r.meta.warnings.length ? ` · ${r.meta.warnings.join(' · ')}` : '');
    status(STATUS[slot], source[slot]);
    const clear = document.querySelector(`[data-clear="${slot}"]`);
    if (clear) clear.hidden = false;
  } catch (e) {
    state[slot] = null;
    status(STATUS[slot], `${LABEL[slot]}을(를) 읽지 못했어요: ${e.message}`, true);
  }
  if (PANEL_SLOTS.includes(slot)) await refreshPanel(); else await refreshSlots();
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
  b.addEventListener('click', async () => {
    const slot = b.dataset.clear;
    state[slot] = null;
    b.hidden = true;
    status(STATUS[slot], '');
    if (PANEL_SLOTS.includes(slot)) await refreshPanel(); else await refreshSlots();
  });
}

// paste dialog
const HINTS = {
  applicants: '머리글까지 복사해 붙여 넣으세요. 예) 수험번호 · 소속 · 분야',
  reviewers: '예) 이름 · 소속 · 분야1 · 분야2 · 분야3 · 정원(빈칸이면 고르게)',
  conflicts: '한 줄에 지원자 번호와 위원 이름 하나씩. 예) A0012 · 김민준',
  neighbors: '한 줄에 분야와 그 이웃 분야. 예) 물리 · 화학',
  requests: '이름과 1~3지망, 또는 이름과 가능한 시간(쉼표로 여러 개)',
  times: '한 줄에 시간 하나(정원은 옆 칸에). 설문지 보기 목록을 그대로 붙여 넣어도 돼요',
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

// ---- tabs
function setMode(mode) {
  for (const b of document.querySelectorAll('[data-mode]')) b.setAttribute('aria-selected', String(b.dataset.mode === mode));
  $('mode-panel').hidden = mode !== 'panel';
  $('mode-slots').hidden = mode !== 'slots';
}
for (const b of document.querySelectorAll('[data-mode]')) b.addEventListener('click', () => setMode(b.dataset.mode));

// ---- 위원 배정
const ROLE = { id: '번호', name: '이름', org: '소속', field: '분야', cap: '정원', applicant: '지원자', reviewer: '위원' };
const colLetter = (c) => { let s = ''; c += 1; while (c > 0) { const r = (c - 1) % 26; s = String.fromCharCode(65 + r) + s; c = Math.floor((c - 1) / 26); } return s; };
function colWords(cols) {
  const seen = new Set();
  return cols.found.filter((f) => { if (f.role === 'field' && seen.has('field')) return false; seen.add(f.role); return true; })
    .map((f) => `${ROLE[f.role] || f.role}: ${cols.header ? `'${f.heading}' 열` : `${colLetter(f.col)}열`}`).join(', ');
}
function panelProblem() {
  return {
    applicants: state.applicants || [], reviewers: state.reviewers || [], conflicts: state.conflicts || [], neighbors: state.neighbors || [],
    per: Math.max(1, Math.min(20, parseInt($('p-per').value, 10) || 3)), same_org: $('p-same').checked, policy: $('p-policy').value,
  };
}
async function refreshPanel() {
  const ready = !!(state.applicants && state.reviewers);
  $('p-go').disabled = !ready;
  if (!ready) return;
  try {
    const m = (await call('panel_inspect', panelProblem())).meta;
    status('a-status', `지원자 ${num(m.applicant_count)}명 · ${colWords(m.columns[0])} · ${source.applicants}`);
    const share = m.auto_caps ? ` · 정원 빈칸 ${num(m.auto_caps)}명은 고르게 나눠요` : '';
    status('r-status', `위원 ${num(m.reviewer_count)}명${share} · 필요한 자리 ${num(m.seats)}, 정원 합 ${num(m.cap_total)} · ${source.reviewers}`, m.cap_total < m.seats);
    if (state.conflicts) status('c-status', `제척 ${num(m.declared_pairs)}쌍을 찾았어요 · ${source.conflicts}`);
    if (state.neighbors) status('n-status', `이웃 분야 ${num(m.neighbor_pairs)}쌍 · ${source.neighbors}`);
    status('p-status', m.notes.length ? '확인해 주세요: ' + m.notes.join(' · ') : '');
  } catch (e) {
    status('p-status', e.message, true);
  }
}
for (const id of ['p-per', 'p-same', 'p-policy']) $(id).addEventListener('change', refreshPanel);

$('p-go').addEventListener('click', async () => {
  const problem = panelProblem();
  $('p-go').disabled = true;
  status('p-status', '배정하는 중…');
  try {
    const t0 = performance.now();
    const r = await call('panel', problem);
    state.panel = r.meta;
    state.panelProblem = problem;
    renderPanel(r.meta);
    const secs = (performance.now() - t0) / 1000;
    status('p-status', `${num(r.meta.applicant_count)}명 배정을 ${secs < 1 ? '1초 안에' : secs.toFixed(1) + '초에'} 끝냈어요` + (r.meta.notes.length ? ' · 확인해 주세요: ' + r.meta.notes.join(' · ') : ''));
    status('p-verify-status', '');
    $('p-result').hidden = false;
    $('p-result').scrollIntoView({ behavior: 'smooth', block: 'start' });
  } catch (e) {
    status('p-status', '배정하지 못했어요: ' + e.message, true);
  } finally {
    $('p-go').disabled = false;
  }
});

function card(id, value, good) {
  const c = $(id);
  c.classList.toggle('good', good === true);
  c.classList.toggle('bad', good === false);
}

function renderPanel(m) {
  const s = m.stats, g = m.greedy;
  $('p-missing').textContent = num(s.missing);
  card('p-c-missing', s.missing, s.missing === 0);
  $('p-zero').textContent = m.fields_used ? num(s.zero) : '–';
  card('p-c-zero', s.zero, m.fields_used ? s.zero === 0 : null);
  $('p-load').textContent = m.load_min === m.load_max ? `${num(m.load_min)}건씩` : `${num(m.load_min)}~${num(m.load_max)}건`;
  card('p-c-load', 0, m.load_max - m.load_min <= 1);
  const fit = m.fields_used ? `, 분야 안 맞는 배정 ${num(g.zero)}, 점수 합 ${num(g.score_sum)}` : '';
  const mine = m.fields_used ? `, 분야 안 맞는 배정 ${num(s.zero)}, 점수 합 ${num(s.score_sum)}` : '';
  $('p-compare').innerHTML = `흔한 방식(앞에서부터 점수 높은 위원 고르기)이었다면 <b>빈자리 ${num(g.missing)}${fit}</b>이었어요. 이 배정은 빈자리 ${num(s.missing)}${mine}이에요.`;
  // empty seats and why
  const box = $('p-unfilled');
  if (m.unfilled.length) {
    box.hidden = false;
    box.innerHTML = `<h3>못 채운 자리가 있는 지원자 ${num(m.unfilled.length)}명</h3><ul>` + m.unfilled.map((u) => {
      const a = m.applicants[u.i];
      return `<li><b>${esc(a.id)}</b>${a.org ? ` (${esc(a.org)})` : ''}: ${u.missing}자리 비어 있어요 <span class="why">— ${esc(u.reason)}</span></li>`;
    }).join('') + '</ul><p class="why">위원을 더 넣거나, 제척 목록·정원을 다시 보거나, 지원자마다 위원 수를 줄이면 채울 수 있어요.</p>';
  } else {
    box.hidden = true;
    box.innerHTML = '';
  }
  // score distribution
  const by = s.by_score, total = by.reduce((a, b) => a + b, 0) || 1;
  const parts = [[3, '3점 주 분야'], [2, '2점 다른 분야'], [1, '1점 이웃 분야'], [0, '0점 안 맞음']];
  $('p-dist').innerHTML = m.fields_used ? parts.filter(([k]) => by[k] > 0).map(([k, l]) => `<span class="s${k}" style="flex:${by[k]}" title="${l} ${num(by[k])}건">${by[k] / total > 0.07 ? num(by[k]) : ''}</span>`).join('') : '<span class="s2" style="flex:1">분야를 비교하지 않았어요</span>';
  $('p-dist').setAttribute('aria-label', parts.map(([k, l]) => `${l} ${by[k]}건`).join(', '));
  $('p-dist-legend').innerHTML = m.fields_used ? parts.map(([k, l]) => `<li><i class="s${k}"></i>${l} ${num(by[k])}건</li>`).join('') : '';
  // loads
  const top = Math.max(1, ...m.reviewers.map((r) => r.cap));
  $('p-loads').innerHTML = m.reviewers.map((r) => `<div class="lrow"><span class="nm" title="${esc(r.name)} ${esc(r.org)}">${esc(r.name)}</span><span class="lbar"><b style="width:${(100 * r.load / top).toFixed(1)}%"></b></span><span class="n">${num(r.load)}/${num(r.cap)}</span></div>`).join('');
  // table
  const hasName = m.applicants.some((a) => a.name && a.name !== a.id);
  $('p-head').innerHTML = `<tr><th>번호</th>${hasName ? '<th>이름</th>' : ''}<th>소속</th><th>분야</th><th>위원(분야 점수)</th></tr>`;
  $('p-rows').innerHTML = m.applicants.map((a) => {
    const panel = a.panel.map(([j, sc]) => `${esc(m.reviewers[j].name)}${m.fields_used ? `<span class="sc s${sc}">${sc}</span>` : ''}`).join(', ');
    const miss = a.missing ? ` <span class="empty-seat">빈자리 ${a.missing}</span>` : '';
    return `<tr${a.missing ? ' class="miss"' : ''}><td>${esc(a.id)}</td>${hasName ? `<td>${esc(a.name)}</td>` : ''}<td>${esc(a.org)}</td><td>${esc(a.field)}</td><td>${panel}${miss}</td></tr>`;
  }).join('');
  $('p-filter').value = '';
  // details
  const cols = m.columns.map((c, k) => c.found.length ? `<p>${['지원자', '위원', '제척'][k]} 명단: ${esc(colWords(c))}${c.header ? '' : ' (머리글이 없어 순서로 읽음)'}</p>` : '').join('');
  $('p-tech-body').innerHTML = `${cols}<p>최적 증명서: 비용 ${esc(m.cert.cost)}, 포텐셜 ${num(m.cert.potentials.length)}개. 비용은 빈자리 → 분야 안 맞는 배정 → 점수 → 부담 순서의 자릿수를 쌓은 한 수예요.</p>` +
    (m.notes.length ? m.notes.map((n) => `<p>${esc(n)}</p>`).join('') : '');
}

$('p-filter').addEventListener('input', () => {
  const q = $('p-filter').value.trim().toLowerCase();
  for (const tr of $('p-rows').rows) tr.hidden = q !== '' && !tr.textContent.toLowerCase().includes(q);
});

async function download(op, problem, extra) {
  const r = await call(op, Object.assign({}, problem, extra));
  await save(r.meta.filename, r.data, r.meta.mime);
}
$('p-xlsx').addEventListener('click', () => download('panel_xlsx', state.panelProblem, { title: $('p-title').value }).catch((e) => status('p-verify-status', e.message, true)));
$('p-hwpx').addEventListener('click', () => download('panel_hwpx', state.panelProblem, { title: $('p-title').value }).catch((e) => status('p-verify-status', e.message, true)));
$('p-verify').addEventListener('click', async () => {
  const m = state.panel;
  status('p-verify-status', '확인하는 중…');
  try {
    const r = await call('panel_verify', { problem: state.panelProblem, assign: m.applicants.map((a) => a.panel.map((x) => x[0])), missing: m.applicants.map((a) => a.missing), potentials: m.cert.potentials });
    status('p-verify-status', (r.meta.ok ? '✓ ' : '✗ ') + r.meta.message, !r.meta.ok);
  } catch (e) {
    status('p-verify-status', e.message, true);
  }
});

// ---- 시간 배정
function slotsProblem() {
  return {
    requests: state.requests || [], slots: state.times || [],
    default_cap: Math.max(1, parseInt($('s-cap').value, 10) || 1), format: $('s-format').value, policy: $('s-policy').value,
  };
}
async function refreshSlots() {
  $('s-go').disabled = !state.requests;
  if (!state.requests) return;
  try {
    const m = (await call('slots_inspect', slotsProblem())).meta;
    const choice = m.columns.filter((c) => c.role === 'choice');
    const form = m.format === 'checkbox'
      ? `가능한 시간 모두 고르기 형식${choice.length === 1 && choice[0].heading ? ` ('${choice[0].heading}' 열)` : ''}`
      : `지망 순서 형식 (${m.ranks}지망까지)`;
    status('q-status', `신청 ${num(m.people_count)}명 · ${form} · ${source.requests}`);
    status('t-status', m.slots_from_requests ? `시간 표가 없어 신청에 나온 시간 ${num(m.slot_count)}개를 정원 ${$('s-cap').value}명으로 써요` : `시간 ${num(m.slot_count)}칸, 정원 합 ${num(m.cap_total)} · ${source.times}`);
    status('s-status', m.notes.filter((n) => !n.startsWith('시간 표가 없어')).length ? '확인해 주세요: ' + m.notes.filter((n) => !n.startsWith('시간 표가 없어')).join(' · ') : '');
  } catch (e) {
    status('s-status', e.message, true);
  }
}
for (const id of ['s-cap', 's-format', 's-policy']) $(id).addEventListener('change', refreshSlots);
for (const b of document.querySelectorAll('[data-preset]')) b.addEventListener('click', () => { $('s-notice').value = b.dataset.preset; });

$('s-go').addEventListener('click', async () => {
  const problem = slotsProblem();
  $('s-go').disabled = true;
  status('s-status', '배정하는 중…');
  try {
    const r = await call('slots', Object.assign({}, problem, { notice: $('s-notice').value }));
    state.slots = r.meta;
    state.slotsProblem = problem;
    renderSlots(r.meta);
    status('s-status', r.meta.notes.length ? '확인해 주세요: ' + r.meta.notes.join(' · ') : '');
    status('s-verify-status', '');
    $('s-result').hidden = false;
    $('s-result').scrollIntoView({ behavior: 'smooth', block: 'start' });
  } catch (e) {
    status('s-status', '배정하지 못했어요: ' + e.message, true);
  } finally {
    $('s-go').disabled = false;
  }
});

function renderSlots(m) {
  const r = m.result, f = m.first_come;
  const ranked = m.format !== 'checkbox';
  $('s-none').textContent = num(r.unassigned);
  card('s-c-none', 0, r.unassigned === 0);
  $('s-c-first').hidden = !ranked;
  if (ranked) $('s-first').textContent = `${num(r.by_rank[0])}명`;
  $('s-done').textContent = `${num(m.people_count - r.unassigned)}명`;
  const f1 = ranked ? `, 1지망 ${num(f.by_rank[0])}명` : '';
  const m1 = ranked ? `, 1지망 ${num(r.by_rank[0])}명` : '';
  const ranks = ranked ? ' (' + r.by_rank.map((c, k) => `${k + 1}지망 ${num(c)}`).join(', ') + ')' : '';
  $('s-compare').innerHTML = `먼저 낸 순서대로 배정했다면 <b>배정 못 받은 사람 ${num(f.unassigned)}명${f1}</b>이었어요. 이 배정에서는 ${num(r.unassigned)}명${m1}이에요${ranks}. 신청 ${num(m.people_count)}명, 정원 합 ${num(m.cap_total)}자리예요.`;
  const box = $('s-unassigned');
  const none = m.people.filter((p) => p.slot === null);
  if (none.length) {
    box.hidden = false;
    box.innerHTML = `<h3>배정 못 받은 사람 ${num(none.length)}명</h3><ul>` + none.map((p) => `<li><b>${esc(p.name)}</b> <span class="why">— ${esc(p.reason)}</span></li>`).join('') + '</ul>';
  } else {
    box.hidden = true;
    box.innerHTML = '';
  }
  const who = m.times.map(() => []);
  m.people.forEach((p) => { if (p.slot !== null) who[p.slot].push(p.name + (ranked && p.rank > 1 ? ` (${p.rank}지망)` : '')); });
  $('s-times').innerHTML = m.times.map((t, k) => `<tr><td>${esc(t.name)}</td><td>${t.load}/${t.cap}</td><td>${esc(who[k].join(', '))}</td></tr>`).join('');
  $('s-notices').value = m.people.filter((p) => p.slot !== null).map((p) => p.notice).join('\n');
  $('s-tech-body').innerHTML = `<p>최적 증명서: 비용 ${esc(m.cert.cost)}, 포텐셜 ${num(m.cert.potentials.length)}개.</p><p>같은 결과가 여럿이면 표에서 앞에 있는 사람(먼저 신청한 사람)에게 더 앞 지망을 줘요.</p>` + m.notes.map((n) => `<p>${esc(n)}</p>`).join('');
}

$('s-xlsx').addEventListener('click', () => download('slots_xlsx', state.slotsProblem, { title: $('s-title').value, notice: $('s-notice').value }).catch((e) => status('s-verify-status', e.message, true)));
$('s-copy').addEventListener('click', async () => {
  const t = $('s-notices');
  try {
    await navigator.clipboard.writeText(t.value);
  } catch {
    t.select();
    document.execCommand('copy');
  }
  status('s-verify-status', '안내 문구를 복사했어요. 문자·메신저에 붙여 넣으세요.');
});
$('s-verify').addEventListener('click', async () => {
  const m = state.slots;
  status('s-verify-status', '확인하는 중…');
  try {
    const r = await call('slots_verify', { problem: state.slotsProblem, assign: m.people.map((p) => (p.slot === null ? [] : [p.slot])), missing: m.people.map((p) => (p.slot === null ? 1 : 0)), potentials: m.cert.potentials });
    status('s-verify-status', (r.meta.ok ? '✓ ' : '✗ ') + r.meta.message, !r.meta.ok);
  } catch (e) {
    status('s-verify-status', e.message, true);
  }
});

// ---- 예시 자료
const tsv = (rows) => rows.map((r) => r.join('\t')).join('\n');
function samplePanel() {
  const fields = ['국어', '영어', '수학', '과학', '사회', '정보'];
  const orgs = ['가람고', '나래고', '다솜고', '라온고'];
  const apps = [['수험번호', '소속', '분야']];
  for (let i = 0; i < 24; i++) apps.push([`A${String(i + 1).padStart(3, '0')}`, orgs[(i * 7) % 4], fields[(i * 5 + (i >> 2)) % 6]]);
  const revs = [['이름', '소속', '분야1', '분야2', '정원'],
    ['김민준', '가람고', '국어', '사회', ''], ['이서연', '나래고', '영어', '', ''], ['박지호', '다솜고', '수학', '정보', ''], ['최유나', '라온고', '과학', '수학', ''],
    ['정도윤', '마루고', '사회', '국어', ''], ['강하은', '바다고', '정보', '과학', ''], ['조시우', '가람고', '영어', '국어', ''], ['윤지아', '새솔고', '수학', '과학', '']];
  return { applicants: tsv(apps), reviewers: tsv(revs), conflicts: tsv([['지원자', '위원'], ['A003', '정도윤'], ['A010', '강하은']]), neighbors: tsv([['분야', '이웃 분야'], ['과학', '수학'], ['정보', '수학'], ['국어', '사회']]) };
}
function sampleSlots() {
  const times = ['11월 20일 오후 3:00', '11월 20일 오후 3:20', '11월 20일 오후 3:40', '11월 20일 오후 4:00', '11월 21일 오후 3:00', '11월 21일 오후 3:20', '11월 21일 오후 3:40', '11월 21일 오후 4:00', '11월 21일 오후 4:20', '11월 21일 오후 4:40'];
  const kids = ['김하늘', '이도현', '박서아', '최지안', '정우진', '강나은', '조민서', '윤태오', '장소율', '임하린', '한지후', '오예린'];
  const rows = [['타임스탬프', '자녀 이름', '가능한 상담 시간을 모두 고르세요']];
  kids.forEach((k, i) => {
    const pick = [times[i % 4], times[(i * 3) % 10]];
    if (i % 3 === 0) pick.push(times[4 + (i % 6)]);
    rows.push([`2026/11/1${i % 9} 오후 ${1 + (i % 8)}:0${i % 6}:00`, k, [...new Set(pick)].sort((a, b) => times.indexOf(a) - times.indexOf(b)).join(', ')]);
  });
  return { requests: tsv(rows), times: tsv([['시간', '정원'], ...times.map((t) => [t, '1'])]) };
}
$('p-sample').addEventListener('click', async () => {
  const s = samplePanel();
  for (const k of PANEL_SLOTS) await loadTable(k, enc.encode(s[k]), 'sample');
});
$('s-sample').addEventListener('click', async () => {
  const s = sampleSlots();
  await loadTable('times', enc.encode(s.times), 'sample');
  await loadTable('requests', enc.encode(s.requests), 'sample');
});

getEngine().catch((e) => status('p-status', '엔진을 불러오지 못했어요: ' + e.message, true));
}
