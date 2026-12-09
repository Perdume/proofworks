// Print what the npm `ini` package reads, flattened to key=value lines.
const fs = require('fs');
const ini = require('ini');
function walk(o, p) {
  for (const k of Object.keys(o)) {
    const v = o[k], key = p ? p + '.' + k : k;
    if (v && typeof v === 'object' && !Array.isArray(v)) walk(v, key);
    else for (const x of [].concat(v)) console.log(key + '=' + JSON.stringify(String(x)));
  }
}
walk(ini.parse(fs.readFileSync(process.argv[2], 'utf8')), '');
