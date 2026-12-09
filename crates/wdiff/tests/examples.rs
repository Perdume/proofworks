//! The probe that motivated the crate (research/nondev/probes3/p10_wdiff.py) and the examples
//! of the README.
mod common;

use common::{Rng, commas};
use wdiff::{Class, Kind, Options, apply, diff};

/// 300 clauses of a service contract; three edits: a period, an amount, a payment method.
fn p10() -> (String, String) {
    let mut r = Rng(2);
    let base: Vec<String> = (1..=300)
        .map(|i| {
            format!(
                "제{}조(대금) 갑은 을에게 용역 대금으로 금 {}원(부가세 별도)을 2026. {}. {}.까지 지급한다. 지급은 계좌 이체로 하며 세금계산서 발행일로부터 30일 이내로 한다.",
                i,
                commas(r.range(1, 98) as u64 * 100_000),
                r.range(1, 11),
                r.range(1, 27)
            )
        })
        .collect();
    let mut new = base.clone();
    new[41] = new[41].replace("30일", "60일");
    let s = new[150].find("금 ").unwrap() + "금 ".len();
    let e = s + new[150][s..].find('원').unwrap();
    new[150].replace_range(s..e, "9,900,000");
    new[222] = new[222].replace("계좌 이체로", "현금으로");
    (base.join("\n"), new.join("\n"))
}

#[test]
fn probe_p10() {
    let (a, b) = p10();
    let t = std::time::Instant::now();
    let d = diff(&a, &b, &Options::default());
    let ms = t.elapsed().as_secs_f64() * 1000.0;
    let got: Vec<(Class, usize, &str, &str)> = d
        .hunks
        .iter()
        .map(|h| (h.class, a[..h.a_range.start].matches('\n').count() + 1, &a[h.a_range.clone()], h.new.as_str()))
        .collect();
    assert_eq!(got.len(), 3, "{got:?}");
    assert_eq!(got[0], (Class::Period, 42, "30일", "60일"));
    assert_eq!(got[1].0, Class::Amount);
    assert_eq!(got[1].1, 151);
    assert!(got[1].2.ends_with('원') && got[1].3 == "9,900,000원", "{:?}", got[1]);
    assert_eq!(got[2], (Class::Text, 223, "계좌 이체로", "현금으로"));
    assert_eq!(apply(&a, &d), b);
    let lines_changed: usize = got.iter().map(|g| a.lines().nth(g.1 - 1).unwrap().chars().count()).sum();
    println!(
        "examples: p10 probe (300 clauses, {} chars): 3 hunks [{}], {} chars to re-read instead of {} for whole lines; {:.1} ms",
        d.a_chars,
        got.iter().map(|g| format!("{} {}: {} → {}", g.0.label_ko(), g.1, g.2, g.3)).collect::<Vec<_>>().join(" | "),
        d.a_changed_chars + d.b_changed_chars,
        lines_changed,
        ms
    );
}

#[test]
fn readme_examples() {
    // Spacing and number format.
    let a = "대금은 금 1,000,000원으로 하고, 계좌 이체로 지급한다.";
    let b = "대금은 금 1000000원으로 하고, 계좌이체로 지급한다.";
    let d = diff(a, b, &Options::default());
    assert_eq!(d.hunks.len(), 1);
    assert_eq!(d.hunks[0].class, Class::Format);
    assert_eq!(d.ignored_space, 1);
    let d = diff(a, b, &Options { ignore_number_format: true, ..Options::default() });
    assert!(d.is_empty());
    let d = diff(a, b, &Options::EXACT);
    assert_eq!(d.hunks.iter().map(|h| h.class).collect::<Vec<_>>(), [Class::Format, Class::Space]);
    assert_eq!(apply(a, &d), b);

    // A clause that moved and was renumbered.
    let a = "제1조(목적) 이 계약은 용역의 내용을 정한다.\n제2조(해지) 갑은 30일 전에 서면으로 통지하여 해지할 수 있다.\n제3조(대금) 대금은 금 5,000,000원으로 한다.\n제4조(기간) 계약 기간은 6개월로 한다.";
    let b = "제1조(목적) 이 계약은 용역의 내용을 정한다.\n제2조(대금) 대금은 금 5,000,000원으로 한다.\n제3조(기간) 계약 기간은 6개월로 한다.\n제4조(해지) 갑은 30일 전에 서면으로 통지하여 해지할 수 있다.";
    let d = diff(a, b, &Options::default());
    let moves: Vec<_> = d.hunks.iter().filter(|h| h.kind == Kind::Move).collect();
    assert_eq!(moves.len(), 2, "{:?}", d.hunks);
    assert_eq!(moves[0].class, Class::Clause);
    let p = &moves[0].parts[0];
    assert_eq!((&a[p.a_range.clone()], &b[p.b_range.clone()]), ("제2조", "제4조"));
    assert_eq!(apply(a, &diff(a, b, &Options::EXACT)), b);
    let s = d.stats();
    assert_eq!(s.moves, 1);
    println!("examples: README cases ok ({} changes in the moved-clause example)", s.changes);
}

#[test]
fn edges() {
    let o = Options::EXACT;
    for (a, b) in [
        ("", ""),
        ("", "가"),
        ("가", ""),
        ("   ", "\n\n"),
        ("가", "가"),
        ("\n가\n", "가"),
        ("가\r\n나", "가\n나"),
        ("가 나 다", "다 나 가"),
        ("1,000", "1,000.0"),
        ("①②③", "①③②"),
        ("👍🏽 좋아요", "👍🏿 좋아요"),
        ("e\u{301}", "\u{e9}"),
    ] {
        let d = diff(a, b, &o);
        assert_eq!(apply(a, &d), b, "{a:?} -> {b:?}: {:?}", d.hunks);
        let _ = wdiff::json::diff_json(a, b, &d);
    }
    assert!(diff("가 나", "가  나", &Options::default()).is_empty());
    assert!(diff("가\r\n나", "가\n나", &Options::default()).is_empty());
}
