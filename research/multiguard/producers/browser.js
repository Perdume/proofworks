// Chromium (Playwright's build) as a multipart producer: real <form> submission
// with <input type=file>, and fetch() with a FormData body.
//   node browser.js BASE_URL
'use strict';
const { chromium } = require('playwright');
const forms = require('./forms.json');

function content(spec) {
  if (spec === 'png') return Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]);
  if (spec === 'bytes:0-255') return Buffer.from([...Array(256).keys()]);
  return Buffer.from(spec, 'utf8');
}

(async () => {
  const base = process.argv[2];
  const browser = await chromium.launch();
  const page = await browser.newPage();
  const entries = Object.entries(forms).filter(([k]) => !k.startsWith('_'));
  entries.push(['emptyfile', { fields: [['title', 'no file chosen']], files: [['optional', null, null, null]] }]);
  for (const [name, f] of entries) {
    await page.goto(base + '/form.html');
    // One <textarea> per field (keeps CR LF), one <input type=file> per file field name.
    const fileNames = [...new Set(f.files.map((x) => x[0]))];
    await page.evaluate(({ name, f, fileNames }) => {
      const form = document.createElement('form');
      form.method = 'post';
      form.enctype = 'multipart/form-data';
      form.action = '/chromium/' + name;
      for (const [n, v] of f.fields) {
        const t = document.createElement('textarea');
        t.name = n;
        t.value = v;
        form.appendChild(t);
      }
      fileNames.forEach((n, i) => {
        const inp = document.createElement('input');
        inp.type = 'file';
        inp.name = n;
        inp.multiple = true;
        inp.id = 'file' + i;
        form.appendChild(inp);
      });
      form.id = 'f';
      document.body.appendChild(form);
    }, { name, f, fileNames });
    for (let i = 0; i < fileNames.length; i++) {
      const files = f.files.filter((x) => x[0] === fileNames[i] && x[1] !== null)
        .map(([, fn, type, c]) => ({ name: fn, mimeType: type, buffer: content(c) }));
      if (files.length) await page.setInputFiles('#file' + i, files);
    }
    await Promise.all([page.waitForNavigation(), page.evaluate(() => document.getElementById('f').submit())]);
    // fetch() with FormData built in the page
    await page.goto(base + '/form.html');
    await page.evaluate(async ({ name, f }) => {
      const fd = new FormData();
      const bytes = (c) => c === 'png' ? new Uint8Array([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a])
        : c === 'bytes:0-255' ? new Uint8Array([...Array(256).keys()]) : new TextEncoder().encode(c);
      for (const [n, v] of f.fields) fd.append(n, v);
      for (const [n, fn, type, c] of f.files) {
        if (fn === null) fd.append(n, new File([], '', { type: 'application/octet-stream' }));
        else fd.append(n, new File([bytes(c)], fn, { type }));
      }
      await fetch('/chromium-fetch/' + name, { method: 'POST', body: fd });
    }, { name, f });
  }
  console.error('chromium', browser.version());
  await browser.close();
})();
