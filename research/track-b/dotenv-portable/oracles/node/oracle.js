// dotenv oracles (Node): per path, print two JSON objects: npm `dotenv`.parse, then built-in util.parseEnv.
const dotenv=require('dotenv'),util=require('util'),fs=require('fs');
for(const p of fs.readFileSync(0,'utf8').split('\n').filter(Boolean)){
  const raw=fs.readFileSync(p); let a,b;
  try{a=JSON.stringify(dotenv.parse(raw))}catch(e){a='"!ERR"'}
  try{b=JSON.stringify(util.parseEnv(raw.toString()))}catch(e){b='"!ERR"'}
  process.stdout.write(a+'\n'+b+'\n');
}
