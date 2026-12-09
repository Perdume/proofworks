{
// The WASM module (base64, filled in by build.py) runs in a Web Worker so a
// long answer does not freeze the page; where a worker cannot start, it runs here.
const WASM_B64 = '__WASM_B64__';
const SAMPLE = '__SAMPLE__';
const $ = (id) => document.getElementById(id);
const esc = (s) => String(s).replace(/[&<>"']/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' })[c]);
const enc = (s) => new TextEncoder().encode(s);
const GLUE = aidocCall.toString();

let engine = null;
async function getEngine() {
  if (engine) return engine;
  const bin = Uint8Array.from(atob(WASM_B64), (c) => c.charCodeAt(0));
  const mod = await WebAssembly.compile(bin);
  engine = await startWorker(mod).catch(() => null);
  if (!engine) {
    const inst = await WebAssembly.instantiate(mod, {});
    engine = { call: async (op, bytes, opts) => aidocCall(inst.exports, op, bytes, opts) };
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
  try { const r = aidocCall(ex, m.op, m.bytes, m.opts); postMessage({ id: m.id, meta: r.meta, data: r.data }, [r.data.buffer]); }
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

// ---- state
const st = { input: 'md', html: '', titleEdited: false, last: null, seq: 0, timer: 0 };
const formValue = () => document.querySelector('input[name=form]:checked').value;
function source() { return st.input === 'html' ? st.html : $('src').value; }
function opts() {
  return {
    form: formValue(), input: st.input, link_urls: $('opt-urls').checked, end_mark: $('opt-end').checked,
    fix_notation: $('opt-fix').checked, title: st.titleEdited ? $('title').value : '',
  };
}
function setMode(html) {
  $('mode').innerHTML = html;
}
const STRUCTURE = /<(p|h[1-6]|ul|ol|li|table|tr|pre|blockquote|div|strong|b|em|code|br|section|article)\b/i;

async function refresh() {
  const src = source();
  const seq = ++st.seq;
  if (!src.trim()) {
    st.last = null;
    $('out').hidden = true;
    $('paste-box').classList.remove('filled');
    $('preview').innerHTML = '<p class="empty">붙여넣은 답변이 문서 모양으로 여기에 보여요.</p>';
    setMode('');
    return;
  }
  let meta;
  try {
    meta = (await (await getEngine()).call('show', enc(src), opts())).meta;
  } catch (e) {
    status('답변을 읽지 못했어요: ' + e.message, 'err');
    return;
  }
  if (seq !== st.seq) return; // a newer edit is on its way
  st.last = meta;
  render(meta);
}
function later() {
  clearTimeout(st.timer);
  st.timer = setTimeout(refresh, 180);
}

const unit = (n, w) => `<li>${w} <b>${n.toLocaleString('ko-KR')}</b>개</li>`;
function render(m) {
  $('out').hidden = false;
  $('paste-box').classList.add('filled');
  document.body.classList.toggle('gongmun', m.form === 'gongmun');
  const s = m.summary, n = m.notes;
  $('diag-title').textContent = m.title ? `“${m.title}” 문서로 바꿀 수 있어요` : '문서로 바꿀 수 있어요';
  const facts = [];
  if (s.headings) facts.push(unit(s.headings, '제목'));
  if (n.headings_to_items) facts.push(`<li>제목 <b>${n.headings_to_items}</b>개를 공문 항목으로</li>`);
  if (s.lists) facts.push(`<li>목록 <b>${s.lists}</b>개 (항목 ${s.items}개)</li>`);
  if (s.tables) facts.push(`<li>표 <b>${s.tables}</b>개 (칸 ${s.cells}개)</li>`);
  if (s.code_blocks) facts.push(unit(s.code_blocks, '코드'));
  if (s.quotes) facts.push(unit(s.quotes, '인용'));
  if (s.links) facts.push(unit(s.links, '링크'));
  if (n.title_heading) facts.push('<li>맨 위 큰 제목은 <b>문서 제목</b>으로</li>');
  if (n.numbers_dropped) facts.push(`<li>답에 적힌 제목 번호 <b>${n.numbers_dropped}</b>개는 양식 번호로</li>`);
  facts.push(`<li>글자 <b>${s.characters.toLocaleString('ko-KR')}</b>자</li>`);
  $('facts').innerHTML = facts.join('');
  $('preview').innerHTML = m.preview;
  if (!st.titleEdited) $('title').value = m.title || '';
  $('title').placeholder = 'AI 답변';
  // 공문
  const gm = m.form === 'gongmun';
  $('gongmun').hidden = !gm;
  if (gm) {
    const fixes = m.fixes || [], check = m.check || [];
    const parts = [];
    if (fixes.length) parts.push(`표기 <b>${fixes.length}</b>곳을 공문 규칙대로 고쳤어요`);
    if (check.length) parts.push(`살펴볼 곳 <b>${check.length}</b>곳`);
    if (n.end_mark) parts.push('본문 끝에 “끝.”을 붙였어요');
    if (n.lines_to_items) parts.push(`답에 적힌 항목 줄 ${n.lines_to_items}개를 공문 항목으로`);
    $('gm-sum').innerHTML = parts.length ? parts.join(' · ') : '항목 기호와 표기가 공문 규칙에 맞아요';
    $('gm-fixes').innerHTML = fixes.slice(0, 60).map(fixLine).join('');
    $('gm-check').innerHTML = check.slice(0, 60).map((f) => `<li>${esc(f.text || '')}${f.fix != null ? ` → <ins>${esc(f.fix)}</ins>` : ''}<span class="why">${esc(f.line)}째 줄 · ${esc(f.message)}${f.advice ? ' (권고)' : ''}</span></li>`).join('');
  }
  const tech = [
    `읽은 방식: ${st.input === 'html' ? '웹 화면 HTML (표·목록·서식 그대로)' : '마크다운 (CommonMark 0.31.2 + GFM, 줄 바꿈 유지)'}`,
    `양식: ${m.form} · 문단 ${s.paragraphs}개 · 남은 마크다운 기호 ${s.markdown_marks}개`,
    n.levels_fixed ? `건너뛴 제목 단계 ${n.levels_fixed}곳을 한 단계씩 맞춤` : '',
    n.too_deep ? `공문 8단계보다 깊은 항목 ${n.too_deep}개` : '',
    '한글: OWPML(.hwpx), mimetype 첫 항목 무압축 · 워드: WordprocessingML(.docx), 맑은 고딕',
  ].filter(Boolean);
  $('tech').innerHTML = tech.map((t) => `<li>${esc(t)}</li>`).join('');
}

// one fix as "context [removed][added] context", so a dropped space shows
const RULES = { date: '날짜', 'date-weekday': '요일', time: '시각', range: '기간', amount: '금액', colon: '쌍점', comma: '쉼표', 'paren-space': '괄호 앞 띄어쓰기', spelling: '맞춤법', spacing: '띄어쓰기' };
function fixLine(f) {
  const a = [...f.before.trim()], b = [...f.after.trim()];
  let p = 0;
  while (p < a.length && p < b.length && a[p] === b[p]) p++;
  let q = 0;
  while (q < a.length - p && q < b.length - p && a[a.length - 1 - q] === b[b.length - 1 - q]) q++;
  // a changed word shows whole (2026년 4월 17일 → 2026. 4. 17.); a dropped space stays a mark
  if (!/^\s*$/.test(a.slice(p, a.length - q).join('') + b.slice(p, b.length - q).join(''))) {
    while (p > 0 && a[p - 1] !== ' ') p--;
    while (q > 0 && a[a.length - q] !== ' ') q--;
  }
  const show = (cs) => (/^\s+$/.test(cs.join('')) ? '<span class="sp">␣</span>'.repeat(cs.length) : esc(cs.join('')));
  const mid = (cs, tag) => (cs.length ? `<${tag}>${show(cs)}</${tag}>` : '');
  return `<li><span class="rule">${esc(RULES[f.rule] || f.rule)}</span>${esc(a.slice(0, p).join(''))}${mid(a.slice(p, a.length - q), 'del')}${p < a.length - q && p < b.length - q ? ' → ' : ''}${mid(b.slice(p, b.length - q), 'ins')}${esc(a.slice(a.length - q).join(''))}</li>`;
}

function status(text, cls) {
  const s = $('status');
  s.textContent = text;
  s.className = 'status' + (cls ? ' ' + cls : '');
}

// ---- input
async function takeHtml(html, plain) {
  // an editor that shows Markdown source puts styled source on the clipboard:
  // when the HTML still reads as Markdown, the plain text is the answer
  let use = 'html';
  try {
    const { meta } = await (await getEngine()).call('show', enc(html), { ...opts(), input: 'html' });
    if (meta.summary.markdown_marks > 0 && plain && plain.trim()) use = 'md';
    if (use === 'html') {
      st.input = 'html';
      st.html = html;
      $('src').value = plain && plain.trim() ? plain : meta.text;
      setMode('<b>웹 화면 서식</b>(표·목록·굵게)을 그대로 읽었어요 · 글을 고치면 칸의 글자로 다시 읽어요');
    }
  } catch { use = 'md'; }
  if (use === 'md') {
    st.input = 'md';
    $('src').value = plain;
    setMode('<b>마크다운</b>으로 읽었어요');
  }
  st.titleEdited = false;
  await refresh();
}
$('src').addEventListener('paste', (e) => {
  const cd = e.clipboardData;
  if (!cd) return;
  const html = cd.getData('text/html');
  if (!html || !STRUCTURE.test(html)) return; // plain text: the textarea takes it
  e.preventDefault();
  takeHtml(html, cd.getData('text/plain'));
});
$('src').addEventListener('input', () => {
  if (st.input === 'html') {
    st.input = 'md';
    setMode('고친 글을 <b>마크다운</b>으로 다시 읽어요');
  } else if (!$('mode').textContent) setMode('<b>마크다운</b>으로 읽었어요');
  later();
});
async function openFile(f) {
  const text = await f.text();
  if (/\.html?$/i.test(f.name) || (f.type === 'text/html')) await takeHtml(text, '');
  else {
    st.input = 'md';
    $('src').value = text;
    setMode(`<b>${esc(f.name)}</b>을 마크다운으로 읽었어요`);
    st.titleEdited = false;
    await refresh();
  }
}
$('file').addEventListener('change', (e) => { const f = e.target.files[0]; if (f) openFile(f); e.target.value = ''; });
const box = $('paste-box');
box.addEventListener('dragover', (e) => { e.preventDefault(); box.classList.add('over'); });
box.addEventListener('dragleave', () => box.classList.remove('over'));
box.addEventListener('drop', (e) => {
  e.preventDefault();
  box.classList.remove('over');
  const dt = e.dataTransfer;
  if (dt.files && dt.files.length) { openFile(dt.files[0]); return; }
  const html = dt.getData('text/html'), plain = dt.getData('text/plain');
  if (html && STRUCTURE.test(html)) takeHtml(html, plain);
  else if (plain) { st.input = 'md'; $('src').value = plain; setMode('<b>마크다운</b>으로 읽었어요'); refresh(); }
});
$('sample').addEventListener('click', () => {
  st.input = 'md';
  st.titleEdited = false;
  $('src').value = SAMPLE;
  setMode('예시 답변(ChatGPT 모양)을 넣었어요 · 양식을 바꿔 보세요');
  refresh();
});
$('clear').addEventListener('click', () => {
  st.input = 'md'; st.html = ''; st.titleEdited = false;
  $('src').value = '';
  $('title').value = '';
  status('');
  refresh();
  $('src').focus();
});
for (const el of document.querySelectorAll('input[name=form], #opt-urls, #opt-end, #opt-fix')) el.addEventListener('change', refresh);
$('title').addEventListener('input', () => { st.titleEdited = $('title').value.trim() !== ''; later(); });

// ---- results
const TYPES = { hwpx: 'application/hwp+zip', docx: 'application/vnd.openxmlformats-officedocument.wordprocessingml.document' };
async function getFile(kind) {
  const src = source();
  if (!src.trim()) return;
  const btn = $('get-' + kind);
  btn.disabled = true;
  status('만드는 중…');
  try {
    const { meta, data } = await (await getEngine()).call(kind, enc(src), opts());
    await save(meta.file, data, TYPES[kind]);
    status(`${meta.file} 저장 (${Math.max(1, Math.round(data.length / 1024))} KB)` + (kind === 'hwpx' ? ' · 한글 2014 이후에서 열려요' : ''), 'ok');
  } catch (e) {
    status(/^저장하지/.test(e.message) ? e.message : '만들지 못했어요: ' + e.message, 'err');
  } finally {
    btn.disabled = false;
  }
}
$('get-hwpx').addEventListener('click', () => getFile('hwpx'));
$('get-docx').addEventListener('click', () => getFile('docx'));
$('copy-text').addEventListener('click', async () => {
  if (!st.last) return;
  const t = st.last.text;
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
  status(ok ? '기호 없는 글을 복사했어요 · 메일, 메신저, 한글에 붙여넣으세요' : '복사하지 못했어요: 미리보기의 글을 직접 선택해 복사하세요', ok ? 'ok' : 'err');
});

getEngine().then(() => { document.body.dataset.ready = 'yes'; }).catch((e) => status('엔진을 불러오지 못했어요: ' + e.message, 'err'));
if ($('src').value.trim()) refresh();
}
