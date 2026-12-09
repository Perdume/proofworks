// Round 36: generate f64 -> ECMAScript number string pairs (JSON.stringify of a
// number == the RFC 8785 number rule). Output lines "bits\texpected".
// Deterministic xorshift64* seed; finite doubles only. Run: node numbers.js > numbers.tsv
let seed = 0x1122334455667788n;
function next(){ seed ^= seed>>12n; seed ^= (seed<<25n)&0xffffffffffffffffn; seed ^= seed>>27n; return (seed*0x2545F4914F6CDD1Dn)&0xffffffffffffffffn; }
const lines=[];
function push(x){
  if(!isFinite(x)) return;
  const b=Buffer.alloc(8); b.writeDoubleLE(x); const bits=b.readBigUInt64LE();
  lines.push(bits.toString()+"\t"+JSON.stringify(x));
}
// edge/representative values
for(const v of [0,-0,1,-1,0.5,-0.5,1.5,4.5,100,1e21,1e20,9.999999999999999e20,1e-6,1e-7,5e-324,1.7976931348623157e308,
  333333333.33333329,1e30,2e-3,1e-27,56,0.1,0.2,0.3,1.1,2.2,100000,1000000000000000000000,9007199254740991,9007199254740993,
  123456789012345680000,0.000001,0.0000001,3.141592653589793,2.718281828459045,6.022e23,1.6e-19]) push(v);
for(let i=0;i<30000;i++){
  const r=Number(next()>>60n);
  if(r<5){ push(Number(next()%1000000000000n)*(r&1?1:-1)); }          // integers
  else if(r<9){ push((Number(next()%100000000n)/Math.pow(10,Number(next()%8n)))*(r&1?1:-1)); } // decimals
  else { const b=Buffer.alloc(8); b.writeBigUInt64LE(next()); push(b.readDoubleLE()); }          // random bits
}
process.stdout.write(lines.join("\n"));
