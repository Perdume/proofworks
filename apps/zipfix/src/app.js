{
// The WASM module (base64, filled in by build.py) runs in a Web Worker so a
// big archive does not freeze the page; where a worker cannot start, it runs here.
const WASM_B64 = '__WASM_B64__';
const $ = (id) => document.getElementById(id);
const esc = (s) => String(s).replace(/[&<>"']/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' })[c]);
const GLUE = zipfixCall.toString() + '\n' + zipfixPack.toString();

let engine = null;
async function getEngine() {
  if (engine) return engine;
  const bin = Uint8Array.from(atob(WASM_B64), (c) => c.charCodeAt(0));
  const mod = await WebAssembly.compile(bin);
  engine = await startWorker(mod).catch(() => null);
  if (!engine) {
    const inst = await WebAssembly.instantiate(mod, {});
    engine = { call: async (op, bytes, opts) => zipfixCall(inst.exports, op, bytes, opts) };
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
  try { const r = zipfixCall(ex, m.op, m.bytes, m.opts); postMessage({ id: m.id, meta: r.meta, data: r.data }, [r.data.buffer]); }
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
async function save(name, bytes) {
  const blob = new Blob([bytes], { type: 'application/zip' });
  if (window.claude?.use) {
    await Promise.race([dlReady, new Promise((r) => setTimeout(r, 1500))]);
    if (downloads) { await downloads.save({ filename: name, data: blob }); return 'saved'; }
  }
  const a = document.createElement('a');
  a.href = URL.createObjectURL(blob);
  a.download = name;
  document.body.append(a);
  a.click();
  setTimeout(() => { URL.revokeObjectURL(a.href); a.remove(); }, 4000);
  return 'saved';
}

// ---- words
const NOTE = {
  composed: '흩어진 자음·모음을 합침', 'flag-wrong': '잘못 적힌 표시를 바로잡음', 'parent-removed': '폴더 밖으로 풀리는 경로를 막음',
  'absolute-removed': '절대 경로를 정리', backslash: '\\ 를 / 로 바꿈', 'windows-char': '윈도우에서 못 쓰는 글자를 바꿈',
  'windows-reserved': '윈도우 예약 이름을 피함', 'windows-trailing': '끝의 점·공백을 지움', 'too-long': '너무 긴 이름을 줄임',
  renumbered: '겹치는 이름에 번호를 붙임', 'duplicate-dir': '겹치는 폴더를 하나로', empty: '이름이 비어 뺌',
};
const JUNK = { macosx: '맥이 넣은 숨은 정보(__MACOSX)', appledouble: '맥이 넣은 숨은 정보(._)', 'ds-store': '맥 폴더 설정(.DS_Store)',
  'mac-volume': '맥 디스크 정보', 'mac-icon': '맥 폴더 아이콘', 'thumbs-db': '윈도우 미리보기 캐시(Thumbs.db)', 'desktop-ini': '윈도우 폴더 설정(desktop.ini)', 'recycle-bin': '휴지통' };
const SOURCE = { 'utf8-flag': 'UTF-8 (표시 있음)', 'unicode-path': 'CP949 + 유니코드 경로 필드(0x7075)', ascii: 'ASCII', utf8: 'UTF-8 (표시 없음, 맥·리눅스식)', cp949: 'CP949 (표시 없음, 윈도우식)', cp437: '알 수 없음(CP437로 읽음)' };
function did(it) {
  const out = [];
  const gone = it.action === 'drop';
  for (const n of it.notes) {
    if (gone && !n.startsWith('junk:') && n !== 'empty' && n !== 'duplicate-dir') continue;
    if (n.startsWith('junk:')) out.push(JUNK[n.slice(5)] + (it.action === 'drop' ? ' · 뺌' : ''));
    else if (n.startsWith('cp949-lossy:')) out.push(`옛 방식에 없는 글자(${n.slice(12)})를 바꿈`);
    else if (NOTE[n]) out.push(NOTE[n]);
  }
  if (it.action === 'rename' && (it.source === 'utf8' || it.source === 'cp949' || it.source === 'unicode-path') && !out.length) out.push('어디서나 읽히는 방식으로 다시 적음');
  if (it.action === 'rename' && !out.length) out.push('이름 표시 방식을 바로잡음');
  if (it.action === 'keep') out.push('그대로');
  if (it.encrypted) out.push('암호 그대로');
  return out.join(' · ');
}
const bytesStr = (n) => n < 1024 ? `${n} B` : n < 1048576 ? `${(n / 1024).toFixed(1)} KB` : n < 1073741824 ? `${(n / 1048576).toFixed(1)} MB` : `${(n / 1073741824).toFixed(2)} GB`;

// ---- fix tab
let fixFile = null, fixBytes = null;
const fixOpts = () => ({ target: document.querySelector('input[name=target]:checked').value, drop_junk: $('opt-junk').checked, windows_safe: $('opt-win').checked });
const fixedName = (n) => n.replace(/\.zip$/i, '') + ' (이름 고침).zip';
const MAX_ROWS = 400;

async function analyzeFix() {
  const st = $('fix-status');
  st.className = 'status';
  st.textContent = '읽는 중…';
  try {
    const eng = await getEngine();
    const { meta } = await eng.call('analyze', fixBytes.slice(), fixOpts());
    if (meta.error) throw new Error(meta.error);
    renderFix(meta);
    st.textContent = '';
  } catch (e) {
    $('fix-out').hidden = false;
    $('diag-title').textContent = '이 파일은 압축파일(.zip)로 읽을 수 없어요';
    $('diag-facts').innerHTML = `<li>${esc(String(e.message || e).replace(/^.*?:\s*/, ''))}</li>`;
    $('rows').innerHTML = ''; $('tech-rows').innerHTML = '';
    $('get-fix').disabled = true;
    st.textContent = '';
  }
}

function renderFix(r) {
  $('fix-out').hidden = false;
  $('get-fix').disabled = false;
  $('fix-file').textContent = `${fixFile.name} · ${bytesStr(fixFile.size)} · 항목 ${r.entries}개`;
  const t = { mac: '맥(또는 리눅스)에서 만든 압축이에요', windows: '윈도우에서 만든 압축이에요', mixed: '맥과 윈도우에서 만든 이름이 섞여 있어요', fine: '이름은 이미 어디서나 제대로 보여요' }[r.origin];
  $('diag-title').textContent = r.clean ? '고칠 것이 없어요. 그대로 쓰셔도 돼요' : t;
  const facts = [];
  const where = r.origin === 'windows' ? '맥이나 다른 프로그램에서' : r.origin === 'mac' ? '윈도우에서' : '다른 컴퓨터에서';
  if (r.garbled) facts.push(`${where} 이름 <b>${r.garbled}개</b>가 깨지거나 흩어져 보여요`);
  if (r.decomposed) facts.push(`자음·모음이 나뉘어 적힌 이름 <b>${r.decomposed}개</b>를 합칠게요`);
  const junk = r.items.filter((i) => i.action === 'drop' && i.notes.some((n) => n.startsWith('junk:'))).length;
  if (junk) facts.push(`몰래 들어간 파일 <b>${junk}개</b>를 뺄게요`);
  const unsafe = r.items.filter((i) => i.notes.some((n) => n === 'parent-removed' || n === 'absolute-removed')).length;
  if (unsafe) facts.push(`폴더 밖에 풀리도록 꾸민 이름 <b>${unsafe}개</b>를 막았어요`);
  const win = r.items.filter((i) => i.notes.some((n) => n.startsWith('windows-') || n === 'too-long')).length;
  if (win) facts.push(`윈도우에서 못 쓰는 이름 <b>${win}개</b>를 바꿀게요`);
  const ren = r.items.filter((i) => i.notes.includes('renumbered')).length;
  if (ren) facts.push(`합치면 겹치는 이름 <b>${ren}개</b>에 번호를 붙일게요`);
  if (r.encrypted) facts.push(`암호가 걸린 파일 <b>${r.encrypted}개</b>는 같은 암호로 그대로 열려요`);
  facts.push('파일 내용은 한 바이트도 바꾸지 않아요');
  $('diag-facts').innerHTML = facts.map((f) => `<li>${f}</li>`).join('');
  $('get-fix-name').textContent = `저장될 이름: ${fixedName(fixFile.name)}`;
  const order = [...r.items].sort((a, b) => (a.action === 'keep') - (b.action === 'keep'));
  const H = ['보이던 이름', '고친 이름', '한 일'];
  $('rows').innerHTML = order.slice(0, MAX_ROWS).map((it) => {
    const same = it.seen_elsewhere === it.name;
    return `<tr class="row-${it.action}"><td class="before${same ? ' same' : ''}" data-l="${H[0]}">${esc(it.seen_elsewhere)}</td>` +
      `<td class="after" data-l="${H[1]}">${it.action === 'drop' ? esc(it.read) : esc(it.name)}</td><td data-l="${H[2]}">${esc(did(it))}</td></tr>`;
  }).join('');
  $('rows-more').textContent = r.items.length > MAX_ROWS ? `외 ${r.items.length - MAX_ROWS}개 (모두 같은 규칙으로 고쳐요)` : '';
  $('tech-summary').textContent = `바뀌는 이름 ${r.renamed}개, 빼는 항목 ${r.dropped}개, 그대로 ${r.entries - r.renamed - r.dropped}개. 요즘 컴퓨터용은 NFC로 합친 UTF-8 이름에 UTF-8 표시(일반 목적 비트 11)를 켜고 유닉스에서 만든 항목으로 적고, 옛 윈도우용은 CP949 이름을 표시 없이 DOS에서 만든 항목으로 적어요. 데이터와 CRC-32는 원본 그대로 복사해요.`;
  $('tech-rows').innerHTML = r.items.slice(0, MAX_ROWS).map((it) =>
    `<tr><td>${it.index}</td><td>${esc(SOURCE[it.source] || it.source)}</td><td><code>${esc(it.raw.length > 96 ? it.raw.slice(0, 96) + '…' : it.raw)}</code></td><td>${esc(it.notes.join(' '))}</td></tr>`).join('');
}

async function getFix() {
  const st = $('fix-status'), btn = $('get-fix');
  btn.disabled = true;
  st.className = 'status';
  st.textContent = '고치는 중…';
  try {
    const eng = await getEngine();
    const { meta, data } = await eng.call('fix', fixBytes.slice(), fixOpts());
    if (meta.error) throw new Error(meta.error);
    renderFix(meta);
    await save(fixedName(fixFile.name), data);
    st.textContent = `저장했어요 (${bytesStr(data.length)})`;
  } catch (e) {
    st.className = 'status err';
    st.textContent = e && e.code === 'declined' ? '저장을 취소했어요' : `저장하지 못했어요: ${e.message || e.code || e}`;
  } finally { btn.disabled = false; }
}

async function takeZip(file) {
  if (!file) return;
  fixFile = file;
  fixBytes = new Uint8Array(await file.arrayBuffer());
  await analyzeFix();
}

// ---- make tab
let makeFiles = [];
const makeOpts = () => ({ target: document.querySelector('input[name=mtarget]:checked').value });
function makeName() {
  const tops = new Set(makeFiles.map((f) => f.path.split('/')[0]));
  const single = tops.size === 1 && makeFiles.some((f) => f.path.includes('/'));
  return (single ? [...tops][0].normalize('NFC') : '압축') + '.zip';
}
async function readEntry(entry, out) {
  if (entry.isFile) {
    const f = await new Promise((ok, bad) => entry.file(ok, bad));
    out.push({ path: entry.fullPath.replace(/^\//, ''), file: f });
  } else if (entry.isDirectory) {
    out.push({ path: entry.fullPath.replace(/^\//, '') + '/', file: null });
    const reader = entry.createReader();
    for (;;) {
      const batch = await new Promise((ok, bad) => reader.readEntries(ok, bad));
      if (!batch.length) break;
      for (const e of batch) await readEntry(e, out);
    }
  }
}
async function takeFiles(list) {
  const st = $('make-status');
  st.className = 'status';
  st.textContent = '파일 읽는 중…';
  makeFiles = [];
  for (const x of list) {
    makeFiles.push({ path: x.path, mtime: x.file ? x.file.lastModified / 1000 : NaN, data: x.file ? new Uint8Array(await x.file.arrayBuffer()) : new Uint8Array(0) });
  }
  st.textContent = '';
  await previewMake();
}
async function previewMake() {
  if (!makeFiles.length) return;
  const eng = await getEngine();
  const { meta } = await eng.call('make', zipfixPack(makeFiles.map((f) => ({ path: f.path, mtime: f.mtime }))), makeOpts());
  if (meta.error) throw new Error(meta.error);
  $('make-out').hidden = false;
  const files = meta.items.filter((i) => !i.dir && i.action !== 'drop').length;
  const total = makeFiles.reduce((s, f) => s + f.data.length, 0);
  $('make-title').textContent = `파일 ${files}개, ${bytesStr(total)}를 어디서나 이름이 바로 보이는 압축으로 만들어요`;
  const facts = [];
  if (meta.decomposed) facts.push(`맥식으로 나뉜 이름 <b>${meta.decomposed}개</b>를 합쳐요`);
  if (meta.dropped) facts.push(`보낼 필요 없는 파일 <b>${meta.dropped}개</b>는 빼요`);
  const win = meta.items.filter((i) => i.notes.some((n) => n.startsWith('windows-'))).length;
  if (win) facts.push(`윈도우에서 못 쓰는 이름 <b>${win}개</b>를 바꿔요`);
  facts.push('사진·동영상·압축처럼 이미 압축된 파일은 그대로 담아요');
  $('make-facts').innerHTML = facts.map((f) => `<li>${f}</li>`).join('');
  $('get-make-name').textContent = `저장될 이름: ${makeName()}`;
  const H = ['넣을 이름', '크기', '한 일'];
  $('make-rows').innerHTML = meta.items.slice(0, MAX_ROWS).map((it) =>
    `<tr class="${it.action === 'drop' ? 'row-drop' : ''}"><td class="after" data-l="${H[0]}">${esc(it.action === 'drop' ? it.read : it.name)}</td><td class="size" data-l="${H[1]}">${it.dir ? '폴더' : bytesStr(it.size)}</td><td data-l="${H[2]}">${esc(it.action === 'drop' || it.notes.length ? did(it) : '')}</td></tr>`).join('');
  $('make-more').textContent = meta.items.length > MAX_ROWS ? `외 ${meta.items.length - MAX_ROWS}개` : '';
}
async function getMake() {
  const st = $('make-status'), btn = $('get-make');
  btn.disabled = true;
  st.className = 'status';
  st.textContent = '압축하는 중…';
  try {
    const eng = await getEngine();
    const { meta, data } = await eng.call('make', zipfixPack(makeFiles), makeOpts());
    if (meta.error) throw new Error(meta.error);
    await save(makeName(), data);
    st.textContent = `저장했어요 (${bytesStr(data.length)})`;
  } catch (e) {
    st.className = 'status err';
    st.textContent = e && e.code === 'declined' ? '저장을 취소했어요' : `만들지 못했어요: ${e.message || e.code || e}`;
  } finally { btn.disabled = false; }
}

// ---- events
function dropZone(el, onDrop) {
  el.addEventListener('dragover', (e) => { e.preventDefault(); el.classList.add('over'); });
  el.addEventListener('dragleave', () => el.classList.remove('over'));
  el.addEventListener('drop', (e) => { e.preventDefault(); el.classList.remove('over'); onDrop(e.dataTransfer); });
}
dropZone($('drop-fix'), (dt) => takeZip(dt.files[0]));
$('in-fix').addEventListener('change', (e) => takeZip(e.target.files[0]));
dropZone($('drop-make'), async (dt) => {
  const items = [...(dt.items || [])].map((i) => i.webkitGetAsEntry && i.webkitGetAsEntry()).filter(Boolean);
  const out = [];
  if (items.length) { for (const en of items) await readEntry(en, out); }
  else for (const f of dt.files) out.push({ path: f.name, file: f });
  takeFiles(out);
});
$('in-make').addEventListener('change', (e) => takeFiles([...e.target.files].map((f) => ({ path: f.name, file: f }))));
$('pick-folder').addEventListener('click', () => $('in-folder').click());
$('in-folder').addEventListener('change', (e) => takeFiles([...e.target.files].map((f) => ({ path: f.webkitRelativePath || f.name, file: f }))));
for (const el of document.querySelectorAll('input[name=target], #opt-junk, #opt-win')) el.addEventListener('change', () => fixBytes && analyzeFix());
for (const el of document.querySelectorAll('input[name=mtarget]')) el.addEventListener('change', previewMake);
$('get-fix').addEventListener('click', getFix);
$('get-make').addEventListener('click', getMake);
for (const tab of document.querySelectorAll('[role=tab]')) {
  tab.addEventListener('click', () => {
    for (const t of document.querySelectorAll('[role=tab]')) {
      const on = t === tab;
      t.setAttribute('aria-selected', String(on));
      $(t.getAttribute('aria-controls')).hidden = !on;
    }
  });
}
document.addEventListener('dragover', (e) => e.preventDefault());
document.addEventListener('drop', (e) => e.preventDefault());
getEngine().catch(() => {});
}
