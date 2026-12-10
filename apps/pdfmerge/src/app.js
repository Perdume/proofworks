{
// The WASM module (base64, filled in by build.py) runs in a Web Worker so a
// big PDF does not freeze the page; where a worker cannot start, it runs here.
const WASM_B64 = '__WASM_B64__';
const $ = (id) => document.getElementById(id);
const esc = (s) => String(s).replace(/[&<>"']/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' })[c]);
const GLUE = pdfmergeCall.toString() + '\n' + pdfmergePack.toString();

let engine = null;
async function getEngine() {
  if (engine) return engine;
  const bin = Uint8Array.from(atob(WASM_B64), (c) => c.charCodeAt(0));
  const mod = await WebAssembly.compile(bin);
  engine = await startWorker(mod).catch(() => null);
  if (!engine) {
    const inst = await WebAssembly.instantiate(mod, {});
    engine = { call: async (op, bytes, opts) => pdfmergeCall(inst.exports, op, bytes, opts) };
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
  try { const r = pdfmergeCall(ex, m.op, m.bytes, m.opts); postMessage({ id: m.id, meta: r.meta, data: r.data }, [r.data.buffer]); }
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
      if (m.error) { p.bad(new Error(m.error)); engine = null; w.terminate(); } else p.ok({ meta: m.meta, data: m.data });
    };
    w.postMessage({ module: mod });
  });
}
const call = async (op, bytes, opts) => (await getEngine()).call(op, bytes, opts);

// ---- saving: the artifact viewer's downloads capability, else a plain download link
let downloads;
const dlReady = (async () => { try { downloads = await window.claude?.use?.('downloads'); } catch { downloads = null; } })();
async function save(name, bytes, type) {
  const blob = new Blob([bytes], { type });
  if (window.claude?.use) {
    await Promise.race([dlReady, new Promise((r) => setTimeout(r, 8000))]);
    if (downloads) { await downloads.save({ filename: name, data: blob }); return; }
  }
  const a = document.createElement('a');
  a.href = URL.createObjectURL(blob);
  a.download = name;
  document.body.append(a);
  a.click();
  setTimeout(() => { URL.revokeObjectURL(a.href); a.remove(); }, 4000);
}

// ---- words
const WHY = {
  encrypted: '암호가 걸린 PDF예요. 이 파일을 여는 프로그램에서 암호를 풀고 다시 저장한 뒤 놓아 주세요.',
  'not-pdf': 'PDF 파일이 아니에요.',
  damaged: '파일이 손상돼서 쪽을 찾지 못했어요. 처음 받은 곳에서 다시 받아 보세요.',
  'too-large': '너무 크거나 복잡한 파일이라 열지 못했어요.',
  unsupported: '이 파일은 아직 다루지 못하는 압축 방식을 써서 열지 못했어요. 다른 프로그램에서 PDF로 다시 저장한 뒤 놓아 주세요.',
};
function rangeWhy(m) {
  if (m.code === 'range-past') return `${m.page > 1e9 ? '그런' : m.page + '번'} 카드는 없어요. 지금 카드는 ${m.count}장이에요.`;
  if (m.code === 'range-syntax') return `"${m.text}"을(를) 읽지 못했어요. 1-3, 5, 8- 처럼 적어 주세요.`;
  if (m.code === 'range-zero') return '번호는 1부터 세요.';
  if (m.code === 'range-empty') return '나눌 범위를 적어 주세요. 예: 1-3, 4-6, 7-';
  return WHY[m.code] || m.error;
}
const bytesStr = (n) => n < 1024 ? `${n} B` : n < 1048576 ? `${(n / 1024).toFixed(1)} KB` : `${(n / 1048576).toFixed(1)} MB`;
const SIZES = [['A3', 842, 1191], ['A4', 595, 842], ['A5', 420, 595], ['B4', 729, 1032], ['B5', 516, 729], ['레터', 612, 792], ['리걸', 612, 1008]];
function sizeLabel(w, h, turn) {
  const [a, b] = turn % 180 ? [h, w] : [w, h];
  const way = Math.abs(a - b) < 1 ? '정사각' : a > b ? '가로' : '세로';
  const lo = Math.min(a, b), hi = Math.max(a, b);
  const std = SIZES.find(([, x, y]) => Math.abs(lo - x) <= 3 && Math.abs(hi - y) <= 3);
  const mm = (v) => Math.round(v * 25.4 / 72);
  return `${std ? std[0] : `${mm(a)}×${mm(b)}mm`} ${way}`;
}

// ---- state
let files = [];   // {id, name, size, bytes, pages, version, recovered, color, error, removed}
let cards = [];   // {f, p, r, sel}
let nextId = 1, colorN = 0;
let undoStack = [];
let lastClick = -1, focusAt = -1;
let mergedUrl = null;
const fileById = (id) => files.find((f) => f.id === id);
const live = () => files.filter((f) => !f.error && !f.removed);
function snap() {
  undoStack.push(JSON.stringify({ cards, removed: files.filter((f) => f.removed).map((f) => f.id) }));
  if (undoStack.length > 100) undoStack.shift();
}
function undo() {
  const s = undoStack.pop();
  if (!s) return;
  const o = JSON.parse(s);
  cards = o.cards;
  for (const f of files) f.removed = o.removed.includes(f.id);
  render();
}
const fresh = () => live().flatMap((f) => f.pages.map((_, p) => ({ f: f.id, p, r: 0, sel: false })));

async function addFiles(list) {
  const st = $('pick-status');
  $('work').hidden = false;
  $('drop').classList.add('compact');
  $('try-sample').parentElement.hidden = true;
  $('drop').querySelector('.big').textContent = 'PDF를 더 놓으면 뒤에 이어 붙어요';
  st.className = 'status';
  st.textContent = '읽는 중…';
  if (cards.length) snap();
  for (const file of list) {
    const bytes = file instanceof Blob ? new Uint8Array(await file.arrayBuffer()) : file.bytes;
    const rec = { id: nextId++, name: file.name, size: bytes.length, bytes };
    try {
      const { meta } = await call('info', bytes.slice(), {});
      if (meta.error) rec.error = meta;
      else Object.assign(rec, { pages: meta.pages, version: meta.version, recovered: meta.recovered, color: colorN++ % 6 });
    } catch (e) {
      rec.error = { code: 'too-large', error: String(e.message || e) };
    }
    files.push(rec);
    if (!rec.error) cards.push(...rec.pages.map((_, p) => ({ f: rec.id, p, r: 0, sel: false })));
  }
  st.textContent = '';
  render();
  $('work').scrollIntoView({ behavior: 'smooth', block: 'start' });
}

// ---- rendering
function paper(f, card) {
  const pg = f.pages[card.p];
  const turn = (pg.rotate + card.r + 360 * 4) % 360;
  const box = innerWidth <= 600 ? 96 : 116;
  const s = box / Math.max(pg.w, pg.h, 1);
  const w = Math.max(18, Math.round(pg.w * s)), h = Math.max(18, Math.round(pg.h * s));
  return { turn, html: `<div class="paper" style="width:${w}px;height:${h}px;transform:rotate(${turn}deg)"><span class="orig">${card.p + 1}쪽</span></div>` };
}
function render() {
  const ok = live();
  const bad = files.filter((f) => f.error && !f.removed);
  $('diag-title').textContent = !ok.length
    ? (bad.length ? '열 수 있는 PDF가 없어요' : 'PDF를 놓아 주세요')
    : `PDF ${ok.length}개, ${cards.length}쪽을 정리해요`;
  $('files').innerHTML = files.filter((f) => !f.removed).map((f) => {
    const n = f.error ? '' : `<span class="pg">${f.pages.length}쪽 · ${bytesStr(f.size)}</span>`;
    const why = f.error ? `<span class="why">${esc(WHY[f.error.code] || f.error.error)}</span>` : '';
    const warn = f.recovered ? '<span class="warn">손상된 부분이 있어 복구해서 읽었어요. 받은 결과를 꼭 열어 확인하세요.</span>' : '';
    return `<li class="${f.error ? 'err' : ''}" style="--fc:var(--f${f.color ?? 0})"><span class="nm">${esc(f.name)}</span>${n}<button type="button" data-rm="${f.id}" aria-label="${esc(f.name)} 빼기">빼기</button>${why}${warn}</li>`;
  }).join('');
  $('cards').innerHTML = cards.length ? cards.map((c, i) => {
    const f = fileById(c.f);
    const { turn, html } = paper(f, c);
    const pg = f.pages[c.p];
    const label = sizeLabel(pg.w, pg.h, turn);
    const turned = c.r % 360 ? `<span class="turn">${(c.r % 360 + 360) % 360 === 270 ? '↺ 90°' : `↻ ${(c.r % 360 + 360) % 360}°`}</span>` : '';
    return `<li class="c${c.sel ? ' sel' : ''}" draggable="true" tabindex="0" data-i="${i}" style="--fc:var(--f${f.color})" aria-label="${i + 1}번, ${esc(f.name)} ${c.p + 1}쪽, ${label}${c.sel ? ', 고름' : ''}">` +
      `<span class="pos">${i + 1}</span><div class="stage">${html}${turned}</div>` +
      `<div class="meta"><span class="fn">${esc(f.name)}</span><span>${label}</span></div>` +
      `<div class="cbtn"><button type="button" class="rl" aria-label="왼쪽으로 돌리기" title="왼쪽으로 돌리기">⟲</button><button type="button" class="rr" aria-label="오른쪽으로 돌리기" title="오른쪽으로 돌리기">⟳</button><button type="button" class="del" aria-label="지우기" title="지우기">✕</button></div></li>`;
  }).join('') : '<li class="empty">카드가 없어요. 위에서 PDF를 더 넣거나 <b>처음대로</b>를 누르세요.</li>';
  const sel = cards.filter((c) => c.sel).length;
  $('sel-info').textContent = sel ? `${sel}장 고름` : '고른 카드 없음';
  for (const id of ['sel-left', 'sel-right', 'sel-del', 'sel-keep', 'sel-none']) $(id).disabled = !sel;
  $('undo').disabled = !undoStack.length;
  $('get-merge').disabled = $('get-split').disabled = !cards.length;
  const used = [...new Set(cards.map((c) => c.f))];
  $('merge-sum').textContent = cards.length ? `${cards.length}쪽을 PDF 하나로 합쳐요` : '합칠 쪽이 없어요';
  $('merge-name').textContent = cards.length ? `저장될 이름: ${mergedName(used)}` : '';
  $('tech-rows').innerHTML = files.map((f) => `<tr><td>${esc(f.name)}</td><td>${f.version ? esc(f.version) : '-'}</td><td>${f.pages ? f.pages.length : '-'}</td><td>${f.removed ? '뺌' : f.error ? esc(f.error.code + ': ' + f.error.error) : f.recovered ? '교차 참조 손상, 객체를 훑어 복구' : '정상'}</td></tr>`).join('');
  if (focusAt >= 0) {
    const el = $('cards').querySelector(`[data-i="${Math.min(focusAt, cards.length - 1)}"]`);
    if (el) el.focus({ preventScroll: false });
    focusAt = -1;
  }
  planSplit();
}
function stem(name) {
  const s = name.replace(/^.*[\\/]/, '').replace(/\.pdf$/i, '').replace(/[\x00-\x1f\\/:*?"<>|]/g, '_').trim().replace(/\.+$/, '');
  return s || '문서';
}
function mergedName(used) {
  const first = cards.length ? fileById(cards[0].f).name : '문서';
  return used.length > 1 ? `${stem(first)} 외 ${used.length - 1}개 (합침).pdf` : `${stem(first)} (편집).pdf`;
}

// ---- edits
function turn(idx, by) { snap(); for (const i of idx) cards[i].r += by; render(); }
function remove(idx) { snap(); const s = new Set(idx); cards = cards.filter((_, i) => !s.has(i)); render(); }
function move(idx, to) {
  const s = new Set(idx);
  const moving = idx.map((i) => cards[i]);
  const rest = cards.filter((_, i) => !s.has(i));
  const at = to - idx.filter((i) => i < to).length;
  snap();
  rest.splice(Math.max(0, Math.min(at, rest.length)), 0, ...moving);
  cards = rest;
  render();
}
const selected = () => cards.map((c, i) => (c.sel ? i : -1)).filter((i) => i >= 0);

$('cards').addEventListener('click', (e) => {
  const li = e.target.closest('.c');
  if (!li) return;
  const i = +li.dataset.i;
  if (e.target.closest('.rl')) { focusAt = i; turn([i], -90); return; }
  if (e.target.closest('.rr')) { focusAt = i; turn([i], 90); return; }
  if (e.target.closest('.del')) { focusAt = i; remove([i]); return; }
  if (e.shiftKey && lastClick >= 0) {
    const [a, b] = [Math.min(lastClick, i), Math.max(lastClick, i)];
    for (let k = a; k <= b; k++) cards[k].sel = true;
  } else cards[i].sel = !cards[i].sel;
  lastClick = i;
  focusAt = i;
  render();
});
$('cards').addEventListener('keydown', (e) => {
  const li = e.target.closest('.c');
  if (!li || e.target !== li) return;
  const i = +li.dataset.i;
  const k = e.key;
  if ((k === 'ArrowLeft' || k === 'ArrowRight') && (e.altKey || e.ctrlKey || e.metaKey)) {
    e.preventDefault();
    const to = k === 'ArrowLeft' ? i - 1 : i + 2;
    if (to < 0 || to > cards.length) return;
    focusAt = k === 'ArrowLeft' ? i - 1 : i + 1;
    move([i], to);
  } else if (k === 'ArrowLeft' || k === 'ArrowRight' || k === 'Home' || k === 'End') {
    e.preventDefault();
    const n = k === 'Home' ? 0 : k === 'End' ? cards.length - 1 : i + (k === 'ArrowLeft' ? -1 : 1);
    $('cards').querySelector(`[data-i="${Math.max(0, Math.min(n, cards.length - 1))}"]`)?.focus();
  } else if (k === 'r' || k === 'R') {
    e.preventDefault(); focusAt = i; turn([i], e.shiftKey ? -90 : 90);
  } else if (k === 'Delete' || k === 'Backspace') {
    e.preventDefault(); focusAt = i; remove([i]);
  } else if (k === ' ' || k === 'Enter') {
    e.preventDefault(); cards[i].sel = !cards[i].sel; lastClick = i; focusAt = i; render();
  }
});

// drag to reorder (a selected card drags every selected card with it)
let dragFrom = null;
const clearMarks = () => { for (const el of $('cards').querySelectorAll('.before,.after,.dragging')) el.classList.remove('before', 'after', 'dragging'); };
$('cards').addEventListener('dragstart', (e) => {
  const li = e.target.closest('.c');
  if (!li) return;
  dragFrom = +li.dataset.i;
  li.classList.add('dragging');
  e.dataTransfer.effectAllowed = 'move';
  e.dataTransfer.setData('text/plain', String(dragFrom));
});
function dropAt(e) {
  const li = e.target.closest('.c');
  if (!li) return cards.length;
  const r = li.getBoundingClientRect();
  return +li.dataset.i + (e.clientX > r.left + r.width / 2 ? 1 : 0);
}
$('cards').addEventListener('dragover', (e) => {
  if (dragFrom === null) return;
  e.preventDefault();
  const li = e.target.closest('.c');
  for (const el of $('cards').querySelectorAll('.before,.after')) el.classList.remove('before', 'after');
  if (li) { const r = li.getBoundingClientRect(); li.classList.add(e.clientX > r.left + r.width / 2 ? 'after' : 'before'); }
});
$('cards').addEventListener('drop', (e) => {
  if (dragFrom === null) return;
  e.preventDefault();
  e.stopPropagation();
  const to = dropAt(e);
  const group = cards[dragFrom].sel ? selected() : [dragFrom];
  focusAt = Math.max(0, to - group.filter((i) => i < to).length);
  dragFrom = null;
  clearMarks();
  move(group, to);
});
$('cards').addEventListener('dragend', () => { dragFrom = null; clearMarks(); });

// toolbar
$('pick-form').addEventListener('submit', async (e) => {
  e.preventDefault();
  const st = $('pick-status');
  st.className = 'status';
  const { meta } = await call('select', new Uint8Array(0), { count: cards.length, ranges: $('range').value });
  if (meta.error) { st.className = 'status err'; st.textContent = rangeWhy(meta); return; }
  const on = new Set(meta.positions.map((p) => p - 1));
  cards.forEach((c, i) => { c.sel = on.has(i); });
  st.textContent = `${on.size}장을 골랐어요. 아래 단추로 돌리거나 지우거나 그 쪽만 남기세요.`;
  render();
});
$('sel-left').addEventListener('click', () => turn(selected(), -90));
$('sel-right').addEventListener('click', () => turn(selected(), 90));
$('sel-del').addEventListener('click', () => remove(selected()));
$('sel-keep').addEventListener('click', () => { const s = new Set(selected()); remove(cards.map((_, i) => i).filter((i) => !s.has(i))); });
$('sel-none').addEventListener('click', () => { for (const c of cards) c.sel = false; render(); });
$('undo').addEventListener('click', undo);
$('reset').addEventListener('click', () => { snap(); for (const f of files) if (f.removed && !f.error) f.removed = false; cards = fresh(); render(); });
$('files').addEventListener('click', (e) => {
  const b = e.target.closest('[data-rm]');
  if (!b) return;
  const id = +b.dataset.rm;
  snap();
  fileById(id).removed = true;
  cards = cards.filter((c) => c.f !== id);
  render();
});
document.addEventListener('keydown', (e) => {
  if ((e.ctrlKey || e.metaKey) && e.key === 'z' && !/^(INPUT|TEXTAREA)$/.test(document.activeElement?.tagName || '')) { e.preventDefault(); undo(); }
});

// ---- merge and split
function packed() {
  const used = [...new Set(cards.map((c) => c.f))];
  const at = new Map(used.map((id, k) => [id, k]));
  return {
    bytes: pdfmergePack(used.map((id) => fileById(id).bytes)),
    picks: cards.map((c) => [at.get(c.f), c.p, c.r]),
    names: used.map((id) => fileById(id).name),
  };
}
async function getMerge() {
  const st = $('merge-status'), btn = $('get-merge');
  btn.disabled = true;
  st.className = 'status';
  st.textContent = '합치는 중…';
  try {
    const p = packed();
    const { meta, data } = await call('merge', p.bytes, { picks: p.picks, names: p.names });
    if (meta.error) throw new Error(WHY[meta.code] || meta.error);
    await save(meta.name, data, 'application/pdf');
    if (mergedUrl) URL.revokeObjectURL(mergedUrl);
    mergedUrl = URL.createObjectURL(new Blob([data], { type: 'application/pdf' }));
    // the artifact viewer blocks new windows; there the saved file is the preview
    $('open-merged').hidden = !!window.claude;
    st.className = 'status ok';
    st.textContent = `저장했어요: ${meta.name} (${meta.pages}쪽, ${bytesStr(data.length)})`;
  } catch (e) {
    st.className = 'status err';
    st.textContent = e && e.code === 'declined' ? '저장을 취소했어요' : `합치지 못했어요: ${e.message || e.code || e}`;
  } finally { btn.disabled = !cards.length; }
}
function splitOpts() {
  const how = document.querySelector('input[name=how]:checked').value;
  const base = cards.length ? fileById(cards[0].f).name : '문서';
  return { split: how, n: Math.max(1, Math.floor(+$('every-n').value || 1)), ranges: $('split-ranges').value, base };
}
let planSeq = 0;
async function planSplit() {
  const seq = ++planSeq;
  const st = $('split-status');
  if (!cards.length) { $('parts').innerHTML = ''; $('split-name').textContent = ''; return; }
  const o = splitOpts();
  const { meta } = await call('plan', new Uint8Array(0), { ...o, count: cards.length });
  if (seq !== planSeq) return;
  if (meta.error) {
    $('parts').innerHTML = '';
    $('split-name').textContent = '';
    st.className = 'status err';
    st.textContent = rangeWhy(meta);
    $('get-split').disabled = true;
    return;
  }
  if (st.classList.contains('err')) { st.className = 'status'; st.textContent = ''; }
  $('get-split').disabled = false;
  const MAX = 24;
  $('parts').innerHTML = meta.parts.slice(0, MAX).map((p) => `<li><span class="nm">${esc(p.name)}</span><span class="n">${p.positions.length}쪽</span></li>`).join('') +
    (meta.parts.length > MAX ? `<li class="more">외 ${meta.parts.length - MAX}개</li>` : '');
  $('split-name').textContent = `파일 ${meta.parts.length}개를 zip 하나로: ${zipName(meta.parts)}`;
}
const zipName = (parts) => (parts[0] ? parts[0].name.replace(/ \([^()]*쪽\)( \(\d+\))?\.pdf$/, '') : '문서') + ' (나눔).zip';
async function getSplit() {
  const st = $('split-status'), btn = $('get-split');
  btn.disabled = true;
  st.className = 'status';
  st.textContent = '나누는 중…';
  try {
    const p = packed();
    const wall = Math.floor(Date.now() / 1000) - new Date().getTimezoneOffset() * 60;
    const { meta, data } = await call('split', p.bytes, { picks: p.picks, ...splitOpts(), mtime: wall });
    if (meta.error) throw new Error(meta.code.startsWith('range-') ? rangeWhy(meta) : WHY[meta.code] || meta.error);
    const name = zipName(meta.parts);
    await save(name, data, 'application/zip');
    st.className = 'status ok';
    st.textContent = `저장했어요: ${name} (PDF ${meta.parts.length}개, ${bytesStr(data.length)})`;
  } catch (e) {
    st.className = 'status err';
    st.textContent = e && e.code === 'declined' ? '저장을 취소했어요' : `나누지 못했어요: ${e.message || e.code || e}`;
  } finally { btn.disabled = !cards.length; }
}
$('get-merge').addEventListener('click', getMerge);
$('get-split').addEventListener('click', getSplit);
$('open-merged').addEventListener('click', () => { if (mergedUrl) window.open(mergedUrl, '_blank', 'noopener'); });
for (const el of document.querySelectorAll('input[name=how]')) el.addEventListener('change', planSplit);
$('every-n').addEventListener('input', () => { document.querySelector('input[name=how][value=every]').checked = true; planSplit(); });
$('split-ranges').addEventListener('input', () => { document.querySelector('input[name=how][value=ranges]').checked = true; planSplit(); });
for (const tab of document.querySelectorAll('[role=tab]')) {
  tab.addEventListener('click', () => {
    for (const t of document.querySelectorAll('[role=tab]')) {
      const on = t === tab;
      t.setAttribute('aria-selected', String(on));
      $(t.getAttribute('aria-controls')).hidden = !on;
    }
  });
}

// ---- files in
function dropZone(el) {
  el.addEventListener('dragover', (e) => { if (dragFrom !== null) return; e.preventDefault(); el.classList.add('over'); });
  el.addEventListener('dragleave', () => el.classList.remove('over'));
  el.addEventListener('drop', (e) => { if (dragFrom !== null) return; e.preventDefault(); e.stopPropagation(); el.classList.remove('over'); if (e.dataTransfer.files.length) addFiles([...e.dataTransfer.files]); });
}
dropZone($('drop'));
$('in-files').addEventListener('change', (e) => { addFiles([...e.target.files]); e.target.value = ''; });
$('add-more').addEventListener('click', () => $('in-more').click());
$('in-more').addEventListener('change', (e) => { addFiles([...e.target.files]); e.target.value = ''; });
document.addEventListener('dragover', (e) => e.preventDefault());
document.addEventListener('drop', (e) => { e.preventDefault(); if (dragFrom === null && e.dataTransfer?.files?.length) addFiles([...e.dataTransfer.files]); });

// ---- sample files, written here (plain PDF 1.4, Helvetica), so the page can be tried at once
function samplePdf(title, pages) {
  const objs = ['<</Type/Catalog/Pages 2 0 R>>', '', '<</Type/Font/Subtype/Type1/BaseFont/Helvetica>>'];
  const kids = [];
  pages.forEach(([w, h, rot], i) => {
    const text = `0.85 0.9 0.95 rg 24 24 ${w - 48} ${h - 48} re f 0 0 0 rg BT /F1 30 Tf 56 ${h - 110} Td (${title}) Tj /F1 18 Tf 0 -40 Td (Page ${i + 1} of ${pages.length}) Tj ET`;
    objs.push(`<</Type/Page/Parent 2 0 R/MediaBox[0 0 ${w} ${h}]${rot ? `/Rotate ${rot}` : ''}/Resources<</Font<</F1 3 0 R>>>>/Contents ${objs.length + 2} 0 R>>`);
    kids.push(`${objs.length} 0 R`);
    objs.push(`<</Length ${text.length}>>\nstream\n${text}\nendstream`);
  });
  objs[1] = `<</Type/Pages/Kids[${kids.join(' ')}]/Count ${pages.length}>>`;
  let out = '%PDF-1.4\n';
  const off = [];
  objs.forEach((o, i) => { off.push(out.length); out += `${i + 1} 0 obj\n${o}\nendobj\n`; });
  const x = out.length;
  out += `xref\n0 ${objs.length + 1}\n0000000000 65535 f \n` + off.map((o) => String(o).padStart(10, '0') + ' 00000 n \n').join('');
  out += `trailer\n<</Size ${objs.length + 1}/Root 1 0 R>>\nstartxref\n${x}\n%%EOF\n`;
  return Uint8Array.from(out, (c) => c.charCodeAt(0));
}
$('try-sample').addEventListener('click', () => addFiles([
  { name: '견본-계약서.pdf', bytes: samplePdf('SAMPLE CONTRACT', [[595, 842], [595, 842], [595, 842]]) },
  { name: '견본-영수증.pdf', bytes: samplePdf('SAMPLE RECEIPT', [[842, 595], [595, 842, 90]]) },
]));
getEngine().catch(() => {});
}
