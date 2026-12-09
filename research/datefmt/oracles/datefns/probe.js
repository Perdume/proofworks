// datefmt oracle: date-fns format() (pinned in package.json / package-lock.json).
//
//   node probe.js CONTEXTS PATTERNS > out.tsv
//
// The zone is applied through process.env.TZ (Node re-reads it on change), so
// format() sees the wall clock of the context's zone, as a browser or server
// running in that zone would. Locale "en" is date-fns's default (enUS).
// "!ERR pattern" when every context throws (date-fns validates the pattern
// while formatting), else "!ERR format" per throwing context.
"use strict";
// date-fns warns on stderr before throwing for YYYY/DD-style tokens; the throw is what is recorded.
console.warn = () => {};
const fs = require("fs");
const { format } = require("date-fns");
const { enUS, enGB } = require("date-fns/locale");

const unesc = (s) => s.replace(/\\(.)/g, (_, c) => (c === "t" ? "\t" : c === "n" ? "\n" : c === "r" ? "\r" : c));
const esc = (s) => s.replace(/\\/g, "\\\\").replace(/\t/g, "\\t").replace(/\n/g, "\\n").replace(/\r/g, "\\r");
const read = (p) => fs.readFileSync(p, "utf8").split("\n").filter((l) => l.length > 0);

const ctx = read(process.argv[2]).map((l) => l.split("\t"));
const locales = { en: undefined, "en-US": enUS, "en-GB": enGB };
const out = [];
for (const line of read(process.argv[3])) {
  const p = unesc(line);
  const fields = [];
  let errs = 0;
  for (const [, sec, ns, zone, loc] of ctx) {
    process.env.TZ = zone;
    const d = new Date(Number(sec) * 1000 + Math.floor(Number(ns) / 1e6));
    try {
      const opts = locales[loc] ? { locale: locales[loc] } : {};
      fields.push(esc(format(d, p, opts)));
    } catch (e) {
      errs++;
      fields.push("!ERR format");
    }
  }
  out.push(errs === ctx.length ? "!ERR pattern" : fields.join("\t"));
}
process.stdout.write(out.join("\n") + "\n");
