//! Folding at every boundary: no physical line over 75 octets, no character
//! cut in two, and unfolding gives the line back. Every Hangul syllable is
//! tried at every one of the 75 offsets a fold can fall on.
use icskit::{MAX_OCTETS, fold, unfold};

fn check(line: &str) {
    let mut out = String::new();
    fold(&mut out, line);
    assert!(out.ends_with("\r\n"));
    let body = &out[..out.len() - 2];
    for (i, phys) in body.split("\r\n").enumerate() {
        assert!(phys.len() <= MAX_OCTETS, "physical line {i} has {} octets: {line:?}", phys.len());
        if i > 0 {
            assert!(phys.starts_with(' '), "continuation {i} does not start with a space");
            assert!(phys.len() > 1, "empty continuation line");
        }
        // Every physical line is UTF-8 on its own: `split` gave &str pieces,
        // so it is enough that no piece starts with a continuation byte.
        assert!(!phys.as_bytes().first().is_some_and(|b| (0x80..0xc0).contains(b)));
    }
    assert_eq!(unfold(&out), format!("{line}\r\n"), "unfold does not give the line back");
    // The reader sees one logical line, no split and no long line.
    let (lines, lay) = icskit::scan(out.as_bytes());
    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0].text, line);
    assert_eq!((lay.split.n, lay.long.n, lay.not_utf8.n), (0, 0, 0));
}

#[test]
fn every_hangul_syllable_at_every_offset() {
    let mut n = 0u64;
    for pad in 0..MAX_OCTETS {
        let prefix = format!("X:{}", "a".repeat(pad));
        for cp in 0xAC00u32..=0xD7A3 {
            let c = char::from_u32(cp).unwrap();
            // Enough of the syllable to cross two folds.
            let line: String = prefix.chars().chain(std::iter::repeat_n(c, 60)).collect();
            check(&line);
            n += 1;
        }
    }
    println!("fold: {n} lines (11,172 Hangul syllables x 75 offsets) fold within 75 octets and unfold exactly");
}

#[test]
fn every_character_width_at_every_offset() {
    let samples = ["a", "é", "가", "😀", "\u{1112}\u{1161}\u{11ab}", "👨\u{200d}👩\u{200d}👧", "\u{FEFF}", "\\,", "\t"];
    let mut n = 0u64;
    for pad in 0..=3 * MAX_OCTETS {
        for s in samples {
            for reps in [1usize, 25, 26, 80] {
                let line = format!("SUMMARY:{}{}", "b".repeat(pad), s.repeat(reps));
                check(&line);
                n += 1;
            }
        }
    }
    // Every scalar value once, in long lines.
    let all: Vec<char> = (0u32..=0x10FFFF).filter_map(char::from_u32).filter(|c| *c != '\r' && *c != '\n').collect();
    for chunk in all.chunks(997) {
        let line: String = "DESCRIPTION:".chars().chain(chunk.iter().copied()).collect();
        check(&line);
        n += 1;
    }
    println!("fold: {n} lines of 1- to 4-octet characters and every Unicode scalar value fold and unfold exactly");
}

#[test]
fn short_lines_are_not_folded() {
    for len in 0..=MAX_OCTETS {
        let line = "x".repeat(len);
        let mut out = String::new();
        fold(&mut out, &line);
        assert_eq!(out, format!("{line}\r\n"));
    }
}

#[test]
fn unfold_handles_every_line_break() {
    assert_eq!(unfold("A:b\r\n c\n d\r e\r\n\tf"), "A:bcdef");
    assert_eq!(unfold("A:b\r\nB:c"), "A:b\r\nB:c");
    assert_eq!(unfold(""), "");
}
