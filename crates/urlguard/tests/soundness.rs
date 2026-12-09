//! Soundness of `check`: every URL it accepts is read identically (host
//! and effective port) by WHATWG, Go net/url, Python urllib, urllib3 and
//! the destination of Python requests — checked
//! with the parser models (bit-exact against the real libraries, see
//! tests/models.rs) on a bounded-exhaustive authority grammar and on random
//! URLs, and against the *recorded real parsers* on the oracle record.
mod common;
use common::{random_url, rows, unesc, Rng};
use urlguard::{analyze, check, Backend, Verdict, HTTP_SCHEMES};

fn assert_sound(input: &str) -> bool {
    let Ok(c) = check(input, HTTP_SCHEMES) else { return false };
    let a = analyze(input);
    assert_eq!(a.verdict(), Verdict::Consistent, "accepted but not consistent: {input:?} {:?}", a.findings());
    let w = a.whatwg_reading().expect("whatwg parses");
    assert_eq!(w.host, c.host, "{input:?}");
    assert_eq!(w.port, Some(c.port as u32), "{input:?}");
    for b in Backend::ALL {
        let r = a.reading(b).unwrap_or_else(|| panic!("{b:?} rejects accepted {input:?}"));
        assert_eq!((r.host, r.port), (c.host.clone(), Some(c.port as u32)), "{b:?} on {input:?}");
    }
    true
}

/// Every authority string of length <= MAX over an alphabet of the
/// characters that matter for host/port splitting and IPv4 detection.
#[test]
fn exhaustive_authority() {
    let max: usize = std::env::var("URLGUARD_EXHAUSTIVE").ok().and_then(|v| v.parse().ok()).unwrap_or(5);
    let alpha: Vec<char> = "a0179xX.-_:[]@%fF".chars().collect();
    let (mut total, mut accepted) = (0u64, 0u64);
    let mut idx = vec![0usize; 0];
    for len in 0..=max {
        idx.clear();
        idx.resize(len, 0);
        loop {
            let auth: String = idx.iter().map(|&i| alpha[i]).collect();
            for (pre, post) in [("http://", "/"), ("https://", ""), ("HTTP://", "?q#f")] {
                total += 1;
                if assert_sound(&format!("{pre}{auth}{post}")) {
                    accepted += 1;
                }
            }
            // odometer
            let mut k = 0;
            while k < len {
                idx[k] += 1;
                if idx[k] < alpha.len() {
                    break;
                }
                idx[k] = 0;
                k += 1;
            }
            if k == len {
                break;
            }
        }
    }
    println!("soundness exhaustive (authority <= {max} chars over {} symbols): {total} URLs, {accepted} accepted, 0 disagreements", alpha.len());
}

#[test]
fn random_urls() {
    let n: u64 = std::env::var("URLGUARD_RANDOM").ok().and_then(|v| v.parse().ok()).unwrap_or(300_000);
    let mut r = Rng(0x5eed_u64);
    let mut accepted = 0;
    for _ in 0..n {
        if assert_sound(&random_url(&mut r)) {
            accepted += 1;
        }
    }
    println!("soundness random: {n} URLs, {accepted} accepted, 0 disagreements");
}

/// Accepted inputs of the oracle record: the *real* node, go, python,
/// urllib3 and requests readings must agree with each other and with `check`.
#[test]
fn recorded_real_parsers_agree_on_accepted() {
    let mut accepted = 0;
    let rows = rows("oracle-record.tsv");
    for r in &rows {
        let input = unesc(&r[0]).unwrap();
        let Ok(c) = check(&input, HTTP_SCHEMES) else { continue };
        accepted += 1;
        let host = c.url.hostname();
        let bare = host.trim_start_matches('[').trim_end_matches(']').to_owned();
        assert_eq!(r[1], host, "node hostname on {input:?}");
        assert_eq!(r[4].to_ascii_lowercase(), bare, "go Hostname on {input:?}");
        assert_eq!(r[6], bare, "python hostname on {input:?}");
        assert_eq!(r[8].trim_start_matches('[').trim_end_matches(']').to_ascii_lowercase(), bare, "urllib3 host on {input:?}");
        assert_eq!(r[10], bare, "requests destination on {input:?}");
        let def = if c.url.scheme() == "https" { 443 } else { 80 };
        let node_port: u16 = if r[2].is_empty() { def } else { r[2].parse().unwrap() };
        let go_port: u16 = if r[5].is_empty() { def } else { r[5].parse().unwrap() };
        let py_port: u16 = if r[7] == "\\N" { def } else { r[7].parse().unwrap() };
        let u3_port: u16 = if r[9] == "\\N" { def } else { r[9].parse().unwrap() };
        let rq_port: u16 = r[11].parse().unwrap();
        assert_eq!([node_port, go_port, py_port, u3_port, rq_port], [c.port; 5], "ports on {input:?}");
    }
    println!("soundness vs recorded real parsers: {accepted} of {} recorded inputs accepted, all read identically by node, go, python, urllib3 and requests", rows.len());
}
