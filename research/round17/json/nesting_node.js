// How deep Node's JSON.parse reads nested arrays and objects.
//
// Writes n_node.tsv next to this file. Run with: node nesting_node.js
// The documents and the rows are those of nesting_py.py.
const fs = require("fs");
const path = require("path");

const SHAPES = ["arrays", "arrays-empty", "objects", "array-first", "object-first"];
const DEPTHS = [1, 129, 1000, 5000, 9997, 9998, 9999, 10000, 10001, 10002];
const SEARCH_TO = 1 << 20;

function document(shape, depth) {
  const isArray = (level) => {
    if (shape === "arrays" || shape === "arrays-empty") return true;
    if (shape === "objects") return false;
    return (level % 2 === 0) === (shape === "array-first");
  };
  const open = [];
  const close = [];
  for (let level = 0; level < depth; level++) {
    open.push(isArray(level) ? "[" : '{"a":');
    close.push(isArray(level) ? "]" : "}");
  }
  return open.join("") + (shape === "arrays-empty" ? "" : "1") + close.reverse().join("");
}

function fnv1a(text) {
  let h = 0x811c9dc5;
  for (let i = 0; i < text.length; i++) h = Math.imul(h ^ text.charCodeAt(i), 0x01000193) >>> 0;
  return h;
}

// The only refusal these documents can meet is a limit on nesting, which V8
// would report as a RangeError; anything else stops the probe.
function reads(doc) {
  try {
    JSON.parse(doc);
    return true;
  } catch (e) {
    if (e instanceof RangeError) return false;
    throw e;
  }
}

const lines = [];
for (const shape of SHAPES) {
  for (const depth of DEPTHS) {
    const doc = document(shape, depth);
    const answer = reads(doc) ? "read" : "refused";
    lines.push(["point", shape, depth, doc.length, fnv1a(doc).toString(16).padStart(8, "0"), answer].join("\t"));
  }
}
for (const shape of SHAPES) {
  // The deepest document first: if that one is read, there is no limit to find.
  let lo = 1;
  let hi = SEARCH_TO + 1;
  let mid = SEARCH_TO;
  while (lo < hi) {
    if (reads(document(shape, mid))) lo = mid + 1;
    else hi = mid;
    mid = Math.floor((lo + hi) / 2);
  }
  lines.push(["limit", shape, lo <= SEARCH_TO ? lo : "none"].join("\t"));
}
fs.writeFileSync(path.join(__dirname, "n_node.tsv"), lines.join("\n") + "\n");
console.log("node nesting done:", lines.length, "rows");
