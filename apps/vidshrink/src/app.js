// 동영상 용량 줄이기 (vidshrink) web app. The engine (engine.js: the
// WebAssembly module from crates/vidshrink + crates/mp4kit, and the WebCodecs
// decode-scale-encode pipeline) runs in a Web Worker; this file is the screen.
// Nothing leaves the browser: no network code exists in this file.
'use strict';
(function () {
  const $ = (id) => document.getElementById(id);
  const MB = 1000000; // 1 MB = 1,000,000 bytes: also under the 1,048,576 reading

  // ---------------------------------------------------------------- engine
  function wasmBytes() {
    const s = atob(VIDSHRINK_WASM_B64);
    const b = new Uint8Array(s.length);
    for (let i = 0; i < s.length; i++) b[i] = s.charCodeAt(i);
    return b;
  }
  const WORKER_SHIM = '\nlet E;self.onmessage=async(e)=>{const m=e.data;' +
    'if(m.wasm){try{E=await vidshrinkEngine(m.wasm);self.postMessage({ready:true});}catch(err){self.postMessage({ready:false,error:String(err)});}return;}' +
    'try{let r;if(m.cmd==="inspect")r=await E.inspect(m.file);else if(m.cmd==="plan")r=E.plan(m.opts);' +
    'else if(m.cmd==="shrink")r=await E.shrink(m.file,m.job,(p)=>self.postMessage({id:m.id,progress:p}));' +
    'self.postMessage({id:m.id,result:r});}catch(err){self.postMessage({id:m.id,error:{message:String(err&&err.message||err),code:(err&&err.code)||""}});}};';

  const engine = (() => {
    const bytes = wasmBytes();
    let worker = null, direct = null, seq = 0, ctrl = null;
    const pending = new Map();
    function startWorker() {
      const src = document.getElementById('glue').textContent + WORKER_SHIM;
      const url = URL.createObjectURL(new Blob([src], { type: 'text/javascript' }));
      const w = new Worker(url);
      return new Promise((resolve, reject) => {
        const t = setTimeout(() => reject(new Error('worker timeout')), 8000);
        w.onmessage = (e) => {
          clearTimeout(t);
          if (!e.data.ready) { reject(new Error(e.data.error)); return; }
          w.onmessage = (ev) => {
            const m = ev.data;
            const p = pending.get(m.id);
            if (!p) return;
            if (m.progress) { if (p.onProgress) p.onProgress(m.progress); return; }
            pending.delete(m.id);
            if (m.error) p.reject(Object.assign(new Error(m.error.message), { code: m.error.code }));
            else p.resolve(m.result);
          };
          resolve(w);
        };
        w.onerror = (e) => { clearTimeout(t); reject(e); };
        w.postMessage({ wasm: bytes.slice().buffer });
      });
    }
    let ready = (async () => {
      try {
        worker = await startWorker();
      } catch (err) {
        // the page runs the engine itself where workers are not allowed
        direct = await vidshrinkEngine(bytes);
      }
    })();
    return {
      get ready() { return ready; },
      get mode() { return worker ? 'worker' : direct ? 'page' : 'starting'; },
      async run(cmd, args, onProgress) {
        await ready;
        if (direct) {
          if (cmd === 'inspect') return direct.inspect(args.file);
          if (cmd === 'plan') return direct.plan(args.opts);
          ctrl = new AbortController();
          return direct.shrink(args.file, args.job, onProgress, ctrl.signal);
        }
        const id = ++seq;
        return new Promise((resolve, reject) => {
          pending.set(id, { resolve, reject, onProgress });
          worker.postMessage({ id, cmd, ...args });
        });
      },
      // Stop everything running: a worker is ended (its decoder and encoder
      // with it) and a fresh one started.
      cancel() {
        if (direct) { if (ctrl) ctrl.abort(); return; }
        if (!worker) return;
        worker.terminate();
        worker = null;
        for (const p of pending.values()) p.reject(Object.assign(new Error('cancelled'), { code: 'cancelled' }));
        pending.clear();
        ready = startWorker().then((w) => { worker = w; });
      },
    };
  })();

  // ---------------------------------------------------------------- state
  const S = { items: [], seq: 0, busy: false, stop: false };
  const FAMILY = { h264: 'H.264', hevc: 'HEVC(H.265)', vp9: 'VP9', av1: 'AV1' };

  const fmtSize = (b) => b >= MB ? (b / MB).toFixed(b >= 100 * MB ? 0 : 1).replace(/\.0$/, '') + ' MB' : Math.max(1, Math.round(b / 1000)) + ' KB';
  function fmtTime(us) {
    const s = Math.round(us / 1e6);
    const h = Math.floor(s / 3600), m = Math.floor(s / 60) % 60, x = s % 60;
    return (h ? h + ':' + String(m).padStart(2, '0') : m) + ':' + String(x).padStart(2, '0');
  }
  function settings() {
    const goal = document.querySelector('input[name=goal]:checked').value;
    let target = null;
    if (goal === 'size') {
      const v = $('target').value === 'custom' ? parseFloat($('target-custom').value) : parseFloat($('target').value);
      target = isFinite(v) && v > 0 ? Math.round(v * MB) : null;
    }
    return { goal, target, quality: $('quality').value,
      res: document.querySelector('input[name=res]:checked').value,
      mute: document.querySelector('input[name=sound]:checked').value === 'mute' };
  }
  function facts(meta, mute) {
    const v = meta.video, a = meta.audio;
    const copy = a && a.copyable && !mute;
    return { width: v.width, height: v.height, fps: v.fps, duration_us: v.duration_us, video_bytes: v.bytes,
      audio_bytes: copy ? a.bytes : 0, audio_samples: copy ? a.samples : 0, frames: v.frames, file_size: meta.size };
  }
  function planOpts(item, st, scale) {
    const o = facts(item.meta, st.mute);
    if (st.goal === 'size' && st.target) o.target_bytes = st.target; else o.quality = st.quality;
    o.res = item.res || st.res;
    o.mute = st.mute;
    if (scale) o.scale = scale;
    return o;
  }

  // ---------------------------------------------------------------- input
  async function addFiles(list) {
    const files = Array.from(list || []);
    if (!files.length) return;
    $('step-goal').hidden = false;
    for (const file of files) {
      const item = { id: ++S.seq, file, name: file.name || 'video.mp4', meta: null, state: 'reading', plan: null, result: null, msg: '', progress: 0 };
      S.items.push(item);
      render();
      try {
        const meta = await engine.run('inspect', { file });
        item.meta = meta;
        if (meta.error) { item.state = 'bad'; item.msg = readError(meta.error); }
        else if (!meta.video) { item.state = 'bad'; item.msg = '영상이 없는 파일이에요(소리만 있는 파일).'; }
        else if (!meta.can_encode) { item.state = 'bad'; item.msg = '이 브라우저는 동영상을 다시 압축하지 못해요.'; $('no-webcodecs').hidden = false; }
        else if (!meta.decodable) {
          item.state = 'bad';
          item.msg = meta.video.family === 'hevc' ? '아이폰 고효율(HEVC) 동영상이라 이 브라우저가 풀지 못해요. 위의 안내를 보세요.'
            : `이 영상 형식(${meta.video.codec})은 이 브라우저가 풀지 못해요.`;
        } else item.state = 'ready';
      } catch (e) {
        item.state = 'bad';
        item.msg = '읽지 못했어요: ' + e.message;
      }
      await replan();
    }
  }
  function readError(code) {
    return code === 'not_mp4' ? 'MP4·MOV 동영상이 아니에요. (WebM·AVI 등은 아직 열지 못해요.)'
      : code === 'no_movie' ? '동영상 파일이 끝까지 저장되지 않았어요(녹화가 중간에 끊긴 파일).'
      : code === 'truncated' ? '파일이 잘려 있어요. 다시 내려받거나 복사해 보세요.'
      : code === 'unsupported' ? '이 동영상의 저장 방식은 아직 읽지 못해요.'
      : '동영상을 읽지 못했어요.';
  }

  async function replan() {
    const st = settings();
    for (const item of S.items) {
      if (!item.meta || !item.meta.video || item.state === 'bad' || item.state === 'working') continue;
      // a new goal makes a skipped, refused, oversized or cancelled video ready again
      if (item.state === 'skip' || item.state === 'failed' || item.state === 'over' || item.state === 'cancelled') {
        item.state = 'ready'; item.msg = ''; item.lower = null;
      }
      try { item.plan = await engine.run('plan', { opts: planOpts(item, st) }); } catch (e) { item.plan = null; }
    }
    render();
  }

  // ---------------------------------------------------------------- work
  async function shrinkItem(item, st) {
    item.state = 'working'; item.progress = 0; item.result = null; item.msg = ''; item.t0 = Date.now();
    render();
    let p = item.plan;
    if (!p) p = item.plan = await engine.run('plan', { opts: planOpts(item, st) });
    if (p.verdict === 'already_small') {
      item.state = 'skip';
      item.msg = `이미 ${fmtSize(st.target)}보다 작아요. 원본을 그대로 보내도 돼요.`;
      return;
    }
    if (p.verdict === 'too_small') {
      item.state = 'failed';
      item.msg = `목표가 너무 작아요. 이 영상은 ${p.short}p에서 ${fmtSize(p.min_bytes)}쯤까지 줄일 수 있어요. 해상도를 낮추거나 소리를 없애면 더 작아져요.`;
      return;
    }
    const onProgress = (pr) => { item.progress = pr.total ? pr.done / pr.total : 0; renderProgress(item); };
    let r = await engine.run('shrink', { file: item.file, job: { plan: p, mute: st.mute } }, onProgress);
    let tries = 1;
    if (st.goal === 'size' && st.target && r.size > st.target) {
      // a second pass, lower by how much the first overshot
      const room = st.target * 0.97 - r.audio_bytes - r.head;
      const scale = Math.max(0.2, Math.min(0.97, room / r.video_bytes * 0.98));
      const o2 = planOpts(item, st, scale);
      o2.res = String(p.short); // same resolution, fewer bits
      const p2 = await engine.run('plan', { opts: o2 });
      item.progress = 0;
      const r2 = await engine.run('shrink', { file: item.file, job: { plan: p2, mute: st.mute } }, onProgress);
      tries = 2;
      if (r2.size < r.size) { r = r2; p = p2; }
    }
    item.result = r; item.used = p; item.tries = tries;
    item.state = 'done';
    const steps = p.steps || [];
    const lower = steps.find((s) => s < p.short);
    if (st.goal === 'size' && st.target && r.size > st.target) {
      item.state = 'over';
      item.msg = `두 번 줄였는데도 ${fmtSize(st.target)}보다 커요.` + (lower ? ` 해상도를 ${lower}p로 낮춰 다시 해 보세요.` : ' 소리를 없애거나 목표를 조금 올려 보세요.');
      item.lower = lower || null;
    } else if (r.size >= item.meta.size) {
      item.msg = '줄인 결과가 원본보다 커요. 원본을 그대로 쓰세요.';
      item.bigger = true;
    } else if (r.check && (r.check.error || r.check.frames !== item.meta.video.frames)) {
      item.msg = '결과 확인: 장면 수가 원본과 달라요(' + (r.check.frames ?? '?') + '/' + item.meta.video.frames + ').';
    }
  }

  async function start(only) {
    if (S.busy) return;
    S.busy = true; S.stop = false;
    renderButtons();
    const st = settings();
    for (const item of S.items) {
      if (S.stop) break;
      if (only ? item !== only : !(item.state === 'ready' || item.state === 'failed' || item.state === 'over' || item.state === 'cancelled')) continue;
      if (!item.meta || !item.meta.video || item.state === 'bad') continue;
      try {
        await shrinkItem(item, st);
      } catch (e) {
        if (e.code === 'cancelled') { item.state = 'cancelled'; item.msg = '취소했어요.'; break; }
        item.state = 'failed';
        item.msg = e.code === 'encoder' ? '이 브라우저가 이 크기의 H.264를 만들지 못해요. 해상도를 낮춰 보세요.'
          : e.code === 'decode' ? '이 브라우저가 이 영상을 풀지 못해요.'
          : '줄이지 못했어요: ' + e.message;
      }
      render();
    }
    S.busy = false;
    render();
    const done = S.items.filter((i) => i.result).length;
    $('status').textContent = S.stop ? '취소했어요.' : done ? '끝났어요. 결과를 받으세요.' : '';
  }

  function cancel() {
    S.stop = true;
    engine.cancel();
    for (const i of S.items) if (i.state === 'working') { i.state = 'cancelled'; i.msg = '취소했어요.'; }
    S.busy = false;
    render();
  }

  // ---------------------------------------------------------------- saving
  // The Claude artifact viewer blocks <a download>; its downloads capability
  // saves instead. Elsewhere window.claude does not exist and the link works.
  const downloadsP = window.claude && typeof window.claude.use === 'function'
    ? Promise.resolve(window.claude.use('downloads')).catch(() => null)
    : Promise.resolve(null);
  function outName(item) {
    const stem = item.name.replace(/\.[^.]+$/, '') || 'video';
    return stem.replace(/[\\/:*?"<>|]/g, '_') + '-줄임.mp4';
  }
  async function save(item, btn) {
    const r = item.result;
    if (!r) return;
    const name = outName(item);
    const dl = await Promise.race([downloadsP, new Promise((res) => setTimeout(() => res(null), 1500))]);
    const st = btn.parentElement.querySelector('.dl-status');
    if (dl && typeof dl.save === 'function') {
      try {
        await dl.save({ filename: name, data: r.blob });
        st.textContent = '저장했어요.'; st.className = 'status ok dl-status';
      } catch (e) {
        const code = e && e.code;
        st.textContent = code === 'declined' ? '저장을 취소했어요.'
          : code === 'rate_limited' ? '저장 창이 이미 열려 있어요. 잠시 뒤 다시 눌러 주세요.'
          : '이 화면에서는 저장하지 못했어요. 단독판(vidshrink.html)을 내려받아 열면 바로 저장돼요.';
        st.className = 'status warn dl-status';
      }
      return;
    }
    const url = URL.createObjectURL(r.blob);
    const a = document.createElement('a');
    a.href = url; a.download = name;
    document.body.append(a); a.click(); a.remove();
    setTimeout(() => URL.revokeObjectURL(url), 60000);
  }

  // ---------------------------------------------------------------- view
  function el(tag, cls, text) { const e = document.createElement(tag); if (cls) e.className = cls; if (text != null) e.textContent = text; return e; }
  function planText(item) {
    const p = item.plan;
    if (!p) return '';
    const v = item.meta.video;
    const turned = v.rotation % 180 === 90;
    const w = turned ? p.height : p.width, h = turned ? p.width : p.height;
    if (p.verdict === 'already_small') return '이미 목표보다 작아요: 줄일 필요가 없어요.';
    if (p.verdict === 'too_small') return `목표가 너무 작아요: ${p.short}p에서 ${fmtSize(p.min_bytes)}쯤부터 돼요.`;
    let t = `→ 약 <b>${fmtSize(p.estimate)}</b> (${w}×${h}, ${p.short}p)`;
    if (p.verdict === 'low_gain') t += ' · 원본이 이미 가벼워 크게 줄지 않아요';
    return t;
  }
  function renderProgress(item) {
    const li = document.querySelector(`li[data-id="${item.id}"]`);
    if (!li) return;
    const bar = li.querySelector('.bar > i');
    if (bar) bar.style.width = (item.progress * 100).toFixed(1) + '%';
    const t = li.querySelector('.eta');
    if (t && item.progress > 0.02) {
      const spent = (Date.now() - item.t0) / 1000;
      const left = Math.max(0, Math.round(spent / item.progress - spent));
      t.textContent = `${Math.round(item.progress * 100)}% · 남은 시간 약 ${left < 60 ? left + '초' : Math.round(left / 60) + '분'}`;
    }
  }
  function render() {
    const ul = $('files');
    ul.textContent = '';
    for (const item of S.items) {
      const li = el('li', 'file ' + item.state);
      li.dataset.id = item.id;
      const r1 = el('div', 'row1');
      r1.append(el('span', 'name', item.name));
      const m = item.meta;
      if (m && m.video) {
        const v = m.video;
        const portrait = v.display_height > v.display_width;
        r1.append(el('span', 'facts', `${fmtTime(m.duration_us)} · ${v.display_width}×${v.display_height}${portrait ? ' 세로' : ''} · ${FAMILY[v.family] || v.fourcc} · ${Math.round(v.fps)}fps · ${fmtSize(m.size)}`));
      } else if (m && m.size) r1.append(el('span', 'facts', fmtSize(m.size)));
      const x = el('button', 'x', '×');
      x.type = 'button'; x.title = '목록에서 빼기'; x.setAttribute('aria-label', item.name + ' 빼기');
      x.disabled = S.busy;
      x.onclick = () => { S.items = S.items.filter((i) => i !== item); render(); };
      r1.append(x);
      li.append(r1);
      if (m && m.video && item.state !== 'bad') {
        const b = el('div', 'badges');
        if (m.video.vfr) b.append(el('span', 'badge', '장면 간격 고르지 않음(휴대폰 방식)'));
        if (m.video.rotation) b.append(el('span', 'badge', `회전 ${m.video.rotation}° 유지`));
        if (m.audio && m.audio.copyable) b.append(el('span', 'badge keep', `소리 ${m.audio.codec.startsWith('mp4a') ? 'AAC' : m.audio.codec} 그대로 복사`));
        else if (m.audio) b.append(el('span', 'badge warn', '소리를 옮길 수 없어 빠져요'));
        else b.append(el('span', 'badge', '소리 없음'));
        if (m.notes.includes('past_end')) b.append(el('span', 'badge warn', '파일 끝이 잘림'));
        li.append(b);
      }
      if (item.state === 'reading') li.append(el('p', 'msg ok', '읽는 중…'));
      if (item.plan && (item.state === 'ready' || item.state === 'cancelled' || item.state === 'failed')) {
        const p = el('div', 'plan');
        p.innerHTML = planText(item);
        li.append(p);
      }
      if (item.state === 'working') {
        const bar = el('div', 'bar'); bar.append(el('i'));
        li.append(bar, el('span', 'status eta', '준비 중…'));
      }
      const r = item.result;
      if (r) {
        const box = el('div', 'result');
        const pct = Math.round(r.size / m.size * 100);
        const num = el('span', 'big-num');
        num.innerHTML = `${fmtSize(m.size)} → <b>${fmtSize(r.size)}</b> (${pct}%)`;
        box.append(num, el('span', 'facts', `${r.width}×${r.height} H.264 · ${Math.round(r.bitrate / 1000)} kb/s${r.audio_bytes ? ' · 소리 원본 그대로' : ''}`));
        const btn = el('button', 'primary dl', '받기');
        btn.type = 'button';
        btn.onclick = () => save(item, btn);
        box.append(btn, el('span', 'status dl-status'));
        li.append(box);
      }
      if (item.msg) li.append(el('p', 'msg' + (item.state === 'skip' ? ' ok' : ''), item.msg));
      if (item.lower && !S.busy) {
        const again = el('button', '', `${item.lower}p로 다시`);
        again.type = 'button';
        again.onclick = () => { item.res = String(item.lower); item.lower = null; item.plan = null; start(item); };
        li.append(again);
      }
      ul.append(li);
      if (item.state === 'working') renderProgress(item);
    }
    const hevc = S.items.filter((i) => i.meta && i.meta.video && !i.meta.decodable && i.meta.video.family === 'hevc');
    $('hevc-note').hidden = !hevc.length;
    $('hevc-names').textContent = hevc.map((i) => i.name).join(', ');
    renderButtons();
  }
  function renderButtons() {
    $('start').hidden = S.busy;
    $('cancel').hidden = !S.busy;
    $('more').disabled = S.busy;
    $('clear').disabled = S.busy;
    const todo = S.items.some((i) => i.state === 'ready' || i.state === 'failed' || i.state === 'over' || i.state === 'cancelled');
    $('start').disabled = !todo;
    if (S.busy) $('status').textContent = '줄이는 중이에요. 이 창을 닫지 마세요.';
    // resolution steps above the largest original are greyed
    const tallest = Math.max(0, ...S.items.filter((i) => i.meta && i.meta.video).map((i) => Math.min(i.meta.video.width, i.meta.video.height)));
    for (const r of document.querySelectorAll('input[name=res]')) {
      const n = parseInt(r.value, 10);
      const off = !!n && tallest > 0 && n >= tallest;
      r.disabled = off || S.busy;
      r.parentElement.classList.toggle('off', off);
    }
    for (const r of document.querySelectorAll('input[name=goal],input[name=sound],#target,#target-custom')) r.disabled = S.busy;
    $('quality').disabled = S.busy || settings().goal !== 'quality';
  }

  // ---------------------------------------------------------------- wiring
  const drop = $('drop');
  drop.addEventListener('click', (e) => { if (e.target === drop || e.target.closest('.drop-big')) $('file').click(); });
  drop.addEventListener('keydown', (e) => { if (e.key === 'Enter' || e.key === ' ') { e.preventDefault(); $('file').click(); } });
  $('pick').onclick = () => $('file').click();
  $('more').onclick = () => $('file').click();
  $('file').onchange = (e) => { const f = e.target.files; addFiles(f); e.target.value = ''; };
  for (const t of ['dragenter', 'dragover']) drop.addEventListener(t, (e) => { e.preventDefault(); drop.classList.add('over'); });
  for (const t of ['dragleave', 'drop']) drop.addEventListener(t, (e) => { e.preventDefault(); drop.classList.remove('over'); });
  drop.addEventListener('drop', (e) => addFiles(e.dataTransfer.files));
  document.addEventListener('dragover', (e) => e.preventDefault());
  document.addEventListener('drop', (e) => { if (!drop.contains(e.target)) { e.preventDefault(); addFiles(e.dataTransfer.files); } });
  $('start').onclick = () => start();
  $('cancel').onclick = cancel;
  $('clear').onclick = () => { S.items = []; $('step-goal').hidden = true; render(); };
  $('target').onchange = () => { $('target-custom-box').hidden = $('target').value !== 'custom'; replan(); };
  for (const id of ['target-custom', 'quality']) $(id).addEventListener('input', replan);
  for (const r of document.querySelectorAll('input[name=goal],input[name=res],input[name=sound]')) {
    r.addEventListener('change', () => { for (const i of S.items) { i.res = null; } renderButtons(); replan(); });
  }
  if (typeof VideoEncoder === 'undefined' || typeof VideoDecoder === 'undefined') $('no-webcodecs').hidden = false;
  window.vidshrink = { engine, S, settings };
})();
