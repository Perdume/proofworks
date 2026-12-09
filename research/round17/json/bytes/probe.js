const fs = require("fs");
const cases = JSON.parse(fs.readFileSync(process.argv[2], "utf8"));
const show = (v) => JSON.stringify(v).replace(/[\u007f-￿]/g, (c) => "\\u" + c.charCodeAt(0).toString(16).padStart(4, "0"));
(async () => {
  for (const [name, hex] of cases) {
    const doc = Buffer.from(hex, "hex");
    const row = [name];
    for (const how of ["JSON.parse(buffer)", "TextDecoder fatal", "Response.json()"]) {
      try {
        let v;
        if (how === "JSON.parse(buffer)") v = JSON.parse(doc);
        else if (how === "TextDecoder fatal") v = JSON.parse(new TextDecoder("utf-8", { fatal: true, ignoreBOM: true }).decode(doc));
        else v = await new Response(doc).json();
        row.push("ok " + show(v));
      } catch (e) {
        row.push("ERR " + e.name);
      }
    }
    console.log(row.join("\t"));
  }
})();
