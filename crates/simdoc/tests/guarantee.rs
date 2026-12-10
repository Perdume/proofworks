//! The winnowing guarantee, tried 100,000 times: two random documents, a passage of `t..=t+50`
//! letters planted in both (at random places, written differently on each side: spaces
//! dropped or added, punctuation changed, upper case, full-width letters, Hangul as separate
//! jamo, accents as combining marks), and the pair must be reported with a span that holds the
//! passage on both sides, on the right alignment. Shorter passages are counted, not required.
//! `SIMDOC_GUARANTEE=n` changes the number of trials.
mod common;

use common::Rng;
use simdoc::{Corpus, Options};

/// Letters a passage is made of (all already normalized: lowercase, NFC, letters and digits).
const LETTERS: &[&str] = &[
    "가", "나", "다", "라", "마", "바", "사", "아", "자", "차", "카", "타", "파", "하", "한", "국", "어", "학", "생",
    "각", "을", "는", "의", "이", "에", "서", "고", "다", "a", "b", "c", "e", "k", "z", "0", "1", "7", "é", "ü", "ñ",
    "ß", "ж", "λ", "ㅋ", "ㅎ", "漢", "字",
];

/// One way to write `letter` that normalizes back to it.
fn render(r: &mut Rng, letter: &str) -> String {
    let c = letter.chars().next().unwrap();
    match r.below(6) {
        0 if c.is_ascii_lowercase() => {
            let up = c.to_ascii_uppercase();
            if r.below(2) == 0 { up.to_string() } else { char::from_u32(up as u32 + 0xFEE0).unwrap().to_string() }
        }
        1 if ('가'..='힣').contains(&c) => {
            // Conjoining jamo, as macOS writes Hangul.
            let s = c as u32 - 0xAC00;
            let mut o = String::new();
            o.push(char::from_u32(0x1100 + s / 588).unwrap());
            o.push(char::from_u32(0x1161 + (s % 588) / 28).unwrap());
            if s % 28 != 0 {
                o.push(char::from_u32(0x11A7 + s % 28).unwrap());
            }
            o
        }
        2 => match letter {
            "é" => "e\u{301}".into(),
            "ü" => {
                if r.below(2) == 0 {
                    "u\u{308}".into()
                } else {
                    "Ü".into()
                }
            }
            "ñ" => "N\u{303}".into(),
            "ж" => "Ж".into(),
            "λ" => "Λ".into(),
            "0" | "1" | "7" => char::from_u32(c as u32 + 0xFEE0).unwrap().to_string(),
            _ => letter.into(),
        },
        _ => letter.into(),
    }
}

/// Text between letters: nothing, spaces, punctuation, line breaks.
fn gap(r: &mut Rng) -> &'static str {
    r.pick(&["", "", "", "", " ", " ", "  ", ".", ", ", "! ", "\n", " - ", "(", ")", "「", "」", "…", "\t"])
}

/// Random filler: `n` letters of a random alphabet with random gaps.
fn filler(r: &mut Rng, n: usize, alphabet: &[&str]) -> String {
    let mut s = String::new();
    for _ in 0..n {
        s.push_str(gap(r));
        let l = *r.pick(alphabet);
        s.push_str(&render(r, l));
    }
    s
}

/// The passage written into a document: letters with gaps, each letter in a random form.
fn write(r: &mut Rng, letters: &[&str]) -> String {
    let mut s = String::new();
    for (i, l) in letters.iter().enumerate() {
        if i > 0 {
            s.push_str(gap(r));
        }
        s.push_str(&render(r, l));
    }
    s
}

struct Trial {
    found: bool,
    len: usize,
}

fn trial(r: &mut Rng, len: usize, opts: &Options) -> Trial {
    // A small alphabet now and then makes repeated k-grams and equal hashes in a window.
    let size = *r.pick(&[3usize, 8, 20, LETTERS.len()]);
    let start = r.below(LETTERS.len() - size + 1);
    let alphabet = &LETTERS[start..start + size];
    let passage: Vec<&str> = (0..len).map(|_| *r.pick(alphabet)).collect();
    let mut docs = Vec::new();
    let mut at = Vec::new();
    for _ in 0..2 {
        let (nb, na) = (r.range(0, 300), r.range(0, 300));
        let before = filler(r, nb, alphabet);
        let after = filler(r, na, alphabet);
        let body = write(r, &passage);
        // A space on each side keeps the passage from composing with its neighbours.
        let doc = format!("{before} {body} {after}");
        let (norm_before, _) = simdoc::normalize(&before, opts);
        at.push(norm_before.chars().count());
        docs.push(doc);
    }
    let mut c = Corpus::new(*opts);
    for (i, d) in docs.iter().enumerate() {
        c.add(&i.to_string(), d);
    }
    let want: String = passage.concat();
    for (i, &p) in at.iter().enumerate() {
        let n: Vec<char> = c.normalized(i).chars().collect();
        let got: String = n[p..p + len].iter().collect();
        assert_eq!(got, want, "generator: passage not where expected in document {i}");
    }
    let pairs = c.pairs(2);
    let found = pairs.iter().any(|q| {
        (q.a, q.b) == (0, 1)
            && q.spans.iter().any(|s| {
                s.a_norm.start <= at[0]
                    && at[0] + len <= s.a_norm.end
                    && s.b_norm.start as i64 - s.a_norm.start as i64 == at[1] as i64 - at[0] as i64
            })
    });
    Trial { found, len }
}

#[test]
fn guarantee() {
    let n: usize = std::env::var("SIMDOC_GUARANTEE").ok().and_then(|v| v.parse().ok()).unwrap_or(100_000);
    let opts = Options::default();
    let t = opts.guarantee();
    let started = std::time::Instant::now();
    // Four threads, each with its own seed.
    let workers: Vec<_> = (0..4u64)
        .map(|w| {
            std::thread::spawn(move || {
                let mut r = Rng(0x05ee_d0f5_1d0c + w * 0x9e37_79b9);
                let mut found = 0;
                for _ in 0..n / 4 + (w < (n % 4) as u64) as usize {
                    let len = r.range(t, t + 50);
                    let tr = trial(&mut r, len, &opts);
                    assert!(tr.found, "a planted passage of {} letters (>= {t}) was not found", tr.len);
                    found += 1;
                }
                found
            })
        })
        .collect();
    let found: usize = workers.into_iter().map(|h| h.join().unwrap()).sum();
    let long = (found, n);
    let mut r = Rng(0x00dd_5eed);
    // Shorter passages: k..t-1 letters.
    let mut short = vec![(0usize, 0usize); t];
    for _ in 0..n / 10 {
        let len = r.range(opts.k, t - 1);
        let tr = trial(&mut r, len, &opts);
        short[len].1 += 1;
        short[len].0 += tr.found as usize;
    }
    let rates: Vec<String> =
        (opts.k..t).map(|l| format!("{l}:{:.0}%", 100.0 * short[l].0 as f64 / short[l].1.max(1) as f64)).collect();
    println!(
        "guarantee: {}/{} planted passages of {t}..{} letters found (spacing, punctuation, case, width, jamo, combining marks varied) in {:.1} s; shorter ones found (default min_shared 2): {}",
        long.0,
        long.1,
        t + 50,
        started.elapsed().as_secs_f64(),
        rates.join(" ")
    );
}

/// The same with other k and w: the threshold moves with them.
#[test]
fn guarantee_other_parameters() {
    let mut r = Rng(0xfeed_beef);
    let mut total = 0;
    for &(k, w) in &[(5, 4), (8, 1), (3, 6), (20, 10), (12, 30)] {
        let opts = Options { k, w, ..Options::default() };
        let t = opts.guarantee();
        for _ in 0..2_000 {
            let len = r.range(t, t + 30);
            assert!(trial(&mut r, len, &opts).found, "k={k} w={w}: a passage of {len} letters (>= {t}) was not found");
            total += 1;
        }
    }
    println!("guarantee: {total}/{total} with k,w = 5,4  8,1  3,6  20,10  12,30");
}
