//! NFC against the official NormalizationTest.txt (Unicode 18.0.0):
//! c2 == NFC(c1) == NFC(c2) == NFC(c3), c4 == NFC(c4) == NFC(c5).
use idnaguard::nfc::{is_nfc, nfc};

fn unesc(s: &str) -> String {
    let mut out = String::new();
    let mut it = s.char_indices().peekable();
    while let Some((i, c)) = it.next() {
        if c == '\\' && s[i..].starts_with("\\u{") {
            let end = s[i..].find('}').unwrap() + i;
            out.push(char::from_u32(u32::from_str_radix(&s[i + 3..end], 16).unwrap()).unwrap());
            while let Some(&(j, _)) = it.peek() {
                if j > end {
                    break;
                }
                it.next();
            }
        } else {
            out.push(c);
        }
    }
    out
}

#[test]
fn normalization_test_nfc_columns() {
    let mut n = 0;
    let mut listed = std::collections::HashSet::new();
    for line in include_str!("data/NormalizationTest-nfc.txt").lines() {
        if line.starts_with('#') {
            continue;
        }
        let c: Vec<String> = line.split(';').map(unesc).collect();
        assert_eq!(c.len(), 5, "{line}");
        for x in [&c[0], &c[1], &c[2]] {
            assert_eq!(nfc(x), c[1], "NFC({x:?}) in {line}");
        }
        for x in [&c[3], &c[4]] {
            assert_eq!(nfc(x), c[3], "NFC({x:?}) in {line}");
        }
        assert!(is_nfc(&c[1]) && is_nfc(&c[3]));
        if c[0].chars().count() == 1 {
            listed.insert(c[0].chars().next().unwrap());
        }
        n += 1;
    }
    assert!(n > 20_000, "{n} lines");
    // Part 1 rule: every code point not listed is unchanged by NFC.
    let mut unlisted = 0;
    for cp in 0..0x110000u32 {
        let Some(ch) = char::from_u32(cp) else {
            continue;
        };
        if listed.contains(&ch) {
            continue;
        }
        let s = ch.to_string();
        assert_eq!(nfc(&s), s, "U+{cp:04X} not listed but changed by NFC");
        unlisted += 1;
    }
    assert!(unlisted > 1_000_000);
}
