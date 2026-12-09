const fs = require("fs");
const querystring = require("querystring");
const data = JSON.parse(fs.readFileSync("/tmp/probe_r16/qs/cases.json", "utf8"));
const outQS = {}, outUSP = {};
for (const [name, q] of Object.entries(data.cases)) {
  // legacy querystring.parse (sep '&', eq '=')
  try {
    const d = querystring.parse(q);
    const norm = {};
    for (const k of Object.keys(d).sort()) {
      const v = d[k];
      norm[k] = Array.isArray(v) ? v : [v];
    }
    outQS[name] = norm;
  } catch (e) { outQS[name] = "ERR:" + e.name; }
  // URLSearchParams
  try {
    const sp = new URLSearchParams(q);
    const norm = {};
    for (const k of [...new Set([...sp.keys()])].sort()) norm[k] = sp.getAll(k);
    outUSP[name] = norm;
  } catch (e) { outUSP[name] = "ERR:" + e.name; }
}
fs.writeFileSync("/tmp/probe_r16/qs/o_node.json",
  JSON.stringify({ "node querystring.parse": outQS, "node URLSearchParams": outUSP }));
console.log("node done");
