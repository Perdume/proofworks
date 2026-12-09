// node-semver oracle for verdiff (round 25): valid(v) for every input, and
// compare(a, b) over a fixed pairing of the valid ones.
// usage: node vnode.js <inputs.json> <out.json>
const s=require("semver");const fs=require("fs");
const inp=JSON.parse(fs.readFileSync(process.argv[2],"utf8"));
const out={};
for(const v of inp){ out[v] = s.valid(v) || null; }
// pairs comparison
const valids=inp.filter(v=>s.valid(v));
const pairs=[];
for(let i=0;i<valids.length;i+=1){
  const a=valids[i], b=valids[(i*7+3)%valids.length];
  pairs.push([a,b, s.compare(a,b)]);
}
fs.writeFileSync(process.argv[3], JSON.stringify({valid:out,pairs:pairs}));
