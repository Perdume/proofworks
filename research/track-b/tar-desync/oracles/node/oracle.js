// node-tar (v8 API) oracle: reads archive paths on stdin, prints one JSON array of member names per archive.
const tar = require('tar'), fs = require('fs');
const out = [];
for (const p of fs.readFileSync(0, 'utf8').split('\n').filter(Boolean)) {
  const names = [];
  try {
    // default (lenient) mode, as npm/pacote use it; NODE_TAR_STRICT=1 makes any warning an error
    const strict = !!process.env.NODE_TAR_STRICT;
    tar.listSync({ file: p, strict, onEntry: e => names.push(e.path.replace(/\/+$/, '')),
                   onWarn: () => { if (strict) names.push('!ERR'); } });
  } catch (err) { names.push('!ERR'); }
  const i = names.indexOf('!ERR');
  out.push(JSON.stringify(i < 0 ? names : names.slice(0, i + 1)));
}
process.stdout.write(out.join('\n') + '\n');
