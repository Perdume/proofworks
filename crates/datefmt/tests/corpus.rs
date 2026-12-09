//! Replays the recorded oracle runs (tests/data/<dialect>.tsv): every
//! pattern at every context must render byte-identically, and every pattern
//! a library rejects must be rejected.

use datefmt::{Dialect, Instant, Locale, RenderError, Zone, render, tokens_in};

const DATA: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data");

fn unesc(s: &str) -> String {
    let mut out = String::new();
    let mut it = s.chars();
    while let Some(c) = it.next() {
        if c == '\\' {
            match it.next() {
                Some('t') => out.push('\t'),
                Some('n') => out.push('\n'),
                Some('r') => out.push('\r'),
                Some(d) => out.push(d),
                None => out.push('\\'),
            }
        } else {
            out.push(c);
        }
    }
    out
}

fn lines(name: &str) -> Vec<String> {
    let text = std::fs::read_to_string(format!("{DATA}/{name}")).unwrap();
    text.split('\n').filter(|l| !l.is_empty()).map(String::from).collect()
}

struct Ctx {
    id: String,
    at: Instant,
    zone: Zone,
    locale: Locale,
}

fn contexts(file: &str) -> Vec<Ctx> {
    lines(file)
        .iter()
        .map(|l| {
            let f: Vec<&str> = l.split('\t').collect();
            Ctx {
                id: f[0].into(),
                at: Instant::new(f[1].parse().unwrap(), f[2].parse().unwrap()),
                zone: Zone::builtin(f[3]).unwrap(),
                locale: Locale::parse(f[4]).unwrap(),
            }
        })
        .collect()
}

fn run(d: Dialect, ctx_file: &str, file: &str, patterns: &str, verbose: bool) -> (usize, usize) {
    let ctx = contexts(ctx_file);
    let pats = lines(patterns);
    let outs = lines(file);
    assert_eq!(pats.len(), outs.len(), "{file}: line count");
    let (mut cases, mut bad) = (0, 0);
    for (p, o) in pats.iter().zip(&outs) {
        let p = unesc(p);
        if o == "!ERR pattern" {
            cases += ctx.len();
            for c in &ctx {
                let r = render(d, &p, c.at, &c.zone, c.locale);
                if !matches!(r, Err(RenderError::Pattern(_))) {
                    bad += 1;
                    if verbose && bad <= 40 {
                        eprintln!("{d} {p:?} @{}: expected pattern error, got {r:?}", c.id);
                    }
                    break;
                }
                if tokens_in(d, &p, c.locale).is_ok() {
                    bad += 1;
                    if verbose && bad <= 40 {
                        eprintln!("{d} {p:?}: tokens() accepts a pattern the library rejects");
                    }
                    break;
                }
            }
            continue;
        }
        let fields: Vec<&str> = o.split('\t').collect();
        assert_eq!(fields.len(), ctx.len(), "{file}: {p:?}: field count");
        // A pattern the library accepts must tokenize too (tokens and lint
        // would otherwise call it rejected).
        if tokens_in(d, &p, ctx[0].locale).is_err() {
            bad += 1;
            if verbose && bad <= 40 {
                eprintln!("{d} {p:?}: tokens() rejects a pattern the library accepts");
            }
        }
        for (c, want) in ctx.iter().zip(fields) {
            cases += 1;
            let want = unesc(want);
            let got = render(d, &p, c.at, &c.zone, c.locale);
            if got.as_deref() != Ok(want.as_str()) {
                bad += 1;
                if verbose && bad <= 40 {
                    eprintln!("{d} {p:?} @{} {} {:?}: want {want:?} got {got:?}", c.id, c.zone.id(), c.locale);
                }
            }
        }
    }
    (cases, bad)
}

#[test]
fn corpus() {
    let verbose = std::env::var("DATEFMT_VERBOSE").is_ok();
    let sets = [
        (Dialect::Java, "java.tsv", "patterns-ldml.txt"),
        (Dialect::JavaSdf, "java-sdf.tsv", "patterns-ldml.txt"),
        (Dialect::Icu, "icu.tsv", "patterns-ldml.txt"),
        (Dialect::DateFns, "date-fns.tsv", "patterns-ldml.txt"),
        (Dialect::Glibc, "glibc.tsv", "patterns-strftime.txt"),
        (Dialect::Python, "python.tsv", "patterns-strftime.txt"),
        (Dialect::Ruby, "ruby.tsv", "patterns-strftime.txt"),
        (Dialect::Php, "php.tsv", "patterns-strftime.txt"),
    ];
    let (mut total, mut mismatches) = (0, 0);
    for (d, file, pats) in sets {
        let (c, b) = run(d, "contexts.tsv", file, pats, verbose);
        let sweep_pats = pats.replace("patterns-", "patterns-sweep-");
        let (c2, b2) = run(d, "sweep-contexts.tsv", &format!("sweep-{file}"), &sweep_pats, verbose);
        println!("corpus {d}: {c} cases + sweep {c2}, {} mismatches", b + b2);
        total += c + c2;
        mismatches += b + b2;
    }
    println!("corpus total: {total} cases, {mismatches} mismatches");
    assert_eq!(mismatches, 0);
}

/// Every recorded zone name (tests/data/zonenames.tsv) comes back from the
/// generated table.
#[test]
fn zone_names() {
    let (mut n, mut bad) = (0, 0);
    for l in lines("zonenames.tsv") {
        let f: Vec<&str> = l.split('\t').collect();
        let (zone, loc, off, tok, want) = (f[0], f[1], f[2], f[3], f[4]);
        let (d, pat) = match tok.split_once(' ') {
            Some(("java", p)) => (Dialect::Java, p),
            Some(("sdf", p)) => (Dialect::JavaSdf, p),
            Some(("icu", p)) if !p.contains(' ') && p != "golden" => (Dialect::Icu, p),
            _ => continue,
        };
        let zone = Zone::builtin(zone).unwrap();
        let off: i32 = off.parse().unwrap();
        // The oracle sampled 2025-01-15 and 2025-07-15 at noon UTC.
        let at = [1736942400, 1752580800].into_iter().map(|s| Instant::new(s, 0)).find(|t| zone.state_at(t.secs).offset == off).unwrap();
        n += 1;
        let got = render(d, pat, at, &zone, Locale::parse(loc).unwrap()).unwrap();
        if got != want {
            bad += 1;
            eprintln!("zone name {} {loc} {off} {tok}: want {want:?} got {got:?}", zone.id());
        }
    }
    println!("zone names: {n} cases, {bad} mismatches");
    assert_eq!(bad, 0);
}
