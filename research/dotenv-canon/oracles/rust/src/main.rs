//! dotenvy 0.15.7 oracle: for each .env path on stdin, call `dotenvy::from_path(path)` (the
//! function `dotenvy::dotenv()` uses), which loads into the process environment without
//! overriding: the first definition of a key wins. Print the variables it added as one JSON
//! line, `{"ok": {...}}`, or on error `{"err": "...", "partial": {...}}` with what was already
//! set when the error stopped the load (what `dotenvy::dotenv().ok()` leaves behind), then
//! remove them again. Run in a clean environment.
use std::collections::{BTreeMap, BTreeSet};
use std::io::{self, BufRead, BufWriter, Write};

fn esc(s: &str) -> String {
    let mut o = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            c if (c as u32) < 0x20 || c == '\u{7f}' => o.push_str(&format!("\\u{:04x}", c as u32)),
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

fn obj(m: &BTreeMap<String, String>) -> String {
    let parts: Vec<String> = m.iter().map(|(k, v)| format!("{}:{}", esc(k), esc(v))).collect();
    format!("{{{}}}", parts.join(","))
}

fn main() {
    let before: BTreeSet<String> = std::env::vars_os().filter_map(|(k, _)| k.into_string().ok()).collect();
    let out = io::stdout();
    let mut w = BufWriter::new(out.lock());
    for line in io::stdin().lock().lines() {
        let p = line.unwrap();
        let r = std::panic::catch_unwind(|| dotenvy::from_path(&p).map_err(|e| format!("{e:?}")));
        let mut got = BTreeMap::new();
        for (k, v) in std::env::vars_os() {
            if let Some(k) = k.to_str() {
                if !before.contains(k) {
                    got.insert(k.to_string(), v.to_string_lossy().into_owned());
                }
            }
        }
        for k in got.keys() {
            std::env::remove_var(k);
        }
        match r {
            Ok(Ok(())) => writeln!(w, "{{\"ok\":{}}}", obj(&got)).unwrap(),
            Ok(Err(e)) => {
                let kind = if e.starts_with("LineParse") { "LineParse" } else { "Io" };
                writeln!(w, "{{\"err\":\"{kind}\",\"partial\":{}}}", obj(&got)).unwrap()
            }
            Err(_) => writeln!(w, "{{\"err\":\"panic\",\"partial\":{}}}", obj(&got)).unwrap(),
        }
    }
}
