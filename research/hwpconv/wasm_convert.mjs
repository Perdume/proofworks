// The page's engine on many files: loads the WASM and glue exactly as they sit
// inside dist/hwpconv.html and writes, for every .hwp given, what the page
// would hand the user: <out>/<name>.docx, .hwpx, .md, .txt, -그림.zip (when it
// converts) and <name>.show.json (the page's description without the preview).
// usage: node wasm_convert.mjs <dist dir> <out dir> <file.hwp>...
import fs from 'node:fs';
import path from 'node:path';

const [dist, out, ...files] = process.argv.slice(2);
const html = fs.readFileSync(path.join(dist, 'hwpconv.html'), 'utf8');
const b64 = html.match(/const WASM_B64 = '([A-Za-z0-9+/=]+)'/)[1];
const glue = html.slice(html.indexOf('/*GLUE*/'), html.indexOf('/*END GLUE*/'));
const { hwpconvCall } = new Function(glue + '\nreturn { hwpconvCall };')();
let ex = (await WebAssembly.instantiate(Buffer.from(b64, 'base64'), {})).instance.exports;
fs.mkdirSync(out, { recursive: true });
const t0 = Date.now();
let n = 0;
for (const file of files) {
  const name = path.basename(file);
  const src = new Uint8Array(fs.readFileSync(file));
  const { meta } = hwpconvCall(ex, 'show', src, { name });
  delete meta.preview;
  fs.writeFileSync(path.join(out, name + '.show.json'), JSON.stringify(meta));
  if (meta.ok) {
    for (const fmt of ['docx', 'hwpx', 'md', 'txt', 'images']) {
      const r = hwpconvCall(ex, 'convert', src, { name, format: fmt });
      fs.writeFileSync(path.join(out, r.meta.file), r.data);
    }
  }
  n++;
}
console.log(`wasm: ${n} files through dist/hwpconv.html's engine in ${((Date.now() - t0) / 1000).toFixed(1)} s`);
