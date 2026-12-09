//! Robustness: random texts over the characters that trip tokenizers and aligners (every kind
//! of white space and line break, full-width digits and commas, combining marks, conjoining
//! jamo, emoji with modifiers and joiners, item markers, brackets, units), mutated at random.
//! No panic, every structural promise of the diff kept under every option, tokens cover the
//! text. `WDIFF_FUZZ=N` sets the number of cases (default 20,000).
mod common;

use common::*;
use wdiff::{Options, TokenKind, diff, json, tokens};

const PIECES: &[&str] = &[
    "가",
    "나",
    "갑은",
    "을에게",
    "원",
    "일",
    "월",
    "년",
    "제",
    "조",
    "항",
    "%",
    "１",
    "０",
    "0",
    "1",
    "2",
    "9",
    "1,000",
    ",",
    ".",
    "-",
    "/",
    ":",
    "(",
    ")",
    "「",
    "」",
    "“",
    " ",
    " ",
    " ",
    "  ",
    "\u{3000}",
    "\t",
    "\n",
    "\n",
    "\r\n",
    "\n\n",
    "\u{200B}",
    "\u{FEFF}",
    "\u{A0}",
    "①",
    "②",
    "e",
    "\u{301}",
    "\u{1100}",
    "\u{1161}",
    "\u{11AB}",
    "👍",
    "\u{1F3FD}",
    "\u{200D}",
    "금",
    "만",
    "억",
    "₩",
    "$",
    "분의",
    "요일",
    "(목)",
    "\u{2028}",
    "０",
    "，",
    "2026. 12. 9.",
    "30일",
    "9,400,000원",
    "제5조",
    "A",
    "b",
    "の",
    "漢",
    "\u{FE0F}",
    "x\u{20E3}",
    "3.50",
    "007",
    "\r",
];

fn text(r: &mut Rng, n: usize) -> String {
    (0..n).map(|_| *r.pick(PIECES)).collect()
}

fn boundary(s: &str, r: &mut Rng) -> usize {
    let mut i = r.below(s.len() + 1);
    while !s.is_char_boundary(i) {
        i -= 1;
    }
    i
}

fn clip(s: &str, i: usize, j: usize) -> usize {
    let mut j = j.min(s.len());
    while !s.is_char_boundary(j) {
        j -= 1;
    }
    j.max(i)
}

fn mutate(r: &mut Rng, s: &str) -> String {
    let mut s = s.to_string();
    for _ in 0..r.range(0, 6) {
        let i = boundary(&s, r);
        let j = boundary(&s, r);
        let (i, j) = (i.min(j), i.max(j));
        match r.below(5) {
            0 => s.insert_str(i, &text(r, 3)),
            1 => {
                let e = clip(&s, i, j.min(i + 12));
                s.replace_range(i..e, "")
            }
            2 => {
                let t = text(r, 2);
                let e = clip(&s, i, j.min(i + 8));
                s.replace_range(i..e, &t)
            }
            3 => {
                // Move a line elsewhere.
                let mut lines: Vec<String> = s.split('\n').map(String::from).collect();
                if lines.len() > 2 {
                    let l = lines.remove(r.below(lines.len()));
                    lines.insert(r.below(lines.len() + 1), l);
                }
                s = lines.join("\n");
            }
            _ => {
                let piece = s[i..j].to_string();
                let k = boundary(&s, r);
                s.insert_str(k, &piece);
            }
        }
    }
    s
}

#[test]
fn random_texts() {
    let n: usize = std::env::var("WDIFF_FUZZ").ok().and_then(|v| v.parse().ok()).unwrap_or(20_000);
    let mut r = Rng(0xF022);
    let option_sets = [
        Options::EXACT,
        Options::default(),
        Options { ignore_line_breaks: true, ignore_space: false, ..Options::default() },
        Options { ignore_line_breaks: true, ..Options::default() },
        Options { ignore_number_format: true, ..Options::default() },
        Options { moves: false, chars: false, ..Options::EXACT },
    ];
    let mut hunks = 0usize;
    for case in 0..n {
        let la = r.range(0, 60);
        let a = text(&mut r, la);
        let lb = r.range(0, 60);
        let b = if r.chance(0.1) { text(&mut r, lb) } else { mutate(&mut r, &a) };
        for o in &option_sets {
            let d = diff(&a, &b, o);
            check(&a, &b, &d, o).unwrap_or_else(|e| panic!("case {case} {o:?}: {e}\nA: {a:?}\nB: {b:?}"));
            hunks += d.hunks.len();
            let _ = json::diff_json(&a, &b, &d);
        }
        for s in [&a, &b] {
            for lb in [false, true] {
                let t = tokens(s, lb);
                let mut covered = vec![false; s.len()];
                let mut end = 0;
                for (rg, k) in &t {
                    assert!(rg.start >= end && rg.start < rg.end, "{s:?}: token order");
                    end = rg.end;
                    let txt = &s[rg.clone()];
                    if *k == TokenKind::Para {
                        assert!(txt.chars().all(|c| c.is_whitespace() || c == '\u{200B}' || c == '\u{FEFF}'));
                    }
                    covered[rg.clone()].iter_mut().for_each(|c| *c = true);
                }
                for (i, c) in s.char_indices() {
                    let ws = c.is_whitespace() || matches!(c, '\u{200B}' | '\u{2060}' | '\u{FEFF}');
                    assert!(ws || covered[i], "{s:?}: {c:?} at {i} not in a token");
                }
            }
        }
    }
    println!(
        "fuzz: {n} random text pairs x {} option sets: no panic, structure and exactness kept ({hunks} hunks), tokens cover every visible character",
        option_sets.len()
    );
}
