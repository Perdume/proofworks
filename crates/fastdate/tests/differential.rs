//! Byte-for-byte agreement with chrono and jiff, without depending on them: the
//! oracle harness (research/fastdate/oracle/) formats the shared input streams with
//! chrono and jiff, checks that the two agree, and records the SHA-256 of each
//! stream in tests/data/oracle_digests.txt. This test regenerates every stream with
//! fastdate and compares digests.
mod common;
use common::streams;
use fastdate::sha256::{Sha256, hex};
use fastdate::{Offset, Timestamp, civil_from_days, httpdate, rfc3339};
use std::fmt::Write;

fn digest(lines: impl Iterator<Item = String>) -> (usize, String) {
    let mut h = Sha256::new();
    let mut n = 0;
    for l in lines {
        h.update(l.as_bytes());
        h.update(b"\n");
        n += 1;
    }
    let mut buf = [0u8; 64];
    (n, hex(&h.finish(), &mut buf).to_string())
}

pub fn fastdate_streams() -> Vec<(&'static str, usize, String)> {
    let utc = streams::utc_secs();
    let no = streams::nanos_offset();
    let sub = streams::sub_second();
    let days = streams::civil_days();
    let mut out = vec![];
    let mut push = |name, (n, d): (usize, String)| out.push((name, n, d));
    push(
        "rfc3339-utc-secs",
        digest(utc.iter().map(|&s| {
            let mut b = [0u8; 20];
            rfc3339::format_utc_secs(s, &mut b).unwrap();
            String::from_utf8(b.to_vec()).unwrap()
        })),
    );
    let fixed: Vec<String> = no
        .iter()
        .map(|&(s, ns, off)| rfc3339::format(Timestamp::new(s, ns).unwrap(), Offset::Fixed(off), rfc3339::Precision::Nanos).unwrap().to_string())
        .collect();
    push("rfc3339-nanos-offset", digest(fixed.iter().cloned()));
    push(
        "rfc3339-autosi",
        digest(sub.iter().map(|&(s, ns)| rfc3339::format(Timestamp::new(s, ns).unwrap(), Offset::Z, rfc3339::Precision::AutoSi).unwrap().to_string())),
    );
    push(
        "rfc3339-trim",
        digest(sub.iter().map(|&(s, ns)| rfc3339::format(Timestamp::new(s, ns).unwrap(), Offset::Z, rfc3339::Precision::Trim).unwrap().to_string())),
    );
    push(
        "httpdate",
        digest(utc.iter().map(|&s| {
            let mut b = [0u8; 29];
            httpdate::format(s, &mut b).unwrap();
            String::from_utf8(b.to_vec()).unwrap()
        })),
    );
    push(
        "civil",
        digest(days.iter().map(|&d| {
            let (y, m, dd) = civil_from_days(d);
            let mut s = String::new();
            write!(s, "{y} {m} {dd}").unwrap();
            s
        })),
    );
    push(
        "rfc3339-parse",
        digest(fixed.iter().map(|s| {
            let t = rfc3339::parse_timestamp(s.as_bytes()).unwrap();
            format!("{} {}", t.secs(), t.nanos())
        })),
    );
    out
}

#[test]
fn matches_chrono_and_jiff() {
    let want: Vec<(String, usize, String)> = include_str!("data/oracle_digests.txt")
        .lines()
        .filter(|l| !l.starts_with('#') && !l.is_empty())
        .map(|l| {
            let f: Vec<&str> = l.split_whitespace().collect();
            (f[0].to_string(), f[1].parse().unwrap(), f[2].to_string())
        })
        .collect();
    let got = fastdate_streams();
    assert_eq!(want.len(), got.len());
    for ((wn, wc, wd), (gn, gc, gd)) in want.iter().zip(got.iter()) {
        assert_eq!((wn.as_str(), *wc, wd.as_str()), (*gn, *gc, gd.as_str()), "stream {gn}");
    }
}
