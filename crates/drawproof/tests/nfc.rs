//! NFC against Python's unicodedata (15.1.0) on 100,000 random strings, plus the clean form.
mod common;
use common::*;
use drawproof::{clean, hex, is_clean_line, is_nfc, nfc};

#[test]
fn unicodedata_100k() {
    let want = corpus("tests/data/nfc-100k.txt", "nfc");
    let got = blocks(
        nfc_inputs(100_000, 1).map(|s| {
            let mut v = nfc(&s).into_bytes();
            v.push(0xFF);
            v
        }),
        1000,
    );
    assert_eq!(want.len(), got.len());
    for (b, (w, g)) in want.iter().zip(&got).enumerate() {
        assert_eq!(hex(w), hex(g), "block {b}: NFC differs from unicodedata");
    }
    println!("nfc: 100,000 random strings equal to Python unicodedata {}", drawproof::nfc::UNICODE_VERSION);
}

#[test]
fn nfc_is_idempotent_and_clean_is_clean() {
    let mut n = 0;
    for s in nfc_inputs(20_000, 3) {
        let once = nfc(&s);
        assert_eq!(nfc(&once), once);
        assert!(is_nfc(&once));
        if let Ok(c) = clean(&s) {
            assert!(is_nfc(&c), "{s:?}");
            assert_eq!(clean(&c).unwrap(), c);
            if !c.is_empty() && c.len() <= 1000 {
                assert!(is_clean_line(&c), "{c:?}");
            }
            n += 1;
        }
    }
    println!("nfc: idempotent; clean(x) is NFC, clean and a fixed point ({n} strings)");
}

#[test]
fn korean_examples() {
    assert_eq!(nfc("\u{1112}\u{1169}\u{11BC}\u{1100}\u{1175}\u{11AF}\u{1103}\u{1169}\u{11BC}"), "홍길동");
    assert_eq!(clean("\u{FEFF}  김 \t 민수\u{3000}").unwrap(), "\u{FEFF} 김 민수");
    assert_eq!(clean("  김\u{A0}\u{A0}민수  ").unwrap(), "김 민수");
    assert!(clean("김\u{7}민수").is_err());
    assert!(!is_clean_line(" 김민수"));
    assert!(!is_clean_line("김  민수"));
    assert!(!is_clean_line("김\t민수"));
    assert!(is_clean_line("김 민수"));
}
