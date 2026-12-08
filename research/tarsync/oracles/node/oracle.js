// node-tar oracle (see ../README.md for the output format).
// usage: node oracle.js 7|8   (node-tar 7.x Parser API or 8.x entriesSync API)
// Lenient mode (warnings do not stop parsing), as npm/pacote use it.
// NODE_TAR_STRICT=1 turns on `strict`, where every warning is an error.
'use strict';
const fs = require('fs');
const crypto = require('crypto');
const major = process.argv[2] || '8';
const strict = !!process.env.NODE_TAR_STRICT;
const KIND = {
  File: 'F', OldFile: 'F', ContiguousFile: 'F', Directory: 'D', SymbolicLink: 'S',
  Link: 'H', CharacterDevice: 'C', BlockDevice: 'B', FIFO: 'P',
};
const l1 = s => Buffer.from(s || '', 'utf8').toString('latin1');
const rec = (e, data) => {
  const { type, path, linkpath, mode } = e;
  const k = KIND[type] || '?' + type;
  let size = 0, sha = '';
  if (k === 'F') {
    size = data.length;
    sha = crypto.createHash('sha256').update(data).digest('hex').slice(0, 16);
  }
  const h = e.header || {};
  const maj = e.devmaj ?? h.devmaj ?? 0, min = e.devmin ?? h.devmin ?? 0;
  const dev = k === 'C' || k === 'B' ? `${maj},${min}` : '';
  const mt = e.mtime ? Math.floor(e.mtime.getTime() / 1000) : 0;
  return [k, l1(path).replace(/\/+$/, ''), l1(linkpath), size, (mode || 0) & 0o7777, sha, e.uid ?? 0, e.gid ?? 0, mt, dev];
};

function list7(p) {
  const tar = require('tar7');
  const m = [], warns = [];
  let err;
  const parser = new tar.Parser({
    strict,
    onwarn: (code, msg) => warns.push(code + ': ' + msg),
    onReadEntry: e => {
      const chunks = [];
      e.on('data', c => chunks.push(c));
      e.on('end', () => m.push(rec(e, Buffer.concat(chunks))));
    },
  });
  parser.on('error', e => { err = err || String(e && e.message || e); });
  try {
    parser.end(fs.readFileSync(p));
  } catch (e) { err = err || String(e && e.message || e); }
  return { m, err, warns };
}

function list8(p) {
  const tar = require('tar8');
  const m = [], warns = [];
  let err;
  try {
    const it = tar.entriesSync(fs.readFileSync(p), {
      strict, onwarn: (code, msg) => warns.push(code + ': ' + msg),
    });
    for (const e of it) m.push(rec(e, Buffer.from(e.bytes())));
  } catch (e) { err = String(e && e.message || e); }
  return { m, err, warns };
}

const list = major === '7' ? list7 : list8;
const out = [];
for (const p of fs.readFileSync(0, 'utf8').split('\n').filter(Boolean)) {
  const r = list(p);
  const o = { m: r.m };
  if (r.err) o.err = r.err;
  if (r.warns.length) o.warn = r.warns.slice(0, 3);
  out.push(JSON.stringify(o));
}
process.stdout.write(out.join('\n') + (out.length ? '\n' : ''));
