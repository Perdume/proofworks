// Runs the WASM engine and the glue exactly as they sit inside dist/copycheck.html (and checks
// the artifact edition carries the same engine), then compares with the copycheck CLI built
// from the same sources:
//   - the compressed engine inflates the same with Node's zlib and with the page's own
//     inflater (the fallback for browsers without DecompressionStream)
//   - op_check on the class in every format (the assignment sheet in another format each
//     time), in mixed formats, in a ZIP archive with folders, and in one archive per student
//     with one essay handed in twice: the same JSON line as `copycheck --json --exclude`, 6
//     pairs; options (--min-shared 1, --keep-case, -k/-w) too; without the sheet its text in
//     5 of the 8 essays is one common passage with common 5, 15 pairs without
//   - op_xlsx: byte-identical to `copycheck --xlsx`
//   - the passages' UTF-16 offsets cut the same letters out of both texts the page shows
//   - a scanned PDF among the essays and as the assignment sheet: refused with its reason, the
//     rest compared; an essay and a sheet that the page could not open: said; a broken call is a
//     JSON error, not a trap
//   - the example inside the page: 8 essays in 6 formats and the sheet give the 6 pairs
// usage: node node_wasm.mjs <dist dir> <copycheck binary> <class fixtures dir>
import fs from 'node:fs';
import path from 'node:path';
import os from 'node:os';
import zlib from 'node:zlib';
import { execFileSync } from 'node:child_process';

const [dist, cli, fixtures] = process.argv.slice(2).map((a) => path.resolve(a));
const html = fs.readFileSync(path.join(dist, 'copycheck.html'), 'utf8');
const art = fs.readFileSync(path.join(dist, 'copycheck.artifact.html'), 'utf8');
const Z = /const WASM_Z = '([A-Za-z0-9+/=]+)'/;
const z = html.match(Z)[1];
if (art.match(Z)[1] !== z) throw new Error('editions carry different engines');
const glue = html.slice(html.indexOf('/*GLUE*/'), html.indexOf('/*END GLUE*/'));
if (art.slice(art.indexOf('/*GLUE*/'), art.indexOf('/*END GLUE*/')) !== glue) throw new Error('editions carry different glue');
const { ccCall, ccPack, ccInflate } = new Function(glue + '\nreturn { ccCall, ccPack, ccInflate };')();
const zbytes = Buffer.from(z, 'base64');
const wasm = zlib.inflateSync(zbytes);
if (Buffer.compare(Buffer.from(ccInflate(new Uint8Array(zbytes))), wasm) !== 0) throw new Error("the page's inflater differs from zlib");
const ex = (await WebAssembly.instantiate(wasm, {})).instance.exports;

const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'copycheck-node-'));
const STUDENTS = ['s01', 's02', 's03', 's04', 's05', 's06', 's07', 's08'];
const FORMATS = ['txt', 'cp949.txt', 'docx', 'odt', 'pdf', 'hwpx', 'hwp', 'html'];
const bytes = (f) => new Uint8Array(fs.readFileSync(path.join(fixtures, f)));
// a file the CLI reads from the scratch folder under the same name the engine gets
const put = (name, data) => {
  fs.mkdirSync(path.dirname(path.join(tmp, name)), { recursive: true });
  fs.writeFileSync(path.join(tmp, name), data);
  return { name, data };
};
const run = (args) => {
  try { return execFileSync(cli, args, { cwd: tmp, stdio: 'pipe', maxBuffer: 1 << 28 }); }
  catch (e) { if (e.status === 1) return e.stdout; throw new Error(`${args.join(' ')}: exit ${e.status}: ${e.stderr}`); }
};
const flagsOf = (o) => [
  ...(o.min_shared ? ['--min-shared', String(o.min_shared)] : []), ...(o.common !== undefined ? ['--common', String(o.common)] : []), ...(o.k ? ['-k', String(o.k)] : []),
  ...(o.w ? ['-w', String(o.w)] : []), ...(o.keep_case ? ['--keep-case'] : []), ...(o.keep_width ? ['--keep-width'] : []),
];
function same(docs, sheets, o, what) {
  const files = [...docs.map((f) => ({ role: 0, ...f })), ...sheets.map((f) => ({ role: 1, ...f }))];
  const { meta } = ccCall(ex, 'check', ccPack(files), o);
  const args = ['--json', ...flagsOf(o), ...sheets.flatMap((s) => ['--exclude', s.name]), ...docs.map((d) => d.name)];
  const line = run(args).toString().trimEnd();
  if (JSON.stringify(meta) !== JSON.stringify(JSON.parse(line))) {
    fs.writeFileSync(path.join(os.tmpdir(), 'copycheck-cli.json'), line);
    fs.writeFileSync(path.join(os.tmpdir(), 'copycheck-wasm.json'), JSON.stringify(meta));
    throw new Error(`${what}: the WASM line differs from the CLI (both in ${os.tmpdir()}/copycheck-*.json)`);
  }
  return meta;
}
const canon = (m) => m.pairs.map((p) => {
  const who = (i) => m.docs[i].name.match(/s0\d/)[0];
  return `${who(p.a)}-${who(p.b)} ${p.shared_chars} ${p.via === null ? '-' : who(p.via)}`;
}).join(', ');
const WANT = 's04-s07 65 -, s04-s06 63 -, s01-s03 59 -, s04-s08 58 -, s06-s08 31 s04, s02-s05 29 -';

let lines = 0;
// every format, the sheet in the next format along
FORMATS.forEach((ext, i) => {
  const docs = STUDENTS.map((s) => put(`${s}.${ext}`, bytes(`${s}.${ext}`)));
  const hx = ['txt', 'docx', 'pdf', 'hwp', 'hwpx', 'odt', 'html', 'txt'][i];
  const sheet = put(`안내문.${hx}`, bytes(`handout.${hx}`));
  const m = same(docs, [sheet], {}, ext);
  if (canon(m) !== WANT) throw new Error(`${ext}: ${canon(m)}`);
  lines++;
});
// mixed formats in folders, and the same in a ZIP archive
const MIXED = ['hwp', 'hwpx', 'docx', 'pdf', 'odt', 'cp949.txt', 'hwp', 'docx'];
const mixed = STUDENTS.map((s, i) => put(`2학년 3반/${String(i + 1).padStart(2, '0')}번 ${s}.${MIXED[i].replace('cp949.', '')}`, bytes(`${s}.${MIXED[i]}`)));
const sheet = put('안내문.hwpx', bytes('handout.hwpx'));
if (canon(same(mixed, [sheet], {}, 'mixed')) !== WANT) throw new Error('mixed formats');
const CRC = new Int32Array(256).map((_, n) => { let c = n; for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1; return c; });
const crc32 = (b) => { let c = -1; for (const x of b) c = CRC[(c ^ x) & 255] ^ (c >>> 8); return (c ^ -1) >>> 0; };
function zipStored(entries) {
  const te = new TextEncoder(), parts = [], central = [];
  let off = 0;
  for (const { name, data } of entries) {
    const n = Buffer.from(te.encode(name)), crc = crc32(data);
    const h = Buffer.alloc(30);
    h.writeUInt32LE(0x04034b50, 0); h.writeUInt16LE(20, 4); h.writeUInt16LE(0x800, 6); h.writeUInt16LE(0x21, 12);
    h.writeUInt32LE(crc, 14); h.writeUInt32LE(data.length, 18); h.writeUInt32LE(data.length, 22); h.writeUInt16LE(n.length, 26);
    parts.push(h, n, Buffer.from(data));
    const c = Buffer.alloc(46);
    c.writeUInt32LE(0x02014b50, 0); c.writeUInt16LE(20, 4); c.writeUInt16LE(20, 6); c.writeUInt16LE(0x800, 8); c.writeUInt16LE(0x21, 14);
    c.writeUInt32LE(crc, 16); c.writeUInt32LE(data.length, 20); c.writeUInt32LE(data.length, 24); c.writeUInt16LE(n.length, 28); c.writeUInt32LE(off, 42);
    central.push(c, n);
    off += 30 + n.length + data.length;
  }
  const cd = Buffer.concat(central), e = Buffer.alloc(22);
  e.writeUInt32LE(0x06054b50, 0); e.writeUInt16LE(entries.length, 8); e.writeUInt16LE(entries.length, 10); e.writeUInt32LE(cd.length, 12); e.writeUInt32LE(off, 16);
  return new Uint8Array(Buffer.concat([...parts, cd, e]));
}
const zipped = put('3반 과제.zip', zipStored([...mixed, { name: '__MACOSX/2학년 3반/._01번 s01.hwp', data: new Uint8Array([0, 5, 22, 7]) }]));
const zm = same([zipped], [sheet], {}, 'archive');
if (canon(zm) !== WANT || zm.ignored !== 1) throw new Error('archive: ' + canon(zm));
// an archive per student, every file with the name the teacher asked for; one essay came twice
const own = (who, s) => put(`${who}.zip`, zipStored([{ name: '독후감.hwp', data: bytes(`${s}.hwp`) }]));
const tm = same([own('20101 김하나', 's01'), own('20102 이두리', 's02'), own('20103 박세찬', 's01')], [sheet], {}, 'an archive per student');
if (tm.docs.length !== 3 || tm.pairs.length !== 1 || !tm.pairs[0].same_file || tm.same_files.join() !== '20101 김하나.zip/독후감.hwp,20103 박세찬.zip/독후감.hwp') throw new Error('one essay twice: ' + JSON.stringify(tm.same_files));
lines += 3;
// options
const docsTxt = STUDENTS.map((s) => put(`${s}.txt`, bytes(`${s}.txt`)));
const sheetTxt = put('안내문.txt', bytes('handout.txt'));
const seen = new Set();
for (const o of [{ min_shared: 1 }, { keep_case: true, keep_width: true }, { k: 8, w: 4 }, { k: 20, w: 12 }]) {
  seen.add(canon(same(docsTxt, [sheetTxt], o, JSON.stringify(o))));
  lines++;
}
if (seen.size < 2) throw new Error('options change nothing');
// what many files share, said once or in every pair
const once = same(docsTxt, [], { common: 5 }, 'common 5'), each = same(docsTxt, [], { common: 0 }, 'common 0');
if (each.pairs.length !== 15 || each.common.length || once.pairs.length !== 6 || once.common.length !== 1 || once.common[0].files.join() !== '0,2,4,6,7') throw new Error('common: ' + JSON.stringify(once.common));
lines += 2;
// the Excel file = the CLI's
let books = 0;
for (const [docs, sheets, o] of [[mixed, [sheet], {}], [[zipped], [sheet], { min_shared: 1 }], [docsTxt, [], {}]]) {
  const files = [...docs.map((f) => ({ role: 0, ...f })), ...sheets.map((f) => ({ role: 1, ...f }))];
  const r = ccCall(ex, 'xlsx', ccPack(files), o);
  run([...flagsOf(o), ...sheets.flatMap((s) => ['--exclude', s.name]), '--xlsx', 'out.xlsx', ...docs.map((d) => d.name)]);
  if (Buffer.compare(Buffer.from(r.data), fs.readFileSync(path.join(tmp, 'out.xlsx'))) !== 0) throw new Error('xlsx differs from the CLI');
  if (r.data[0] !== 0x50 || r.data[1] !== 0x4b || typeof r.meta.pairs !== 'number') throw new Error('xlsx result');
  books++;
}
// the texts the page shows, cut at the UTF-16 offsets: the same letters on both sides
const withTexts = ccCall(ex, 'check', ccPack([...mixed.map((f) => ({ role: 0, ...f })), { role: 1, ...sheet }]), { texts: true }).meta;
if (withTexts.texts.length !== 8) throw new Error('texts');
const letters = (s) => s.toLowerCase().replace(/[^\p{L}\p{N}]/gu, '');
let spans = 0;
for (const p of withTexts.pairs) {
  for (const s of p.spans) {
    const a = letters(withTexts.texts[p.a].slice(s.a16[0], s.a16[1])), b = letters(withTexts.texts[p.b].slice(s.b16[0], s.b16[1]));
    if (a !== b || a.length !== s.chars) throw new Error(`passage ${a} | ${b} (${s.chars})`);
    spans++;
  }
}
// refusals
const scan = put('스캔.pdf', bytes('scan.pdf'));
const r1 = same([...docsTxt, scan], [sheetTxt], {}, 'scanned essay');
if (r1.skipped.length !== 1 || r1.skipped[0].reason !== 'pdf-scanned' || canon(r1) !== WANT) throw new Error('scanned essay: ' + JSON.stringify(r1.skipped));
const r2 = same(docsTxt, [scan], {}, 'scanned sheet');
if (r2.handouts_skipped.length !== 1 || r2.pairs.length !== 15) throw new Error('scanned sheet: ' + r2.pairs.length);
const gone = [{ role: 0, name: '2반/', lost: true }, { role: 1, name: '안내문.hwp', lost: true }];
const r3 = ccCall(ex, 'check', ccPack([...docsTxt.map((f) => ({ role: 0, ...f })), ...gone]), {}).meta;
if (r3.docs.length !== 8 || r3.ok || [r3.skipped, r3.handouts_skipped].some((l) => l.length !== 1 || l[0].reason !== 'unopened')) throw new Error('files that did not open: ' + JSON.stringify([r3.skipped, r3.handouts_skipped]));
const bad = ccCall(ex, 'check', new Uint8Array([9, 0, 0, 0, 1]), {}).meta;
if (bad.error !== 'bad input') throw new Error('garbage accepted: ' + JSON.stringify(bad));
// the example inside the page
const example = JSON.parse(html.match(/const EXAMPLE = (\[.*?\]);\n/)[1]);
const exFiles = example.map((f) => ({ role: f.role, name: f.name, data: new Uint8Array(Buffer.from(f.b64, 'base64')) }));
const exm = ccCall(ex, 'check', ccPack(exFiles), { texts: true }).meta;
const exWant = '04번-07번 65, 04번-06번 63, 01번-03번 59, 04번-08번 58, 06번-08번 31, 02번-05번 29';
const exGot = exm.pairs.map((p) => `${exm.docs[p.a].name.slice(0, 3)}-${exm.docs[p.b].name.slice(0, 3)} ${p.shared_chars}`).join(', ');
if (exGot !== exWant || exm.handouts.length !== 1 || exm.docs.length !== 8) throw new Error('example: ' + exGot);
const formats = new Set(exm.docs.map((d) => d.format));
fs.rmSync(tmp, { recursive: true });
console.log(`app engine (dist/copycheck.html WASM + glue in Node ${process.version}; ${zbytes.length.toLocaleString('en')} B compressed, ` +
  `the page's inflater = zlib): ${lines} JSON lines = CLI (8 formats, mixed, archive, an archive per student, 6 option sets), ${books} workbooks byte-identical, ` +
  `${spans} passages cut at the UTF-16 offsets match, scanned PDF refused as essay and as sheet, files that did not open said, example in ${formats.size} formats = the 6 pairs`);
