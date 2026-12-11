// Node on each document of cases.json (cases.py says how the values are
// written), by the ways the bytes become the string JSON.parse reads:
// buffer.toString() (what fs.readFileSync(path, "utf8") gives too), a
// TextDecoder created with fatal: true, new Response(bytes).json() (fetch),
// and require() of the bytes as a .json file. Writes b_node.tsv.
"use strict";
const fs = require("fs");
const os = require("os");
const path = require("path");

function text(s) {
  let out = '"';
  // Code point by code point; a surrogate that is not part of a pair comes on its own.
  for (const ch of s) {
    const c = ch.codePointAt(0);
    if (ch === '"' || ch === "\\") out += "\\" + ch;
    else if (c >= 0x20 && c < 0x7f) out += ch;
    else out += "\\u{" + c.toString(16).toUpperCase() + "}";
  }
  return out + '"';
}

function byCodePoint(a, b) {
  const x = Array.from(a, (ch) => ch.codePointAt(0));
  const y = Array.from(b, (ch) => ch.codePointAt(0));
  for (let i = 0; i < Math.min(x.length, y.length); i++) {
    if (x[i] !== y[i]) return x[i] - y[i];
  }
  return x.length - y.length;
}

function render(v) {
  if (v === null) return "null";
  if (v === true) return "true";
  if (v === false) return "false";
  if (typeof v === "number") {
    if (Number.isNaN(v)) return "NaN";
    if (!Number.isFinite(v)) return v > 0 ? "Infinity" : "-Infinity";
    if (Number.isInteger(v) && Math.abs(v) < 1e21) return BigInt(v).toString();
    return String(v);
  }
  if (typeof v === "string") return text(v);
  if (Array.isArray(v)) return "[" + v.map(render).join(",") + "]";
  return "{" + Object.keys(v).sort(byCodePoint).map((k) => text(k) + ":" + render(v[k])).join(",") + "}";
}

const dir = fs.mkdtempSync(path.join(os.tmpdir(), "json-bytes-"));
let files = 0;
const readers = [
  ["node-text", (doc) => JSON.parse(doc.toString("utf8"))],
  ["node-fatal", (doc) => JSON.parse(new TextDecoder("utf-8", { fatal: true }).decode(doc))],
  ["node-fetch", (doc) => new Response(doc).json()],
  [
    "node-require",
    (doc) => {
      const file = path.join(dir, `case${files++}.json`);
      fs.writeFileSync(file, doc);
      return require(file);
    },
  ],
];

(async () => {
  const cases = JSON.parse(fs.readFileSync(path.join(__dirname, "cases.json"), "ascii"));
  const lines = [["name", "hex", ...readers.map(([name]) => name)].join("\t")];
  for (const [name, hex] of cases) {
    const row = [name, hex];
    for (const [, read] of readers) {
      try {
        row.push(render(await read(Buffer.from(hex, "hex"))));
      } catch {
        row.push("refused");
      }
    }
    lines.push(row.join("\t"));
  }
  fs.rmSync(dir, { recursive: true, force: true });
  fs.writeFileSync(path.join(__dirname, "b_node.tsv"), lines.join("\n") + "\n");
  console.log(`node: ${cases.length} documents`);
})();
