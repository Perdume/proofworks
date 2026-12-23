// The engine inside a built page gives what the command line gives: the report
// of every file (JSON, through the page's two calls: name and size first, then
// the bytes), the result workbook (.xlsx bytes) and the locked copy (.zip bytes
// for the same seed).
//
// usage: node parity.mjs PAGE.html PISCAN_BIN DIR...
import { readFileSync, readdirSync, statSync, writeFileSync, mkdtempSync, rmSync } from "node:fs";
import { execFileSync, spawnSync } from "node:child_process";
import { basename, join } from "node:path";
import { tmpdir } from "node:os";
import { inflateRawSync } from "node:zlib";
import { isDeepStrictEqual } from "node:util";

const [page, bin, ...dirs] = process.argv.slice(2);
const html = readFileSync(page, "latin1");
const b64 = html.match(/<script type="application\/octet-stream" id="engine" data-encoding="deflate-raw">([A-Za-z0-9+/=\s]+)<\/script>/)[1];
const { instance } = await WebAssembly.instantiate(inflateRawSync(Buffer.from(b64, "base64")), {});
const ex = instance.exports;
const enc = new TextEncoder();
const YEAR = 2026;

function put(bytes) {
  const p = ex.mem_alloc(bytes.length);
  new Uint8Array(ex.memory.buffer, p, bytes.length).set(bytes);
  return p;
}
function call(op, bytes, opts) {
  const ob = enc.encode(opts);
  const ip = put(bytes), opp = put(ob);
  const r = ex["op_" + op](ip, bytes.length, opp, ob.length);
  ex.mem_free(ip, bytes.length);
  ex.mem_free(opp, ob.length);
  const ptr = Number(r >> 32n), len = Number(r & 0xffffffffn);
  const buf = new Uint8Array(ex.memory.buffer, ptr, len).slice();
  ex.mem_free(ptr, len);
  const jl = new DataView(buf.buffer).getUint32(0, true);
  return { meta: JSON.parse(new TextDecoder().decode(buf.subarray(4, 4 + jl))), data: buf.subarray(4 + jl) };
}

// The page's two calls for one file.
function pageScan(path, bytes) {
  const q = `name=${encodeURIComponent(path)}&year=${YEAR}&kinds=rrn,frn,passport,license,card,account`;
  let r = call("scan", new Uint8Array(0), `${q}&size=${bytes.length}`);
  if (r.meta.need) r = call("scan", bytes, q);
  const { ok, ...rest } = r.meta;
  if (ok !== true) throw new Error(`${path}: ${JSON.stringify(r.meta)}`);
  return rest;
}

const tmp = mkdtempSync(join(tmpdir(), "piscan-parity-"));
const failures = [];
let files = 0;
const t0 = performance.now();
for (const dir of dirs) {
  const names = readdirSync(dir).filter((f) => statSync(join(dir, f)).isFile()).sort((a, b) => Buffer.compare(Buffer.from(a), Buffer.from(b)));
  const paths = names.map((f) => join(dir, f));
  // scan: one JSON line per file, the page's report after input, ok and findings
  const out = spawnSync(bin, ["scan", "--json", "--fail-on", "never", "--year", String(YEAR), ...paths], { maxBuffer: 1 << 28 });
  if (out.status !== 0) throw new Error(`piscan scan: exit ${out.status} ${out.stderr}`);
  const lines = out.stdout.toString("utf8").trim().split("\n");
  if (lines.length !== paths.length) failures.push(`${dir}: ${lines.length} lines for ${paths.length} files`);
  const records = [];
  paths.forEach((path, i) => {
    const { input, ok, findings, ...cli } = JSON.parse(lines[i]);
    const mine = pageScan(path, new Uint8Array(readFileSync(path)));
    if (input !== path || typeof ok !== "boolean" || !Array.isArray(findings)) failures.push(`${path}: CLI line without input, ok, findings`);
    if (!isDeepStrictEqual(mine, cli)) failures.push(`${path}: page and command line differ\n  page ${JSON.stringify(mine).slice(0, 300)}\n  cli  ${JSON.stringify(cli).slice(0, 300)}`);
    records.push(JSON.stringify({ path, ...mine }));
    files++;
  });
  // the result workbook
  const xlsx = join(tmp, "report.xlsx");
  execFileSync(bin, ["report", "--fail-on", "never", "--year", String(YEAR), "-o", xlsx, ...paths], { stdio: "ignore" });
  const book = call("report", enc.encode(records.join("\n") + "\n"), "");
  if (!book.meta.ok || !Buffer.from(book.data).equals(readFileSync(xlsx))) failures.push(`${dir}: result workbook differs (${book.data.length} vs ${statSync(xlsx).size} bytes)`);
  // the locked copy of the folder, with the same seed
  const seed = "5a".repeat(64);
  const pw = join(tmp, "pw.txt");
  writeFileSync(pw, "parity-pass\n");
  const zip = join(tmp, "copy.zip");
  execFileSync(bin, ["lock", "--password-file", pw, "--seed", seed, "-o", zip, dir], { stdio: "ignore" });
  const parts = [];
  const top = basename(dir);
  for (const f of names) {
    const name = enc.encode(`${top}/${f}`);
    const t = Buffer.alloc(8);
    t.writeBigUInt64LE(BigInt(Math.floor(statSync(join(dir, f)).mtimeMs / 1000)));
    const data = readFileSync(join(dir, f));
    const n = Buffer.alloc(4), d = Buffer.alloc(4);
    n.writeUInt32LE(name.length);
    d.writeUInt32LE(data.length);
    parts.push(n, Buffer.from(name), t, d, data);
  }
  const locked = call("lock", Buffer.concat(parts), `password=parity-pass&seed=${seed}`);
  if (!locked.meta.ok || !Buffer.from(locked.data).equals(readFileSync(zip))) failures.push(`${dir}: locked copy differs`);
  for (const made of [xlsx, zip]) rmSync(made); // the command line writes new files only
}
rmSync(tmp, { recursive: true, force: true });
const secs = ((performance.now() - t0) / 1000).toFixed(1);
if (failures.length) {
  console.error(failures.join("\n"));
  console.error(`parity: FAIL (${failures.length} of ${files} files)`);
  process.exit(1);
}
console.log(`parity: ${files} files: page engine = command line (report of every file, result workbook bytes, locked copy bytes for one seed) in ${secs} s`);
