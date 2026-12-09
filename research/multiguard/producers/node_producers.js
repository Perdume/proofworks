// Node producers: the built-in fetch's FormData (undici) and the `form-data`
// package (axios and request in Node).   node node_producers.js BASE_URL
'use strict';
const http = require('http');
const forms = require('./forms.json');
const FormDataPkg = require('form-data');

function content(spec) {
  if (spec === 'png') return Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]);
  if (spec === 'bytes:0-255') return Buffer.from([...Array(256).keys()]);
  return Buffer.from(spec, 'utf8');
}

(async () => {
  const base = process.argv[2];
  for (const [name, f] of Object.entries(forms).filter(([k]) => !k.startsWith('_'))) {
    const fd = new FormData();
    for (const [n, v] of f.fields) fd.append(n, v);
    for (const [n, fn, type, c] of f.files) fd.append(n, new File([content(c)], fn, { type }));
    await fetch(`${base}/node-fetch/${name}`, { method: 'POST', body: fd });

    const p = new FormDataPkg();
    for (const [n, v] of f.fields) p.append(n, v);
    for (const [n, fn, type, c] of f.files) p.append(n, content(c), { filename: fn, contentType: type });
    const body = p.getBuffer();
    await new Promise((res, rej) => {
      const u = new URL(`${base}/node-form-data/${name}`);
      const r = http.request({ host: u.hostname, port: u.port, path: u.pathname, method: 'POST', headers: { ...p.getHeaders(), 'content-length': body.length } }, (resp) => { resp.resume(); resp.on('end', res); });
      r.on('error', rej);
      r.end(body);
    });
  }
})();
