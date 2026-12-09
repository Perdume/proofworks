// 비밀 키 가리개 (secretmask) web app. The engine is the secretmask WebAssembly
// module (Rust crate secretmask, with kpii for personal data), run in a Web
// Worker so long logs do not freeze the page. Nothing leaves the browser: no
// network code exists in this file.
'use strict';
(function () {
  const $ = (id) => document.getElementById(id);
  const enc = new TextEncoder();
  const dec = new TextDecoder();
  const PREVIEW_BYTES = 300000;
  const LIST_ROWS = 200;
  const YEAR = new Date().getFullYear();

  // ---------------------------------------------------------------- engine
  function wasmBytes() {
    const s = atob(SECRETMASK_WASM_B64);
    const b = new Uint8Array(s.length);
    for (let i = 0; i < s.length; i++) b[i] = s.charCodeAt(i);
    return b;
  }

  const engine = (() => {
    let worker = null;
    let direct = null;
    let seq = 0;
    const pending = new Map();
    const ready = (async () => {
      const bytes = wasmBytes();
      try {
        const src = document.getElementById('glue').textContent +
          '\nlet call;self.onmessage=async(e)=>{const m=e.data;if(m.wasm){try{const r=await WebAssembly.instantiate(m.wasm,{});call=secretmaskGlue(r.instance);self.postMessage({ready:true});}catch(err){self.postMessage({ready:false,error:String(err)});}return;}' +
          'try{const r=call(m.op,m.bytes,m.opts);self.postMessage({id:m.id,meta:r.meta,data:r.data},[r.data.buffer]);}catch(err){self.postMessage({id:m.id,error:String(err)});}};';
        const url = URL.createObjectURL(new Blob([src], { type: 'text/javascript' }));
        const w = new Worker(url);
        await new Promise((resolve, reject) => {
          const t = setTimeout(() => reject(new Error('worker timeout')), 4000);
          w.onmessage = (e) => { clearTimeout(t); e.data.ready ? resolve() : reject(new Error(e.data.error)); };
          w.onerror = (e) => { clearTimeout(t); reject(e); };
          w.postMessage({ wasm: bytes.slice().buffer });
        });
        w.onmessage = (e) => {
          const p = pending.get(e.data.id);
          if (!p) return;
          pending.delete(e.data.id);
          e.data.error ? p.reject(new Error(e.data.error)) : p.resolve({ meta: e.data.meta, data: e.data.data });
        };
        worker = w;
      } catch (err) {
        // the page runs the engine itself where workers are not allowed
        const r = await WebAssembly.instantiate(bytes, {});
        direct = secretmaskGlue(r.instance);
      }
    })();
    return {
      ready,
      get mode() { return worker ? 'worker' : direct ? 'page' : 'starting'; },
      async call(op, bytes, opts) {
        await ready;
        if (direct) return direct(op, bytes, opts);
        const id = ++seq;
        return new Promise((resolve, reject) => {
          pending.set(id, { resolve, reject });
          worker.postMessage({ id, op, bytes, opts });
        });
      },
    };
  })();

  // ---------------------------------------------------------------- state
  const S = {
    raw: null,                // file bytes as dropped
    bytes: new Uint8Array(0), // UTF-8 text the findings refer to
    name: null,               // file name, null for pasted text
    bom: false,
    meta: null,
    items: [],                // {s, e, kind, verdict, why, detail, line, on}
    mode: 'token',
    masked: null,
    mapText: null,            // the map JSON (token mode, or loaded)
    mapFrom: null,            // 'mask' | 'file'
    restored: null,
  };
  const GROUPS = ['valid', 'unverifiable', 'invalid', 'pii'];

  function debounce(f, ms) {
    let t = 0;
    return (...a) => { clearTimeout(t); t = setTimeout(() => f(...a), ms); };
  }
  function show(id, on) { $(id).hidden = !on; }
  function setStatus(id, text, cls) { const el = $(id); el.textContent = text; el.className = 'status' + (cls ? ' ' + cls : ''); }
  function sizeText(n) {
    if (n < 1024) return n + ' B';
    if (n < 1048576) return (n / 1024).toFixed(1) + ' KB';
    return (n / 1048576).toFixed(1) + ' MB';
  }

  // ---------------------------------------------------------------- input
  async function loadFile(file) {
    S.raw = new Uint8Array(await file.arrayBuffer());
    S.name = file.name;
    $('src').hidden = true;
    show('filebox', true);
    $('fname').textContent = file.name;
    $('fsize').textContent = '(' + sizeText(file.size) + ')';
    $('fnote').textContent = '';
    await analyze();
  }

  function clearFile() {
    S.name = null;
    S.raw = null;
    S.bytes = new Uint8Array(0);
    $('src').hidden = false;
    $('src').value = '';
    show('filebox', false);
    $('file').value = '';
    analyze();
    $('src').focus();
  }

  // The sample is a template: the engine fills in look-alike keys (the GitHub
  // and npm ones with a correct checksum), so this file holds no key a secret
  // scanner would flag.
  const SAMPLE = [
    '2026-12-09 11:02:11 ERROR deploy failed: could not push to https://ci-bot:{{password:7}}@git.example.com/shop/app.git',
    'GITHUB_TOKEN={{github:1}}',
    'OLD_GITHUB_TOKEN={{github-bad:2}}   # 검증 숫자가 틀린 토큰',
    'AWS_ACCESS_KEY_ID=AKIAIOSFODNN7EXAMPLE   # AWS 문서의 예시 키',
    'STRIPE_SECRET_KEY={{stripe:3}}',
    'Authorization: Bearer {{jwt:4}}',
    'DATABASE_URL=postgres://app:{{password:5}}@db.internal:5432/shop',
    'password: ${DB_PASSWORD}',
    '{{pem:6}}',
    '',
  ].join('\n');

  // ---------------------------------------------------------------- scan
  function lineStarts(b) {
    const v = [0];
    for (let i = 0; i < b.length; i++) if (b[i] === 10) v.push(i + 1);
    return v;
  }
  function lineOf(starts, pos) {
    let lo = 0, hi = starts.length - 1;
    while (lo < hi) { const m = (lo + hi + 1) >> 1; if (starts[m] <= pos) lo = m; else hi = m - 1; }
    return lo + 1;
  }

  let scanSeq = 0;
  async function analyze() {
    const my = ++scanSeq;
    const input = S.name ? S.raw : enc.encode($('src').value);
    if (input.length === 0) {
      S.bytes = input;
      S.items = [];
      show('step-review', false);
      show('step-mask', false);
      return;
    }
    const r = await engine.call('scan', input, { pii: $('pii').checked, year: YEAR });
    if (my !== scanSeq) return;
    if (r.meta.error) {
      $('summary').textContent = r.meta.message;
      show('step-review', true);
      return;
    }
    S.bytes = r.data;
    S.bom = r.meta.bom;
    S.meta = r.meta;
    if (S.name) {
      $('fnote').textContent = r.meta.lossy ? 'UTF-8이 아닌 부분 ' + r.meta.lossy + '곳은 \uFFFD로 바꿔 읽었어요.' : '';
    }
    const prev = new Map(S.items.map((x) => [x.s + ':' + x.e + ':' + x.kind, x.on]));
    const starts = lineStarts(S.bytes);
    S.items = r.meta.findings.map(([s, e, kind, verdict, why, detail]) => {
      const key = s + ':' + e + ':' + kind;
      return { s, e, kind, verdict, why, detail, line: lineOf(starts, s), on: prev.has(key) ? prev.get(key) : verdict !== 'invalid' };
    });
    renderReview();
    await remask();
  }

  function renderReview() {
    show('step-review', true);
    show('step-mask', true);
    const items = S.items;
    const n = {};
    const on = {};
    for (const g of GROUPS) { n[g] = 0; on[g] = 0; }
    for (const x of items) { n[x.verdict]++; if (x.on) on[x.verdict]++; }
    const sum = $('summary');
    sum.textContent = '';
    const secrets = n.valid + n.unverifiable + n.invalid;
    if (items.length === 0) {
      sum.textContent = '비밀 키를 찾지 못했어요.' + ($('pii').checked ? ' 개인정보도 없어요.' : '') + ' 이 도구가 찾는 종류는 아래 "자세히"에 있어요.';
    } else {
      const total = items.filter((x) => x.on).length;
      sum.append('모두 ');
      const b = document.createElement('b');
      b.textContent = total + '건';
      sum.append(b, '을 가려요.');
      if (secrets) {
        sum.append(' 비밀 ' + secrets + '건 중 진짜형 ' + n.valid + '건, 검증 불가 ' + n.unverifiable + '건');
        sum.append(n.invalid ? ', 예시·변조 ' + n.invalid + '건' + (on.invalid ? '' : '(가리지 않고 표시만 해요)') + '.' : '.');
      }
      if (n.pii) sum.append(' 개인정보 ' + n.pii + '건.');
    }
    const chips = $('chips');
    chips.textContent = '';
    for (const g of GROUPS) {
      if (!n[g]) continue;
      const c = document.createElement('button');
      c.type = 'button';
      c.className = 'chip v-' + g;
      const all = on[g] === n[g];
      c.setAttribute('aria-pressed', String(on[g] > 0));
      c.append(S.meta.verdicts[g] + ' ');
      const k = document.createElement('span');
      k.className = 'n';
      k.textContent = on[g] && !all ? on[g] + '/' + n[g] : n[g];
      c.append(k);
      c.title = on[g] ? '누르면 이 판정의 항목을 모두 가리지 않아요' : '누르면 이 판정의 항목을 모두 가려요';
      c.onclick = () => {
        const to = on[g] === 0;
        for (const x of S.items) if (x.verdict === g) x.on = to;
        renderReview();
        remask();
      };
      chips.append(c);
    }
    renderPreview();
    renderList();
  }

  function title(x) {
    return S.meta.verdicts[x.verdict] + ' · ' + S.meta.labels[x.kind] + ' · ' + x.why + (x.on ? ' (누르면 빼요)' : ' (누르면 가려요)');
  }

  function renderPreview() {
    const pv = $('preview');
    const b = S.bytes;
    const limit = Math.min(b.length, PREVIEW_BYTES);
    const frag = document.createDocumentFragment();
    let pos = 0;
    S.items.forEach((x, i) => {
      if (x.s >= limit) return;
      if (x.s > pos) frag.append(dec.decode(b.subarray(pos, x.s)));
      const m = document.createElement('mark');
      m.className = 'v-' + x.verdict + (x.on ? ' on' : ' off');
      m.dataset.i = i;
      m.tabIndex = 0;
      m.title = title(x);
      m.textContent = dec.decode(b.subarray(x.s, x.e));
      frag.append(m);
      pos = x.e;
    });
    if (pos < limit) {
      let end = limit;
      while (end < b.length && (b[end] & 0xc0) === 0x80) end++;
      frag.append(dec.decode(b.subarray(pos, end)));
    }
    pv.textContent = '';
    pv.append(frag);
    const cut = $('preview-cut');
    cut.hidden = b.length <= PREVIEW_BYTES;
    cut.textContent = '긴 파일이라 앞부분 ' + sizeText(PREVIEW_BYTES) + '만 보여 줘요. 가리기는 파일 전체에 적용돼요.';
  }

  function renderList() {
    const ul = $('list');
    ul.textContent = '';
    S.items.slice(0, LIST_ROWS).forEach((x, i) => {
      const li = document.createElement('li');
      const bt = document.createElement('button');
      bt.type = 'button';
      bt.className = 'v-' + x.verdict + (x.on ? ' on' : ' off');
      bt.dataset.i = i;
      bt.title = x.on ? '누르면 이 항목은 가리지 않아요' : '누르면 이 항목도 가려요';
      const badge = document.createElement('span');
      badge.className = 'badge v-' + x.verdict;
      badge.textContent = S.meta.verdicts[x.verdict];
      const name = document.createElement('b');
      name.textContent = S.meta.labels[x.kind];
      const why = document.createElement('span');
      why.className = 'why';
      why.textContent = x.line + '번째 줄 · ' + x.why;
      bt.append(badge, name, why);
      li.append(bt);
      ul.append(li);
    });
    if (S.items.length > LIST_ROWS) {
      const li = document.createElement('li');
      li.className = 'more';
      li.textContent = '그 밖에 ' + (S.items.length - LIST_ROWS) + '건은 위 미리보기에서 볼 수 있어요.';
      ul.append(li);
    }
  }

  function toggleItem(i) {
    const x = S.items[i];
    if (!x) return;
    x.on = !x.on;
    renderReview();
    remask();
  }

  // ---------------------------------------------------------------- mask
  let maskSeq = 0;
  async function remask() {
    const my = ++maskSeq;
    if (!S.bytes.length) return;
    const findings = S.items.filter((x) => x.on).map((x) => [x.s, x.e, x.kind, x.detail]);
    // one map per tab: keys masked earlier keep their tokens, so an answer
    // about an earlier text still restores after a new one is masked
    const opts = { mode: S.mode, findings };
    if (S.mode === 'token' && S.mapText) opts.base = S.mapText;
    const r = await engine.call('mask', S.bytes, opts);
    if (my !== maskSeq) return;
    if (r.meta.error) { setStatus('mask-status', r.meta.message, 'warn'); return; }
    S.masked = r.data;
    $('out').value = dec.decode(r.data);
    $('savemap').hidden = S.mode !== 'token';
    $('mapnote').hidden = S.mode !== 'token';
    if (S.mode === 'token') {
      S.mapText = r.meta.map;
      if (S.mapFrom !== 'file') S.mapFrom = 'mask';
      setStatus('map-status', (S.mapFrom === 'file' ? '불러온 대응표에 이어 쓰고 있어요(' : '이 탭의 대응표(') + r.meta.entries + '개)' + (S.mapFrom === 'file' ? '.' : '를 쓰고 있어요.'), 'ok');
      restoreNow();
    }
    setStatus('mask-status', r.meta.count + '건을 가렸어요.', 'ok');
  }

  // ---------------------------------------------------------------- restore
  let restoreSeq = 0;
  async function restoreNow() {
    const my = ++restoreSeq;
    const text = $('reply').value;
    if (!text || !S.mapText) { show('restored-box', false); return; }
    const r = await engine.call('restore', enc.encode(text), { map: S.mapText });
    if (my !== restoreSeq) return;
    show('restored-box', true);
    if (r.meta.error) {
      $('restore-summary').textContent = '대응표를 읽지 못했어요. 비밀 키 가리개에서 저장한 대응표 파일인지 확인해 주세요.';
      $('restored').value = '';
      return;
    }
    S.restored = r.data;
    $('restored').value = dec.decode(r.data);
    let msg = r.meta.replaced + '곳을 원래 값으로 되돌렸어요.';
    if (r.meta.unknown) msg += ' 대응표에 없는 표시 ' + r.meta.unknown + '개는 그대로 두었어요.';
    if (!r.meta.replaced && !r.meta.unknown) msg = '되돌릴 표시([GITHUB_TOKEN_1] 같은)를 찾지 못했어요.';
    $('restore-summary').textContent = msg;
  }

  async function loadMap(file) {
    const text = await file.text();
    const probe = await engine.call('restore', new Uint8Array(0), { map: text });
    if (probe.meta.error) { setStatus('map-status', '대응표 파일이 아니에요: ' + file.name, 'warn'); return; }
    S.mapText = text;
    S.mapFrom = 'file';
    setStatus('map-status', '불러온 대응표(' + probe.meta.entries + '개)를 쓰고 있어요: ' + file.name, 'ok');
    restoreNow();
  }

  // ---------------------------------------------------------------- output
  function baseName() {
    const i = S.name.lastIndexOf('.');
    return i > 0 ? S.name.slice(0, i) : S.name;
  }
  function extName() {
    if (!S.name) return '.txt';
    const i = S.name.lastIndexOf('.');
    return i > 0 ? S.name.slice(i) : '.txt';
  }

  // The Claude artifact viewer blocks <a download>; its downloads capability
  // saves instead. Elsewhere window.claude does not exist and the link works.
  const downloadsP = window.claude && typeof window.claude.use === 'function'
    ? Promise.resolve(window.claude.use('downloads')).catch(() => null)
    : Promise.resolve(null);
  const SAVE_EXT = /\.(txt|csv|md|json)$/i; // within the viewer's allowlist

  async function saveFile(filename, bytes, mime, statusId) {
    // a viewer that never answers resolves null only after a minute: do not wait
    const dl = await Promise.race([downloadsP, new Promise((r) => setTimeout(() => r(null), 1500))]);
    if (dl && typeof dl.save === 'function') {
      const name = SAVE_EXT.test(filename) ? filename : filename.replace(/\.[^.]*$/, '') + '.txt';
      try {
        await dl.save({ filename: name, data: new Blob([bytes], { type: mime }) });
        return true;
      } catch (e) {
        const code = e && e.code;
        setStatus(statusId, code === 'declined' ? '저장을 취소했어요.'
          : code === 'rate_limited' ? '저장 창이 이미 열려 있어요. 잠시 뒤 다시 눌러 주세요.'
          : '이 화면에서는 파일로 저장할 수 없어요. 복사하기를 써 주세요.', 'warn');
        return false;
      }
    }
    const url = URL.createObjectURL(new Blob([bytes], { type: mime }));
    const a = document.createElement('a');
    a.href = url;
    a.download = filename;
    document.body.append(a);
    a.click();
    a.remove();
    setTimeout(() => URL.revokeObjectURL(url), 10000);
    return true;
  }

  function withBom(bytes) {
    const out = new Uint8Array(bytes.length + 3);
    out.set([0xef, 0xbb, 0xbf]);
    out.set(bytes, 3);
    return out;
  }

  async function copy(text, statusId) {
    try {
      await navigator.clipboard.writeText(text);
    } catch (e) {
      const t = document.createElement('textarea');
      t.value = text;
      document.body.append(t);
      t.select();
      document.execCommand('copy');
      t.remove();
    }
    if (statusId) setStatus(statusId, '복사했어요.', 'ok');
  }

  // ---------------------------------------------------------------- wiring
  const onType = debounce(() => analyze(), 250);
  $('src').addEventListener('input', onType);
  $('pii').addEventListener('change', () => analyze());
  $('pick').onclick = () => $('file').click();
  $('file').onchange = (e) => e.target.files[0] && loadFile(e.target.files[0]);
  $('clearfile').onclick = clearFile;
  $('sample').onclick = async () => {
    if (S.name) clearFile();
    const r = await engine.call('expand', enc.encode(SAMPLE), {});
    $('src').value = dec.decode(r.data);
    analyze();
  };
  const drop = $('drop');
  ['dragenter', 'dragover'].forEach((t) => drop.addEventListener(t, (e) => { e.preventDefault(); drop.classList.add('over'); }));
  ['dragleave', 'drop'].forEach((t) => drop.addEventListener(t, (e) => { e.preventDefault(); drop.classList.remove('over'); }));
  drop.addEventListener('drop', (e) => { const f = e.dataTransfer.files[0]; if (f) loadFile(f); });
  $('preview').addEventListener('click', (e) => { const m = e.target.closest('mark'); if (m) toggleItem(+m.dataset.i); });
  $('preview').addEventListener('keydown', (e) => {
    const m = e.target.closest && e.target.closest('mark');
    if (m && (e.key === 'Enter' || e.key === ' ')) { e.preventDefault(); toggleItem(+m.dataset.i); }
  });
  $('list').addEventListener('click', (e) => { const b = e.target.closest('button[data-i]'); if (b) toggleItem(+b.dataset.i); });
  document.querySelectorAll('input[name=mode]').forEach((r) => r.addEventListener('change', () => { S.mode = r.value; remask(); }));
  $('copy').onclick = () => copy($('out').value, 'mask-status');
  $('download').onclick = async () => {
    if (!S.masked) return;
    const bytes = S.bom ? withBom(S.masked) : S.masked;
    const name = S.name ? baseName() + '_가림' + extName() : '가린글.txt';
    if (await saveFile(name, bytes, 'text/plain', 'mask-status')) setStatus('mask-status', '파일로 저장했어요.', 'ok');
  };
  $('savemap').onclick = async () => {
    if (!S.mapText) return;
    const name = S.name ? '대응표_' + baseName() + '.secretmask.json' : '대응표.secretmask.json';
    if (await saveFile(name, enc.encode(S.mapText), 'application/json', 'mask-status')) setStatus('mask-status', '대응표를 저장했어요. 이 파일은 보내지 마세요.', 'warn');
  };
  $('reply').addEventListener('input', debounce(restoreNow, 200));
  $('loadmap').onclick = () => $('mapfile').click();
  $('mapfile').onchange = (e) => e.target.files[0] && loadMap(e.target.files[0]);
  $('copy2').onclick = () => copy($('restored').value);
  $('download2').onclick = () => S.restored && saveFile(S.name ? baseName() + '_되돌림' + extName() : '되돌린글.txt', S.restored, 'text/plain', 'map-status');

  engine.ready.catch((err) => {
    $('summary').textContent = '이 브라우저에서 검사 엔진을 시작하지 못했어요: ' + err;
    show('step-review', true);
  });
  // a test hook: the engine call the page uses
  window.secretmask = { engine, state: S };
})();
