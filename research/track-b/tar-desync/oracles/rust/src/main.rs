// tar-rs oracle: reads archive paths on stdin, prints one JSON array of member names per archive.
use std::io::{self, BufRead, Read, Write};

fn list(p: &str) -> Vec<String> {
    let mut out = Vec::new();
    let Ok(f) = std::fs::File::open(p) else { out.push("!ERR".into()); return out };
    let mut ar = tar::Archive::new(f);
    let Ok(entries) = ar.entries() else { out.push("!ERR".into()); return out };
    for e in entries {
        let Ok(mut e) = e else { out.push("!ERR".into()); return out };
        let name = String::from_utf8_lossy(&e.path_bytes()).trim_end_matches('/').to_string();
        out.push(name);
        if io::copy(&mut e.by_ref(), &mut io::sink()).is_err() { out.push("!ERR".into()); return out }
    }
    out
}

fn main() {
    let stdout = io::stdout(); let mut w = io::BufWriter::new(stdout.lock());
    for line in io::stdin().lock().lines() {
        let v: Vec<String> = list(&line.unwrap()).iter().map(|s| format!("{:?}", s)).collect();
        writeln!(w, "[{}]", v.join(",")).unwrap();
    }
}
