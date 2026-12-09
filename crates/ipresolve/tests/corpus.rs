//! Recorded corpus: tests/corpus/{glibc,musl,musl32}.tsv hold 339 curated host
//! strings (SSRF payloads, boundaries, scopes, whitespace, long names) with
//! the answers of the real glibc 2.39 and musl 1.2 (64- and 32-bit), recorded by
//! research/ipresolve/corpus.py. This test needs no oracle, so it runs on any
//! platform; `make verify-full` re-records the labels and requires them to be
//! byte-identical.

mod common;

use common::*;
use ipresolve::Libc;

fn load(name: &str) -> Vec<(Vec<u8>, String)> {
    let path = format!("{}/tests/corpus/{name}.tsv", env!("CARGO_MANIFEST_DIR"));
    let text = std::fs::read_to_string(&path).unwrap();
    text.lines()
        .map(|l| {
            let (h, rest) = l.split_once('\t').unwrap();
            (unhex(h), rest.to_string())
        })
        .collect()
}

fn ifs() -> IfTable {
    let mut t = IfTable::default();
    t.0.insert(b"lo".to_vec(), 1);
    t
}

fn check(l: Libc, name: &str) {
    let rows = load(name);
    assert!(rows.len() >= 300, "corpus {name} too small");
    let ifs = ifs();
    let bad: Vec<_> = rows
        .iter()
        .filter_map(|(s, o)| {
            let m = model_row(l, s, &ifs);
            (&m != o).then(|| (s.clone(), m, o.clone()))
        })
        .collect();
    assert!(bad.is_empty(), "{}", explain(l, &bad));
    // Rows where getaddrinfo dials an address that inet_pton (the strict
    // form every language parser implements) rejects.
    let legacy = rows
        .iter()
        .filter(|(_, o)| {
            let c: Vec<&str> = o.split('\t').collect();
            c[4].starts_with("4:") && c[2] == "-" && c[3] == "-"
        })
        .count();
    println!("corpus {name}: {} rows x 10 columns match; {legacy} strings getaddrinfo dials as IPv4 that inet_pton rejects", rows.len());
}

#[test]
fn corpus_glibc() {
    check(Libc::Glibc, "glibc");
}

#[test]
fn corpus_musl() {
    check(Libc::Musl, "musl");
}

#[test]
fn corpus_musl32() {
    check(Libc::Musl32, "musl32");
}

/// Where the libraries differ on the corpus (documented in README.md).
#[test]
fn corpus_libc_differences() {
    let g = load("glibc");
    let m = load("musl");
    let m32 = load("musl32");
    assert_eq!(g.len(), m.len());
    assert_eq!(g.len(), m32.len());
    let col = |r: &str, i: usize| r.split('\t').nth(i).unwrap().to_string();
    let mut aton = 0;
    let mut gai = 0;
    let mut gai32 = 0;
    for (((s, gr), (_, mr)), (_, m32r)) in g.iter().zip(&m).zip(&m32) {
        if col(gr, 0) != col(mr, 0) {
            aton += 1;
        }
        if col(gr, 4) != col(mr, 4) {
            gai += 1;
        }
        if col(mr, 4) != col(m32r, 4) {
            gai32 += 1;
            // 32-bit musl only ever adds 255.255.255.255 for overflowing numbers.
            assert_eq!(col(m32r, 4), "4:255.255.255.255", "{:?}", show(s));
        }
    }
    let row = |name: &[u8]| g.iter().position(|(s, _)| s == name).unwrap();
    // Trailing space: glibc inet_aton stops there, musl refuses.
    let r = row(b"127.0.0.1 evil.com");
    assert_eq!((col(&g[r].1, 0), col(&m[r].1, 0)), ("127.0.0.1".into(), "-".into()));
    // AF_INET unwraps IPv4-mapped on glibc only.
    let r = row(b"::ffff:127.0.0.1");
    assert_eq!((col(&g[r].1, 5), col(&m[r].1, 5)), ("4:127.0.0.1".into(), "E-5".into()));
    // A 16+ byte scope is refused by glibc, cut to 15 bytes by musl.
    let r = row(b"fe80::1%lo:aaaaaaaaaaaaa");
    assert_eq!((col(&g[r].1, 4), col(&m[r].1, 4)), ("E-2".into(), "6:fe800000000000000000000000000001%1".into()));
    println!("corpus differences: inet_aton glibc/musl on {aton} strings, getaddrinfo(AF_UNSPEC) glibc/musl on {gai}, musl/musl32 on {gai32}");
}

/// C sees a string up to its first NUL; the models do the same.
#[test]
fn nul_truncates_like_c() {
    use ipresolve::{Family, Gai, Hints, NoInterfaces, glibc, musl};
    let s = b"127.0.0.1\0.evil.example";
    assert_eq!(glibc::inet_aton(s), Some([127, 0, 0, 1].into()));
    assert_eq!(musl::inet_aton(s), Some([127, 0, 0, 1].into()));
    assert!(matches!(glibc::getaddrinfo(s, Hints::family(Family::Unspec), &NoInterfaces), Gai::Addr(_)));
    // The high-level check refuses NUL outright: Rust's CString::new fails on
    // it while C silently truncates, so two layers would disagree.
    assert_eq!(ipresolve::check(s, &ipresolve::Policy::default()), ipresolve::Verdict::Block(ipresolve::Reason::Nul));
}

/// Every corpus string that any modeled library would dial as a non-public
/// address is blocked by the default policy (README "The gap, measured").
#[test]
fn check_blocks_every_nonpublic_dial_in_the_corpus() {
    use ipresolve::{Policy, Verdict, check, class::effective, classify};
    let p = Policy::default();
    let mut dialed_nonpublic = 0;
    for name in ["glibc", "musl", "musl32"] {
        for (s, row) in load(name) {
            let c = row.split('\t').nth(4).unwrap();
            let ip: Option<std::net::IpAddr> = if let Some(v4) = c.strip_prefix("4:") {
                Some(v4.parse().unwrap())
            } else if let Some(v6) = c.strip_prefix("6:") {
                let b = unhex(&v6[..32]);
                Some(std::net::IpAddr::from(<[u8; 16]>::try_from(b).unwrap()))
            } else {
                None
            };
            let Some(ip) = ip else { continue };
            if classify(effective(ip)).is_public() {
                continue;
            }
            dialed_nonpublic += 1;
            assert!(matches!(check(&s, &p), Verdict::Block(_)), "{name}: {:?} dials {ip} but check says {:?}", show(&s), check(&s, &p));
        }
    }
    println!("corpus: check blocks all {dialed_nonpublic} (library, string) pairs that dial a non-public address");
}
