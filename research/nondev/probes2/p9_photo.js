// Probe 9: can the browser alone (canvas.toBlob JPEG) hit an upload limit such as "200 KB or less" at a
// required pixel size (413x531, 3.5x4.5 cm at 300 dpi) from a 12 MP phone photo, how many encodes, how long,
// and does the output keep EXIF (GPS)? Runs in the preinstalled Chromium.
const { chromium } = require('playwright');
(async () => {
  const b = await chromium.launch(); const p = await b.newPage();
  const r = await p.evaluate(async () => {
    const W = 4000, H = 3000, src = new OffscreenCanvas(W, H), g = src.getContext('2d');
    const img = g.createImageData(W, H); let s = 7;
    for (let i = 0; i < img.data.length; i += 4) { s = (s * 1103515245 + 12345) >>> 0; const v = (i / 4 % W) / W * 200 + (s >>> 24) / 8; img.data[i] = v; img.data[i+1] = v * .8; img.data[i+2] = 255 - v; img.data[i+3] = 255; }
    g.putImageData(img, 0, 0);
    const out = []; 
    for (const [w, h, limit] of [[413, 531, 200e3], [413, 531, 50e3], [3000, 2250, 500e3], [1600, 1200, 100e3]]) {
      const c = new OffscreenCanvas(w, h); c.getContext('2d').drawImage(src, 0, 0, w, h);
      let lo = 0.05, hi = 1, best = null, n = 0; const t = performance.now();
      for (let k = 0; k < 8; k++) { const q = (lo + hi) / 2; const bl = await c.convertToBlob({ type: 'image/jpeg', quality: q }); n++;
        if (bl.size <= limit) { best = { q, size: bl.size }; lo = q; } else hi = q; }
      out.push({ w, h, limit, best, encodes: n, ms: Math.round(performance.now() - t) });
    }
    const tiny = new OffscreenCanvas(10, 10); tiny.getContext('2d').fillRect(0,0,5,5); const bl = await tiny.convertToBlob({ type: 'image/jpeg' });
    const head = new Uint8Array(await bl.arrayBuffer()).slice(0, 40);
    out.push({ app1Exif: Array.from(head).some((x, i) => x === 0xFF && head[i+1] === 0xE1) });
    return out;
  });
  console.log(JSON.stringify(r)); await b.close();
})();
