//! NormalizationTest-17.0.0: the committed lines (every part but Part 1), or the whole file
//! from $HANENC_DATA (`make verify-full`), including the Part 1 rule that every scalar value
//! not listed normalizes to itself.
use hanenc::normalize::{is_nfc, is_nfd, nfc, nfd, nfkc, nfkd};

fn field(f: &str) -> String {
    f.split_whitespace().map(|h| char::from_u32(u32::from_str_radix(h, 16).unwrap()).unwrap()).collect()
}

fn run(text: &str) -> (usize, Vec<u32>) {
    let mut lines = 0;
    let mut part1 = Vec::new();
    let mut part = "";
    for line in text.lines() {
        if line.starts_with('@') {
            part = line.split_whitespace().next().unwrap();
            continue;
        }
        let line = line.split('#').next().unwrap().trim();
        if line.is_empty() {
            continue;
        }
        let f: Vec<String> = line.split(';').take(5).map(field).collect();
        let (c1, c2, c3, c4, c5) = (&f[0], &f[1], &f[2], &f[3], &f[4]);
        for (x, name) in [(c1, "c1"), (c2, "c2"), (c3, "c3")] {
            assert_eq!(&nfc(x), c2, "NFC({name}) on {line}");
            assert_eq!(&nfd(x), c3, "NFD({name}) on {line}");
        }
        for (x, name) in [(c4, "c4"), (c5, "c5")] {
            assert_eq!(&nfc(x), c4, "NFC({name}) on {line}");
            assert_eq!(&nfd(x), c5, "NFD({name}) on {line}");
        }
        for x in [c1, c2, c3, c4, c5] {
            assert_eq!(&nfkc(x), c4, "NFKC on {line}");
            assert_eq!(&nfkd(x), c5, "NFKD on {line}");
        }
        assert!(is_nfc(c2) && is_nfc(c4) && is_nfd(c3) && is_nfd(c5), "is_nf* on {line}");
        assert_eq!(is_nfc(c1), c1 == c2, "is_nfc(c1) on {line}");
        if part == "@Part1" {
            let mut cs = c1.chars();
            if let (Some(c), None) = (cs.next(), cs.next()) {
                part1.push(c as u32);
            }
        }
        lines += 1;
    }
    (lines, part1)
}

#[test]
fn normalization_test_committed_parts() {
    let (lines, _) = run(include_str!("data/NormalizationTest-17.0.0-no-part1.txt"));
    assert_eq!(lines, 2948);
    println!("normalization: NormalizationTest-17.0.0 parts 0, 2-5: {lines} lines pass");
}

#[test]
fn normalization_test_full_file() {
    let Ok(dir) = std::env::var("HANENC_DATA") else {
        println!("normalization: full NormalizationTest skipped (set HANENC_DATA; make verify-full)");
        return;
    };
    let text = std::fs::read_to_string(format!("{dir}/NormalizationTest.txt")).unwrap();
    let (lines, mut part1) = run(&text);
    part1.sort();
    let mut buf = [0u8; 4];
    let mut identity = 0;
    for c in (0u32..0x110000).filter_map(char::from_u32) {
        if part1.binary_search(&(c as u32)).is_err() {
            let s = c.encode_utf8(&mut buf);
            assert!(
                nfc(s) == *s && nfd(s) == *s && nfkc(s) == *s && nfkd(s) == *s,
                "U+{:04X} not listed but changes",
                c as u32
            );
            identity += 1;
        }
    }
    println!(
        "normalization: full NormalizationTest-17.0.0: {lines} lines pass; {identity} unlisted scalars are invariant"
    );
}

#[test]
fn mac_hangul_file_names() {
    // macOS writes names decomposed; NFC puts them back.
    let mac = "\u{1112}\u{1161}\u{11AB}\u{1100}\u{1173}\u{11AF} \u{1107}\u{1169}\u{1100}\u{1169}\u{1109}\u{1165}.hwp";
    assert_eq!(nfc(mac), "한글 보고서.hwp");
    assert_eq!(nfd("한글 보고서.hwp"), mac);
    assert!(!is_nfc(mac) && is_nfc("한글 보고서.hwp"));
    assert_eq!(nfkc("０１０－１２３４　⑳ ﬁ ㈜"), "010-1234 20 fi (주)");
}
