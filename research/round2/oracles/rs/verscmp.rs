use std::str::FromStr;
fn arr(raw: &str, key: &str) -> Vec<(String, String)> {
    let s = &raw[raw.find(&format!("\"{key}\"")).unwrap()..];
    let s = &s[s.find("\"pairs\": [").unwrap() + 10..];
    let mut v = Vec::new(); let mut cur = Vec::new(); let mut buf = String::new(); let mut inq = false; let mut esc = false;
    for c in s.chars() {
        if inq { if esc { buf.push(c); esc = false } else if c == '\\' { esc = true } else if c == '"' { inq = false; cur.push(std::mem::take(&mut buf)); if cur.len() == 2 { let b = cur.pop().unwrap(); let a = cur.pop().unwrap(); v.push((a, b)) } } else { buf.push(c) } }
        else if c == '"' { inq = true } else if c == ']' && cur.is_empty() && s.as_bytes().get(0).is_some() { if v.len() > 0 && !inq { /* end of a pair or list */ } }
        if !inq && c == '}' { break }
    }
    v
}
fn sign(o: std::cmp::Ordering) -> String { (o as i8).to_string() }
fn main() {
    let raw = std::fs::read_to_string("/tmp/probe_r2/vers/cases.json").unwrap();
    let mut out = String::from("{");
    let col = |name: &str, key: &str, f: &dyn Fn(&str, &str) -> Option<std::cmp::Ordering>| -> String {
        let v: Vec<String> = arr(&raw, key).iter().map(|(a, b)| match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f(a, b))) { Ok(Some(o)) => sign(o), Ok(None) => "\"ERR\"".into(), Err(_) => "\"PANIC\"".into() }).collect();
        format!("\"{name}\": [{}],", v.join(","))
    };
    out += &col("deb/rust-debversion", "deb", &|a, b| Some(debversion::Version::from_str(a).ok()?.cmp(&debversion::Version::from_str(b).ok()?)));
    out += &col("pep440/pep440_rs(uv)", "pep440", &|a, b| Some(pep440_rs::Version::from_str(a).ok()?.cmp(&pep440_rs::Version::from_str(b).ok()?)));
    out += &col("semver/rust-semver(Ord)", "semver", &|a, b| Some(semver::Version::parse(a).ok()?.cmp(&semver::Version::parse(b).ok()?)));
    out += &col("semver/rust-semver(cmp_precedence)", "semver", &|a, b| Some(semver::Version::parse(a).ok()?.cmp_precedence(&semver::Version::parse(b).ok()?)));
    out.pop(); out += "}";
    std::fs::write("/tmp/probe_r2/vers/o_rs.json", out).unwrap();
}
