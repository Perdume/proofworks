//! Windows file name rules.
use hanenc::winname::{Problem, Replacement, check, is_reserved, is_safe, sanitize};

#[test]
fn reserved_names() {
    for n in [
        "CON",
        "con",
        "Nul.txt",
        "nul.tar.gz",
        "COM1",
        "com9.log",
        "LPT¹",
        "COM³.x",
        "AUX ",
        "PRN .txt",
        "COM0",
        "lpt0",
    ] {
        assert!(is_reserved(n), "{n}");
    }
    for n in ["CONSOLE", "COM10", "LPT", "con_", "NULL.txt", "보고서.txt", "COM1a"] {
        assert!(!is_reserved(n), "{n}");
    }
}

#[test]
fn problems() {
    assert!(is_safe("2026년 1분기 보고서 (최종).xlsx"));
    let p: Vec<Problem> = check("a:b?.").into_iter().map(|i| i.problem).collect();
    assert_eq!(p, [Problem::ForbiddenChar(':'), Problem::ForbiddenChar('?'), Problem::TrailingDotOrSpace]);
    assert_eq!(check("x\u{1}y")[0].offset, Some(1));
    assert_eq!(check("")[0].problem, Problem::Empty);
    assert_eq!(check("..")[0].problem, Problem::DotName);
    let long = "가".repeat(256);
    assert_eq!(check(&long)[0].problem, Problem::TooLong(256));
}

#[test]
fn sanitize_rules() {
    assert_eq!(sanitize("견적서: 1/2 \"최종\"?.txt", Replacement::Underscore), "견적서_ 1_2 _최종__.txt");
    assert_eq!(sanitize("견적서: 1/2.txt", Replacement::FullWidth), "견적서： 1／2.txt");
    assert_eq!(sanitize("CON.txt", Replacement::Underscore), "_CON.txt");
    assert_eq!(sanitize("보고서. . ", Replacement::Underscore), "보고서");
    assert_eq!(sanitize("...", Replacement::Underscore), "_");
    let long = format!("{}.xlsx", "가".repeat(300));
    let s = sanitize(&long, Replacement::Underscore);
    assert!(is_safe(&s) && s.ends_with(".xlsx") && s.encode_utf16().count() == 255);
    for n in ["보고서.hwp", "a b.c", "x"] {
        assert_eq!(sanitize(n, Replacement::Underscore), n);
    }
}

#[test]
fn sanitize_is_always_safe() {
    let pool: Vec<char> = "a.가 :?*\"<>|/\\\u{1}CONLPT1¹".chars().collect();
    let mut x: u64 = 99;
    for _ in 0..50000 {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        let len = (x % 9) as usize;
        let s: String = (0..len).map(|i| pool[((x >> (i * 5)) % pool.len() as u64) as usize]).collect();
        for r in [Replacement::Underscore, Replacement::FullWidth] {
            let out = sanitize(&s, r);
            assert!(is_safe(&out), "{s:?} -> {out:?}");
            if is_safe(&s) {
                assert_eq!(out, s);
            }
        }
    }
    println!("winname: sanitize of 50000 random names is always safe and keeps safe names");
}
