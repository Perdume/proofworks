// Node validators over the ipresolve corpus: net.isIP, and the WHATWG URL
// host parser (which, unlike net.isIP, normalizes legacy IPv4 forms).
const fs = require("fs");
const net = require("net");
for (const line of fs.readFileSync(process.argv[2], "utf8").split("\n")) {
  if (!line) continue;
  const cols = line.split("\t");
  const s = Buffer.from(cols[0], "hex").toString("latin1");
  const r = { hex: cols[0], node_isip: net.isIP(s) !== 0 ? s : null };
  try {
    const host = new URL("http://" + (s.includes(":") && !s.startsWith("[") ? "[" + s + "]" : s) + "/").hostname;
    r.whatwg = host;
  } catch (e) {
    r.whatwg = null;
  }
  console.log(JSON.stringify(r));
}
