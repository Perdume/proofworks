// P22: 이 환경의 Playwright Chromium이 WebCodecs로 어떤 영상·음성 부호화를 지원하는지(동영상 용량 줄이기 도구의 시험 가능성). 사용: node p22_webcodecs.js
const { chromium } = require('playwright');
(async () => {
  const b = await chromium.launch(); const p = await b.newPage();
  const srv = require('http').createServer((q, s) => { s.setHeader('content-type', 'text/html'); s.end('<html><body>probe</body></html>'); }).listen(0, '127.0.0.1'); await new Promise(r => srv.on('listening', r)); await p.goto('http://127.0.0.1:' + srv.address().port + '/'); console.log('secure context:', await p.evaluate(() => isSecureContext));
  const r = await p.evaluate(async () => {
    const out = { ua: navigator.userAgent, VideoEncoder: typeof VideoEncoder, AudioEncoder: typeof AudioEncoder };
    const v = { 'avc1.42001f (H.264)': 'avc1.42001f', 'avc1.640028 (H.264 High)': 'avc1.640028', 'vp8': 'vp8', 'vp09.00.10.08 (VP9)': 'vp09.00.10.08', 'av01.0.04M.08 (AV1)': 'av01.0.04M.08', 'hvc1.1.6.L93.B0 (HEVC)': 'hvc1.1.6.L93.B0' };
    for (const [k, c] of Object.entries(v)) {
      try { const e = await VideoEncoder.isConfigSupported({ codec: c, width: 1280, height: 720, bitrate: 2e6, framerate: 30 }); out['enc ' + k] = e.supported; } catch (e) { out['enc ' + k] = 'err ' + e.name; }
      try { const d = await VideoDecoder.isConfigSupported({ codec: c, codedWidth: 1280, codedHeight: 720 }); out['dec ' + k] = d.supported; } catch (e) { out['dec ' + k] = 'err ' + e.name; }
    }
    for (const c of ['mp4a.40.2', 'opus']) { try { out['aenc ' + c] = (await AudioEncoder.isConfigSupported({ codec: c, sampleRate: 48000, numberOfChannels: 2, bitrate: 128000 })).supported; } catch (e) { out['aenc ' + c] = 'err ' + e.name; } }
    // 실제로 H.264 몇 프레임 부호화해 속도 측정
    try {
      const cv = new OffscreenCanvas(1280, 720); const g = cv.getContext('2d'); let n = 0, bytes = 0;
      const enc = new VideoEncoder({ output: (ch) => { n++; bytes += ch.byteLength; }, error: (e) => { out.encErr = String(e); } });
      enc.configure({ codec: 'avc1.42001f', width: 1280, height: 720, bitrate: 2e6, framerate: 30, avc: { format: 'avc' } });
      const t0 = performance.now();
      for (let i = 0; i < 60; i++) { g.fillStyle = `hsl(${i * 6},70%,50%)`; g.fillRect(0, 0, 1280, 720); g.fillStyle = '#fff'; g.fillText('frame ' + i, 50 + i * 10, 100); const f = new VideoFrame(cv, { timestamp: i * 33333 }); enc.encode(f, { keyFrame: i % 30 === 0 }); f.close(); }
      await enc.flush(); out.h264_60frames_ms = Math.round(performance.now() - t0); out.h264_chunks = n; out.h264_bytes = bytes;
    } catch (e) { out.h264_run = 'err ' + e.name + ' ' + e.message; }
    return out;
  });
  console.log(JSON.stringify(r, null, 1)); await b.close(); srv.close();
})();
