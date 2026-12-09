// P24: 브라우저에서 "폴더 안 파일 이름 바로 바꾸기"가 되나 — File System Access API(showDirectoryPicker, FileSystemHandle.move/remove) 존재 여부를 localhost와 file://에서. 사용: node p24_fsa.js
const { chromium } = require('playwright'); const fs = require('fs');
(async () => {
  fs.writeFileSync('/tmp/p24.html', '<html><body>x</body></html>');
  const b = await chromium.launch(); const p = await b.newPage();
  const srv = require('http').createServer((q, s) => { s.setHeader('content-type', 'text/html'); s.end('<html><body>x</body></html>'); }).listen(0, '127.0.0.1');
  await new Promise(r => srv.on('listening', r));
  for (const url of ['http://127.0.0.1:' + srv.address().port + '/', 'file:///tmp/p24.html']) {
    await p.goto(url);
    const r = await p.evaluate(async () => {
      const o = { secure: isSecureContext, showDirectoryPicker: typeof window.showDirectoryPicker, showSaveFilePicker: typeof window.showSaveFilePicker,
        move: typeof (window.FileSystemFileHandle && FileSystemFileHandle.prototype.move), remove: typeof (window.FileSystemHandle && FileSystemHandle.prototype.remove),
        removeEntry: typeof (window.FileSystemDirectoryHandle && FileSystemDirectoryHandle.prototype.removeEntry), opfs: typeof (navigator.storage && navigator.storage.getDirectory) };
      try { // 사용자 몸짓이 필요 없는 출처 전용 파일 시스템(OPFS)에서 move()로 이름 바꾸기 실제 시험
        const root = await navigator.storage.getDirectory(); const f = await root.getFileHandle('IMG_0001.jpg', { create: true });
        const w = await f.createWritable(); await w.write('hello'); await w.close();
        await f.move('2026-03-02_홍길동.jpg'); const names = []; for await (const [n] of root.entries()) names.push(n); o.opfs_move_result = names;
        for (const n of names) await root.removeEntry(n);
      } catch (e) { o.opfs_move_error = e.name + ': ' + e.message; }
      return o;
    });
    console.log(url.split(':')[0], JSON.stringify(r));
  }
  await b.close(); srv.close();
})();
