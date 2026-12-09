fn main() {
    let raw = std::fs::read_to_string("/tmp/probe_r3/ranges/cases.json").unwrap();
    let mut strs = Vec::new(); let mut cur = String::new(); let mut inq = false; let mut esc = false;
    for c in raw.chars() { if inq { if esc { cur.push(c); esc = false } else if c == '\\' { esc = true } else if c == '"' { inq = false; strs.push(std::mem::take(&mut cur)) } else { cur.push(c) } } else if c == '"' { inq = true } }
    let pairs: Vec<(&String, &String)> = strs[1..].chunks(2).map(|c| (&c[0], &c[1])).collect();
    let r: Vec<String> = pairs.iter().map(|(v, rg)| match std::panic::catch_unwind(|| {
        let v = nodejs_semver::Version::parse(v.as_str()).ok()?; let r = nodejs_semver::Range::parse(rg.as_str()).ok()?; Some(r.satisfies(&v)) }) {
        Ok(Some(b)) => b.to_string(), Ok(None) => "\"ERR\"".into(), Err(_) => "\"PANIC\"".into() }).collect();
    std::fs::write("/tmp/probe_r3/ranges/o_rs.json", format!("{{\"rust nodejs-semver 8.0.1\": [{}]}}", r.join(","))).unwrap();
}
