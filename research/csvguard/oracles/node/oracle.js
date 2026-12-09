// csvguard oracle: papaparse and csv-parse with default options.
//
//   node oracle.js papaparse|csv-parse < STREAM
//
// One JSON line per document: {"rows": [...], "err": null | "kind"}.
// papaparse: Papa.parse(text) with no config; it always returns all rows, and err lists the
//            error codes it reports (sorted, deduplicated, joined by '+').
// csv-parse: the sync parse(text) with no options; no rows on an error, err is the code.
"use strict";
const which = process.argv[2];
const Papa = require("papaparse");
const { parse } = require("csv-parse/sync");

const chunks = [];
process.stdin.on("data", (c) => chunks.push(c));
process.stdin.on("end", () => {
  const data = Buffer.concat(chunks);
  const out = [];
  let i = 0;
  while (i < data.length) {
    const nl = data.indexOf(10, i);
    const n = parseInt(data.subarray(i, nl).toString("latin1"), 10);
    const text = data.subarray(nl + 1, nl + 1 + n).toString("utf8");
    i = nl + 1 + n;
    let res;
    if (which === "papaparse") {
      const r = Papa.parse(text);
      const codes = [...new Set(r.errors.map((e) => e.code))].sort();
      res = { rows: r.data, err: codes.length ? codes.join("+") : null };
    } else {
      try {
        res = { rows: parse(text), err: null };
      } catch (e) {
        res = { rows: [], err: e.code || String(e.message) };
      }
    }
    out.push(JSON.stringify(res));
  }
  process.stdout.write(out.length ? out.join("\n") + "\n" : "");
});
