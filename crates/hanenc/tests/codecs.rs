//! UTF-8, UTF-16, CP949 encoder fallbacks and what they report.
mod common;
use common::Rng;
use hanenc::cp949::{self, Fallback};
use hanenc::{utf8, utf16};

#[test]
fn utf8_lossy_matches_std() {
    let mut rng = Rng(0x5eed);
    for _ in 0..20000 {
        let len = rng.below(12);
        let alphabet = [0x41u8, 0xC3, 0xA9, 0xED, 0x95, 0x9C, 0xF0, 0x9F, 0x98, 0x80, 0xFF, 0x80, 0xE0, 0x0A];
        let bytes: Vec<u8> = (0..len).map(|_| alphabet[rng.below(alphabet.len())]).collect();
        let d = utf8::decode(&bytes);
        assert_eq!(d.text, String::from_utf8_lossy(&bytes), "{bytes:02X?}");
        assert_eq!(d.errors, d.text.matches('\u{FFFD}').count());
    }
    println!("codecs: utf-8 lossy decoding equals std on 20000 random inputs");
}

#[test]
fn utf16_round_trip_and_errors() {
    let s = "주문번호,받는분\r\n2026,김민준 😀\n";
    for e in [utf16::Endian::Little, utf16::Endian::Big] {
        let b = utf16::encode(s, e, false);
        assert_eq!(utf16::decode(&b, e).text, s);
    }
    assert_eq!(utf16::encode("A", utf16::Endian::Little, true), b"\xFF\xFEA\x00");
    // lone surrogates and an odd trailing byte
    let d = utf16::decode(b"\x00\xD8A\x00\x00\xDC\x41", utf16::Endian::Little);
    assert_eq!(d.text, "\u{FFFD}A\u{FFFD}\u{FFFD}");
    assert_eq!((d.errors, d.first_error), (3, Some(0)));
}

#[test]
fn cp949_decode_whatwg_error_handling() {
    // a lead byte followed by ASCII: U+FFFD, then the ASCII byte is read again
    assert_eq!(cp949::decode(b"\x81,").text, "\u{FFFD},");
    // lead + non-ASCII trail that is not a code: both bytes consumed
    assert_eq!(cp949::decode(b"\xC9\xA1x").text, "\u{FFFD}x");
    // 0x80 and 0xFF are never valid; a lead at the end is an error
    let d = cp949::decode(b"\x80\xFFA\xB0");
    assert_eq!(d.text, "\u{FFFD}\u{FFFD}A\u{FFFD}");
    assert_eq!((d.errors, d.first_error), (3, Some(0)));
    assert_eq!(cp949::decode(b"\xB0\xA1\x8C\x63").text, "가똠");
    assert_eq!(cp949::decode_strict(b"ok\xB0"), Err(2));
}

fn enc(s: &str, f: Fallback) -> (String, Vec<(usize, String, String)>) {
    let e = cp949::encode(s, f);
    let back = cp949::decode(&e.bytes);
    assert_eq!(back.errors, 0);
    (back.text, e.unmappable.into_iter().map(|u| (u.offset, u.text, u.replacement)).collect())
}

#[test]
fn cp949_fallbacks_report_everything() {
    let s = "확인✔︎ 배송—빠름 • 😀 ⑳ café 똠";
    let (q, list) = enc(s, Fallback::Question);
    assert_eq!(q, "확인? 배송?빠름 ? ? ? caf? 똠");
    let texts: Vec<&str> = list.iter().map(|(_, t, _)| t.as_str()).collect();
    assert_eq!(texts, ["✔︎", "—", "•", "😀", "⑳", "é"]);
    for (off, t, _) in &list {
        assert!(s[*off..].starts_with(t.as_str()));
    }
    let (sim, _) = enc(s, Fallback::Similar);
    assert_eq!(sim, "확인√ 배송-빠름 · ? 20 cafe 똠");
    let (drop, _) = enc(s, Fallback::Drop);
    assert_eq!(drop, "확인 배송빠름   ⑳ caf 똠".replace('⑳', ""));
    let (ncr, _) = enc("A😀", Fallback::NumericRef);
    assert_eq!(ncr, "A&#128512;");
}

#[test]
fn cp949_similar_composes_mac_hangul() {
    // NFD Hangul (as macOS writes) is not in CP949 jamo by jamo, but composes.
    let mac = "\u{1112}\u{1161}\u{11AB}\u{1100}\u{1173}\u{11AF}";
    let (out, list) = enc(mac, Fallback::Similar);
    assert_eq!(out, "한글");
    assert_eq!(list.len(), 2);
    // Combining marks on an encodable base are handled with their base.
    let (out, list) = enc("e\u{301}x", Fallback::Similar);
    assert_eq!((out.as_str(), list.len()), ("ex", 1));
    // Compatibility ideographs that CP949 holds stay as they are (no NFC on encodable text).
    let (out, list) = enc("\u{F900}", Fallback::Similar);
    assert_eq!((out.as_str(), list.len()), ("\u{F900}", 0));
}

#[test]
fn cp949_unmappable_listing() {
    assert!(cp949::unmappable("주문 2026-12-09, 김민준").is_empty());
    assert_eq!(cp949::unmappable("a😀b👍🏽c"), vec![(1, "😀"), (6, "👍🏽")]);
    assert_eq!(cp949::unmappable("👨‍👩‍👧"), vec![(0, "👨‍👩‍👧")]);
    assert!(cp949::is_ksx1001('가') && !cp949::is_ksx1001('똠') && cp949::can_encode('똠'));
}

#[test]
fn cp949_encode_random_text_round_trips() {
    let mut rng = Rng(42);
    let pool: Vec<char> = "가나다똠햏뷁ABC,\"\n 0123①㈜￦·—😀é\u{301}\u{1100}\u{1161}".chars().collect();
    for _ in 0..20000 {
        let s: String = (0..rng.below(10)).map(|_| pool[rng.below(pool.len())]).collect();
        let e = cp949::encode(&s, Fallback::Question);
        let back = cp949::decode(&e.bytes).text;
        if e.unmappable.is_empty() {
            assert_eq!(back, s);
        }
        let mut rebuilt = String::new();
        let mut at = 0;
        for u in &e.unmappable {
            rebuilt.push_str(&s[at..u.offset]);
            rebuilt.push('?');
            at = u.offset + u.text.len();
        }
        rebuilt.push_str(&s[at..]);
        assert_eq!(back, rebuilt, "{s:?}");
    }
    println!("codecs: cp949 encode of 20000 random strings: reported runs account for every change");
}
