// tar-rs oracle (see ../README.md for the output format).
use sha2::{Digest, Sha256};
use std::io::{self, BufRead, Read, Write};
use tar::EntryType;

fn latin1(b: &[u8]) -> String {
    b.iter().map(|&c| c as char).collect()
}

fn js(s: &str) -> String {
    let mut o = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            c if (c as u32) < 0x20 || (c as u32) >= 0x7f => o.push_str(&format!("\\u{:04x}", c as u32)),
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

fn kind(t: EntryType) -> Option<String> {
    Some(match t {
        EntryType::Regular | EntryType::Continuous | EntryType::GNUSparse => "F".into(),
        EntryType::Directory => "D".into(),
        EntryType::Symlink => "S".into(),
        EntryType::Link => "H".into(),
        EntryType::Char => "C".into(),
        EntryType::Block => "B".into(),
        EntryType::Fifo => "P".into(),
        EntryType::XGlobalHeader => return None,
        other => format!("?{}", other.as_byte() as char),
    })
}

fn list(p: &str) -> String {
    let mut m: Vec<String> = Vec::new();
    let done = |m: &Vec<String>, err: Option<String>| match err {
        None => format!("{{\"m\":[{}]}}", m.join(",")),
        Some(e) => format!("{{\"m\":[{}],\"err\":{}}}", m.join(","), js(&e)),
    };
    let f = match std::fs::File::open(p) {
        Ok(f) => f,
        Err(e) => return done(&m, Some(e.to_string())),
    };
    let mut ar = tar::Archive::new(f);
    let entries = match ar.entries() {
        Ok(e) => e,
        Err(e) => return done(&m, Some(e.to_string())),
    };
    for e in entries {
        let mut e = match e {
            Ok(e) => e,
            Err(err) => return done(&m, Some(err.to_string())),
        };
        let Some(k) = kind(e.header().entry_type()) else {
            let _ = io::copy(&mut e, &mut io::sink());
            continue;
        };
        let name = latin1(&e.path_bytes());
        let name = name.trim_end_matches('/').to_string();
        let link = e.link_name_bytes().map(|b| latin1(&b)).unwrap_or_default();
        let mode = e.header().mode().unwrap_or(0) & 0o7777;
        let hd0 = e.header().clone();
        let (mut size, mut sha) = (0u64, String::new());
        if k == "F" {
            let mut buf = Vec::new();
            if let Err(err) = e.read_to_end(&mut buf) {
                return done(&m, Some(err.to_string()));
            }
            size = buf.len() as u64;
            let d = Sha256::digest(&buf);
            sha = d.iter().take(8).map(|b| format!("{:02x}", b)).collect();
        } else {
            let _ = io::copy(&mut e, &mut io::sink());
        }
        let hd = &hd0;
        let dev = if k == "C" || k == "B" {
            format!("{},{}", hd.device_major().ok().flatten().unwrap_or(0), hd.device_minor().ok().flatten().unwrap_or(0))
        } else {
            String::new()
        };
        let (uid, gid, mtime) = (hd.uid().unwrap_or(0), hd.gid().unwrap_or(0), hd.mtime().unwrap_or(0));
        m.push(format!("[{},{},{},{},{},{},{},{},{},{}]", js(&k), js(&name), js(&link), size, mode, js(&sha), uid, gid, mtime, js(&dev)));
    }
    done(&m, None)
}

fn main() {
    let stdout = io::stdout();
    let mut w = io::BufWriter::new(stdout.lock());
    for line in io::stdin().lock().lines() {
        writeln!(w, "{}", list(&line.unwrap())).unwrap();
    }
}
