{
// The WASM module (base64, filled in by build.py) runs in a Web Worker so a
// big document does not freeze the page; where a worker cannot start, it runs here.
const WASM_B64 = '__WASM_B64__';
const $ = (id) => document.getElementById(id);
const esc = (s) => String(s).replace(/[&<>"']/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' })[c]);
const enc = (s) => new TextEncoder().encode(s);
const GLUE = hwpconvCall.toString();
const MAX_FILE = 200 * 1024 * 1024;

let engine = null;
async function getEngine() {
  if (engine) return engine;
  const bin = Uint8Array.from(atob(WASM_B64), (c) => c.charCodeAt(0));
  const mod = await WebAssembly.compile(bin);
  engine = await startWorker(mod).catch(() => null);
  if (!engine) {
    const inst = await WebAssembly.instantiate(mod, {});
    engine = { call: async (op, bytes, opts) => hwpconvCall(inst.exports, op, bytes, opts) };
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
  try { const r = hwpconvCall(ex, m.op, m.bytes, m.opts); postMessage({ id: m.id, meta: r.meta, data: r.data }, [r.data.buffer]); }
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
        // the file's bytes stay with the page (they are converted again later): send a copy
        resolve({ call: (op, bytes, opts) => new Promise((ok, bad) => { const id = ++n; const b = bytes.slice(); waiting.set(id, { ok, bad }); w.postMessage({ id, op, bytes: b, opts }, [b.buffer]); }) });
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
async function call(op, bytes, opts) {
  return (await getEngine()).call(op, bytes, opts);
}

// ---- saving: the artifact viewer's downloads capability, else a plain download link
let downloads;
const dlReady = (async () => { try { downloads = await window.claude?.use?.('downloads'); } catch { downloads = null; } })();
async function save(name, bytes, type) {
  const blob = new Blob([bytes], { type });
  if (window.claude?.use) {
    await Promise.race([dlReady, new Promise((r) => setTimeout(r, 1500))]);
    if (downloads) {
      try { await downloads.save({ filename: name, data: blob }); } catch (e) { throw new Error('저장하지 않았어요 (' + (e && e.message ? e.message : e) + ')'); }
      return;
    }
  }
  const a = document.createElement('a');
  a.href = URL.createObjectURL(blob);
  a.download = name;
  document.body.append(a);
  a.click();
  setTimeout(() => { URL.revokeObjectURL(a.href); a.remove(); }, 4000);
}

// ---- state: the files put in, each with what the engine said about it
const st = { files: [], sel: -1, next: 1 };
const n = (x) => Number(x || 0).toLocaleString('ko-KR');
const kb = (b) => (b < 1024 * 1024 ? `${Math.max(1, Math.round(b / 1024))} KB` : `${(b / 1024 / 1024).toFixed(1)} MB`);

async function addFiles(list) {
  const added = [];
  for (const f of list) {
    const item = { id: st.next++, name: f.name, size: f.size, bytes: null, meta: null, busy: true };
    st.files.push(item);
    added.push([item, f]);
  }
  if (!added.length) return;
  if (st.sel < 0 || !st.files[st.sel] || !st.files[st.sel].meta?.ok) st.sel = st.files.indexOf(added[0][0]);
  renderList();
  for (const [item, f] of added) {
    try {
      if (f.size > MAX_FILE) throw new Error(`파일이 너무 커요 (${kb(f.size)}). 200 MB 아래 문서만 바꿀 수 있어요.`);
      item.bytes = new Uint8Array(await f.arrayBuffer());
      item.meta = (await call('show', item.bytes, { name: item.name })).meta;
    } catch (e) {
      item.meta = { ok: false, error: e.message.startsWith('파일이') ? e.message : '읽는 중에 멈췄어요: ' + e.message, error_kind: 'engine', locked: false };
    }
    item.busy = false;
    if (!st.files.includes(item)) continue; // removed meanwhile
    // show the first readable file of a drop
    const cur = st.files[st.sel];
    if (item.meta.ok && cur && !cur.meta?.ok) st.sel = st.files.indexOf(item);
    renderList();
    if (st.files[st.sel] === item || !st.files[st.sel]?.meta) renderSel();
  }
  renderSel();
  document.body.dataset.shown = String(st.files.filter((f) => f.meta).length);
}

function chip(f) {
  if (f.busy) return '<span class="chip busy">읽는 중…</span>';
  if (f.meta.ok) return `<span class="chip ok">바꿀 수 있어요</span>`;
  if (f.meta.locked) return '<span class="chip lock">잠긴 문서</span>';
  return '<span class="chip bad">바꿀 수 없어요</span>';
}
function renderList() {
  const box = $('files-box');
  box.hidden = st.files.length === 0;
  $('files-count').textContent = st.files.length ? `${st.files.length}개` : '';
  $('files').innerHTML = st.files.map((f, i) => `<li class="${i === st.sel ? 'sel' : ''}">
    <button type="button" class="pick-file" data-i="${i}" role="option" aria-selected="${i === st.sel}">
      <span class="fname">${esc(f.name)}</span>
      <span class="fmeta">${chip(f)}<span class="fsize">${kb(f.size)}</span>${f.meta && f.meta.ok ? `<span class="fsum">${esc(shortSummary(f.meta))}</span>` : ''}</span>
    </button>
    <button type="button" class="rm" data-rm="${i}" aria-label="${esc(f.name)} 빼기">×</button></li>`).join('');
  $('drop').classList.toggle('filled', st.files.length > 0);
  const ok = st.files.filter((f) => f.meta && f.meta.ok).length;
  $('get-all').hidden = st.files.length < 2;
  $('all-hint').textContent = ok < st.files.length ? `바꿀 수 있는 ${ok}개를 zip 하나로` : `${ok}개를 zip 하나로`;
}
function shortSummary(m) {
  const v = m.moved;
  const parts = [`문단 ${n(v.paragraphs)}`];
  if (v.tables) parts.push(`표 ${n(v.tables)}`);
  if (v.pictures) parts.push(`그림 ${n(v.pictures)}`);
  return parts.join(' · ');
}

const KIND = { kept: ['✓', '옮김'], approx: ['≈', '비슷하게'], dropped: ['−', '빠짐'], warn: ['!', '알림'] };
const STEPS = {
  encrypted: ['한글에서 파일을 열고 암호를 넣어요.', '[파일] → [문서 암호 설정]에서 암호를 지워요.', '다시 저장한 파일을 여기에 넣어요.'],
  distribution: ['배포용 문서는 만든 사람만 제한을 풀 수 있어요.', '작성자에게 배포용 설정을 풀어 다시 저장한 파일을 부탁해요.', '받은 파일을 여기에 넣어요.'],
  drm: ['문서를 만든 기관의 보안(DRM) 프로그램이 걸려 있어요.', '그 기관의 컴퓨터에서 보안을 해제한 파일을 받아요.', '받은 파일을 여기에 넣어요.'],
};

function renderSel() {
  const f = st.files[st.sel];
  if (!f) {
    $('out').hidden = true;
    $('preview').innerHTML = '<p class="empty">.hwp 파일을 넣으면 문단과 표가 여기에 보여요.</p>';
    $('pv-hint').textContent = '받을 문서에 들어갈 글과 표예요';
    return;
  }
  $('out').hidden = false;
  status('');
  if (f.busy || !f.meta) {
    $('diag-title').textContent = `“${f.name}” 읽는 중…`;
    $('facts').innerHTML = '';
    for (const id of ['locked', 'get-one', 'report']) $(id).hidden = true;
    return;
  }
  const m = f.meta;
  if (!m.ok) {
    $('diag-title').textContent = m.locked ? `“${f.name}” 파일은 잠긴 문서예요` : `“${f.name}” 파일은 바꿀 수 없어요`;
    $('facts').innerHTML = '';
    $('get-one').hidden = true;
    $('report').hidden = true;
    $('locked').hidden = false;
    $('locked').className = 'locked' + (m.locked ? '' : ' bad');
    $('locked-title').textContent = m.locked ? '여는 데 제한이 걸린 문서라 멈췄어요' : '이유';
    $('locked-why').textContent = m.error;
    $('locked-steps').innerHTML = (STEPS[m.error_kind] || []).map((s) => `<li>${esc(s)}</li>`).join('');
    $('preview').innerHTML = `<p class="empty">${esc(m.error)}</p>`;
    $('pv-hint').textContent = '';
    $('tech').innerHTML = [`판정: ${m.error_kind}`, m.detail ? `자세한 이유: ${m.detail}` : '', `파일 크기: ${n(m.size)} 바이트`]
      .filter(Boolean).map((t) => `<li>${esc(t)}</li>`).join('');
    return;
  }
  $('locked').hidden = true;
  $('get-one').hidden = false;
  const v = m.moved;
  $('diag-title').textContent = `“${m.stem}” 바꿀 준비가 됐어요`;
  const facts = [`<li>문단 <b>${n(v.paragraphs)}</b>개</li>`];
  if (v.tables) facts.push(`<li>표 <b>${n(v.tables)}</b>개${v.merged_cells ? ` (합친 칸 ${n(v.merged_cells)})` : ''}</li>`);
  if (v.pictures) facts.push(`<li>그림 <b>${n(v.pictures)}</b>개</li>`);
  if (v.notes) facts.push(`<li>각주·미주 <b>${n(v.notes)}</b>개</li>`);
  facts.push(`<li>글자 <b>${n(m.chars)}</b>자</li>`);
  $('facts').innerHTML = facts.join('');
  $('get-images').disabled = !m.usable_pictures;
  $('img-count').textContent = m.usable_pictures ? `.zip · ${n(m.usable_pictures)}개` : '그림 없음';
  $('report').hidden = false;
  $('report-lines').innerHTML = m.lines.map((l) => `<li class="k-${l.kind}"><span class="mk" aria-hidden="true">${KIND[l.kind][0]}</span><span class="sr">${KIND[l.kind][1]}: </span>${esc(l.text)}</li>`).join('');
  $('preview').innerHTML = m.preview;
  // a picture the browser cannot draw (damaged, or a format it lacks) shows as its label
  for (const img of $('preview').querySelectorAll('img')) {
    img.addEventListener('error', () => {
      const s = document.createElement('span');
      s.className = 'pic';
      s.textContent = '그림' + (img.alt ? ' · ' + img.alt : '');
      img.replaceWith(s);
    }, { once: true });
  }
  $('pv-hint').textContent = m.preview_cut ? '앞부분만 보여요 · 받을 파일에는 모두 들어가요' : '받을 문서에 들어갈 글과 표예요';
  const r = m.read;
  $('tech').innerHTML = [
    `한글 문서 판: HWP ${m.version} · 파일 ${n(m.size)} 바이트`,
    `읽은 것: 문단 ${n(r.paragraphs)}, 표 ${n(r.tables)}, 그림 ${n(r.pictures)}, 각주·미주 ${n(r.notes)}, 머리말·꼬리말 ${n(r.headers_footers)}, 글상자 ${n(r.text_boxes)}, 건너뛴 개체 ${n(r.skipped)}`,
    `파일 속 그림 ${n(m.stored_pictures)}개 중 그림 형식 ${n(m.usable_pictures)}개`,
    ...m.warnings.map((w) => `경고 ${w.code} ×${w.count}: ${w.message}`),
    'HWPX: OWPML, mimetype 첫 항목 무압축, 함초롬바탕 · 워드: WordprocessingML · 마크다운: CommonMark + GFM 표',
    m.engine || '',
  ].filter(Boolean).map((t) => `<li>${esc(t)}</li>`).join('');
}

function status(text, cls, id) {
  const s = $(id || 'status');
  s.textContent = text;
  s.className = 'status' + (cls ? ' ' + cls : '');
}

// ---- input
$('file').addEventListener('change', (e) => { addFiles([...e.target.files]); e.target.value = ''; });
const drop = $('drop');
let depth = 0;
document.addEventListener('dragenter', (e) => { if (e.dataTransfer?.types?.includes('Files')) { depth++; drop.classList.add('over'); } });
document.addEventListener('dragleave', () => { if (--depth <= 0) { depth = 0; drop.classList.remove('over'); } });
document.addEventListener('dragover', (e) => { if (e.dataTransfer?.types?.includes('Files')) e.preventDefault(); });
document.addEventListener('drop', (e) => {
  if (!e.dataTransfer?.files?.length) return;
  e.preventDefault();
  depth = 0;
  drop.classList.remove('over');
  addFiles([...e.dataTransfer.files]);
});
$('files').addEventListener('click', (e) => {
  const rm = e.target.closest('[data-rm]');
  if (rm) {
    const i = Number(rm.dataset.rm);
    st.files.splice(i, 1);
    if (st.sel >= st.files.length) st.sel = st.files.length - 1;
    else if (i < st.sel) st.sel--;
    renderList();
    renderSel();
    return;
  }
  const b = e.target.closest('[data-i]');
  if (b) { st.sel = Number(b.dataset.i); renderList(); renderSel(); }
});
$('clear').addEventListener('click', () => { st.files = []; st.sel = -1; renderList(); renderSel(); status('', '', 'status-all'); });

// ---- results
const TYPES = {
  hwpx: 'application/hwp+zip', docx: 'application/vnd.openxmlformats-officedocument.wordprocessingml.document',
  md: 'text/markdown;charset=utf-8', txt: 'text/plain;charset=utf-8', images: 'application/zip',
};
const HOW = { hwpx: ' · 한글 2014 이후에서 열려요', docx: ' · 워드·구글 문서·리브레오피스에서 열려요', md: '', txt: '', images: '' };
async function getFile(fmt) {
  const f = st.files[st.sel];
  if (!f || !f.meta?.ok) return;
  const btn = $('get-' + fmt);
  btn.disabled = true;
  status('만드는 중…');
  try {
    const { meta, data } = await call('convert', f.bytes, { name: f.name, format: fmt });
    if (!meta.ok) throw new Error(meta.error);
    await save(meta.file, data, TYPES[fmt]);
    status(`${meta.file} 저장 (${kb(data.length)})${HOW[fmt]}`, 'ok');
  } catch (e) {
    status(/^저장하지/.test(e.message) ? e.message : '만들지 못했어요: ' + e.message, 'err');
  } finally {
    btn.disabled = fmt === 'images' ? !f.meta.usable_pictures : false;
  }
}
for (const fmt of ['hwpx', 'docx', 'md', 'txt', 'images']) $('get-' + fmt).addEventListener('click', () => getFile(fmt));

$('copy-text').addEventListener('click', async () => {
  const f = st.files[st.sel];
  if (!f || !f.meta?.ok) return;
  let t = '';
  try { t = new TextDecoder().decode((await call('convert', f.bytes, { name: f.name, format: 'txt' })).data); } catch (e) { status('글을 꺼내지 못했어요: ' + e.message, 'err'); return; }
  let ok = false;
  try { await navigator.clipboard.writeText(t); ok = true; } catch { ok = false; }
  if (!ok) {
    const ta = document.createElement('textarea');
    ta.value = t;
    ta.setAttribute('readonly', '');
    ta.style.position = 'fixed'; ta.style.opacity = '0';
    document.body.append(ta);
    ta.select();
    try { ok = document.execCommand('copy'); } catch { ok = false; }
    ta.remove();
  }
  document.body.dataset.copied = ok ? 'yes' : 'no';
  status(ok ? `글 ${n(t.length)}자를 복사했어요 · 메일, 메신저, 메모에 붙여넣으세요` : '복사하지 못했어요: 텍스트로 받아 쓰세요', ok ? 'ok' : 'err');
});

// many files: [u32 count] then per file [u32 name length][name][u32 length][bytes]
function container(files) {
  const names = files.map((f) => enc(f.name));
  let total = 4;
  files.forEach((f, i) => { total += 8 + names[i].length + f.bytes.length; });
  const out = new Uint8Array(total);
  const dv = new DataView(out.buffer);
  dv.setUint32(0, files.length, true);
  let at = 4;
  files.forEach((f, i) => {
    dv.setUint32(at, names[i].length, true); out.set(names[i], at + 4); at += 4 + names[i].length;
    dv.setUint32(at, f.bytes.length, true); out.set(f.bytes, at + 4); at += 4 + f.bytes.length;
  });
  return out;
}
$('get-zip').addEventListener('click', async () => {
  const fmt = document.querySelector('input[name=all]:checked').value;
  const files = st.files.filter((f) => f.bytes);
  if (!files.length) return;
  const btn = $('get-zip');
  btn.disabled = true;
  status(`${files.length}개 바꾸는 중…`, '', 'status-all');
  try {
    const { meta, data } = await call('bundle', container(files), { format: fmt });
    const bad = meta.files.filter((x) => !x.ok);
    if (!meta.ok) throw new Error(bad.length ? bad.map((x) => `${x.name}: ${x.error}`).join(' / ') : meta.error);
    await save(meta.file, data, 'application/zip');
    const done = meta.files.length - bad.length;
    status(`${meta.file} 저장 (${kb(data.length)}) · ${done}개 바꿈` + (bad.length ? ` · 못 바꾼 ${bad.length}개: ${bad.map((x) => x.name).join(', ')}` : ''), bad.length ? 'warn' : 'ok', 'status-all');
  } catch (e) {
    status(/^저장하지/.test(e.message) ? e.message : '만들지 못했어요: ' + e.message, 'err', 'status-all');
  } finally {
    btn.disabled = false;
  }
});

getEngine().then(() => { document.body.dataset.ready = 'yes'; }).catch((e) => status('엔진을 불러오지 못했어요: ' + e.message, 'err'));
}
