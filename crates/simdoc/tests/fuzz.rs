//! Random text of tricky characters (combining marks, conjoining jamo, full-width and
//! upper-case letters, İ, emoji with joiners, controls, U+2028) through every option: no panic,
//! every invariant of `common::check`, and valid JSON. `SIMDOC_FUZZ=n` sets the case count.
mod common;

use common::{Rng, check, json_ok};
use simdoc::{Corpus, Options};

const PIECES: &[&str] = &[
    "가",
    "각",
    "\u{1100}",
    "\u{1161}",
    "\u{11A8}",
    "\u{1100}\u{1161}",
    "ㅋ",
    "a",
    "A",
    "Ａ",
    "ａ",
    "1",
    "１",
    "e",
    "\u{301}",
    "\u{323}",
    "\u{302}",
    "é",
    "İ",
    "ß",
    "Σ",
    "ς",
    " ",
    "  ",
    "\n",
    "\r\n",
    "\t",
    ".",
    ",",
    "!",
    "\"",
    "\\",
    "\u{1}",
    "\u{7f}",
    "\u{2028}",
    "\u{200d}",
    "👩\u{200d}💻",
    "🇰🇷",
    "\u{FEFF}",
    "漢",
    "①",
    "\u{0F73}",
    "\u{0344}",
    "\u{1D15E}",
    "ǅ",
    "ﬁ",
    "\u{3000}",
];

fn junk(r: &mut Rng, lo: usize, hi: usize, alphabet: &[&str]) -> String {
    let n = r.range(lo, hi);
    (0..n).map(|_| *r.pick(alphabet)).collect()
}

#[test]
fn fuzz() {
    let n: usize = std::env::var("SIMDOC_FUZZ").ok().and_then(|v| v.parse().ok()).unwrap_or(20_000);
    let mut r = Rng(0xf022_f022);
    let mut pairs_seen = 0;
    for case in 0..n {
        let size = r.range(1, PIECES.len());
        let off = r.below(PIECES.len() - size + 1);
        let alphabet = &PIECES[off..off + size];
        let opts = Options {
            k: *r.pick(&[1, 2, 3, 5, 12, 12, 12, 40]),
            w: *r.pick(&[1, 2, 8, 8, 8, 50]),
            fold_case: r.below(2) == 0,
            fold_width: r.below(2) == 0,
        };
        let base = junk(&mut r, 0, 120, alphabet);
        let mut c = Corpus::new(opts);
        for _ in 0..r.range(0, 2) {
            let e = junk(&mut r, 0, 60, alphabet);
            c.exclude(&e);
        }
        let docs = r.range(0, 6);
        for d in 0..docs {
            // Mostly variations of one text, so that documents share passages.
            let text = if r.below(4) == 0 {
                junk(&mut r, 0, 150, alphabet)
            } else {
                let chars: Vec<char> = base.chars().collect();
                let a = r.below(chars.len() + 1);
                let b = r.range(a, chars.len());
                let pre = junk(&mut r, 0, 20, alphabet);
                let post = junk(&mut r, 0, 20, alphabet);
                format!("{pre}{}{post}", chars[a..b].iter().collect::<String>())
            };
            c.add(&format!("d{d}\"\\\u{1}"), &text);
        }
        let min_shared = r.range(0, 3);
        let pairs = c.pairs(min_shared);
        check(&c, &pairs, min_shared);
        let j = simdoc::json::report(&c, &pairs, min_shared);
        assert!(json_ok(&j), "case {case}: invalid JSON: {j}");
        assert!(!j.contains('\n') && !j.contains('\u{2028}'));
        pairs_seen += pairs.len();
    }
    println!(
        "fuzz: {n} random corpora of tricky characters ({pairs_seen} pairs): no panic, every invariant, valid JSON"
    );
}

/// Degenerate inputs.
#[test]
fn edges() {
    let o = Options::default();
    let c = Corpus::new(o);
    assert!(c.pairs(1).is_empty() && c.is_empty());
    let mut c = Corpus::new(Options { k: 0, w: 0, ..o }); // clamped to 1, 1
    assert_eq!((c.options().k, c.options().w), (1, 1));
    c.add("a", "가");
    c.add("b", "가");
    let p = c.pairs(1);
    assert_eq!(p.len(), 1);
    assert_eq!(p[0].spans[0].a, 0..3);
    // Shorter than k: no fingerprint, no pair.
    let mut c = Corpus::new(o);
    c.add("a", "짧은 글");
    c.add("b", "짧은 글");
    assert!(c.pairs(1).is_empty() && c.fingerprints(0).is_empty());
    // Exactly k letters: one k-gram, one fingerprint.
    let mut c = Corpus::new(o);
    c.add("a", "가나다라마바사아자차카타");
    c.add("b", "!가나다라마바사아자차카타?");
    assert_eq!(c.fingerprints(0).len(), 1);
    let p = c.pairs(1);
    assert_eq!(p[0].spans[0].b, 1..37);
    assert!(c.pairs(2).is_empty(), "one fingerprint and 12 < 19 letters: hidden by default");
    // Excluding everything leaves nothing.
    let mut c = Corpus::new(o);
    let t = "모두가 똑같이 받은 안내문을 그대로 옮겨 적었다 그리고 끝";
    c.exclude(t);
    c.add("a", t);
    c.add("b", t);
    assert!(c.pairs(1).is_empty());
    assert_eq!(c.own_len(0), 0);
    // Identical documents: one span over everything.
    let mut c = Corpus::new(o);
    let t = "기후 변화는 먼 미래의 일이 아니라 지금 우리 생활을 바꾸고 있는 현실이다.";
    for i in 0..5 {
        c.add(&i.to_string(), t);
    }
    let p = c.pairs(2);
    assert_eq!(p.len(), 10);
    assert!(p.iter().all(|q| q.spans.len() == 1 && q.score_a() == 1.0 && q.via.is_none() && q.also_in == 3));
    check(&c, &p, 2);
}
