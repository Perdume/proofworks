//! revision_diff: the same opcodes as CPython's difflib (recorded), byte
//! ranges on char boundaries, and time on long texts.
mod common;
use common::*;
use maskcheck::*;
use std::time::Instant;

fn tag(t: OpTag) -> &'static str {
    match t {
        OpTag::Equal => "equal",
        OpTag::Replace => "replace",
        OpTag::Delete => "delete",
        OpTag::Insert => "insert",
    }
}

#[test]
fn difflib_oracle() {
    let path = std::env::var("MASKCHECK_DIFFLIB")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|_| data("difflib.jsonl"));
    let text = std::fs::read_to_string(&path).unwrap();
    let mut n = 0;
    for line in text.lines() {
        let j = json(line);
        let (a, b) = (j.get("a").str(), j.get("b").str());
        let want: Vec<String> = j
            .get("ops")
            .arr()
            .iter()
            .map(|o| {
                let o = o.arr();
                format!(
                    "{} {} {} {} {}",
                    o[0].str(),
                    o[1].num(),
                    o[2].num(),
                    o[3].num(),
                    o[4].num()
                )
            })
            .collect();
        let got: Vec<String> = char_opcodes(a, b)
            .iter()
            .map(|o| format!("{} {} {} {} {}", tag(o.tag), o.i1, o.i2, o.j1, o.j2))
            .collect();
        assert_eq!(got, want, "a={a:?} b={b:?}");
        for r in revision_diff(a, b) {
            assert!(a.is_char_boundary(r.start) && a.is_char_boundary(r.end) && r.start < r.end);
            assert!(
                a[r].chars()
                    .any(|c| !c.is_whitespace() && !('\u{1c}'..='\u{1f}').contains(&c))
            );
        }
        n += 1;
    }
    println!(
        "difflib: {n}/{n} pairs give CPython's SequenceMatcher(autojunk=False) opcodes ({})",
        path.display()
    );
}

#[test]
fn long_texts() {
    // a 40,000-character page text with a 7-digit number removed in the middle
    let mut s = String::new();
    let mut x = 7u64;
    while s.chars().count() < 40_000 {
        x = x.wrapping_mul(6364136223846793005).wrapping_add(1);
        s.push_str(
            [
                "주민등록번호 ",
                "서울 ",
                "홍길동 ",
                "2026. 3. 5 ",
                "a ",
                "\n",
            ][(x >> 40) as usize % 6],
        );
    }
    let mid = s.char_indices().nth(20_000).unwrap().0;
    let old = format!("{}RRN 900101-1234567 {}", &s[..mid], &s[mid..]);
    let new = format!("{}RRN 900101- {}", &s[..mid], &s[mid..]);
    let t = Instant::now();
    let f = old_revision_finding(&old, &new).unwrap();
    let ms = t.elapsed().as_secs_f64() * 1000.0;
    assert_eq!(f.glyphs, 7);
    assert!(ms < 5000.0, "{ms} ms");
    println!("long: 40,000-char revision diff in {ms:.0} ms, 7 removed chars found");
}
