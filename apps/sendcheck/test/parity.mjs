// The engine inside a built page gives what the command line gives, byte for
// byte: the check report (JSON) and the recommended copy (.xlsx) of every file.
//
// usage: node parity.mjs PAGE.html SENDCHECK_BIN DIR...
import { readFileSync, readdirSync, mkdtempSync, rmSync } from "node:fs";
import { execFileSync } from "node:child_process";
import { join } from "node:path";
import { tmpdir } from "node:os";
import { isDeepStrictEqual } from "node:util";

const [page, bin, ...dirs] = process.argv.slice(2);
const html = readFileSync(page, "latin1");
const b64 = html.match(/<script type="application\/octet-stream" id="engine">([A-Za-z0-9+/=\s]+)<\/script>/)[1];
const { instance } = await WebAssembly.instantiate(Buffer.from(b64, "base64"), {});
const ex = instance.exports;
const enc = new TextEncoder();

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
  return { meta: new TextDecoder().decode(buf.subarray(4, 4 + jl)), data: buf.subarray(4 + jl) };
}

const tmp = mkdtempSync(join(tmpdir(), "sendcheck-parity-"));
let files = 0, failures = [];
const t0 = performance.now();
let wasmMs = 0;
// The command line puts input, ok and findings (CLI.md) before the report the
// page gets; the report's own ok (true: the file was read) is the page's.
function report(line, path) {
  const { input, ok, findings, ...rest } = JSON.parse(line);
  if (input !== path || typeof ok !== "boolean" || !Array.isArray(findings)) failures.push(`${path}: CLI line without input, ok, findings`);
  return { ok: true, ...rest };
}
for (const dir of dirs) {
  for (const f of readdirSync(dir).filter((f) => f.endsWith(".xlsx")).sort()) {
    const path = join(dir, f);
    const bytes = new Uint8Array(readFileSync(path));
    const t = performance.now();
    const check = call("check", bytes, "year=2026");
    const copy = call("copy", bytes, "year=2026");
    wasmMs += performance.now() - t;
    let cli;
    try {
      cli = execFileSync(bin, ["check", path, "--json", "--year", "2026"], { encoding: "utf8" });
    } catch (e) {
      cli = e.stdout; // exit 1 = hidden places found
    }
    if (!isDeepStrictEqual(JSON.parse(check.meta), report(cli, path))) failures.push(`${f}: check report differs`);
    const out = join(tmp, "copy.xlsx");
    let cliCopy;
    try {
      cliCopy = execFileSync(bin, ["copy", path, out, "--json", "--year", "2026"], { encoding: "utf8" });
    } catch (e) {
      cliCopy = e.stdout;
    }
    if (!isDeepStrictEqual(JSON.parse(copy.meta), report(cliCopy, path))) failures.push(`${f}: copy report differs`);
    if (!Buffer.from(copy.data).equals(readFileSync(out))) failures.push(`${f}: copy bytes differ`);
    files++;
  }
}
// Refusals and bad options come back as JSON, not as a trap.
for (const [bytes, code] of [[new Uint8Array(0), "empty"], [enc.encode("not a zip"), "not-zip"]]) {
  const m = JSON.parse(call("check", bytes, "").meta);
  if (m.ok || m.error !== code) failures.push(`refusal ${code}: got ${JSON.stringify(m)}`);
}
if (JSON.parse(call("copy", enc.encode("x"), "mask=maybe").meta).error !== "usage") failures.push("bad option not reported");
rmSync(tmp, { recursive: true, force: true });
if (failures.length) {
  console.error(failures.join("\n"));
  process.exit(1);
}
console.log(`wasm parity: ${files} files, page engine = command line for check report, copy report and copy bytes (engine ${(wasmMs / files).toFixed(1)} ms per file in Node)`);
