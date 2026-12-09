use std::str::FromStr;
fn js(s: &str) -> String { format!("{:?}", s) }
fn main() {
    let raw = std::fs::read_to_string("/tmp/probe_r3/imgref/refs.json").unwrap();
    let mut refs = Vec::new(); let mut cur = String::new(); let mut inq = false; let mut esc = false;
    for c in raw.chars() { if inq { if esc { cur.push(c); esc = false } else if c == '\\' { esc = true } else if c == '"' { inq = false; refs.push(std::mem::take(&mut cur)) } else { cur.push(c) } } else if c == '"' { inq = true } }
    let v: Vec<String> = refs.iter().map(|s| match std::panic::catch_unwind(|| oci_spec::distribution::Reference::from_str(s)) {
        Ok(Ok(r)) => format!("[{},{},{},{}]", js(r.registry()), js(r.repository()), js(r.tag().unwrap_or("")), js(r.digest().unwrap_or(""))),
        Ok(Err(_)) => "\"ERR\"".into(), Err(_) => "\"PANIC\"".into() }).collect();
    std::fs::write("/tmp/probe_r3/imgref/o_rs.json", format!("{{\"rust oci-spec 0.10 Reference\": [{}]}}", v.join(","))).unwrap();
}
