// vidshrink engine: the WebAssembly module (inspect, plan, mux from
// crates/vidshrink + crates/mp4kit) and the WebCodecs pipeline (decode the
// original, scale, encode H.264). The original's sound is never decoded: the
// mux copies its samples by reference. Runs in a Web Worker, or in the page
// where workers are not allowed. No network code exists in this file.
//
// vidshrinkEngine(wasmBytes) -> Promise<{ inspect, plan, shrink }>
//   inspect(file)                      -> { meta }   (meta.decodable: this browser decodes the video)
//   plan(opts)                         -> plan meta  (crates/vidshrink plan::plan)
//   shrink(file, job, progress, signal) -> { blob, ... }
function vidshrinkEngine(wasmBytes) {
  'use strict';
  const KEY = 1, DISCARD = 2, PAST_END = 4, ROW = 32, FRAME_ROW = 24;
  const WINDOW = 4 << 20; // sample bytes read from the file at a time

  // ------------------------------------------------------------ the file the module reads
  // The module asks for box headers, the moov and each moof through
  // src_read(offset, ptr, len). In a worker FileReaderSync answers at once; in
  // the page a miss is remembered, read asynchronously, and the call repeated.
  const R = { blob: null, size: 0, cache: [], miss: null, misses: 0,
    sync: typeof FileReaderSync === 'function' ? new FileReaderSync() : null };
  let ex = null;
  function hostRead(off, ptr, len) {
    ptr >>>= 0; len >>>= 0;
    if (!(off >= 0) || off + len > R.size) return 0;
    const dst = new Uint8Array(ex.memory.buffer, ptr, len);
    for (const c of R.cache) {
      if (off >= c.off && off + len <= c.off + c.bytes.length) {
        dst.set(c.bytes.subarray(off - c.off, off - c.off + len));
        return 1;
      }
    }
    if (R.sync) {
      const want = Math.min(R.size - off, Math.max(len, 65536));
      const b = new Uint8Array(R.sync.readAsArrayBuffer(R.blob.slice(off, off + want)));
      if (b.length < len) return 0;
      if (R.cache.length > 64) R.cache.shift();
      R.cache.push({ off, bytes: b });
      new Uint8Array(ex.memory.buffer, ptr, len).set(b.subarray(0, len));
      return 1;
    }
    if (!R.miss) R.miss = { off, len };
    return 0;
  }
  const imports = { vidshrink: { src_size: () => R.size, src_read: hostRead } };

  return WebAssembly.instantiate(wasmBytes, imports).then((res) => {
    const instance = res.instance || res;
    ex = instance.exports;
    const call = vidshrinkGlue(instance);

    // Run `op` with `blob` as the module's file, one call at a time (the
    // reader state is shared and a page-mode miss awaits a read).
    let queue = Promise.resolve();
    function on(blob, op, bytes, opts) {
      const run = queue.then(() => onNow(blob, op, bytes, opts));
      queue = run.catch(() => {});
      return run;
    }
    async function onNow(blob, op, bytes, opts) {
      R.blob = blob; R.size = blob ? blob.size : 0; R.cache = []; R.misses = 0;
      try {
        for (;;) {
          R.miss = null;
          const r = call(op, bytes, opts);
          if (!R.miss) return r;
          const { off, len } = R.miss;
          const want = Math.min(R.size - off, Math.max(len, 1 << 20));
          R.cache.push({ off, bytes: new Uint8Array(await blob.slice(off, off + want).arrayBuffer()) });
          R.misses++;
        }
      } finally {
        R.blob = null; R.cache = [];
      }
    }

    const hexToBytes = (h) => { const b = new Uint8Array(h.length >> 1); for (let i = 0; i < b.length; i++) b[i] = parseInt(h.substr(2 * i, 2), 16); return b; };
    const bytesToHex = (b) => Array.from(b, (x) => x.toString(16).padStart(2, '0')).join('');

    function decoderConfig(v) {
      const c = { codec: v.codec, codedWidth: v.width, codedHeight: v.height };
      if ((v.family === 'h264' || v.family === 'hevc') && v.config) c.description = hexToBytes(v.config);
      return c;
    }

    async function inspect(file) {
      const r = await on(file, 'inspect', new Uint8Array(0), {});
      const meta = r.meta;
      if (meta.error) return { meta };
      meta.decodable = false;
      if (meta.video && typeof VideoDecoder !== 'undefined') {
        try { meta.decodable = !!(await VideoDecoder.isConfigSupported(decoderConfig(meta.video))).supported; } catch (e) { meta.decodable = false; }
      }
      meta.can_encode = typeof VideoEncoder !== 'undefined';
      return { meta, table: r.data };
    }

    function plan(opts) {
      return call('plan', new Uint8Array(0), opts).meta;
    }

    function encoderConfig(codec, p, fps) {
      return { codec, width: p.width, height: p.height, bitrate: p.bitrate, framerate: Math.max(1, Math.round(fps)),
        bitrateMode: 'variable', latencyMode: 'quality', avc: { format: 'avc' } };
    }

    async function pickCodec(p, fps) {
      if (typeof VideoEncoder === 'undefined') return null;
      for (const c of p.codecs) {
        try { if ((await VideoEncoder.isConfigSupported(encoderConfig(c, p, fps))).supported) return c; } catch (e) { /* next */ }
      }
      return null;
    }

    // One decode, scale, encode pass over the video. `mode`: 'direct' (same
    // size), 'encoder' (the encoder scales, as WebCodecs says it must) or
    // 'canvas' (scale on an OffscreenCanvas first).
    async function encodePass(file, meta, table, job, codec, mode, progress, signal) {
      const v = meta.video;
      const ts = v.timescale;
      const toUs = (t) => Math.round(t * 1e6 / ts);
      const dv = new DataView(table.buffer, table.byteOffset, table.byteLength);
      const rows = [];
      for (let o = 0; o + ROW <= table.length; o += ROW) {
        rows.push({ off: Number(dv.getBigUint64(o, true)), pts: Number(dv.getBigInt64(o + 8, true)),
          size: dv.getUint32(o + 16, true), dur: dv.getUint32(o + 20, true), flags: dv.getUint32(o + 24, true) });
      }
      const pending = new Map(); // µs -> rows waiting for their decoded frame
      const encoding = new Map(); // µs -> rows waiting for their chunk
      const push = (m, k, r) => { const q = m.get(k); if (q) q.push(r); else m.set(k, [r]); };
      const pop = (m, k) => { const q = m.get(k); if (!q) return null; const r = q.shift(); if (!q.length) m.delete(k); return r; };
      let total = 0;
      for (const r of rows) if (!(r.flags & (DISCARD | PAST_END))) total++;

      const chunks = [];
      const frames = [];
      let desc = null, failure = null, encoded = 0, lastKey = -Infinity, sent = 0;
      const p = job.plan;
      const cv = mode === 'canvas' ? new OffscreenCanvas(p.width, p.height) : null;
      const g = cv ? cv.getContext('2d') : null;
      const encoder = new VideoEncoder({
        output(chunk, md) {
          const b = new Uint8Array(chunk.byteLength);
          chunk.copyTo(b);
          chunks.push(b);
          const r = pop(encoding, chunk.timestamp);
          frames.push({ pts: r ? r.pts : Math.round(chunk.timestamp * ts / 1e6), size: b.length, dur: r ? r.dur : 0, key: chunk.type === 'key' });
          if (md && md.decoderConfig && md.decoderConfig.description) {
            const d = md.decoderConfig.description;
            desc = ArrayBuffer.isView(d) ? new Uint8Array(d.buffer, d.byteOffset, d.byteLength).slice() : new Uint8Array(d).slice();
          }
          encoded++;
          if (progress && (encoded % 10 === 0 || encoded === total)) progress({ done: encoded, total });
        },
        error(e) { failure = failure || e; },
      });
      encoder.configure(encoderConfig(codec, p, v.fps));
      const decoder = new VideoDecoder({
        output(frame) {
          const r = pop(pending, frame.timestamp);
          if (!r || (r.flags & DISCARD) || failure || encoder.state !== 'configured') { frame.close(); return; }
          let f = frame;
          if (g) {
            g.drawImage(frame, 0, 0, p.width, p.height);
            f = new VideoFrame(cv, { timestamp: frame.timestamp, duration: frame.duration ?? undefined });
            frame.close();
          }
          const key = sent === 0 || f.timestamp - lastKey >= p.keyint_us;
          if (key) lastKey = f.timestamp;
          push(encoding, f.timestamp, r);
          try { encoder.encode(f, { keyFrame: key }); } catch (e) { failure = failure || e; }
          sent++;
          f.close();
        },
        error(e) { failure = failure || e; },
      });
      decoder.configure(decoderConfig(v));
      const tick = () => new Promise((res) => setTimeout(res, 0));
      let win = null, winOff = 0;
      let started = false;
      try {
        for (const r of rows) {
          if (signal && signal.aborted) throw Object.assign(new Error('cancelled'), { code: 'cancelled' });
          if (failure) throw failure;
          if ((r.flags & PAST_END) || r.size === 0) continue;
          if (!started && !(r.flags & KEY)) continue; // a decoder starts on a key frame
          started = true;
          if (!win || r.off < winOff || r.off + r.size > winOff + win.length) {
            winOff = r.off;
            win = new Uint8Array(await file.slice(r.off, r.off + Math.max(r.size, WINDOW)).arrayBuffer());
            if (win.length < r.size) throw Object.assign(new Error('read'), { code: 'read' });
          }
          const us = toUs(r.pts);
          push(pending, us, r);
          decoder.decode(new EncodedVideoChunk({ type: r.flags & KEY ? 'key' : 'delta', timestamp: us,
            duration: toUs(r.dur) || undefined, data: win.subarray(r.off - winOff, r.off - winOff + r.size) }));
          while (decoder.decodeQueueSize > 3 || encoder.encodeQueueSize > 3) {
            if (failure) throw failure;
            await tick();
          }
        }
        await decoder.flush();
        if (failure) throw failure;
        await encoder.flush();
        if (failure) throw failure;
      } finally {
        try { decoder.close(); } catch (e) { /* closed */ }
        try { encoder.close(); } catch (e) { /* closed */ }
      }
      if (!desc) throw Object.assign(new Error('the encoder gave no H.264 configuration'), { code: 'encoder' });
      return { chunks, frames, desc, total, encoded };
    }

    async function shrink(file, job, progress, signal) {
      const t0 = Date.now();
      const { meta, table } = await inspect(file);
      if (meta.error) throw Object.assign(new Error(meta.message), { code: meta.error });
      if (!meta.video) throw Object.assign(new Error('no video'), { code: 'no_video' });
      if (!meta.decodable) throw Object.assign(new Error(meta.video.codec), { code: 'decode' });
      const p = job.plan;
      const codec = await pickCodec(p, meta.video.fps);
      if (!codec) throw Object.assign(new Error(p.codecs.join(', ')), { code: 'encoder' });
      const same = p.width === meta.video.width && p.height === meta.video.height;
      const modes = same ? ['direct'] : ['encoder', 'canvas'];
      let pass = null, mode = null, lastErr = null;
      for (const m of modes) {
        try { pass = await encodePass(file, meta, table, job, codec, m, progress, signal); mode = m; break; } catch (e) {
          if (e && e.code === 'cancelled') throw e;
          lastErr = e;
        }
      }
      if (!pass) throw Object.assign(new Error(String(lastErr && lastErr.message || lastErr)), { code: 'encode' });
      const rows = new Uint8Array(pass.frames.length * FRAME_ROW);
      const dv = new DataView(rows.buffer);
      pass.frames.forEach((f, i) => {
        const o = i * FRAME_ROW;
        dv.setBigInt64(o, BigInt(f.pts), true);
        dv.setUint32(o + 8, f.size, true);
        dv.setUint32(o + 12, f.dur, true);
        dv.setUint32(o + 16, f.key ? 1 : 0, true);
      });
      const v = meta.video;
      const mx = await on(file, 'mux', rows, { video: { config: bytesToHex(pass.desc), fourcc: 'avc1', width: p.width,
        height: p.height, timescale: v.timescale, rotation: v.rotation }, audio: !job.mute });
      if (mx.meta.error) throw Object.assign(new Error(mx.meta.message), { code: 'mux' });
      const encoded = new Blob(pass.chunks);
      const parts = mx.meta.parts.map((q) => q[0] === 0 ? mx.data.subarray(q[1], q[1] + q[2])
        : q[0] === 1 ? (q[1] === 0 ? file : encoded).slice(q[2], q[2] + q[3]) : new Uint8Array(q[1]));
      const blob = new Blob(parts, { type: 'video/mp4' });
      // read the result back with the same engine
      const back = await on(blob, 'inspect', new Uint8Array(0), {});
      const check = back.meta.video ? { frames: back.meta.video.frames, duration_us: back.meta.video.duration_us,
        audio: !!back.meta.audio, rotation: back.meta.video.rotation } : { error: back.meta.error || 'no video' };
      return { blob, size: blob.size, codec, mode, width: p.width, height: p.height, bitrate: p.bitrate,
        frames: pass.encoded, expected: pass.total, video_bytes: mx.meta.video_bytes, audio_bytes: mx.meta.audio_bytes,
        head: mx.meta.head, check, ms: Date.now() - t0 };
    }

    return { inspect: (f) => inspect(f).then((r) => r.meta), plan, shrink, on, get misses() { return R.misses; } };
  });
}
if (typeof module !== 'undefined') module.exports = { vidshrinkEngine };
