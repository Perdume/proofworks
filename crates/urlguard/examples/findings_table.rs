//! Prints the numbers and tables of FINDINGS.md from the parser models
//! (bit-exact against the real libraries on the oracle record).
//! usage: cargo run --release -p urlguard --example findings_table -- <oracle-record.tsv> <payloads.txt>
use std::collections::BTreeMap;
use urlguard::{analyze, Backend, Finding, Verdict};

fn unesc(s: &str) -> String {
    let mut out = String::new();
    let mut it = s.chars();
    while let Some(c) = it.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match it.next() {
            Some('t') => out.push('\t'),
            Some('n') => out.push('\n'),
            Some('r') => out.push('\r'),
            Some('u') => {
                it.next();
                let h: String = it.by_ref().take_while(|&d| d != '}').collect();
                out.push(char::from_u32(u32::from_str_radix(&h, 16).unwrap()).unwrap());
            }
            Some(o) => out.push(o),
            None => {}
        }
    }
    out
}

fn show(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            '|' => "\\|".to_string(),
            c if c.is_control() || c == '\u{ad}' || c == '\u{200b}' || c == '\u{feff}' => format!("\\u{{{:x}}}", c as u32),
            c => c.to_string(),
        })
        .collect()
}

fn cell(a: &urlguard::Analysis, b: Option<Backend>) -> String {
    let r = match b {
        None => a.whatwg_reading(),
        Some(b) => a.reading(b),
    };
    match r {
        Some(r) if r.raw.is_empty() => "(no host)".into(),
        Some(r) => format!("`{}`", show(&r.raw)),
        None => "error".into(),
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let record = std::fs::read_to_string(&args[1]).unwrap();
    let payloads = std::fs::read_to_string(&args[2]).unwrap();
    // source of each input, from the inputs header order is lost; classify by payload set
    let payload_set: Vec<String> = payloads.lines().filter(|l| !l.starts_with('#') && !l.is_empty()).map(unesc).collect();
    let mut stats: BTreeMap<&str, [u64; 6]> = BTreeMap::new();
    let _ = &payload_set;
    let mut total = [0u64; 6];
    for line in record.lines().filter(|l| !l.starts_with('#')) {
        let cols: Vec<&str> = line.split('\t').collect();
        let input = unesc(cols[0]);
        let src = *cols.last().unwrap();
        let a = analyze(&input);
        let f = a.findings();
        let w_ok = a.whatwg.is_ok();
        let http = a.whatwg.as_ref().map(|u| u.scheme().starts_with("http")).unwrap_or(false);
        let key = match src {
            "wpt" => "WPT absolute inputs",
            "payload" => "SSRF payloads",
            "random" => "random authority mutations",
            "canonical" => "canonical URLs",
            "near-miss" => "one-edit near misses",
            _ => "other",
        };
        let s = stats.entry(key).or_default();
        let hm = |b| f.iter().any(|x| matches!(x, Finding::HostMismatch { backend, .. } if *backend == b));
        let row = [
            1,
            (w_ok && http) as u64,
            (http && hm(Backend::Go)) as u64,
            (http && hm(Backend::Python)) as u64,
            (http && a.verdict() == Verdict::Divergent) as u64,
            (http && f.iter().any(|x| matches!(x, Finding::PortMismatch { .. }))) as u64,
        ];
        for i in 0..6 {
            s[i] += row[i];
            total[i] += row[i];
        }
    }
    println!("| inputs | count | WHATWG http(s) ok | Go host != WHATWG | Python host != WHATWG | divergent (any) | port mismatch |");
    println!("|---|---|---|---|---|---|---|");
    for (k, s) in stats.iter().chain(std::iter::once((&"all", &total))) {
        println!("| {k} | {} | {} | {} | {} | {} | {} |", s[0], s[1], s[2], s[3], s[4], s[5]);
    }
    println!();
    println!("| payload | WHATWG (browser, fetch) | Go net/url | Python urllib | verdict |");
    println!("|---|---|---|---|---|");
    for p in &payload_set {
        let a = analyze(p);
        println!("| `{}` | {} | {} | {} | {} |", show(p), cell(&a, None), cell(&a, Some(Backend::Go)), cell(&a, Some(Backend::Python)), a.verdict());
    }
}
