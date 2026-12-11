//! Any bytes: no panic, findings in order and inside the file, JSON that
//! stays one balanced line; and time linear in the input, also on inputs
//! built to be slow.
mod common;

use common::*;
use std::time::Instant;

fn invariants(input: &[u8]) {
    let r = icskit::read(input);
    for w in r.findings.windows(2) {
        assert!(w[0].severity() >= w[1].severity(), "findings out of order");
    }
    for f in &r.findings {
        assert!(f.line <= r.layout.lines, "finding on line {} of {}", f.line, r.layout.lines);
        assert!(f.count >= 1 && !f.message.is_empty());
    }
    let per = r.findings.iter().fold(std::collections::BTreeMap::new(), |mut m, f| {
        *m.entry(f.check).or_insert(0usize) += 1;
        m
    });
    assert!(per.values().all(|n| *n <= icskit::MAX_PER_CHECK + 1));
    let j = r.to_json();
    assert!(!j.contains('\n') && !j.contains('\r'));
    let mut s = String::new();
    for e in r.events() {
        s.push_str(&e.to_json());
        let _ = (e.effective_end(), e.last_day());
    }
    assert!(!s.contains('\n'));
}

fn seeds() -> Vec<Vec<u8>> {
    let mut v: Vec<Vec<u8>> = Vec::new();
    for dir in ["export", "lint"] {
        for p in files_in(&data(dir), "ics") {
            v.push(std::fs::read(p).unwrap());
        }
    }
    let mut rng = Rng(99);
    for i in 0..20 {
        v.push(icskit::write(&calendar(&mut rng, i)).unwrap().into_bytes());
    }
    v
}

const TOKENS: &[&[u8]] = &[
    b"BEGIN:VCALENDAR\r\n", b"END:VCALENDAR\r\n", b"BEGIN:VEVENT\r\n", b"END:VEVENT\r\n", b"BEGIN:VALARM\r\n",
    b"DTSTART;VALUE=DATE:20260302\r\n", b"DTEND:20260302T", b"DURATION:P", b"RRULE:FREQ=", b";UNTIL=", b"\r\n ",
    b"\r\n\t", b"\n", b"\r", b":", b";", b"=", b"\"", b",", b"\\", b"^", b"TZID=", b"\xea\xb0", b"\x80", b"\xff",
    b"\xef\xbb\xbf", b"UID:x\r\n", b"Z", b"T", b"-", b"9", b"\x00",
];

#[test]
fn random_and_mutated_inputs_never_panic() {
    let n: usize = std::env::var("ICSKIT_FUZZ").ok().and_then(|v| v.parse().ok()).unwrap_or(40_000);
    let seeds = seeds();
    let mut rng = Rng(7);
    for i in 0..n {
        let mut b: Vec<u8> = if i % 4 == 0 {
            (0..rng.below(400)).flat_map(|_| rng.pick(TOKENS).to_vec()).collect()
        } else {
            rng.pick(&seeds).clone()
        };
        for _ in 0..1 + rng.below(8) {
            if b.is_empty() {
                b.extend_from_slice(rng.pick(TOKENS));
                continue;
            }
            let at = rng.below(b.len() as u64 + 1) as usize;
            match rng.below(6) {
                0 => {
                    let at = at.min(b.len() - 1);
                    b[at] = rng.next() as u8;
                }
                1 => b.splice(at..at, rng.pick(TOKENS).iter().copied()).for_each(drop),
                2 => b.truncate(at),
                3 => {
                    let end = (at + rng.below(200) as usize).min(b.len());
                    b.drain(at..end);
                }
                4 => {
                    let end = (at + rng.below(300) as usize).min(b.len());
                    let chunk = b[at..end].to_vec();
                    b.splice(at..at, chunk).for_each(drop);
                }
                _ => b.splice(at..at, std::iter::repeat_n(b' ', 1 + rng.below(3) as usize)).for_each(drop),
            }
        }
        invariants(&b);
    }
    println!("robustness: {n} random and mutated inputs without a panic, findings ordered and capped, JSON one line");
}

fn per_mb(build: &dyn Fn(usize) -> Vec<u8>, small: usize, big: usize) -> (f64, f64) {
    let time = |b: &[u8]| {
        let mut best = f64::MAX;
        for _ in 0..3 {
            let t = Instant::now();
            let r = icskit::read(b);
            std::hint::black_box(&r);
            best = best.min(t.elapsed().as_secs_f64());
        }
        best
    };
    let (a, b) = (build(small), build(big));
    (time(&a) / (a.len() as f64 / 1e6), time(&b) / (b.len() as f64 / 1e6))
}

#[test]
fn time_is_linear_in_the_input() {
    // Sizes past the caches, best of three, and a generous bound: a runner
    // that is busy for a moment must not fail the gate (GAPS A1).
    let events = |n: usize| {
        let mut rng = Rng(5);
        let mut s = String::from("BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:x\r\n");
        let cal = calendar(&mut rng, 0);
        let one = icskit::write(&cal).unwrap();
        let body = one.split_once("END:VTIMEZONE\r\n").map_or(one.as_str(), |x| x.1).replace("END:VCALENDAR\r\n", "");
        while s.len() < n {
            s.push_str(&body);
        }
        s.push_str("END:VCALENDAR\r\n");
        s.into_bytes()
    };
    let one_line = |n: usize| {
        let mut s = b"BEGIN:VCALENDAR\r\nX-LONG;A=\"".to_vec();
        s.extend(std::iter::repeat_n(b'a', n));
        s.extend_from_slice(b"\":v\r\nEND:VCALENDAR\r\n");
        s
    };
    let folds = |n: usize| {
        let mut s = b"BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nDESCRIPTION:".to_vec();
        while s.len() < n {
            s.extend_from_slice("\r\n \\,가\\n".as_bytes());
        }
        s.extend_from_slice(b"\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n");
        s
    };
    let nesting = |n: usize| {
        let mut s = Vec::new();
        while s.len() < n {
            s.extend_from_slice(b"BEGIN:X\r\n");
        }
        s
    };
    let ends = |n: usize| {
        let mut s = b"BEGIN:VCALENDAR\r\n".to_vec();
        while s.len() < n {
            s.extend_from_slice(b"END:VEVENT\r\nBEGIN:VEVENT\r\n");
        }
        s
    };
    let mut worst: f64 = 0.0;
    for (name, f) in [
        ("events", &events as &dyn Fn(usize) -> Vec<u8>),
        ("one 16 MB line", &one_line),
        ("folds", &folds),
        ("nesting", &nesting),
        ("unpaired END", &ends),
    ] {
        let (small, big) = per_mb(f, 2 << 20, 16 << 20);
        let ratio = big / small;
        worst = worst.max(ratio);
        println!("linear time: {name}: {:.1} ms/MB at 2 MB, {:.1} ms/MB at 16 MB ({ratio:.2}x)", small * 1e3, big * 1e3);
        assert!(ratio < 3.0, "{name}: {ratio:.2}x per MB at 8 times the size");
    }
    println!("linear time: 16 MB inputs cost at most {worst:.2}x per MB of 2 MB ones");
}
