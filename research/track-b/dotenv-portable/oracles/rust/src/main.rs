// dotenvy oracle: for each path on stdin, print a JSON object of key->value (or "!ERR").
use std::io::{self,BufRead,Write};
fn parse(p:&str)->Option<Vec<(String,String)>>{
    let it = dotenvy::from_path_iter(p).ok()?; let mut v=Vec::new();
    for r in it { let (k,val)=r.ok()?; v.push((k,val)); } Some(v)
}
fn esc(s:&str)->String{ let mut o=String::from("\""); for c in s.chars(){ match c {'"'=>o.push_str("\\\""),'\\'=>o.push_str("\\\\"),'\n'=>o.push_str("\\n"),'\r'=>o.push_str("\\r"),'\t'=>o.push_str("\\t"),c if (c as u32)<0x20=>o.push_str(&format!("\\u{:04x}",c as u32)),c=>o.push(c)} } o.push('"'); o }
fn main(){ let o=io::stdout(); let mut w=io::BufWriter::new(o.lock());
 for l in io::stdin().lock().lines(){ let p=l.unwrap();
  match parse(&p){ Some(v)=>{ let parts:Vec<String>=v.iter().map(|(k,val)|format!("{}:{}",esc(k),esc(val))).collect(); writeln!(w,"{{{}}}",parts.join(",")).unwrap(); }, None=>writeln!(w,"\"!ERR\"").unwrap() } } }
