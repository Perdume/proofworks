// P28b: 브라우저(Chromium)에서 폴더 통째로 고르기(<input webkitdirectory>)로 파일 3,000개를 읽는 속도와 한글 경로 보존
// 사용: LANG=C.UTF-8 node p28b_folder.js 폴더  (로캘이 없으면 Chromium이 한글 경로에서 멈춘다: 테스트 환경 주의)
const { chromium } = require('playwright'); const path = require('path'); const fs = require('fs');
(async () => {
  const dir = path.resolve(process.argv[2]); const b = await chromium.launch({ args: ['--disable-dev-shm-usage'] }); const p = await b.newPage();
  await p.setContent(`<input type=file id=d webkitdirectory multiple><script>
    d.onchange = async () => { const t0 = performance.now(); let n = 0, bytes = 0, names = [];
      for (const f of d.files) { const a = await f.arrayBuffer(); bytes += a.byteLength; n++; if (names.length < 3) names.push(f.webkitRelativePath); }
      window.R = { n, bytes, ms: performance.now() - t0, names, sample: [...d.files].find(f => f.webkitRelativePath.includes('개인정보'))?.webkitRelativePath || null }; };</script>`);
  const t0 = Date.now(); await p.setInputFiles('#d', dir); await p.waitForFunction(() => window.R, null, { timeout: 120000 });
  const r = await p.evaluate(() => window.R); const total = Date.now() - t0;
  console.log(`files ${r.n}, ${(r.bytes / 1e6).toFixed(1)} MB read in ${r.ms.toFixed(0)} ms = ${(r.bytes / 1e6 / (r.ms / 1000)).toFixed(0)} MB/s, ${(r.n / (r.ms / 1000)).toFixed(0)} files/s (pick+read ${total} ms)`);
  console.log('paths keep Korean folder names:', r.names.slice(0, 2).join(' | '));
  await b.close();
})();
