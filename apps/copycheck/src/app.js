{
// The engine (WASM, zlib-compressed and base64, filled in by build.py) runs in a Web Worker so
// a large class does not freeze the page; where a worker cannot start, it runs here.
const WASM_Z = '__WASM_Z_B64__';
const EXAMPLE = __EXAMPLE__;
const $ = (id) => document.getElementById(id);
const esc = (s) => String(s).replace(/[&<>"']/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' })[c]);
const GLUE = ccCall.toString() + '\n' + ccPack.toString();
const b64bytes = (s) => Uint8Array.from(atob(s), (c) => c.charCodeAt(0));

async function wasmBytes() {
  const z = b64bytes(WASM_Z);
  if (typeof DecompressionStream === 'function') {
    try {
      const s = new Blob([z]).stream().pipeThrough(new DecompressionStream('deflate'));
      return new Uint8Array(await new Response(s).arrayBuffer());
    } catch { /* the inflater in the glue below */ }
  }
  return ccInflate(z);
}
let engine = null;
async function getEngine() {
  if (engine) return engine;
  const mod = await WebAssembly.compile(await wasmBytes());
  engine = await startWorker(mod).catch(() => null);
  if (!engine) {
    const inst = await WebAssembly.instantiate(mod, {});
    engine = { call: async (op, bytes, opts) => ccCall(inst.exports, op, bytes, opts) };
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
  try { const r = ccCall(ex, m.op, m.bytes, m.opts); postMessage({ id: m.id, meta: r.meta, data: r.data }, [r.data.buffer]); }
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

// ---- inputs: assignments (files, archives, folders) and the texts everyone was given
const lists = { docs: [], sheet: [] };
const sizeStr = (n) => n < 1024 ? `${n} B` : n < 1048576 ? `${(n / 1024).toFixed(1)} KB` : `${(n / 1048576).toFixed(1)} MB`;
function sameBytes(a, b) {
  if (a.length !== b.length) return false;
  for (let i = 0; i < a.length; i++) if (a[i] !== b[i]) return false;
  return true;
}
// the same bytes as a file before it in the list (empty files say nothing)
const isCopy = (f, i, list) => f.data.length > 0 && list.slice(0, i).some((x) => sameBytes(x.data, f.data));
function add(which, files) {
  if (!files.length) { showError('파일이 하나도 없어요. 폴더라면 안에 파일이 들어 있는지 확인해 주세요.'); return; }
  const list = lists[which];
  for (const f of files) {
    // an assignment that comes twice stays, since two students may have handed in one file
    if (which === 'docs' || !list.some((x) => x.name === f.name && sameBytes(x.data, f.data))) list.push(f);
  }
  showList(which);
  $('error').classList.add('hidden');
  schedule(250);
}
function showList(which) {
  const list = lists[which];
  const copies = list.map(isCopy);
  $(which + '-list').innerHTML = list.map((f, i) =>
    `<li><span class="fname" title="${esc(f.name)}">${esc(f.name)}</span>${copies[i] ? '<small class="twin">앞 파일과 똑같음</small>' : ''}${f.lost ? '<small class="lost">열지 못함</small>' : `<small>${sizeStr(f.data.length)}</small>`}` +
    `<button type="button" class="x" data-which="${which}" data-i="${i}" aria-label="${esc(f.name)} 빼기">×</button></li>`).join('');
  const total = list.reduce((s, f) => s + f.data.length, 0);
  $(which + '-count').textContent = list.length ? `${list.length}개 · ${sizeStr(total)}` : '';
  if (which === 'docs') {
    $('clear-docs').classList.toggle('hidden', !list.length);
    $('one-each').classList.toggle('hidden', !copies.includes(true));
  }
}
document.addEventListener('click', (e) => {
  const b = e.target.closest && e.target.closest('button.x');
  if (!b) return;
  lists[b.dataset.which].splice(Number(b.dataset.i), 1);
  showList(b.dataset.which);
  schedule(250);
});
$('clear-docs').addEventListener('click', () => { lists.docs = []; showList('docs'); hideResult(); });
$('one-each').addEventListener('click', () => { lists.docs = lists.docs.filter((f, i, l) => !isCopy(f, i, l)); showList('docs'); schedule(250); });
// what the browser cannot open stays in the list, and the engine says it with the files it cannot read
const lost = (name) => ({ name, data: new Uint8Array(0), lost: true });
const read = async (name, file) => {
  try { return { name, data: new Uint8Array(await (await file).arrayBuffer()) }; } catch { return lost(name); }
};
const readFiles = (fs) => Promise.all([...fs].map((f) => read(f.webkitRelativePath || f.name, f)));
// a dropped entry with the methods of a file system handle
function asHandle(entry) {
  const ask = (o, what) => new Promise((ok, bad) => o[what](ok, bad));
  return {
    kind: entry.isDirectory ? 'directory' : 'file',
    name: entry.name,
    getFile: () => ask(entry, 'file'),
    async *values() {
      const r = entry.createReader();
      for (let batch; (batch = await ask(r, 'readEntries')).length;) yield* batch.map(asHandle);
    },
  };
}
async function walk(h, name, out, depth) {
  if (h.kind === 'file') { out.push(await read(name, h.getFile())); return; }
  try {
    if (depth > 32) throw new Error('folders nested too deep');
    for await (const x of h.values()) await walk(x, `${name}/${x.name}`, out, depth + 1);
  } catch { out.push(lost(name + '/')); }
}
// what was dropped: files, and folders walked to their files. Chrome and Edge give a page opened
// from a file handles only (their entries fail), Firefox and Safari have only entries. The drop
// event holds all of them until the first await.
async function dropped(dt) {
  const items = [...(dt.items || [])].filter((i) => i.kind === 'file').map((i) => ({
    file: i.getAsFile(),
    entry: i.webkitGetAsEntry && i.webkitGetAsEntry(),
    handle: i.getAsFileSystemHandle ? i.getAsFileSystemHandle().catch(() => null) : null,
  }));
  if (!items.length) return readFiles(dt.files);
  const out = [];
  for (const { file, entry, handle } of items) {
    const h = (await handle) || (entry && asHandle(entry));
    if (h) await walk(h, h.name, out, 0);
    else if (file) out.push(await read(file.name, file)); // from another program, not on the disk
  }
  return out;
}
for (const [which, input, slot, drop] of [['docs', 'file-docs', 'slot-docs', 'drop-docs'], ['sheet', 'file-sheet', 'slot-sheet', 'drop-sheet']]) {
  $(input).addEventListener('change', async () => { add(which, await readFiles($(input).files)); $(input).value = ''; });
  $(slot).addEventListener('dragover', (e) => { e.preventDefault(); $(drop).classList.add('over'); });
  $(slot).addEventListener('dragleave', () => $(drop).classList.remove('over'));
  $(slot).addEventListener('drop', async (e) => {
    e.preventDefault();
    e.stopPropagation();
    $(drop).classList.remove('over');
    add(which, await dropped(e.dataTransfer));
  });
}
$('dir-docs').addEventListener('change', async () => { add('docs', await readFiles($('dir-docs').files)); $('dir-docs').value = ''; });
// dropped anywhere else on the page: assignments
document.addEventListener('dragover', (e) => e.preventDefault());
document.addEventListener('drop', async (e) => {
  e.preventDefault();
  add('docs', await dropped(e.dataTransfer));
});
$('try').addEventListener('click', () => {
  lists.docs = EXAMPLE.filter((f) => !f.role).map((f) => ({ name: f.name, data: b64bytes(f.b64) }));
  lists.sheet = EXAMPLE.filter((f) => f.role).map((f) => ({ name: f.name, data: b64bytes(f.b64) }));
  showList('docs');
  showList('sheet');
  run();
});

// ---- options
const opts = (extra) => Object.assign({ min_shared: $('o-short').checked ? 1 : 2, common: $('o-common').checked ? 0 : undefined, keep_case: $('o-case').checked, keep_width: $('o-width').checked }, extra || {});
['o-short', 'o-common', 'o-case', 'o-width'].forEach((id) => $(id).addEventListener('change', () => { if (meta) run(); }));

let timer = null;
const ready = () => lists.docs.length >= 2 || (lists.docs.length === 1 && /\.zip$/i.test(lists.docs[0].name));
function schedule(ms) {
  clearTimeout(timer);
  if (ready()) timer = setTimeout(run, ms);
  else hideResult();
}
$('go').addEventListener('click', () => {
  if (!lists.docs.length) { showError('학생 과제 파일을 놓거나 골라 주세요.'); return; }
  run();
});
function showError(msg) {
  $('error').textContent = msg;
  $('error').classList.remove('hidden');
}
function hideResult() {
  meta = null;
  $('result').classList.add('hidden');
}

// ---- checking
let meta = null, seq = 0, cur = { pair: -1, span: -1 };
const packed = () => ccPack([...lists.docs.map((f) => ({ role: 0, ...f })), ...lists.sheet.map((f) => ({ role: 1, ...f }))]);
async function run() {
  clearTimeout(timer);
  if (!lists.docs.length) return;
  const my = ++seq;
  $('busy').textContent = '찾는 중…';
  $('go').disabled = true;
  try {
    const { meta: m } = await (await getEngine()).call('check', packed(), opts({ texts: true }));
    if (my !== seq) return;
    if (m.error) throw new Error(m.error);
    if (m.docs.length + m.skipped.length < 2) {
      hideResult();
      showError(m.docs.length + m.skipped.length === 1 ? '과제 파일이 하나뿐이에요. 둘 이상 놓아 주세요.' : '비교할 과제 파일이 없어요.');
      return;
    }
    $('error').classList.add('hidden');
    render(m);
  } catch (e) {
    if (my !== seq) return;
    // what is shown is not about these files
    hideResult();
    showError('찾지 못했어요: ' + (e && e.message ? e.message : e));
  } finally {
    if (my === seq) { $('busy').textContent = ''; $('go').disabled = false; }
  }
}

const FORMAT = { hwp: '한글(.hwp)', hwpx: '한글(.hwpx)', hml: '한글(.hml)', docx: '워드(.docx)', odt: 'ODT', pdf: 'PDF', txt: '텍스트', html: '웹 문서(.html)', ipynb: '주피터 노트북(.ipynb)' };
const pct = (x) => `${(x * 100).toFixed(1)}%`;
const name = (i) => meta.docs[i].name;
// what is said about a file's pictures (the engine reads no letters in them)
const pictures = (d) => d.format === 'pdf' ? `그림이 있는 쪽 ${d.pictures}쪽` : `그림 ${d.pictures}장`;
const whole = (d) => !d.pictures && !d.unread;
// the other files that are the same as this one, byte for byte
function twins(m, n) {
  const g = m.same_files.find((g) => g.includes(n));
  return g ? `통째로 똑같은 파일: ${g.filter((x) => x !== n).join(', ')}.` : '';
}
function note(p) {
  if (p.same_file) return '파일이 통째로 똑같아요';
  if (p.identical) return whole(meta.docs[p.a]) && whole(meta.docs[p.b]) ? '글 전체가 같아요' : '읽은 글자는 모두 같아요(그림 속 글자는 비교하지 않았어요)';
  if (p.via !== null) return `같은 부분이 모두 ${name(p.via)}에도 있어요(그 글을 거쳤을 수 있어요)`;
  return '';
}
function render(m) {
  const keep = meta && cur.pair >= 0 ? [name(meta.pairs[cur.pair].a), name(meta.pairs[cur.pair].b)].join('\n') : null;
  meta = m;
  $('result').classList.remove('hidden');
  const n = m.pairs.length, same = m.same_files.length, common = m.common.length, part = m.docs.filter((d) => d.unread);
  const found = [n && `같은 구간이 있는 짝 ${n}쌍`, same && `통째로 똑같은 파일 ${same}묶음`, common && `여러 파일에 함께 있는 글 ${common}곳`].filter(Boolean);
  // green only when nothing is shared and everything was read
  $('verdict').classList.toggle('same', m.ok);
  $('headline').textContent = found[0] || (m.docs.length < 2 ? `읽은 과제가 ${m.docs.length}개뿐이라 비교하지 못했어요`
    : m.ok ? '같은 구간이 있는 짝이 없어요' : '읽은 글에는 같은 구간이 있는 짝이 없어요');
  const facts = [`<li>과제 ${m.docs.length}개 비교</li>`];
  if (m.handouts.length) facts.push(`<li>안내문 ${m.handouts.length}개는 빼고</li>`);
  if (found.length && !n && m.docs.length > 1) facts.push('<li>같은 구간이 있는 짝은 없음</li>');
  for (const f of found.slice(1)) facts.push(`<li class="warn">${f}</li>`);
  if (m.skipped.length) facts.push(`<li class="warn">읽지 못한 파일 ${m.skipped.length}개</li>`);
  if (part.length) facts.push(`<li class="warn">일부만 읽은 파일 ${part.length}개</li>`);
  if (m.ignored) facts.push(`<li>건너뛴 파일 ${m.ignored}개(.DS_Store 같은 숨은 파일, 폴더)</li>`);
  facts.push(`<li>${m.options.guarantee}자 이상 같은 구간은 모두 찾았어요</li>`);
  $('facts').innerHTML = facts.join('');
  const notes = [];
  if (same) notes.push(`통째로 똑같은 파일: ${m.same_files.slice(0, 10).map((g) => g.join(' = ')).join(' / ')}${same > 10 ? ` 외 ${same - 10}묶음(아래 '자세히'에 모두 있어요)` : ''}. 실수로 두 번 넣은 파일이면 목록에서 하나를 빼 주세요.`);
  for (const s of m.handouts_skipped) notes.push(`안내문 ${s.name}: ${s.message} 이 글은 빼지 못했어요.`);
  for (const h of m.handouts) if (h.unread) notes.push(`안내문 ${h.name}: ${h.unread} 읽지 못한 글은 빼지 못했어요.`);
  for (const s of m.skipped) notes.push(`${s.name}: ${s.message}`);
  for (const d of part) notes.push(`${d.name}: ${d.unread}`);
  for (const d of m.docs) if (d.warnings.length) notes.push(`${d.name}: ${d.warnings.join(' ')}`);
  const pics = m.docs.filter((d) => d.pictures && !d.unread);
  if (pics.length) notes.push(`그림이 든 파일 ${pics.length}개는 글자만 비교했어요. 그림 속 글자는 읽지 못해요: ${pics.slice(0, 5).map((d) => `${d.name}(${pictures(d)})`).join(', ')}${pics.length > 5 ? ` 외 ${pics.length - 5}개` : ''}`);
  if (n && !common && !m.handouts.length && !lists.sheet.length) notes.push('과제 안내문을 넣지 않았어요. 모두가 받은 안내문·읽기 자료를 넣으면 그 글과 같은 부분은 빼고 찾아요.');
  $('notes').innerHTML = notes.map((t) => `<li>${esc(t)}</li>`).join('');
  $('notes').classList.toggle('hidden', !notes.length);
  $('common-box').classList.toggle('hidden', !common);
  $('common').innerHTML = m.common.map((c) => {
    const all = c.files.length === m.docs.length;
    return `<li><b>${all ? '모든 파일' : '파일'} ${c.files.length}개 · ${c.chars.toLocaleString()}자</b>“${esc(excerpt(m.texts[c.files[0]].slice(c.at16[0], c.at16[1]), 200))}”` +
      (all ? '' : `<small>${esc(c.files.map(name).join(', '))}</small>`) + '</li>';
  }).join('');
  $('pairs-box').classList.toggle('hidden', !n);
  $('pairs').innerHTML = m.pairs.map((p, i) =>
    `<tr data-p="${i}" tabindex="0"><td class="n">${i + 1}</td><td>${esc(name(p.a))}</td><td>${esc(name(p.b))}</td>` +
    `<td class="n">${p.shared_chars.toLocaleString()}자</td><td class="n">${pct(p.score_a)}</td><td class="n">${pct(p.score_b)}</td>` +
    `<td class="n">${p.spans.length}곳</td><td class="note">${esc(note(p))}</td></tr>`).join('');
  const rows = m.docs.map((d, i) => {
    const mine = m.pairs.filter((p) => p.a === i || p.b === i);
    const top = mine.reduce((x, p) => Math.max(x, p.a === i ? p.score_a : p.score_b), 0);
    return `<tr><td>${esc(d.name)}</td><td>${esc((FORMAT[d.format] || d.format) + (d.encoding ? ` (${d.encoding})` : ''))}</td>` +
      `<td class="n">${d.chars.toLocaleString()}</td><td class="n">${mine.length}</td><td class="n">${mine.length ? pct(top) : ''}</td><td>${esc([twins(m, d.name), d.unread, ...d.warnings, d.pictures && !d.unread && pictures(d)].filter(Boolean).join(' '))}</td></tr>`;
  });
  for (const s of m.skipped) rows.push(`<tr class="bad"><td>${esc(s.name)}</td><td colspan="4">읽지 못함</td><td>${esc([twins(m, s.name), s.message].filter(Boolean).join(' '))}</td></tr>`);
  $('tech').innerHTML = rows.join('');
  $('get-status').textContent = '';
  const again = keep === null ? -1 : m.pairs.findIndex((p) => [name(p.a), name(p.b)].join('\n') === keep);
  if (again >= 0) showPair(again, false);
  else if (n) showPair(0, false);
  else { cur = { pair: -1, span: -1 }; $('detail').classList.add('hidden'); }
}

// ---- one pair: both texts side by side, the shared passages marked
function marked(text, ranges) {
  const order = ranges.map((r, k) => ({ s: r[0], e: r[1], k })).sort((x, y) => x.s - y.s);
  let out = '', at = 0;
  for (const r of order) {
    const s = Math.max(r.s, at);
    if (r.e <= s) continue;
    out += esc(text.slice(at, s)) + `<mark data-s="${r.k}">${esc(text.slice(s, r.e))}</mark>`;
    at = r.e;
  }
  return out + esc(text.slice(at));
}
function excerpt(s, max) {
  const t = s.replace(/\s+/g, ' ').trim();
  return t.length > max ? t.slice(0, max) + '…' : t;
}
function showPair(i, scroll) {
  const p = meta.pairs[i];
  cur = { pair: i, span: -1 };
  document.querySelectorAll('#pairs tr').forEach((r) => r.classList.toggle('cur', Number(r.dataset.p) === i));
  $('detail').classList.remove('hidden');
  $('detail-title').textContent = `${i + 1}. ${name(p.a)} ↔ ${name(p.b)}`;
  const n = note(p);
  $('detail-note').textContent = `같은 구간 ${p.spans.length}곳, 같은 글자 ${p.shared_chars.toLocaleString()}자(과제 1의 ${pct(p.score_a)}, 과제 2의 ${pct(p.score_b)}), 같은 지문 ${p.shared_fingerprints}개.` + (n ? ` ${n}.` : '');
  const ta = meta.texts[p.a], tb = meta.texts[p.b];
  $('spans').innerHTML = p.spans.map((s, k) =>
    `<li data-s="${k}"><button type="button"><span class="num">${k + 1}</span><span class="meta">${s.chars}자 · 과제 1 ${s.a_line}줄 ↔ 과제 2 ${s.b_line}줄</span>` +
    `<span class="ov">“${esc(excerpt(ta.slice(s.a16[0], s.a16[1]), 90))}”</span></button></li>`).join('');
  $('head-a').textContent = '과제 1 · ' + name(p.a);
  $('head-b').textContent = '과제 2 · ' + name(p.b);
  $('text-a').innerHTML = marked(ta, p.spans.map((s) => s.a16));
  $('text-b').innerHTML = marked(tb, p.spans.map((s) => s.b16));
  $('pos').textContent = `– / ${p.spans.length}`;
  if (scroll) $('detail').scrollIntoView({ behavior: 'smooth', block: 'start' });
}
function goSpan(k) {
  if (!meta || cur.pair < 0) return;
  const p = meta.pairs[cur.pair];
  if (!p.spans.length) return;
  cur.span = (k + p.spans.length) % p.spans.length;
  document.querySelectorAll('#detail .cur').forEach((e) => e.classList.remove('cur'));
  document.querySelectorAll(`#detail [data-s="${cur.span}"]`).forEach((e) => e.classList.add('cur'));
  for (const id of ['text-a', 'text-b']) {
    const box = $(id), m = box.querySelector(`mark[data-s="${cur.span}"]`);
    if (m) box.scrollTo({ top: Math.max(0, m.offsetTop - box.offsetTop - box.clientHeight / 3), behavior: 'smooth' });
  }
  $('pos').textContent = `${cur.span + 1} / ${p.spans.length}`;
}
$('pairs').addEventListener('click', (e) => { const r = e.target.closest('tr[data-p]'); if (r) showPair(Number(r.dataset.p), true); });
$('pairs').addEventListener('keydown', (e) => { const r = e.target.closest('tr[data-p]'); if (r && (e.key === 'Enter' || e.key === ' ')) { e.preventDefault(); showPair(Number(r.dataset.p), true); } });
$('spans').addEventListener('click', (e) => { const li = e.target.closest('li[data-s]'); if (li) goSpan(Number(li.dataset.s)); });
for (const id of ['text-a', 'text-b']) $(id).addEventListener('click', (e) => { const m = e.target.closest('mark[data-s]'); if (m) goSpan(Number(m.dataset.s)); });
$('next').addEventListener('click', () => goSpan(cur.span + 1));
$('prev').addEventListener('click', () => goSpan(cur.span < 0 ? -1 : cur.span - 1));
document.addEventListener('keydown', (e) => {
  if (!meta || e.ctrlKey || e.metaKey || e.altKey || /^(INPUT|TEXTAREA|SELECT)$/.test(e.target.tagName)) return;
  if (e.key === 'n' || e.key === 'j') { goSpan(cur.span + 1); e.preventDefault(); }
  if (e.key === 'p' || e.key === 'k') { goSpan(cur.span < 0 ? -1 : cur.span - 1); e.preventDefault(); }
});

// ---- the Excel file
$('get-xlsx').addEventListener('click', async () => {
  if (!meta) return;
  const st = $('get-status');
  st.className = 'status';
  st.textContent = '만드는 중…';
  const fname = '과제 같은 구간.xlsx';
  try {
    const { meta: m, data } = await (await getEngine()).call('xlsx', packed(), opts());
    if (m.error) throw new Error(m.error);
    await save(fname, data, 'application/vnd.openxmlformats-officedocument.spreadsheetml.sheet');
    st.textContent = `${fname} 파일을 저장했어요.`;
  } catch (e) {
    st.className = 'status err';
    st.textContent = e && e.code === 'declined' ? '저장을 취소했어요.'
      : e && e.code === 'host_unavailable' ? '이 앱에서는 파일을 저장할 수 없어요. 브라우저나 컴퓨터에서 열어 저장해 주세요.'
      : '만들지 못했어요: ' + (e && e.message ? e.message : e);
  }
});
}
