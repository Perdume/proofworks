//! `git config --type=color` cases: every value of up to three words from a
//! vocabulary that covers each rule of `color_parse_mem`, every value of up
//! to four bytes over the characters that matter to it, and random files.

use gitconfig::write::quote_value;

use super::{Case, Op, Rng, exhaustive_nth};

/// One word per rule: names (case), `bright`, `default`, `normal`, `reset`,
/// attributes (case-sensitive, `no`/`no-`), the number ranges, `+`, both
/// hex forms (`#rgb` is not a color in 2.43) and an invalid word.
pub const WORDS: [&[u8]; 24] = [
    b"red",
    b"RED",
    b"brightblue",
    b"Bright",
    b"default",
    b"normal",
    b"reset",
    b"bold",
    b"Bold",
    b"no-bold",
    b"nodim",
    b"no",
    b"strike",
    b"-1",
    b"-2",
    b"7",
    b"15",
    b"16",
    b"255",
    b"256",
    b"+3",
    b"#ff8000",
    b"#f80",
    b"x",
];

/// Bytes whose class matters: digits, signs, `#`, hex and non-hex letters,
/// and the three kinds of blank (git's `isspace` has SP and TAB, C's
/// `strtol` also skips VT).
pub const BYTES: &[u8] = b"019-+#af \t\x0b";

fn doc_with(value: &[u8]) -> Vec<u8> {
    let mut d = b"[c]\n\tk = ".to_vec();
    d.extend_from_slice(&quote_value(value));
    d.push(b'\n');
    d
}

fn get(doc: Vec<u8>, all: bool) -> Case {
    Case {
        doc: Some(doc),
        op: Op::Get {
            key: b"c.k".to_vec(),
            ty: Some("color"),
            all,
        },
    }
}

/// Number of values of up to three words.
pub fn words_len() -> usize {
    (0..=3).map(|n| WORDS.len().pow(n)).sum()
}

pub fn words_case(mut i: usize) -> Case {
    let mut n = 0;
    while i >= WORDS.len().pow(n) {
        i -= WORDS.len().pow(n);
        n += 1;
    }
    let mut words = Vec::new();
    for _ in 0..n {
        words.push(WORDS[i % WORDS.len()]);
        i /= WORDS.len();
    }
    get(doc_with(&words.join(&b' ')), false)
}

pub fn bytes_case(i: usize) -> Case {
    get(doc_with(&exhaustive_nth(BYTES, 4, i)), false)
}

fn token(r: &mut Rng) -> Vec<u8> {
    let flip = |r: &mut Rng, w: &[u8]| -> Vec<u8> {
        w.iter()
            .map(|&c| {
                if r.chance(30) {
                    c.to_ascii_uppercase()
                } else {
                    c
                }
            })
            .collect()
    };
    match r.below(20) {
        0..=5 => {
            let names: &[&[u8]] = &[
                b"black", b"red", b"green", b"yellow", b"blue", b"magenta", b"cyan", b"white",
                b"default", b"normal", b"reset",
            ];
            let mut w = Vec::new();
            if r.chance(30) {
                w.extend_from_slice(b"bright");
            }
            w.extend_from_slice(r.pick(names));
            flip(r, &w)
        }
        6..=12 => {
            let attrs: &[&[u8]] = &[
                b"bold", b"dim", b"italic", b"ul", b"blink", b"reverse", b"strike",
            ];
            let mut w = Vec::new();
            match r.below(4) {
                0 => w.extend_from_slice(b"no"),
                1 => w.extend_from_slice(b"no-"),
                _ => {}
            }
            w.extend_from_slice(r.pick(attrs));
            if r.chance(5) { flip(r, &w) } else { w }
        }
        13..=15 => {
            let n = if r.chance(85) {
                r.below(256) as i64
            } else {
                r.below(600) as i64 - 300
            };
            let mut w = Vec::new();
            if r.chance(10) {
                w.push(*r.pick(b"+\x0b"));
            }
            w.extend_from_slice(n.to_string().as_bytes());
            w
        }
        16 | 17 => {
            let len = if r.chance(80) {
                6
            } else {
                *r.pick(&[3usize, 5, 7])
            };
            let digits: &[u8] = if r.chance(85) {
                b"0123456789abcdefABCDEF"
            } else {
                b"0123456789abcdefABCDEFg"
            };
            let mut w = b"#".to_vec();
            for _ in 0..len {
                w.push(*r.pick(digits));
            }
            w
        }
        18 => {
            let junk: &[&[u8]] = &[
                b"brigh",
                b"bright",
                b"no-",
                b"0x10",
                b"1e2",
                b"#",
                b"-",
                b"+",
                b"bright7",
                b"bright-1",
                b"bright#fff",
                b"brightbright",
                b"-0",
                b"007",
                b"red\x0cbold",
                b"red\x0bbold",
                b"\xc2\xa0",
                b"#\xff\xff\xff",
                b"nobright",
                b"no-reset",
            ];
            r.pick(junk).to_vec()
        }
        _ => {
            let n = 1 + r.below(4);
            (0..n).map(|_| *r.pick(b"abdglnorstu-#0")).collect()
        }
    }
}

pub fn random_value(r: &mut Rng) -> Vec<u8> {
    let mut v = Vec::new();
    if r.chance(15) {
        v.extend_from_slice(r.pick(&[&b" "[..], b"\t", b"  "]));
    }
    let n = r.below(4);
    for i in 0..n {
        if i > 0 {
            v.extend_from_slice(r.pick(&[
                &b" "[..],
                b" ",
                b" ",
                b"\t",
                b"  ",
                b" \t",
                b"\n",
                b"\r",
            ]));
        }
        v.extend_from_slice(&token(r));
    }
    if r.chance(15) {
        v.extend_from_slice(r.pick(&[&b" "[..], b"\t"]));
    }
    v
}

/// Random files: one to four `c.k` values (some valueless), other keys,
/// sometimes a bad line after them, `--get` or `--get-all`.
pub fn random_case(r: &mut Rng) -> Case {
    let mut doc = b"[c]\n".to_vec();
    let n = 1 + r.below(4);
    for _ in 0..n {
        if r.chance(20) {
            doc.extend_from_slice(b"\tother = bold\n");
        }
        if r.chance(5) {
            doc.extend_from_slice(b"\tk\n");
        } else {
            doc.extend_from_slice(b"\tk = ");
            doc.extend_from_slice(&quote_value(&random_value(r)));
            doc.push(b'\n');
        }
    }
    if r.chance(5) {
        doc.extend_from_slice(b"\tbad = \"x\n");
    }
    get(doc, r.chance(30))
}
