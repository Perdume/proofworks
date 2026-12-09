//! Region gate: every spelling in tests/data/regions.tsv (made from the
//! official 법정동코드 list by research/kanon/mk_spellings.py) reads as the
//! 시군구 and 시도 it names, and the values that must not be guessed stay
//! unread.
use kanon::Hierarchy;

#[test]
fn spellings() {
    let text = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/data/regions.tsv"
    ))
    .unwrap();
    let h = Hierarchy::Region;
    let (mut known, mut unread, mut bad) = (0, 0, Vec::new());
    for line in text.lines() {
        let f: Vec<&str> = line.split('\t').collect();
        let want0 = (f[1] != "-").then_some(f[1]);
        let want1 = (f[2] != "-").then_some(f[2]);
        let got0 = h.generalize(f[0], 0);
        let got1 = h.generalize(f[0], 1);
        if got0.as_deref() != want0 || got1.as_deref() != want1 {
            bad.push(format!(
                "{:?}: got {:?} / {:?}, want {:?} / {:?}",
                f[0], got0, got1, want0, want1
            ));
        }
        if want0.is_some() {
            known += 1
        } else {
            unread += 1
        }
    }
    assert!(
        bad.is_empty(),
        "{} of {} spellings misread:\n{}",
        bad.len(),
        known + unread,
        bad.join("\n")
    );
    assert!(known >= 200);
    println!(
        "regions: {known} spellings read as their 시군구 (official 법정동코드 {}), {unread} left unread as they must be",
        kanon::REGION_SOURCE
    );
}

#[test]
fn table() {
    // 230 units: 시, 군, 자치구 (일반구 folded), 세종 one unit
    let all: Vec<_> = kanon::sigungu().collect();
    assert_eq!(all.len(), 230);
    assert!(
        all.iter()
            .any(|&(c, s, n)| c == 12300 && s == "전남광주통합특별시" && n == "북구")
    );
    assert!(all.iter().any(|&(c, _, n)| c == 28290 && n == "검단구"));
    assert!(
        all.iter()
            .all(|&(c, s, _)| !s.is_empty() && (11000..53000).contains(&c))
    );
}
