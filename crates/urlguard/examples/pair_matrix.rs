//! Filter/client host disagreements over the oracle record: for every pair
//! (filter parser, client), how many inputs both accept while reading
//! different hosts, with the shortest examples. The clients are WHATWG
//! (browsers, fetch/undici) and requests (where Python's requests connects).
//! usage: cargo run --release -p urlguard --example pair_matrix -- <oracle-record.tsv> [examples per pair]
use urlguard::{analyze, Backend, HostKey};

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
            c if c.is_control() || matches!(c, '\u{ad}' | '\u{200b}'..='\u{200f}' | '\u{feff}') => format!("\\u{{{:x}}}", c as u32),
            c => c.to_string(),
        })
        .collect()
}

type Read = Option<(HostKey, Option<u32>)>;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let record = std::fs::read_to_string(&args[1]).unwrap();
    let k: usize = args.get(2).and_then(|v| v.parse().ok()).unwrap_or(3);
    let filters: Vec<(&str, Option<Backend>)> =
        vec![("WHATWG", None), ("Go net/url", Some(Backend::Go)), ("Python urllib", Some(Backend::Python)), ("urllib3 parse_url", Some(Backend::Urllib3))];
    let clients: Vec<(&str, Option<Backend>)> = vec![("WHATWG fetch", None), ("requests", Some(Backend::Requests))];
    let mut host = vec![vec![0u64; clients.len()]; filters.len()];
    let mut port = vec![vec![0u64; clients.len()]; filters.len()];
    let mut both = vec![vec![0u64; clients.len()]; filters.len()];
    let mut ex: Vec<Vec<Vec<String>>> = vec![vec![Vec::new(); clients.len()]; filters.len()];
    let mut n = 0;
    for line in record.lines().filter(|l| !l.starts_with('#')) {
        let input = unesc(line.split('\t').next().unwrap());
        let a = analyze(&input);
        let read = |b: Option<Backend>| -> Read {
            let r = match b {
                None => a.whatwg_reading().filter(|_| a.whatwg.as_ref().is_ok_and(|u| matches!(u.scheme(), "http" | "https"))),
                Some(b) => a.reading(b),
            }?;
            Some((r.host, r.port))
        };
        n += 1;
        for (fi, f) in filters.iter().enumerate() {
            let Some(fr) = read(f.1) else { continue };
            for (ci, c) in clients.iter().enumerate() {
                if f.1 == c.1 {
                    continue;
                }
                let Some(cr) = read(c.1) else { continue };
                both[fi][ci] += 1;
                if fr.0 != cr.0 {
                    host[fi][ci] += 1;
                    ex[fi][ci].push(input.clone());
                } else if fr.1 != cr.1 {
                    port[fi][ci] += 1;
                    ex[fi][ci].push(input.clone());
                }
            }
        }
    }
    println!("{n} recorded inputs; a cell counts inputs that the filter and the client both accept (client: http(s) only)\n");
    print!("| filter \\ client |");
    for c in &clients {
        print!(" {} |", c.0);
    }
    println!();
    println!("|---|{}", "---|".repeat(clients.len()));
    for (fi, f) in filters.iter().enumerate() {
        print!("| {} |", f.0);
        for ci in 0..clients.len() {
            if f.1 == clients[ci].1 {
                print!(" — |");
            } else {
                print!(" {} host + {} port of {} |", host[fi][ci], port[fi][ci], both[fi][ci]);
            }
        }
        println!();
    }
    for (fi, f) in filters.iter().enumerate() {
        for (ci, c) in clients.iter().enumerate() {
            let e = &mut ex[fi][ci];
            if e.is_empty() {
                continue;
            }
            // addresses first: the client reaching an IP the filter did not see
            let ip = |s: &String| {
                let a = analyze(s);
                let r = match c.1 {
                    None => a.whatwg_reading(),
                    Some(b) => a.reading(b),
                };
                !matches!(r.map(|r| r.host), Some(HostKey::Ipv4(_) | HostKey::Ipv6(_)))
            };
            e.sort_by_cached_key(|s| (ip(s), s.chars().count(), s.clone()));
            e.dedup();
            println!("\n{} checks, {} connects:", f.0, c.0);
            for s in e.iter().take(k) {
                let a = analyze(s);
                let r = |b: Option<Backend>| match b {
                    None => a.whatwg_reading(),
                    Some(b) => a.reading(b),
                };
                let (fr, cr) = (r(f.1).unwrap(), r(c.1).unwrap());
                println!("  `{}`  filter sees {} :{:?}, client goes to {} :{:?}", show(s), fr.host, fr.port, cr.host, cr.port);
            }
        }
    }
}
