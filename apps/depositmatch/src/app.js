{
// The WASM module (base64, filled in by build.py) runs in a Web Worker so a big statement
// does not freeze the page; where a worker cannot start, it runs here.
const WASM_B64 = '__WASM_B64__';
const $ = (id) => document.getElementById(id);
const esc = (s) => String(s ?? '').replace(/[&<>"']/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' })[c]);
const GLUE = depositmatchCall.toString();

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
        try { return depositmatchCall(inst.exports, op, bytes, opts); }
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
  try { const r = depositmatchCall(ex, m.op, m.bytes, m.opts); postMessage({ id: m.id, meta: r.meta, data: r.data }, [r.data.buffer]); }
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
// [u32 LE statement length][statement][roster]
function pack() {
  const a = state.st || new Uint8Array(0), b = state.ro || new Uint8Array(0);
  const out = new Uint8Array(4 + a.length + b.length);
  new DataView(out.buffer).setUint32(0, a.length, true);
  out.set(a, 4);
  out.set(b, 4 + a.length);
  return out;
}
async function call(op) {
  const eng = await getEngine();
  const { meta, data } = await eng.call(op, pack(), state.opts);
  if (meta.error) { const e = new Error(meta.message || meta.error); e.meta = meta; throw e; }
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

// ---- state
const state = {
  st: null, stName: '', ro: null, roName: '',
  opts: { statement: {}, roster: {}, decide: [], fuzzy: true },
  result: null,
};
// rows of deposits that have a card although nothing about them is doubtful (바꾸기)
const opened = new Set();
// choices are about the rows of one file as it was read
function forget() {
  state.opts.decide = [];
  opened.clear();
}
const won = (n) => (n == null ? '' : Number(n).toLocaleString('ko-KR') + '원');
const STATUS = { paid: '냄', short: '덜 냄', over: '더 냄', unpaid: '안 냄', unknown: '모름' };
const VERDICT = { sure: '확실', check: '확인 필요', none: '모르는 입금', skip: '관계없음' };
const KIND = { xlsx: '엑셀(.xlsx)', xls: '옛 엑셀(.xls)', html: '은행 엑셀(HTML 표)', xml2003: '엑셀 2003 XML', csv: 'CSV', tsv: '탭으로 나눈 글' };
const ENC = { 'utf-8': 'UTF-8', cp949: 'CP949(euc-kr)', 'utf-16le': 'UTF-16', 'utf-16be': 'UTF-16' };
const S_ROLES = [['date', '날짜'], ['time', '시간'], ['in', '입금액'], ['out', '출금액'], ['amount', '거래금액(+/-)'], ['kind', '입출금 구분'], ['who', '입금자명'], ['memo', '메모']];

function status(msg, err) {
  $('status').textContent = msg || '';
  $('status').classList.toggle('err', !!err);
}

// ---- reading the files
async function setStatement(name, bytes) {
  state.st = bytes; state.stName = name;
  state.opts.statement = {};
  forget();
  $('drop-st').classList.add('done');
  $('st-hint').textContent = name;
  await refresh();
}
async function setRoster(name, bytes) {
  state.ro = bytes; state.roName = name;
  state.opts.roster = {};
  forget();
  $('drop-ro').classList.add('done');
  $('ro-hint').textContent = name;
  await refresh();
}

let busy = Promise.resolve();
function refresh() {
  busy = busy.then(doRefresh, doRefresh);
  return busy;
}
async function doRefresh() {
  status('읽는 중…');
  try {
    const { meta } = await call('inspect');
    $('read').hidden = false;
    renderStatement(meta.statement);
    renderRoster(meta.roster);
    const ok = meta.statement && !meta.statement.error && meta.roster && !meta.roster.error;
    if (!ok) {
      $('result').hidden = true;
      status(!state.st ? '1번 칸에 통장 거래내역을 놓아 주세요.' : !state.ro ? '2번 칸에 명단을 놓거나 붙여 넣어 주세요.' : '', false);
      return;
    }
    const { meta: m } = await call('match');
    state.result = m;
    renderResult(m);
    status('');
  } catch (e) {
    $('result').hidden = true;
    status(e.message, true);
  }
}

function fileLine(f, name) {
  const bits = [KIND[f.kind] || f.kind];
  if (f.encoding && ENC[f.encoding]) bits.push(ENC[f.encoding]);
  if (f.sheets.length > 1) bits.push(`시트 '${f.sheets[f.sheet]}'`);
  return `<p class="file">${esc(name)} · ${esc(bits.join(' · '))}</p>`;
}
function previewTable(rows, first, header) {
  if (!rows || !rows.length) return '';
  const w = Math.max(...rows.map((r) => r.length));
  const body = rows.slice(0, 12).map((r, i) => {
    const n = first + i;
    return `<tr${n === header ? ' class="hd"' : ''}><td class="rn">${n}</td>${Array.from({ length: w }, (_, c) => `<td>${esc(r[c] ?? '')}</td>`).join('')}</tr>`;
  }).join('');
  return `<div class="scroll"><table class="preview"><tbody>${body}</tbody></table></div>`;
}
function colSelect(names, key, value, which) {
  const opts = [`<option value="-1">(없음)</option>`].concat(names.map((n, i) => `<option value="${i}"${value === i ? ' selected' : ''}>${esc(n || `${i + 1}번째 열`)}</option>`));
  return `<select data-${which}="${key}">${opts.join('')}</select>`;
}
function sheetSelect(f, which) {
  if (!f.sheets || f.sheets.length < 2) return '';
  return `<label>시트 <select data-${which}-sheet>${f.sheets.map((s, i) => `<option value="${i}"${i === f.sheet ? ' selected' : ''}>${esc(s)}</option>`).join('')}</select></label>`;
}

function renderStatement(f) {
  const el = $('st-card');
  el.hidden = !f;
  if (!f) return;
  if (f.error) {
    el.innerHTML = `<h3>통장 거래내역</h3><p class="bad">${esc(f.message)}</p>` +
      (f.preview ? `<p class="lead">머리글(날짜, 입금액 같은 열 이름)이 있는 줄 번호를 적어 주세요.</p>
        <div class="pick">${f.sheets && f.sheets.length > 1 ? sheetSelect(f, 'st') : ''}<label>머리글 줄 <input type="number" min="1" data-st-header value="${esc(state.opts.statement.header || '')}"></label></div>
        ${previewTable(f.preview, 1, state.opts.statement.header)}` : '');
    return;
  }
  const c = f.columns;
  const found = S_ROLES.filter(([k]) => c[k] != null).map(([k, ko]) => `${ko} '${esc(f.names[c[k]])}'`);
  const period = f.period ? ` (${esc(f.period[0])} ~ ${esc(f.period[1])})` : '';
  const unread = f.unread.map((u) => `<li>${u.row}행 ${esc([u.who, u.amount].filter(Boolean).join(' '))}: ${esc(u.why)}</li>`).join('');
  el.innerHTML = `<h3>통장 거래내역</h3>${fileLine(f, state.stName)}
    <ul class="facts"><li>입금 <b>${f.deposits}</b>건${period}</li><li>출금 ${f.withdrawals}건</li>${f.skipped ? `<li>거래가 아닌 줄 ${f.skipped}개 건너뜀</li>` : ''}${f.repeated.length ? `<li>똑같은 줄 ${f.repeated.length}개는 한 번만 셌어요</li>` : ''}<li>입금 합계 ${won(f.in_total)}</li></ul>
    ${unread ? `<div class="warn-line"><b>읽지 못한 줄 ${f.unread.length}개</b>는 입금에 넣지 않았어요. 거래내역에서 직접 확인해 주세요.<ul class="unread">${unread}</ul></div>` : ''}
    <p class="found">머리글 ${f.header}번째 줄 · ${found.join(' · ')}</p>
    <details class="fix"${state.opts.statement.header || state.opts.statement.columns ? ' open' : ''}><summary>열이 틀렸으면 직접 고르기</summary>
      <div class="pick">${sheetSelect(f, 'st')}<label>머리글 줄 <input type="number" min="1" data-st-header value="${f.header}"></label>
      ${S_ROLES.map(([k, ko]) => `<label>${ko} ${colSelect(f.names, k, c[k], 'st-col')}</label>`).join('')}</div>
      ${previewTable([f.names].concat(f.preview), f.header, f.header)}
    </details>`;
}

function renderRoster(f) {
  const el = $('ro-card');
  el.hidden = !f;
  if (!f) return;
  if (f.error) {
    el.innerHTML = `<h3>명단</h3><p class="bad">${esc(f.message)}</p>` +
      (f.preview ? `<p class="lead">머리글(이름 같은 열 이름)이 있는 줄 번호를 적어 주세요. 머리글이 없으면 0.</p>
        <div class="pick">${f.sheets && f.sheets.length > 1 ? sheetSelect(f, 'ro') : ''}<label>머리글 줄 <input type="number" min="0" data-ro-header value="${esc(state.opts.roster.header ?? '')}"></label></div>
        ${previewTable(f.preview, 1, state.opts.roster.header)}` : '');
    return;
  }
  const c = f.columns;
  const names = f.names;
  const found = [`이름 '${esc(names[c.name])}'`];
  if (c.amount != null) found.push(`낼 돈 '${esc(names[c.amount])}'`);
  if (c.alias.length) found.push(`입금자명 ${c.alias.map((a) => `'${esc(names[a])}'`).join(', ')}`);
  const dup = f.duplicates.map(([n, rows]) => `<li class="warn">같은 이름 ${esc(n)} ${rows.length}명 (${rows.join(', ')}행)</li>`).join('');
  const noDue = c.amount == null && f.amount == null;
  const unread = f.unread.slice(0, 8).map((u) => `${esc(u.name)}(${u.row}행) <b>'${esc(u.due)}'</b>`).join(', ') + (f.unread.length > 8 ? ` 외 ${f.unread.length - 8}명` : '');
  el.innerHTML = `<h3>명단</h3>${fileLine(f, state.roName)}
    <ul class="facts"><li><b>${f.people}</b>명</li>${f.amount != null ? `<li>모두 ${won(f.amount)}</li>` : ''}${dup}</ul>
    ${noDue ? '<p class="warn-line">명단에 낼 돈이 없어요. 위의 <b>모두가 낼 돈</b>을 적으면 덜 냄·더 냄도 알 수 있어요.</p>' : ''}
    ${unread ? `<p class="warn-line">낼 돈을 읽지 못한 사람이 있어요: ${unread}. 명단에 숫자로 적어 주세요(낼 돈이 없으면 0).</p>` : ''}
    <p class="found">${f.header ? `머리글 ${f.header}번째 줄` : '머리글 없음'} · ${found.join(' · ')}</p>
    <details class="fix"${state.opts.roster.header != null || state.opts.roster.columns ? ' open' : ''}><summary>열이 틀렸으면 직접 고르기</summary>
      <div class="pick">${sheetSelect(f, 'ro')}<label>머리글 줄 <input type="number" min="0" data-ro-header value="${f.header}"></label>
      <label>이름 ${colSelect(names, 'name', c.name, 'ro-col')}</label><label>낼 돈 ${colSelect(names, 'amount', c.amount, 'ro-col')}</label>
      <span class="aliases">입금자명 ${names.map((n, i) => i === c.name || i === c.amount ? '' : `<label><input type="checkbox" data-ro-alias="${i}"${c.alias.includes(i) ? ' checked' : ''}> ${esc(n || `${i + 1}번째 열`)}</label>`).join('')}</span></div>
      ${previewTable(f.header ? [names].concat(f.preview) : f.preview, f.header || 1, f.header)}
    </details>`;
}

// changes in the two cards
document.addEventListener('change', (e) => {
  const t = e.target;
  const o = state.opts;
  if (t.matches('[data-st-header]')) { const n = parseInt(t.value, 10); o.statement = { ...o.statement, header: n >= 1 ? n : undefined }; delete o.statement.columns; }
  else if (t.matches('[data-st-sheet]')) { o.statement = { sheet: +t.value }; }
  else if (t.matches('[data-st-col]')) {
    const cols = {};
    document.querySelectorAll('[data-st-col]').forEach((s) => { cols[s.dataset.stCol] = +s.value; });
    o.statement = { ...o.statement, columns: cols };
  } else if (t.matches('[data-ro-header]')) { const n = parseInt(t.value, 10); o.roster = { ...o.roster, header: n >= 0 ? n : undefined }; delete o.roster.columns; }
  else if (t.matches('[data-ro-sheet]')) { o.roster = { sheet: +t.value }; }
  else if (t.matches('[data-ro-col], [data-ro-alias]')) {
    const cols = { alias: [] };
    document.querySelectorAll('[data-ro-col]').forEach((s) => { cols[s.dataset.roCol] = +s.value; });
    document.querySelectorAll('[data-ro-alias]').forEach((x) => { if (x.checked) cols.alias.push(+x.dataset.roAlias); });
    o.roster = { ...o.roster, columns: cols };
  } else return;
  forget();
  refresh();
});

// ---- the result
function personName(row) {
  const p = state.people.get(row);
  return p ? `${p.name}(${row}행)` : `${row}행`;
}
function renderResult(m) {
  state.people = new Map(m.people.map((p) => [p.row, p]));
  const s = m.summary;
  $('result').hidden = false;
  $('totals').innerHTML = `
    <div class="tot"><span class="k">명단 ${s.people}명</span><span class="v">
      <b class="st-paid">냄 ${s.paid}</b><b class="st-short">덜 냄 ${s.short}</b><b class="st-over">더 냄 ${s.over}</b><b class="st-unpaid">안 냄 ${s.unpaid}</b>${s.unknown ? `<b class="st-unknown">모름 ${s.unknown}</b>` : ''}</span></div>
    <div class="tot"><span class="k">입금 ${s.deposits}건</span><span class="v">
      <b class="v-sure">확실 ${s.sure}</b><b class="v-check">확인 필요 ${s.check}</b><b class="v-none">모르는 입금 ${s.none}</b>${s.skip ? `<b class="v-skip">관계없음 ${s.skip}</b>` : ''}${m.statement.unread.length ? `<b class="v-none">읽지 못한 줄 ${m.statement.unread.length}</b>` : ''}</span></div>
    <div class="tot"><span class="k">돈</span><span class="v">받을 돈 ${won(s.due_total)} · 명단에서 받은 돈 ${won(s.paid_total)} · 입금 합계 ${won(s.in_total)}</span></div>`;
  const checks = m.deposits.filter((d) => d.verdict === 'check' || opened.has(d.row));
  $('n-check').textContent = `${s.check}건`;
  $('checks').innerHTML = checks.length ? checks.map(checkCard).join('') : '<p class="done-line">확인할 입금이 없어요.</p>';
  const byRow = new Map(m.deposits.map((d) => [d.row, d]));
  $('decided-box').hidden = !state.opts.decide.length;
  $('n-decided').textContent = `${state.opts.decide.length}건`;
  $('decided').innerHTML = state.opts.decide.map((x) => {
    const d = byRow.get(x.row);
    const to = x.to.length ? x.to.map(personName).join(' + ') : '관계없음';
    return `<li><span>${x.row}행 ${esc(d ? d.who : '')} ${d ? won(d.amount) : ''} → <b>${esc(to)}</b></span> <button type="button" class="link small" data-undo="${x.row}">되돌리기</button></li>`;
  }).join('');
  renderPeople();
  renderDeposits();
}
function whose(d) {
  return d.to.map((t) => personName(t.row) + (d.to.length > 1 ? ' ' + won(t.amount) : '')).join(', ');
}
function checkCard(d) {
  const sug = d.suggest.length ? `<button type="button" class="primary sm" data-pick="${d.row}" data-to="${d.suggest.join('+')}">추천: ${esc(d.suggest.map(personName).join(' + '))}</button>` : '';
  const others = d.candidates.filter((c) => !(d.suggest.length === 1 && c.row === d.suggest[0]))
    .map((c) => `<button type="button" class="ghost sm" data-pick="${d.row}" data-to="${c.row}" title="${esc(c.why.join(' / '))}">${esc(personName(c.row))}</button>`).join('');
  const all = [...state.people.values()].map((p) => `<option value="${p.row}">${esc(p.name)} (${p.row}행${p.extra.filter(Boolean).length ? ', ' + esc(p.extra.filter(Boolean).join(', ')) : ''})</option>`).join('');
  return `<article class="chk" data-row="${d.row}">
    <p class="dep"><span class="rn">${d.row}행</span> <span class="date">${esc(d.date)}</span> <b class="who">${esc(d.who || '(이름 없음)')}</b>${d.memo ? ` <span class="memo">${esc(d.memo)}</span>` : ''} <b class="amt">${won(d.amount)}</b></p>
    ${opened.has(d.row) ? `<p class="now">지금: <b>${esc(whose(d) || VERDICT[d.verdict])}</b></p>` : ''}
    <ul class="why">${d.why.map((w) => `<li>${esc(w)}</li>`).join('')}</ul>
    <div class="cands">${sug}${others}
      <select data-other="${d.row}" aria-label="다른 사람 고르기"><option value="">다른 사람…</option>${all}</select>
      <button type="button" class="link" data-pick="${d.row}" data-to="">관계없음</button>${opened.has(d.row) ? `<button type="button" class="link" data-close="${d.row}">그대로 두기</button>` : ''}</div>
  </article>`;
}
function decide(row, to) {
  const o = state.opts;
  opened.delete(row);
  o.decide = o.decide.filter((x) => x.row !== row).concat([{ row, to }]);
  refresh();
}
document.addEventListener('click', (e) => {
  const b = e.target.closest('[data-pick]');
  if (b) { decide(+b.dataset.pick, b.dataset.to ? b.dataset.to.split('+').map(Number) : []); return; }
  const c = e.target.closest('[data-open], [data-close]');
  if (c) {
    const row = +(c.dataset.open || c.dataset.close);
    if (c.dataset.open) opened.add(row); else opened.delete(row);
    renderResult(state.result);
    const card = document.querySelector(`.chk[data-row="${row}"]`);
    card?.scrollIntoView({ block: 'center' });
    (card ? card.querySelector('select') : document.querySelector(`[data-open="${row}"]`))?.focus({ preventScroll: !!card });
    return;
  }
  const u = e.target.closest('[data-undo]');
  if (u) { state.opts.decide = state.opts.decide.filter((x) => x.row !== +u.dataset.undo); refresh(); }
});
document.addEventListener('change', (e) => {
  if (e.target.matches('[data-other]') && e.target.value) decide(+e.target.dataset.other, [+e.target.value]);
});

function renderPeople() {
  const m = state.result;
  if (!m) return;
  const f = $('p-filter').value;
  const rows = m.people.filter((p) => !f || p.status === f).map((p) => `<tr>
    <td class="rn">${p.row}</td><td>${esc(p.name)}${p.extra.filter(Boolean).length ? ` <span class="soft">${esc(p.extra.filter(Boolean).join(' · '))}</span>` : ''}</td>
    <td>${esc(p.alias.join(', '))}</td><td class="money">${won(p.due)}</td><td class="money">${won(p.paid)}</td>
    <td><span class="badge st-${p.status}">${STATUS[p.status]}</span></td>
    <td>${p.deposits.map((d) => d.row).join(', ')}${p.pending.length ? ` <span class="soft">(확인: ${p.pending.join(', ')})</span>` : ''}</td><td>${esc(p.note)}</td></tr>`);
  $('people').tBodies[0].innerHTML = rows.join('') || '<tr><td colspan="8" class="soft">없어요</td></tr>';
}
function renderDeposits() {
  const m = state.result;
  if (!m) return;
  const f = $('d-filter').value;
  const rows = m.deposits.filter((d) => !f || d.verdict === f).map((d) => `<tr>
    <td class="rn">${d.row}</td><td>${d.date.split(' ').map((x) => `<span class="nw">${esc(x)}</span>`).join(' ')}</td><td>${esc(d.who)}</td><td>${esc(d.memo)}</td><td class="money">${won(d.amount)}</td>
    <td><span class="badge v-${d.verdict}">${VERDICT[d.verdict]}</span>${d.verdict === 'check' || opened.has(d.row) ? '' : ` <button type="button" class="link small" data-open="${d.row}">바꾸기</button>`}</td>
    <td>${esc(whose(d))}</td>
    <td class="small">${esc(d.why.join(' / '))}</td></tr>`);
  $('deposits').tBodies[0].innerHTML = rows.join('') || '<tr><td colspan="8" class="soft">없어요</td></tr>';
}
$('p-filter').addEventListener('change', renderPeople);
$('d-filter').addEventListener('change', renderDeposits);

// ---- downloads
$('get').addEventListener('click', async () => {
  try { const { meta, data } = await call('xlsx'); await save(meta.name, data, XLSX_TYPE); status(`${meta.name}을 받았어요.`); }
  catch (e) { status(e.message, true); }
});
$('get-roster').addEventListener('click', async () => {
  try {
    const { meta, data } = await call('roster');
    await save(meta.name, data, XLSX_TYPE);
    status(meta.added ? `${meta.name}: 입금자명 ${meta.added}개를 더했어요. 다음 달에는 이 명단을 쓰세요.` : `${meta.name}: 더할 입금자명이 없어 처음 명단 그대로예요.`);
  } catch (e) { status(e.message, true); }
});

// ---- inputs
async function fromFile(input, set) {
  const f = input.files && input.files[0];
  if (!f) return;
  await set(f.name, new Uint8Array(await f.arrayBuffer()));
  input.value = '';
}
$('in-st').addEventListener('change', () => fromFile($('in-st'), setStatement));
$('in-ro').addEventListener('change', () => fromFile($('in-ro'), setRoster));
for (const [drop, set] of [['drop-st', setStatement], ['drop-ro', setRoster]]) {
  const el = $(drop);
  el.addEventListener('dragover', (e) => { e.preventDefault(); el.classList.add('over'); });
  el.addEventListener('dragleave', () => el.classList.remove('over'));
  el.addEventListener('drop', async (e) => {
    e.preventDefault();
    el.classList.remove('over');
    const f = e.dataTransfer.files[0];
    if (f) await set(f.name, new Uint8Array(await f.arrayBuffer()));
  });
}
$('paste-ro').addEventListener('click', () => { $('paste-box').hidden = !$('paste-box').hidden; if (!$('paste-box').hidden) $('ro-text').focus(); });
$('ro-text-ok').addEventListener('click', () => {
  const t = $('ro-text').value.trim();
  if (!t) { status('명단을 붙여 넣어 주세요.', true); return; }
  setRoster('붙여 넣은 명단', new TextEncoder().encode(t + '\n'));
});
$('amount').addEventListener('change', async () => {
  const el = $('amount'), ok = el.validity.valid, n = ok ? Number(el.value.replace(/\D/g, '')) : 0;
  if (n > 0) state.opts.amount = n; else delete state.opts.amount;
  if (ok) el.value = n > 0 ? n.toLocaleString('ko-KR') : '';
  await refresh();
  if (!ok) status('모두가 낼 돈은 숫자로만 적어 주세요. 예: 30,000', true);
});
$('fuzzy').addEventListener('change', () => { state.opts.fuzzy = $('fuzzy').checked; refresh(); });

// ---- the example: one month of a class's fees
const EX_ST = `거래내역 조회
거래일시,적요,보낸분,메모,출금액,입금액
2026-03-02 09:12,타행이체,김철수,,0,30000
2026-03-02 11:40,체크카드,편의점,,3500,0
2026-03-03 13:22,타행이체,박지영,,0,50000
2026-03-04 08:30,인터넷뱅킹,최정희,,0,60000
2026-03-04 15:00,타행이체,김민수3반,,0,50000
2026-03-05 09:45,모바일,김민수,,0,50000
2026-03-05 18:20,타행이체,하은맘,,0,40000
2026-03-07 09:00,타행이체,윤지후,,0,30000
2026-03-07 20:15,모바일,강도윤외1,,0,60000
2026-03-09 14:00,타행이체,한유진,,0,45000
2026-03-10 16:45,ATM,현금입금,,0,25000
2026-03-12 13:30,타행이체,홍길동,,0,30000
2026-03-13 09:00,타행이체,김철수,3월 나머지,0,20000
`;
const EX_RO = `이름\t반\t보호자\t회비
김철수\t3반\t\t50000
박민준\t2반\t박지영\t50000
최서연\t2반\t최정희\t30000
최서준\t1반\t최정희\t30000
김민수\t3반\t\t50000
김민수\t5반\t\t50000
이하은\t1반\t\t40000
윤지호\t3반\t\t30000
강도윤\t1반\t\t30000
강서아\t2반\t\t30000
한유진\t1반\t\t30000
서지우\t1반\t\t25000
오승민\t2반\t\t30000
`;
$('example').addEventListener('click', async () => {
  state.st = new TextEncoder().encode(EX_ST); state.stName = '예시 거래내역.csv';
  state.ro = new TextEncoder().encode(EX_RO); state.roName = '예시 명단.txt';
  state.opts = { statement: {}, roster: {}, decide: [], fuzzy: $('fuzzy').checked };
  opened.clear();
  $('amount').value = '';
  $('drop-st').classList.add('done'); $('st-hint').textContent = state.stName;
  $('drop-ro').classList.add('done'); $('ro-hint').textContent = state.roName;
  await refresh();
});

getEngine();
}
