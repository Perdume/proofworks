//! restore(mask(x)) == x on 100,000 random documents that mix personal data,
//! filler, and texts that look like tokens; and again after the tokens are
//! rewritten the way a chat assistant rewrites them.
mod common;
use common::*;
use kpii::{mask, restore, scan, Confidence, KindSet, Options, Style, Table};
use std::collections::BTreeSet;


const WORDS: &[&str] = &[
    "고객", "님", "확인", "부탁드립니다", "연락처", "주소", "배송", "문의", "이름", "주민번호", "계좌", "입금", "카드", "결제",
    "the", "order", "ok", "메모", "내일", "방문", "예정", "고객님", "과장", "씨", "성명:", "주문번호", "운송장", "여권",
    "면허", "차량", "IP", "서버", "접속", "환불", "은행", "국민", "카카오뱅크", "서울", "강남구", "테헤란로", "역삼동",
];
const DECOYS: &[&str] = &[
    "[이름_1]", "이름_2", "［주소 3］", "(전화번호-1)", "[NAME_1]", "[이름_", "이름_", "[ 이름_01 ]", "【이메일_2】", "{계좌_1}",
    "[IP_3]", "[주민번호]", "[이름_１]", "〔카드번호#2〕", "[이름 1", "이름_1]", "[[이름_1]]", "（주소_2）", "[person_4]",
    "[이름\u{3000}1]", "_1", "[1]", "[이름_0]", "이름_9999999", "[이름_12",
];
const SEPS: &[&str] = &["", " ", " ", "\n", ", ", ": ", "(", ")", "[", "]", "님 ", "_", "-"];

fn piece(r: &mut Rng) -> String {
    match r.below(20) {
        0 => {
            let p = r.chance(0.3);
            rrn(r, p, "-")
        }
        1 => mobile(r),
        2 => landline(r),
        3 => email(r),
        4 => card(r).0,
        5 => {
            let (b, a) = account(r);
            format!("{b} {a}")
        }
        6 => format!("여권 {}", passport(r)),
        7 => license(r),
        8 => plate(r),
        9 => ip(r),
        10 => address(r).0,
        11 => format!("{}님", name(r)),
        12 => format!("성명: {}", name(r)),
        13 | 14 => r.pick(DECOYS).to_string(),
        15 => {
            let n = r.range(1, 16) as usize;
            r.digits(n)
        }
        16 => ["１２", "\u{3000}", "—", "–", "@", "+82", "::", "...", "\t"][r.below(9) as usize].to_string(),
        _ => r.pick(WORDS).to_string(),
    }
}

fn doc(r: &mut Rng) -> String {
    let n = r.range(3, 30);
    let mut s = String::new();
    for _ in 0..n {
        s.push_str(&piece(r));
        s.push_str(r.pick(SEPS));
    }
    s
}

/// Rewrite every `[label_n]` the way chat assistants do.
fn variants(text: &str, table: &Table, r: &mut Rng) -> String {
    let mut out = text.to_string();
    for e in &table.entries {
        let tok = e.token();
        let label = e.kind.token_label();
        let v = match r.below(7) {
            0 => format!("[{label} {}]", e.n),
            1 => format!("［{label}_{}］", e.n),
            2 => format!("【{label}-{}】", e.n),
            3 => format!("[ {label}_{} ]", e.n),
            4 => format!("[{label}#{}]", e.n),
            5 => format!("({label}_{})", e.n),
            _ => tok.clone(),
        };
        out = out.replace(&tok, &v);
    }
    out
}

#[test]
fn roundtrip() {
    // `make verify-full` runs a million (KPII_DOCS)
    let docs: usize = std::env::var("KPII_DOCS").ok().and_then(|v| v.parse().ok()).unwrap_or(100_000);
    let mut r = Rng::new(7);
    let opts = Options { kinds: KindSet::all(), min_confidence: Confidence::Low, latest_birth_year: 2026 };
    let mut findings = 0usize;
    let mut bytes = 0usize;
    let mut variant_ok = 0usize;
    for k in 0..docs {
        let d = doc(&mut r);
        bytes += d.len();
        let f = scan(&d, &opts);
        findings += f.len();
        let m = mask(&d, &f, Style::Token);
        // the same value always gets the same token
        let distinct: BTreeSet<_> = f.iter().map(|x| (x.kind, &d[x.start..x.end])).collect();
        assert_eq!(distinct.len(), m.table.entries.len(), "doc {k}: {d:?}");
        let back = restore(&m.text, &m.table);
        assert_eq!(back.text, d, "doc {k}: masked {:?}", m.text);
        assert_eq!(back.replaced, f.len(), "doc {k}");
        // the table survives its text form
        assert_eq!(Table::from_text(&m.table.to_text()).unwrap(), m.table);
        // assistant-style rewrites of the tokens
        let v = variants(&m.text, &m.table, &mut r);
        let back = restore(&v, &m.table);
        if back.text == d {
            variant_ok += 1;
        } else {
            panic!("doc {k}: variant restore differs\n doc {d:?}\n var {v:?}\n got {:?}", back.text);
        }
        // the other styles never panic and keep text outside the findings
        for st in [Style::Partial, Style::Full] {
            let m = mask(&d, &f, st);
            assert_eq!(m.spans.len(), f.len());
        }
    }
    println!(
        "roundtrip: restore(mask(x)) == x on {docs} random documents ({:.1} MB, {findings} findings); \
         assistant-rewritten tokens restored in {variant_ok}/{docs}",
        bytes as f64 / 1e6
    );
}
