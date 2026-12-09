//! Speed: a 100-page contract (about 180,000 characters) with 60 edits and 5 moves, the same
//! at 400 pages (time should grow about linearly), and inputs built to defeat the aligner:
//! unrelated documents, reversed paragraphs, one paragraph repeated, no line breaks at all,
//! one token repeated, a shifted two-token pattern, the probe's templated clauses.
//! `WDIFF_PERF_BIG=1` adds 1,000 pages.
mod common;

use std::time::Instant;

use common::*;
use wdiff::{Options, apply, diff};

/// About `chars` characters of clauses (1,800 characters is a page of a Korean contract).
fn pages(g: &mut Gen, chars: usize, templated: bool) -> Doc {
    let mut d = Vec::new();
    let mut n = 0;
    while n < chars {
        let p = if templated { g.templated(d.len() + 1) } else { g.paragraph(d.len() + 1) };
        n += p.iter().map(|w| w.text.chars().count() + 1).sum::<usize>();
        d.push(p);
    }
    d
}

fn time(a: &str, b: &str, o: &Options) -> (f64, wdiff::Diff) {
    let mut best = f64::MAX;
    let mut out = None;
    for _ in 0..3 {
        let t = Instant::now();
        let d = diff(a, b, o);
        best = best.min(t.elapsed().as_secs_f64() * 1000.0);
        out = Some(d);
    }
    (best, out.unwrap())
}

fn revised(seed: u64, chars: usize, edits: usize, templated: bool) -> (String, String, usize) {
    let mut g = Gen::new(seed);
    let a = pages(&mut g, chars, templated);
    let (b, _) = revise_with(&mut g, &a, edits, 5, templated);
    let n = a.len();
    (render(&a).0, render(&b).0, n)
}

#[test]
fn hundred_pages() {
    let (a, b, n) = revised(1, 180_000, 60, false);
    let (ms, d) = time(&a, &b, &Options::default());
    let (_, e) = time(&a, &b, &Options::EXACT);
    assert_eq!(apply(&a, &e), b);
    let s = d.stats();
    println!(
        "perf: 100 pages ({} chars, {} paragraphs), 60 edits + 5 moves: {:.1} ms, {} changes ({} moves)",
        a.chars().count(),
        n,
        ms,
        s.changes,
        s.moves
    );
    assert!(ms < 1000.0, "100 pages took {ms:.0} ms");

    let (a4, b4, n4) = revised(2, 720_000, 240, false);
    let (ms4, d4) = time(&a4, &b4, &Options::default());
    assert!(!d4.is_empty());
    println!(
        "perf: 400 pages ({} chars, {} paragraphs), 240 edits: {:.1} ms ({:.1}x the time for 4x the text)",
        a4.chars().count(),
        n4,
        ms4,
        ms4 / ms
    );
    assert!(ms4 < 4000.0 && ms4 / ms < 12.0, "400 pages: {ms4:.0} ms");

    if std::env::var("WDIFF_PERF_BIG").is_ok() {
        let (a10, b10, n10) = revised(3, 1_800_000, 600, false);
        let (ms10, _) = time(&a10, &b10, &Options::default());
        println!("perf: 1,000 pages ({} chars, {} paragraphs), 600 edits: {:.1} ms", a10.chars().count(), n10, ms10);
    }
}

#[test]
fn adversarial() {
    let o = Options::default();
    let mut g = Gen::new(9);
    let hundred = render(&pages(&mut g, 180_000, false)).0;
    let other = render(&pages(&mut g, 180_000, false)).0;
    let reversed: String = hundred.split('\n').rev().collect::<Vec<_>>().join("\n");
    let one_para = render(&vec![pages(&mut g, 180_000, false).into_iter().flatten().collect()]).0;
    let one_para_b = {
        let mut words: Vec<String> = one_para.split(' ').map(String::from).collect();
        let mut r = Rng(5);
        for _ in 0..60 {
            let k = r.below(words.len());
            words[k] = word(&mut r);
        }
        words.join(" ")
    };
    let rep_p = "갑은 을에게 매월 말일까지 보고서를 제출한다.";
    let repeated = vec![rep_p; 3000].join("\n");
    let repeated_b = {
        let mut v = vec![rep_p.to_string(); 3000];
        let mut r = Rng(6);
        for _ in 0..30 {
            let k = r.below(v.len());
            v[k] = format!("{} {}", rep_p, word(&mut r));
        }
        v.join("\n")
    };
    let tok = "가 ".repeat(60_000);
    let tok_b = {
        let mut v: Vec<&str> = vec!["가"; 60_000];
        let mut r = Rng(7);
        for _ in 0..100 {
            let k = r.below(v.len());
            v.remove(k);
        }
        v.join(" ")
    };
    let alt = "가 나 ".repeat(30_000);
    let alt_b = format!("나 {}", alt);
    let (ta, tb, _) = revised(10, 180_000, 60, true);
    let cases: Vec<(&str, &str, &str)> = vec![
        ("unrelated 100-page documents", &hundred, &other),
        ("paragraphs reversed", &hundred, &reversed),
        ("100 pages in one paragraph, 60 words replaced", &one_para, &one_para_b),
        ("one sentence repeated 3,000 times, 30 edited", &repeated, &repeated_b),
        ("one token 60,000 times, 100 deleted", &tok, &tok_b),
        ("two tokens alternating, shifted by one", &alt, &alt_b),
        ("probe template, 100 pages, 60 edits", &ta, &tb),
    ];
    let mut report = Vec::new();
    for (name, a, b) in cases {
        let t = Instant::now();
        let d = diff(a, b, &o);
        let ms = t.elapsed().as_secs_f64() * 1000.0;
        let e = diff(a, b, &Options::EXACT);
        assert_eq!(apply(a, &e), *b, "{name}");
        report.push(format!("{name} {ms:.0} ms ({} changes)", d.stats().changes));
        assert!(ms < 5000.0, "{name}: {ms:.0} ms");
    }
    println!("perf: adversarial: {}", report.join("; "));
}
