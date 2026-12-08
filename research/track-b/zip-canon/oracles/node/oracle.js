// yauzl oracle: reads zip paths on stdin, prints JSON array of entry names (lazyEntries, central-directory walk).
const yauzl=require('yauzl'),fs=require('fs');
(async()=>{ const out=[];
 for(const p of fs.readFileSync(0,'utf8').split('\n').filter(Boolean)){
  const names=await new Promise(res=>{ const n=[];
   yauzl.open(p,{lazyEntries:true},(err,zf)=>{ if(err){return res(['!ERR'])}
    zf.on('entry',e=>{n.push(e.fileName);zf.readEntry()}); zf.on('end',()=>res(n)); zf.on('error',()=>res(n.concat('!ERR'))); zf.readEntry(); }); });
  out.push(JSON.stringify(names)); }
 process.stdout.write(out.join('\n')+'\n'); })();
