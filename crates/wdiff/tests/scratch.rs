use wdiff::*;
fn show(a: &str, b: &str, o: &Options) {
    let d = diff(a, b, o);
    println!("--- {:?} | {:?}", a, b);
    for h in &d.hunks {
        println!("  {:?} {:?} {:?} -> {:?} parts={:?} pair={:?}", h.kind, h.class, &a[h.a_range.clone()], h.new,
            h.parts.iter().map(|p| (&a[p.a_range.clone()], &b[p.b_range.clone()])).collect::<Vec<_>>(), h.pair);
    }
    let ex = diff(a, b, &Options::EXACT);
    assert_eq!(apply(a, &ex), b);
}
#[test]
fn scratch() {
    let o = Options::default();
    show("갑은 을에게 지급", "갑은 반드시 을에게 지급", &o);
    show("A B C", "A C", &Options::EXACT);
    show("금 9,400,000원(부가세 별도)", "금 9,900,000원(부가세 별도)", &o);
    show("지급은 계좌 이체로 하며", "지급은 현금으로 하며", &o);
    show("계좌 이체로", "계좌이체로", &Options::EXACT);
    show("2026. 12. 9.", "2026. 12. 19.", &o);
    show("제5조(해지)", "제6조(해지)", &o);
    show("연 10%로", "연 15%로", &o);
    show("1,000,000원", "1000000원", &o);
    show("P1 첫째 문단입니다.\n움직일 문단은 이것입니다.\nP2 둘째 문단입니다.\nP3 셋째 문단입니다.", "P1 첫째 문단입니다.\nP2 둘째 문단입니다.\nP3 셋째 문단입니다.\n움직일 문단은 이것입니다.", &o);
    show("제5조(해지) 갑은 30일 전에 통지한다.\nA 문단 하나.\nB 문단 둘.\nC 문단 셋.", "A 문단 하나.\nB 문단 둘.\nC 문단 셋.\n제7조(해지) 갑은 30일 전에 통지한다.", &o);
    show("12월 9일(목)", "12월 9일(금)", &o);
    show("3억 5천만 원", "3억 6천만 원", &o);
    show("", "새 글", &o);
    show("옛 글", "", &o);
    show("가\n\n나", "가\n나", &Options::EXACT);
}
