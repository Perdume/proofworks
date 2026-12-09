// node-ignore (7.0.17): default options (ignorecase: true) and ignorecase: false.
// Single-list library: only cases whose one ignore file is the top .gitignore.
//   node node_impls.js OUTDIR/manifest.jsonl > out_node.jsonl
const fs = require('fs');
const ignore = require((process.env.ORACLES || '/tmp/ignorespec-oracles') + '/node/node_modules/ignore');
for (const line of fs.readFileSync(process.argv[2], 'utf8').trim().split('\n')) {
  const c = JSON.parse(line);
  if (!c.single) continue;
  for (const [name, opts] of [['node-ignore', {}], ['node-ignore(ignorecase:false)', { ignorecase: false }]]) {
    let res;
    try {
      const ig = ignore(opts).add(c.gitignore);
      res = { ignored: c.files.filter((f) => ig.ignores(f)).sort() };
    } catch (e) {
      res = { error: `${e.name}: ${String(e.message).slice(0, 80)}` };
    }
    console.log(JSON.stringify({ impl: name, id: c.id, ...res }));
  }
}
