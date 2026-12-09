// Record a short canvas clip with Chromium's MediaRecorder as MP4 (it writes
// fragmented MP4: moov/mvex + moof/traf/trun + mdat, default-base-is-moof).
// The app this engine serves gets files like this from phones and browsers.
//   node research/mp4kit/record.js <out.mp4> [seconds]
const { chromium } = require('playwright');
const fs = require('fs');
(async () => {
  const secs = Number(process.argv[3] || 1.5);
  const b = await chromium.launch();
  const p = await b.newPage();
  const srv = require('http').createServer((q, s) => { s.setHeader('content-type', 'text/html'); s.end('<canvas id=c width=160 height=96></canvas>'); }).listen(0, '127.0.0.1');
  await new Promise(r => srv.on('listening', r));
  await p.goto('http://127.0.0.1:' + srv.address().port + '/');
  const r = await p.evaluate(async (secs) => {
    const mt = 'video/mp4;codecs=avc1.42E01E';
    if (!MediaRecorder.isTypeSupported(mt)) return { err: 'MediaRecorder cannot write ' + mt };
    const c = document.getElementById('c'), g = c.getContext('2d');
    const rec = new MediaRecorder(c.captureStream(30), { mimeType: mt, videoBitsPerSecond: 3e5 });
    const parts = []; rec.ondataavailable = e => parts.push(e.data); rec.start(250);
    let i = 0; const n = Math.round(secs * 30);
    await new Promise(res => {
      rec.onstop = res;
      const iv = setInterval(() => {
        g.fillStyle = `hsl(${i * 7},70%,50%)`; g.fillRect(0, 0, 160, 96);
        g.fillStyle = '#fff'; g.font = '20px sans-serif'; g.fillText('f' + i, 10 + i, 50);
        if (++i > n) { clearInterval(iv); rec.stop(); }
      }, 33);
    });
    return { bytes: Array.from(new Uint8Array(await new Blob(parts).arrayBuffer())) };
  }, secs);
  await b.close(); srv.close();
  if (r.err) { console.error(r.err); process.exit(1); }
  fs.writeFileSync(process.argv[2], Buffer.from(r.bytes));
  console.log('saved', r.bytes.length, 'bytes');
})();
