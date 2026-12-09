//! Differential + speed comparison: idnaguard vs the `idna` crate (servo/rust-url,
//! the UTS #46 implementation behind the `url` crate, reqwest, hyper ...).
//!
//!   idnaguard-oracle diff FILE    one domain per line; compares WHATWG
//!                                  domain-to-ASCII and strict UTS #46 ToASCII
//!   idnaguard-oracle bench        throughput of both on the same mix
use std::io::BufRead;
use std::time::Instant;

use idna::uts46::{AsciiDenyList, DnsLength, Hyphens, Uts46};

fn servo_browser(s: &str) -> Option<String> {
    idna::domain_to_ascii(s).ok().filter(|x| !x.is_empty())
}

fn servo_strict(s: &str) -> Option<String> {
    Uts46::new()
        .to_ascii(s.as_bytes(), AsciiDenyList::STD3, Hyphens::Check, DnsLength::Verify)
        .ok()
        .map(|c| c.into_owned())
}

// UTS #46 ToASCII with the URL Standard's beStrict=false flags, plus the
// empty-result failure: the URL Standard before its ASCII pass-through rule,
// which is what idna 1.1.0's domain_to_ascii implements.
fn ours_browser(s: &str) -> Option<String> {
    idnaguard::whatwg::domain_parser_to_ascii(s, false).ok().filter(|x| !x.is_empty())
}

// The current URL Standard domain parser (ASCII input passes lowercased).
fn ours_url_standard(s: &str) -> Option<String> {
    idnaguard::whatwg::domain_to_ascii(s, false).ok()
}

fn ours_strict(s: &str) -> Option<String> {
    idnaguard::uts46::to_ascii(s, &idnaguard::uts46::Config::STRICT).ok()
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    match args.get(1).map(|s| s.as_str()) {
        Some("diff") => diff(&args[2]),
        Some("bench") => bench(),
        _ => eprintln!("usage: idnaguard-oracle diff FILE | bench"),
    }
}

fn diff(path: &str) {
    let f = std::io::BufReader::new(std::fs::File::open(path).unwrap());
    let (mut n, mut db, mut ds, mut du) = (0usize, 0usize, 0usize, 0usize);
    for line in f.lines() {
        let s = line.unwrap();
        n += 1;
        if ours_url_standard(&s) != servo_browser(&s) {
            du += 1;
        }
        let (a, b) = (ours_browser(&s), servo_browser(&s));
        if a != b {
            db += 1;
            println!("browser\t{}\t{:?}\t{:?}", esc(&s), a, b);
        }
        let (a, b) = (ours_strict(&s), servo_strict(&s));
        if a != b {
            ds += 1;
            println!("strict\t{}\t{:?}\t{:?}", esc(&s), a, b);
        }
    }
    eprintln!("diff: {n} inputs, browser profile {db} differ, strict profile {ds} differ");
    eprintln!("      current URL Standard domain parser (ASCII pass-through) vs idna::domain_to_ascii: {du} differ");
}

fn esc(s: &str) -> String {
    s.chars().map(|c| format!("{:X}", c as u32)).collect::<Vec<_>>().join(" ")
}

fn bench() {
    let base = [
        "www.example.com", "api.github.com", "Mail.Google.COM", "faß.de", "bücher.example",
        "пример.испытание", "例え.テスト", "مثال.إختبار", "xn--fa-hia.de", "xn--mller-kva.example",
        "ＥＸＡＭＰＬＥ．ｃｏｍ", "δοκιμή.gr", "한국어.한국", "παράδειγμα.δοκιμή", "ex\u{00AD}ample.org",
        "cafe\u{0301}.fr",
    ];
    let idn: Vec<&str> = base.iter().copied().filter(|d| !d.is_ascii() || d.contains("xn--")).collect();
    let ascii = ["www.example.com", "api.github.com", "Mail.Google.COM", "cdn.jsdelivr.net"];
    for (label, set) in [("mixed", &base[..]), ("IDN only", &idn[..]), ("ASCII only", &ascii[..])] {
        let reps = 1_000_000usize;
        for round in 0..2 {
            let t = Instant::now();
            let mut sink = 0usize;
            for i in 0..reps {
                sink += ours_url_standard(set[i % set.len()]).map_or(1, |s| s.len());
            }
            let ours = t.elapsed().as_secs_f64() * 1e9 / reps as f64;
            let t = Instant::now();
            for i in 0..reps {
                sink += servo_browser(set[i % set.len()]).map_or(1, |s| s.len());
            }
            let servo = t.elapsed().as_secs_f64() * 1e9 / reps as f64;
            std::hint::black_box(sink);
            if round == 1 {
                println!("{label:<10} domain_to_ascii  idnaguard {ours:7.1} ns   idna 1.1.0 {servo:7.1} ns   ratio {:.2}x", servo / ours);
            }
        }
    }
}
