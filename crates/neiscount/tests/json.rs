//! The JSON the CLI and the app read: offsets in bytes, characters and UTF-16 code units
//! (JavaScript string indices).

use neiscount::{Level, RuleSet, check, json};

#[test]
fn finding_offsets() {
    let set = RuleSet::builtin(2026, Level::High).unwrap();
    // The emoji is 4 bytes, 1 character and 2 UTF-16 units; 토익 starts after it and a space.
    let text = "😀 토익 점수와\t\"서울대\" 진학 희망.";
    let found = check(text, &set);
    let all = json::findings(text, &found);
    assert_eq!(found.len(), 2, "{all}");
    assert!(
        all.starts_with(
            r#"[{"start":5,"end":11,"char_start":2,"char_end":4,"utf16_start":3,"utf16_end":5,"text":"토익""#
        ),
        "{all}"
    );
    assert!(
        all.contains(
            r#"{"start":23,"end":32,"char_start":10,"char_end":13,"utf16_start":11,"utf16_end":14,"text":"서울대""#
        ),
        "{all}"
    );
    // The array is the findings one by one.
    let one_by_one: Vec<String> = found.iter().map(|f| json::finding(text, f)).collect();
    assert_eq!(all, format!("[{}]", one_by_one.join(",")));
    // Offsets agree with what a JavaScript host would slice.
    let utf16: Vec<u16> = text.encode_utf16().collect();
    assert_eq!(String::from_utf16(&utf16[11..14]).unwrap(), "서울대");
    // Out-of-order input still gets the right offsets.
    let reversed: Vec<_> = found.iter().rev().cloned().collect();
    let r = json::findings(text, &reversed);
    assert!(r.starts_with(r#"[{"start":23,"end":32,"char_start":10,"char_end":13,"utf16_start":11"#), "{r}");
    assert_eq!(json::findings(text, &[]), "[]");
    println!("json: byte, character and UTF-16 offsets");
}
