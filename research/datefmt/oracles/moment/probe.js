// datefmt oracle: moment and dayjs format() (pinned in package.json /
// package-lock.json).
//
//   node probe.js moment|dayjs CONTEXTS PATTERNS > out.tsv
//
// Every zone runs in its own Node process started with TZ set, as a browser
// or server running in that zone would: moment caches zone-dependent state
// (its era boundaries are resolved to instants on first use), so switching
// process.env.TZ inside one process would leak the first zone into later
// ones. Both libraries format the wall clock in their default local mode.
// Locales: "en" and "en-US" are the libraries' default "en"; "en-GB" loads
// their "en-gb" locale. Neither library throws on a pattern; "!ERR format"
// would mark a throw.
"use strict";
const fs = require("fs");
const lib = process.argv[2];
const moment = require("moment");
require("moment/locale/en-gb");
const dayjs = require("dayjs");
require("dayjs/locale/en-gb");

const unesc = (s) => s.replace(/\\(.)/g, (_, c) => (c === "t" ? "\t" : c === "n" ? "\n" : c === "r" ? "\r" : c));
const esc = (s) => s.replace(/\\/g, "\\\\").replace(/\t/g, "\\t").replace(/\n/g, "\\n").replace(/\r/g, "\\r");
const read = (p) => fs.readFileSync(p, "utf8").split("\n").filter((l) => l.length > 0);

const loc = { en: "en", "en-US": "en", "en-GB": "en-gb" };
const fmt = {
  moment: (d, p, l) => moment(d).locale(l).format(p),
  dayjs: (d, p, l) => dayjs(d).locale(l).format(p),
}[lib];
if (!fmt) throw new Error("usage: node probe.js moment|dayjs CONTEXTS PATTERNS");
const ctx = read(process.argv[3]).map((l) => l.split("\t"));
const pats = read(process.argv[4]).map(unesc);

if (process.argv[5] === "--zone") worker();
else main();

// The contexts of one zone (this process's TZ): one JSON array of outputs
// per pattern on stdout.
function worker() {
  const mine = ctx.filter((c) => c[3] === process.env.TZ);
  const rows = pats.map((p) =>
    mine.map(([, sec, ns, , l]) => {
      const d = new Date(Number(sec) * 1000 + Math.floor(Number(ns) / 1e6));
      try {
        return String(fmt(d, p, loc[l]));
      } catch (e) {
        return null;
      }
    }),
  );
  process.stdout.write(JSON.stringify(rows));
}

function main() {
  const { execFileSync } = require("child_process");
  const byZone = {};
  for (const z of new Set(ctx.map((c) => c[3]))) {
    const out = execFileSync(process.execPath, [__filename, lib, process.argv[3], process.argv[4], "--zone"], {
      env: { ...process.env, TZ: z },
      maxBuffer: 1 << 30,
    });
    byZone[z] = JSON.parse(out.toString("utf8"));
  }
  // The k-th context of a zone is column k of that zone's rows.
  const col = [];
  const count = {};
  for (const c of ctx) {
    col.push(count[c[3]] ?? 0);
    count[c[3]] = (count[c[3]] ?? 0) + 1;
  }
  const out = pats.map((_, j) => {
    const fields = ctx.map((c, i) => byZone[c[3]][j][col[i]]);
    if (fields.every((f) => f === null)) return "!ERR pattern";
    return fields.map((f) => (f === null ? "!ERR format" : esc(f))).join("\t");
  });
  process.stdout.write(out.join("\n") + "\n");
}
