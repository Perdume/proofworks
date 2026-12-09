// P23: ffmpeg 없이 MP4 픽스처를 만들 수 있나 — Chromium MediaRecorder로 캔버스 3초를 mp4(avc1)로 녹화해 파일로 저장. 사용: node p23_mp4.js 출력.mp4
const { chromium } = require('playwright'); const fs = require('fs');
(async () => {
  const b = await chromium.launch(); const p = await b.newPage();
  const srv = require('http').createServer((q, s) => { s.setHeader('content-type', 'text/html'); s.end('<canvas id=c width=640 height=360></canvas>'); }).listen(0, '127.0.0.1');
  await new Promise(r => srv.on('listening', r)); await p.goto('http://127.0.0.1:' + srv.address().port + '/');
  const r = await p.evaluate(async () => {
    const types = ['video/mp4;codecs=avc1.42E01E', 'video/mp4;codecs=avc1.42E01E,mp4a.40.2', 'video/mp4', 'video/webm;codecs=vp9', 'video/webm;codecs=h264'];
    const sup = Object.fromEntries(types.map(t => [t, MediaRecorder.isTypeSupported(t)]));
    const mt = types.find(t => t.startsWith('video/mp4') && MediaRecorder.isTypeSupported(t)); if (!mt) return { sup };
    const c = document.getElementById('c'), g = c.getContext('2d'); const st = c.captureStream(30); const rec = new MediaRecorder(st, { mimeType: mt, videoBitsPerSecond: 1e6 });
    const parts = []; rec.ondataavailable = e => parts.push(e.data); rec.start(500); let i = 0;
    await new Promise(res => { const iv = setInterval(() => { g.fillStyle = `hsl(${i * 4},70%,50%)`; g.fillRect(0, 0, 640, 360); g.fillStyle = '#fff'; g.font = '40px sans-serif'; g.fillText('프레임 ' + i, 40 + i * 3, 180); if (++i > 90) { clearInterval(iv); rec.stop(); } }, 33); rec.onstop = res; });
    const buf = new Uint8Array(await new Blob(parts, { type: mt }).arrayBuffer()); return { sup, mt, b64: btoa(String.fromCharCode(...buf.subarray(0, 0))) && '', bytes: Array.from(buf) };
  });
  console.log(JSON.stringify(r.sup), r.mt || ''); if (r.bytes) { fs.writeFileSync(process.argv[2], Buffer.from(r.bytes)); console.log('saved', r.bytes.length, 'bytes'); }
  await b.close(); srv.close();
})();
