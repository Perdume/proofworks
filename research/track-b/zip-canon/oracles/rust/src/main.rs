// zip crate oracle: reads zip paths on stdin, prints JSON array of member names.
use std::io::{self,BufRead,Write};
fn list(p:&str)->Vec<String>{
    let mut out=Vec::new();
    let Ok(f)=std::fs::File::open(p) else { out.push("!ERR".into()); return out };
    let Ok(mut z)=zip::ZipArchive::new(f) else { out.push("!ERR".into()); return out };
    for i in 0..z.len(){ match z.by_index(i){ Ok(e)=>out.push(e.name().to_string()), Err(_)=>{out.push("!ERR".into());return out} } }
    out
}
fn main(){ let o=io::stdout(); let mut w=io::BufWriter::new(o.lock());
    for l in io::stdin().lock().lines(){ let v:Vec<String>=list(&l.unwrap()).iter().map(|s|format!("{:?}",s)).collect(); writeln!(w,"[{}]",v.join(",")).unwrap(); } }
