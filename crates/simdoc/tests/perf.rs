//! Time bounds (release build, one thread). The browser target is 200 essays of 5,000
//! characters in under 2 s in wasm32 (research/simdoc/wasmbench, `make verify`); natively the
//! same corpus must take well under that. Adversarial corpora (everyone identical, one letter
//! repeated, a passage everyone shares, a 2-letter alphabet, one huge document) each get a
//! bound too. `SIMDOC_PERF_BIG=1` adds 1,000 essays.
mod common;

use common::Rng;
use simdoc::{Corpus, Options};
use std::time::Instant;

/// P25-style essays: random words of Hangul syllables in sentences, each about `chars` long,
/// all starting with the same assignment text, with `plants` copied passages.
pub fn essays(r: &mut Rng, n: usize, chars: usize, plants: usize) -> (String, Vec<String>) {
    let syl: Vec<char> = (0..900).map(|_| char::from_u32(0xAC00 + r.below(11172) as u32).unwrap()).collect();
    let words: Vec<String> = (0..3000).map(|_| (0..r.range(1, 4)).map(|_| *r.pick(&syl)).collect()).collect();
    let prompt = "다음 글을 읽고 자신의 생각을 논리적으로 서술하시오. 근거를 두 가지 이상 제시할 것.".to_string();
    let mut docs: Vec<String> = (0..n)
        .map(|_| {
            let mut d = prompt.clone();
            while d.chars().count() < chars {
                d.push(' ');
                for i in 0..r.range(5, 14) {
                    if i > 0 {
                        d.push(' ');
                    }
                    d.push_str(r.pick(&words));
                }
                d.push(*r.pick(&['.', '.', '!', '?']));
            }
            d
        })
        .collect();
    for _ in 0..plants {
        let (a, b) = (r.below(n), r.below(n));
        if a == b {
            continue;
        }
        let ca: Vec<char> = docs[a].chars().collect();
        let len = *r.pick(&[20, 30, 60, 120, 300]);
        let s = r.below(ca.len() - len);
        let piece: String = ca[s..s + len].iter().collect();
        let cb: Vec<char> = docs[b].chars().collect();
        let at = r.below(cb.len());
        docs[b] = format!("{} {piece} {}", cb[..at].iter().collect::<String>(), cb[at..].iter().collect::<String>());
    }
    (prompt, docs)
}

fn time(label: &str, bound_ms: f64, f: impl FnOnce() -> String) {
    let t = Instant::now();
    let what = f();
    let ms = t.elapsed().as_secs_f64() * 1e3;
    println!("perf: {label}: {ms:.0} ms (bound {bound_ms:.0}) {what}");
    assert!(ms < bound_ms, "{label}: {ms:.0} ms, bound {bound_ms:.0} ms");
}

fn run(prompt: Option<&str>, docs: &[String], opts: Options) -> String {
    let mut c = Corpus::new(opts);
    if let Some(p) = prompt {
        c.exclude(p);
    }
    for (i, d) in docs.iter().enumerate() {
        c.add(&i.to_string(), d);
    }
    let pairs = c.pairs(2);
    let json = simdoc::json::report(&c, &pairs, 2);
    format!(
        "{} pairs, {} spans, JSON {} KB",
        pairs.len(),
        pairs.iter().map(|p| p.spans.len()).sum::<usize>(),
        json.len() / 1024
    )
}

#[test]
fn perf() {
    let o = Options::default();
    let mut r = Rng(0x9e7f);
    let (prompt, docs) = essays(&mut r, 200, 5000, 150);
    time("200 essays x 5,000 characters, 150 copies, assignment excluded", 1500.0, || run(Some(&prompt), &docs, o));
    time("the same, assignment not excluded", 4000.0, || run(None, &docs, o));

    let same: Vec<String> = vec![docs[0].clone(); 200];
    time("200 identical essays of 5,000 characters", 6000.0, || run(None, &same, o));

    let kk: Vec<String> = (0..30).map(|i| "ㅋ".repeat(5000 + i)).collect();
    time("30 documents of 5,000 ㅋ", 4000.0, || run(None, &kk, o));

    let shared: String = docs[1].chars().take(1000).collect();
    let common: Vec<String> =
        docs.iter().map(|d| format!("{shared} {}", d.chars().skip(1000).collect::<String>())).collect();
    time("200 essays that all share the same 1,000 characters", 6000.0, || run(None, &common, o));

    let ab: Vec<String> =
        (0..100).map(|_| (0..2000).map(|_| if r.below(2) == 0 { '가' } else { '나' }).collect()).collect();
    time("100 documents of 2,000 letters from 2", 6000.0, || run(None, &ab, o));

    let big: Vec<String> = (0..2)
        .map(|_| {
            let (_, d) = essays(&mut r, 1, 1_000_000, 0);
            d.into_iter().next().unwrap()
        })
        .collect();
    time("2 documents of 1,000,000 characters", 3000.0, || run(None, &big, o));

    if std::env::var("SIMDOC_PERF_BIG").is_ok() {
        let (prompt, docs) = essays(&mut r, 1000, 5000, 800);
        time("1,000 essays x 5,000 characters, 800 copies", 20000.0, || run(Some(&prompt), &docs, o));
    }
}
