//! Amount reading: shared vectors (agreed with hangulkit), every power-of-ten
//! boundary up to 10^19, 100,000 random amounts against an independent oracle,
//! and the round trip through the lenient reader.
mod common;

use common::Rng;
use gongmun::{amount_hangul, amount_text, parse_hangul_amount};

/// Independent oracle: walks the decimal string from the left, one digit at a
/// time, instead of splitting into 4-digit groups arithmetically.
fn oracle(n: u64) -> String {
    if n == 0 {
        return "영".into();
    }
    let digits = ["", "일", "이", "삼", "사", "오", "육", "칠", "팔", "구"];
    let small = ["", "십", "백", "천"];
    let big = ["", "만", "억", "조", "경"];
    let s = n.to_string();
    let len = s.len();
    let mut out = String::new();
    let mut group_nonzero = false;
    for (k, ch) in s.chars().enumerate() {
        let pos = len - 1 - k; // power of ten
        let d = ch.to_digit(10).unwrap() as usize;
        if d != 0 {
            out.push_str(digits[d]);
            out.push_str(small[pos % 4]);
            group_nonzero = true;
        }
        if pos % 4 == 0 {
            if group_nonzero {
                out.push_str(big[pos / 4]);
            }
            group_nonzero = false;
        }
    }
    out
}

fn vectors(path: &str) -> Vec<(u128, String)> {
    let data = std::fs::read_to_string(path).unwrap_or_default();
    data.lines()
        .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
        .map(|l| {
            let mut f = l.split('\t');
            let n: u128 = f.next().unwrap().trim().parse().unwrap();
            (n, f.next().unwrap().trim().to_string())
        })
        .collect()
}

#[test]
fn shared_vectors() {
    let here = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/amount_gongmun.tsv");
    let mine = vectors(here);
    assert!(mine.len() >= 20);
    for (n, want) in &mine {
        let n = u64::try_from(*n).unwrap();
        assert_eq!(amount_hangul(n), *want, "{n}");
    }
    // hangulkit's copy, once that crate is in the workspace
    let theirs_path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../hangulkit/tests/data/amount_gongmun.tsv"
    );
    let theirs = vectors(theirs_path);
    let mut cross = 0;
    for (n, want) in &theirs {
        if let Ok(n) = u64::try_from(*n) {
            assert_eq!(amount_hangul(n), *want, "hangulkit vector {n}");
            cross += 1;
        }
    }
    println!(
        "amount: {} shared vectors match; hangulkit vectors: {}",
        mine.len(),
        if theirs.is_empty() {
            String::from("not in this checkout yet")
        } else {
            format!("{cross} match")
        }
    );
}

#[test]
fn boundaries_and_random() {
    let mut checked = 0u64;
    let mut values: Vec<u64> = Vec::new();
    let mut p: u64 = 1;
    for _ in 0..=19 {
        values.extend([
            p.saturating_sub(1),
            p,
            p.saturating_add(1),
            p.saturating_mul(2) - 1,
        ]);
        // 10^k with every digit pattern 1..9 in the top place
        for d in 1..=9u64 {
            if let Some(v) = p.checked_mul(d) {
                values.push(v);
            }
        }
        match p.checked_mul(10) {
            Some(n) => p = n,
            None => break,
        }
    }
    values.extend([
        u64::MAX,
        u64::MAX - 1,
        10u64.pow(16) - 1,
        10u64.pow(16),
        10u64.pow(16) + 1,
    ]);
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    for _ in 0..100_000 {
        // spread over every magnitude, with zero-heavy digits
        let len = 1 + rng.below(20) as u32;
        let mut v: u64 = 0;
        for _ in 0..len {
            let d = if rng.below(3) == 0 { 0 } else { rng.below(10) };
            v = v.saturating_mul(10).saturating_add(d);
        }
        values.push(v);
    }
    for &v in &values {
        let h = amount_hangul(v);
        assert_eq!(h, oracle(v), "{v}");
        assert_eq!(
            parse_hangul_amount(&h),
            Some(u128::from(v)),
            "round trip {v}: {h}"
        );
        assert_eq!(
            parse_hangul_amount(&format!("금{h}원")),
            Some(u128::from(v))
        );
        assert!(!h.contains(' '));
        assert_eq!(v == 0, h.contains('영'));
        checked += 1;
    }
    assert_eq!(
        amount_text(113_560),
        "금113,560원(금일십일만삼천오백육십원)"
    );
    assert_eq!(amount_text(100_000), "금100,000원(금일십만원)");
    println!(
        "amount: {checked} values (every 10^k boundary to 10^19, u64::MAX, 100,000 random) match the oracle and read back"
    );
}

#[test]
fn lenient_reader() {
    for (s, v) in [
        ("금일십일만삼천오백육십원", 113_560u128),
        ("십일만 삼천오백육십", 113_560),
        ("일만원정", 10_000),
        ("만", 10_000),
        ("일억일만", 100_010_000),
        ("영", 0),
    ] {
        assert_eq!(parse_hangul_amount(s), Some(v), "{s}");
    }
    for s in [
        "",
        "금원",
        "일일",
        "백십천",
        "만억",
        "abc",
        "일십일만삼천오백육십달러",
    ] {
        assert_eq!(parse_hangul_amount(s), None, "{s}");
    }
}
