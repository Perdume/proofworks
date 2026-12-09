// MG-17: formidable lists the files of one name in the order their disk writes
// finish, not in body order. Parses one body with N_FILES files under the name
// "files" (sizes decreasing) RUNS times and prints how often the order differed
// from the body's.   node formidable_order.js [RUNS]
'use strict';
const fs = require('fs');
const os = require('os');
const path = require('path');
const { Readable } = require('stream');
const { formidable } = require('formidable');

const N_FILES = 4;
const parts = [];
for (let i = 0; i < N_FILES; i++) {
  const data = Buffer.alloc((N_FILES - i) * 256 * 1024, 0x61 + i);
  parts.push(Buffer.from(`--X\r\nContent-Disposition: form-data; name="files"; filename="${i}.bin"\r\nContent-Type: application/octet-stream\r\n\r\n`), data, Buffer.from('\r\n'));
}
const body = Buffer.concat([...parts, Buffer.from('--X--\r\n')]);
const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'mg-order-'));

function once() {
  return new Promise((resolve, reject) => {
    const req = Readable.from([body]);
    req.headers = { 'content-type': 'multipart/form-data; boundary=X', 'content-length': String(body.length) };
    formidable({ uploadDir: dir, maxFileSize: 64 << 20, maxTotalFileSize: 64 << 20 }).parse(req, (err, fields, files) => {
      if (err) return reject(err);
      const order = files.files.map((f) => f.originalFilename).join(',');
      for (const f of files.files) fs.unlinkSync(f.filepath);
      resolve(order);
    });
  });
}

(async () => {
  const runs = Number(process.argv[2] || 20);
  const want = [...Array(N_FILES).keys()].map((i) => `${i}.bin`).join(',');
  const seen = {};
  for (let i = 0; i < runs; i++) {
    const o = await once();
    seen[o] = (seen[o] || 0) + 1;
  }
  fs.rmSync(dir, { recursive: true });
  const wrong = runs - (seen[want] || 0);
  console.log(JSON.stringify({ runs, body_order: want, orders: seen, out_of_order: wrong }));
})();
