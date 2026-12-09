//! Byte counts by character kind under both newline settings, a counting identity on random
//! text, and trim_to's guarantees.

mod common;

use common::{Rng, text};
use neiscount::{Boundary, ByteRules, count, trim_to};

/// (text, bytes with Enter = 1, bytes with Enter = 2, what it is)
const KINDS: &[(&str, usize, usize, &str)] = &[
    ("가", 3, 3, "Hangul syllable: 3 (guide)"),
    ("힣", 3, 3, "last Hangul syllable"),
    ("a", 1, 1, "ASCII letter: 1 (guide)"),
    ("Z", 1, 1, "ASCII capital"),
    ("7", 1, 1, "digit: 1 (guide)"),
    (" ", 1, 1, "space"),
    (".", 1, 1, "ASCII punctuation"),
    ("\n", 1, 2, "Enter (LF): 1 (guide)"),
    ("\r\n", 1, 2, "Enter (CRLF) counts once"),
    ("\r", 1, 2, "old Mac line end"),
    ("\n\n", 2, 4, "empty line"),
    ("\t", 1, 1, "tab (UTF-8)"),
    ("·", 2, 2, "middle dot U+00B7 (UTF-8 2)"),
    ("ㆍ", 3, 3, "Hangul araea used as a middle dot"),
    ("※", 3, 3, "reference mark"),
    ("Ａ", 3, 3, "full-width letter"),
    ("（", 3, 3, "full-width parenthesis"),
    ("ㄱ", 3, 3, "compatibility jamo"),
    ("學", 3, 3, "Hanja"),
    ("é", 2, 2, "Latin-1 letter"),
    ("😀", 4, 4, "emoji"),
    ("👨\u{200d}👩\u{200d}👧", 18, 18, "family emoji: 3 emoji + 2 zero-width joiners"),
    ("\u{1112}\u{1161}\u{11ab}", 9, 9, "decomposed 한 (macOS paste): three jamo"),
    ("세특 1,500바이트.\n", 23, 24, "mixed"),
];

#[test]
fn bytes_by_character_kind() {
    for &(t, one, two, what) in KINDS {
        assert_eq!(count(t, &ByteRules::OFFICIAL).bytes, one, "{what}: {t:?}");
        assert_eq!(count(t, &ByteRules::NEWLINE_2).bytes, two, "{what}: {t:?} (Enter = 2)");
    }
    // Calculators that charge every non-ASCII BMP character 3 bytes and UTF-16 units 3 each.
    let wide = ByteRules { newline: 2, two_byte: 3, astral: 6 };
    assert_eq!(count("·é😀\n", &wide).bytes, 3 + 3 + 6 + 2);
    let c = count("가·\n😀", &ByteRules::OFFICIAL);
    assert_eq!((c.chars, c.lines, c.unspecified), (4, 2, 2));
    println!("documented: {} character kinds, Enter = 1 and Enter = 2", KINDS.len());
}

#[test]
fn counting_identity_on_random_text() {
    let mut rng = Rng::new(7);
    for _ in 0..20_000 {
        let t = text(&mut rng, 40);
        let crlf = t.matches("\r\n").count();
        let breaks = t.matches('\n').count() + t.matches('\r').count() - crlf;
        for nl in [1usize, 2] {
            let rules = ByteRules { newline: nl as u32, ..ByteRules::OFFICIAL };
            // UTF-8 length with each line break (\r\n, \n, \r) replaced by `nl` bytes.
            let utf8 = t.len() - (crlf * 2 + (breaks - crlf)) + breaks * nl;
            let c = count(&t, &rules);
            assert_eq!(c.bytes, utf8, "{t:?}");
            assert_eq!(c.chars, t.chars().count() - crlf);
            assert_eq!(c.lines, if t.is_empty() { 0 } else { breaks + 1 });
        }
    }
}

#[test]
fn trim_to_guarantees() {
    let mut rng = Rng::new(11);
    let rules = ByteRules::OFFICIAL;
    let mut kinds = [0usize; 4];
    for _ in 0..20_000 {
        let t = text(&mut rng, 30);
        let limit = rng.below(80);
        let x = trim_to(&t, limit, &rules);
        assert!(t.is_char_boundary(x.cut) && t.is_char_boundary(x.hard), "{t:?}");
        assert_eq!(x.total, count(&t, &rules).bytes);
        assert_eq!(x.kept, count(&t[..x.cut], &rules).bytes);
        assert!(!(t[..x.cut].ends_with('\r') && t[x.cut..].starts_with('\n')), "cut inside CRLF: {t:?}");
        match x.boundary {
            Boundary::Whole => {
                assert!(x.total <= limit);
                assert_eq!(x.cut, t.len());
            }
            _ => {
                assert!(x.total > limit);
                assert!(x.kept <= limit, "{t:?} {limit}: kept {}", x.kept);
                assert!(count(&t[..x.hard], &rules).bytes <= limit);
                // The hard cut is the longest prefix that fits.
                let next = t[x.hard..].chars().next().unwrap();
                let step = if t[x.hard..].starts_with("\r\n") { 2 } else { next.len_utf8() };
                assert!(count(&t[..x.hard + step], &rules).bytes > limit, "{t:?} {limit}");
                assert!(x.cut <= x.hard);
                assert!(!t[..x.cut].ends_with(char::is_whitespace));
            }
        }
        if x.boundary == Boundary::Sentence {
            let kept = &t[..x.cut];
            let last = kept.chars().last().unwrap();
            assert!(
                matches!(
                    last,
                    '.' | '!'
                        | '?'
                        | '。'
                        | '！'
                        | '？'
                        | '…'
                        | '．'
                        | ')'
                        | ']'
                        | '}'
                        | '"'
                        | '\''
                        | '”'
                        | '’'
                        | '」'
                        | '』'
                        | '）'
                        | '］'
                        | '〉'
                        | '》'
                ) || t[x.cut..].trim_start_matches([' ', '\t']).starts_with(['\n', '\r']),
                "sentence cut not after a sentence end: {kept:?} | {:?}",
                &t[x.cut..]
            );
        }
        kinds[x.boundary as usize] += 1;
    }
    println!(
        "trim: 20,000 random cuts (whole {}, sentence {}, word {}, char {})",
        kinds[0], kinds[1], kinds[2], kinds[3]
    );
}

#[test]
fn trim_examples() {
    let r = ByteRules::OFFICIAL;
    let t = "수학적 모델링에 관심이 많음. 실생활 문제를 함수로 표현하여 해결함. 탐구 보고서를 작성함.";
    let x = trim_to(t, 100, &r);
    assert_eq!(
        (x.boundary, &t[..x.cut]),
        (Boundary::Sentence, "수학적 모델링에 관심이 많음. 실생활 문제를 함수로 표현하여 해결함.")
    );
    let x = trim_to("“좋은 질문이다.” 라고 말함. 끝", 30, &r);
    assert_eq!(&"“좋은 질문이다.” 라고 말함. 끝"[..x.cut], "“좋은 질문이다.”");
    let x = trim_to("첫 줄\n둘째 줄은 길다", 12, &r);
    assert_eq!((x.boundary, x.cut), (Boundary::Sentence, "첫 줄".len()));
    let x = trim_to("", 0, &r);
    assert_eq!((x.boundary, x.cut, x.kept), (Boundary::Whole, 0, 0));
}
