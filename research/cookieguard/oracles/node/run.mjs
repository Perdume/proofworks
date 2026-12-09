// npm `cookie` parse (Express via cookie-parser uses 0.7.x; 2.x is current) on
// one Cookie header per input line (hex). Node hands header values to
// JavaScript as Latin-1 strings. Output strings are written back as bytes:
// Latin-1 up to U+00FF, UTF-8 above (decodeURIComponent produces those).
//
//   node run.mjs 0.7|2 < corpus.hex
import { createRequire } from "node:module";
import readline from "node:readline";

const require = createRequire(import.meta.url);
const which = process.argv[2];
const parse = which === "0.7" ? require("cookie07").parse : (await import("cookie")).parseCookie;

function norm(s) {
  const out = [];
  for (const ch of s) {
    const c = ch.codePointAt(0);
    if (c < 256) out.push(c);
    else out.push(...Buffer.from(ch, "utf8"));
  }
  return Buffer.from(out).toString("hex");
}

const rl = readline.createInterface({ input: process.stdin, crlfDelay: Infinity });
const lines = [];
for await (const line of rl) {
  const h = Buffer.from(line.trim(), "hex").toString("latin1");
  const o = parse(h);
  lines.push(JSON.stringify({ ok: Object.entries(o).map(([k, v]) => [norm(k), norm(v)]) }));
}
process.stdout.write(lines.join("\n") + "\n");
