// Node oracles for multiguard.
//
//   busboy      busboy 1.6.0 defaults (Express multer, Fastify): field / file events in order -> L view
//   formidable  formidable 3.5.4 IncomingForm.parse: fields / files maps                       -> M view
//   undici      Node's built-in fetch (undici in Node 22): new Response(body).formData()      -> L view
//
// Input lines: id \t content-type hex \t body hex. Output: id \t view (see ../run.py).
'use strict';
const fs = require('fs');
const os = require('os');
const path = require('path');
const { Readable } = require('stream');
const readline = require('readline');

const hx = (v) => (v === undefined || v === null ? '-' : Buffer.from(v, typeof v === 'string' ? 'utf8' : undefined).toString('hex'));
const short = (e) => String((e && (e.code || e.name)) + ':' + (e && e.message)).slice(0, 40).replace(/[^ -~]|[|;\t]/g, '_');

function mView(fields, files) {
  const key = (n) => Buffer.from(n, 'utf8');
  const cmp = (a, b) => Buffer.compare(key(a), key(b));
  const out = [];
  for (const name of [...new Set(fields.map((f) => f[0]))].sort(cmp))
    for (const [n, v] of fields) if (n === name) out.push(`n=${hx(n)};f=-;t=-;d=${hx(v)}`);
  for (const name of [...new Set(files.map((f) => f[0]))].sort(cmp))
    for (const [n, fn, t, d] of files) if (n === name) out.push(`n=${hx(n)};f=${hx(fn)};t=${hx(t)};d=${d.toString('hex')}`);
  return 'M:' + out.join('|');
}

function busboyView(ct, body) {
  const busboy = require('busboy');
  return new Promise((resolve) => {
    let bb;
    try {
      bb = busboy({ headers: { 'content-type': ct } });
    } catch (e) {
      return resolve('E:' + short(e));
    }
    const parts = [];
    const pending = [];
    let done = false;
    const finish = (v) => { if (!done) { done = true; resolve(v); } };
    bb.on('field', (name, val, info) => {
      parts.push(Promise.resolve(`n=${hx(name)};f=-;t=-;d=${hx(val)}`));
    });
    bb.on('file', (name, stream, info) => {
      const chunks = [];
      const p = new Promise((res) => {
        stream.on('data', (c) => chunks.push(c));
        stream.on('end', () => res(`n=${hx(name)};f=${hx(info.filename)};t=${hx(info.mimeType)};d=${Buffer.concat(chunks).toString('hex')}`));
        stream.on('error', (e) => res('E'));
      });
      parts.push(p);
    });
    bb.on('error', (e) => finish('E:' + short(e)));
    bb.on('close', async () => {
      const vs = await Promise.all(parts);
      finish('L:' + vs.join('|'));
    });
    bb.end(body);
  });
}

let tmpRoot = null;
function formidableView(ct, body) {
  const { formidable } = require('formidable');
  if (!tmpRoot) tmpRoot = fs.mkdtempSync(path.join(os.tmpdir(), 'mg-formidable-'));
  return new Promise((resolve) => {
    const req = Readable.from([body]);
    req.headers = { 'content-type': ct, 'content-length': String(body.length) };
    let form;
    try {
      form = formidable({ uploadDir: tmpRoot, keepExtensions: false, allowEmptyFiles: true, minFileSize: 0 });
    } catch (e) {
      return resolve('E:' + short(e));
    }
    form.parse(req, (err, fields, files) => {
      if (err) return resolve('E:' + short(err));
      try {
        const fl = [];
        for (const [n, vs] of Object.entries(fields)) for (const v of vs) fl.push([n, v]);
        const fi = [];
        for (const [n, fsx] of Object.entries(files))
          for (const f of fsx) {
            fi.push([n, f.originalFilename, f.mimetype, fs.readFileSync(f.filepath)]);
            fs.unlinkSync(f.filepath);
          }
        // formidable lists the files of one name in the order their writes finish, not
        // in body order, so that order changes from run to run (FINDINGS.md MG-17).
        // Record them sorted so the record is reproducible; rule N07 protects formidable.
        const k = (f) => hx(f[0]) + ':' + hx(f[1]) + ':' + f[3].toString('hex');
        fi.sort((a, b) => (k(a) < k(b) ? -1 : k(a) > k(b) ? 1 : 0));
        resolve(mView(fl, fi));
      } catch (e) {
        resolve('E:' + short(e));
      }
    });
  });
}

async function undiciView(ct, body) {
  let fd;
  try {
    fd = await new Response(body, { headers: { 'content-type': ct } }).formData();
  } catch (e) {
    return 'E:' + short(e);
  }
  const parts = [];
  for (const [name, v] of fd.entries()) {
    if (typeof v === 'string') parts.push(`n=${hx(name)};f=-;t=-;d=${hx(v)}`);
    else parts.push(`n=${hx(name)};f=${hx(v.name)};t=${hx(v.type)};d=${Buffer.from(await v.arrayBuffer()).toString('hex')}`);
  }
  return 'L:' + parts.join('|');
}

const ORACLES = { busboy: busboyView, formidable: formidableView, undici: undiciView };

async function main() {
  const fn = ORACLES[process.argv[2]];
  const rl = readline.createInterface({ input: process.stdin, crlfDelay: Infinity });
  const out = [];
  for await (const line of rl) {
    const [id, cth, bh] = line.split('\t');
    const ct = Buffer.from(cth, 'hex').toString('latin1');
    const body = Buffer.from(bh, 'hex');
    let v, timer;
    try {
      const timeout = new Promise((res) => { timer = setTimeout(() => res('E:hang'), 1500); });
      v = await Promise.race([fn(ct, body), timeout]);
      clearTimeout(timer);
    } catch (e) {
      v = 'E:' + short(e);
    }
    out.push(`${id}\t${v}\n`);
    if (out.length >= 512) process.stdout.write(out.splice(0).join(''));
  }
  process.stdout.write(out.join(''));
  if (tmpRoot) fs.rmSync(tmpRoot, { recursive: true, force: true });
}
process.on('uncaughtException', (e) => { console.error('uncaught', e); });
main();
