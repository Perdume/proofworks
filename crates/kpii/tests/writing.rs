//! One number, the ways people and programs write it: other dashes and spaces, full-width
//! digits, a hyphen with spaces or a line break, the boxes of a form, a list without spaces.
//! And the numbers of the same shape that say something else.
mod common;
use kpii::{mask, scan, scan_cell, Confidence, Kind, KindSet, Options, Style};

fn opts() -> Options {
    Options { kinds: KindSet::all(), latest_birth_year: 2026, ..Options::default() }
}

/// What is found in `t` at the default confidence.
fn found(t: &str) -> Vec<(Kind, &str)> {
    scan(t, &opts()).iter().map(|f| (f.kind, &t[f.start..f.end])).collect()
}

/// The registration numbers found in a table cell under `header`.
fn cell<'a>(t: &'a str, header: &str) -> Vec<(&'a str, Confidence)> {
    let f = scan_cell(t, header, &opts());
    f.iter().filter(|f| matches!(f.kind, Kind::Rrn | Kind::Frn)).map(|f| (&t[f.start..f.end], f.confidence)).collect()
}

fn full(t: &str) -> String {
    mask(t, &scan(t, &opts()), Style::Full).text
}

#[test]
fn dashes_and_spaces() {
    let seps = [
        "-", "–", "—", "‑", "‐", "−", "－", "﹣", "ㅡ", "─", "\u{ad}", " - ", "- ", " -", "\u{a0}-\u{a0}", "  –  ", "--",
        "-\n", "-\r\n", " -\n  ", "\u{2060}-\u{200b}", " ", "\u{a0}", "\u{2007}", "\u{3000}", "\u{202f}",
    ];
    for sep in seps {
        for (a, b) in [("900101", "1234568"), ("201105", "3123456")] {
            let v = format!("{a}{sep}{b}");
            for (l, r) in [("주민등록번호: ", ""), ("", ""), ("본인 ", " 확인"), ("홍길동,", ",서울"), ("1,", ",2"), ("3/", "/4")] {
                let t = format!("{l}{v}{r}");
                assert_eq!(found(&t), [(Kind::Rrn, v.as_str())], "{t:?}");
            }
        }
    }
    println!("writing: a resident number is found with {} separators", seps.len());
}

#[test]
fn full_width_digits() {
    for (t, k, m) in [
        ("９００１０１－１２３４５６８", Kind::Rrn, "９００１０１－１******"),
        ("９００１０１1234568", Kind::Rrn, "９００１０１1******"),
        ("０１０－１２３４－５６７８", Kind::Phone, "０１０－****－５６７８"),
        ("４１１１－１１１１－１１１１－１１１１", Kind::Card, "４１１１－１１**－****－１１１１"),
    ] {
        assert_eq!(found(t), [(k, t)]);
        assert_eq!(mask(t, &scan(t, &opts()), Style::Partial).text, m);
    }
    // the offsets are those of the text as given, whatever stands before the number
    let t = "１번 “홍길동” ９００１０１－１２３４５６８, 서울시 중구 세종대로 １１０";
    assert_eq!(full(t), "１번 “홍길동” [주민번호], [주소]");
}

#[test]
fn other_numbers_too() {
    for (t, want) in [
        ("010 - 1234 - 5678", "[전화번호]"),
        ("010\u{a0}1234\u{a0}5678", "[전화번호]"),
        ("02-123-4567/010-1234-5678", "[전화번호]/[전화번호]"),
        ("홍길동,010-1234-5678,900101-1234568,4111-1111-1111-1111,서울", "홍길동,[전화번호],[주민번호],[카드번호],서울"),
        ("카드 4111–1111–1111–1111", "카드 [카드번호]"),
        ("카드 4111 - 1111 - 1111 - 1111", "카드 [카드번호]"),
        // three more digits: the security code, or a card of 19
        ("카드 4111 1111 1111 1111 123, 12/29", "카드 [카드번호] 123, 12/29"),
        ("카드 4111 1111 1111 1111 110/1", "카드 [카드번호]/1"),
        ("국민은행 123456–01–123456", "국민은행 [계좌번호]"),
        ("국민은행 123456 - 01 - 123456", "국민은행 [계좌번호]"),
        ("국민은행 123456-01-\n123456", "국민은행 [계좌번호]"),
        ("면허 11–12–345678–90", "면허 [면허번호]"),
        // the separator does not change within a number: an account, then a date
        ("국민은행 123456-01-123456 - 2024-01-05", "국민은행 [계좌번호] - 2024-01-05"),
        ("010-1234-5678 - 010-2345-6789", "[전화번호] - [전화번호]"),
    ] {
        assert_eq!(full(t), want, "{t:?}");
    }
}

/// Whatever is found in ASCII is found, at the same place, in every other writing of it.
#[test]
fn the_same_in_any_writing() {
    let mut r = common::Rng::new(5);
    let dashes = ['–', '‑', '−', '－', 'ㅡ', '\u{ad}'];
    let mut n = 0;
    for k in 0..6000 {
        let v = match k % 6 {
            0 => common::rrn(&mut r, false, "-"),
            1 => common::rrn(&mut r, true, "-"),
            2 => common::mobile(&mut r),
            3 => common::landline(&mut r),
            4 => common::card(&mut r).0,
            _ => common::license(&mut r),
        };
        let t = format!("“{k}” 카드·연락처 {v}, 홍길동님");
        let want: Vec<_> = scan(&t, &opts()).iter().map(|f| (f.kind, f.confidence, t[..f.start].chars().count(), t[..f.end].chars().count())).collect();
        assert!(!want.is_empty(), "{t}");
        let (dash, wide) = (r.pick(&dashes), r.chance(0.5));
        let between = |i: usize| i > 0 && [i - 1, i + 1].iter().all(|&j| t.as_bytes().get(j).is_some_and(u8::is_ascii_digit));
        let w: String = t
            .char_indices()
            .map(|(i, c)| match c {
                '-' if between(i) => dash,
                ' ' => '\u{a0}',
                '0'..='9' if wide => char::from_u32(c as u32 - '0' as u32 + '０' as u32).unwrap(),
                c => c,
            })
            .collect();
        let got: Vec<_> = scan(&w, &opts()).iter().map(|f| (f.kind, f.confidence, w[..f.start].chars().count(), w[..f.end].chars().count())).collect();
        assert_eq!(got, want, "{t:?} {w:?}");
        n += got.len();
    }
    println!("writing: {n} findings are the same with other dashes, spaces and digits");
}

#[test]
fn halves_apart() {
    // two columns, two lines, one digit to a box: a word says what they are
    let boxes = "9 0 0 1 0 1 1 2 3 4 5 6 8";
    for v in ["900101\t1234568", "900101   1234568", "900101\n1234568", "900101\n-1234568", boxes] {
        assert_eq!(cell(v, "주민등록번호"), [(v, Confidence::High)], "{v:?}");
        assert_eq!(cell(v, "비고"), [], "{v:?}");
        let t = format!("주민등록번호 {v}");
        assert_eq!(found(&t), [(Kind::Rrn, v)], "{t:?}");
    }
    for v in ["9 0 0 1 0 1 - 1 2 3 4 5 6 8", "9  0  0  1  0  1  -  1  2  3  4  5  6  8"] {
        assert_eq!(found(v), [(Kind::Rrn, v)]);
        assert_eq!(mask(v, &scan(v, &opts()), Style::Partial).text.matches('*').count(), 6);
    }
    // a date and an amount in two columns or lines, a row of answers
    for t in ["260315\t1500000", "260315   1500000", "260315\n1500000", "4 9 0 0 1 0 1 1 2 3 4 5 6 8", "9 0 0 1 0 1 1 2 3 4 5 6 8 2"] {
        assert_eq!(found(t), [], "{t:?}");
    }
    assert_eq!(cell("4 9 0 0 1 0 1 1 2 3 4 5 6 8", "주민등록번호"), []);
}

#[test]
fn next_to_another_label() {
    // a right check digit after a hyphen outweighs a word such as 고객번호
    for t in ["학번 20231234 홍길동 900101-1234568", "고객번호 900101-1234568", "회원번호: 900101–1234568"] {
        assert_eq!(found(t).len(), 1, "{t:?}");
    }
    for t in ["고객번호 900101-1234567", "주문번호 9001011234568", "주문번호 900101 1234568"] {
        assert_eq!(found(t), [], "{t:?}");
    }
    assert_eq!(cell("900101-1234568", "고객번호"), [("900101-1234568", Confidence::Medium)]);
    // a header that names two things names this one
    for h in ["주민번호/학번", "주민등록번호(사번)", "주민등록번호 또는 고객번호"] {
        assert_eq!(cell("2011053123456", h), [("2011053123456", Confidence::High)], "{h}");
    }
}

#[test]
fn numbers_a_spreadsheet_changed() {
    // the zeros of 2000-2009 are gone: 1 for 2001 to 2009, 2 for October to December 2000, 3 before
    for v in ["102034123453", "11054123454", "1013123451"] {
        assert_eq!(cell(v, "주민등록번호"), [(v, Confidence::High)], "{v}");
        assert_eq!(cell(v, "번호"), [], "{v}");
        // written as a float
        let f = format!("{v}.0");
        assert_eq!(cell(&f, "주민등록번호"), [(v, Confidence::High)], "{f}");
    }
    // a phone number without its zero
    assert_eq!(cell("1012345678", "주민등록번호/연락처"), []);
    assert_eq!(found("rrn 9001011234568.0"), [(Kind::Rrn, "9001011234568")]);
    for t in ["0.9001011234568", "9001011234568.5", "9001011234568.0.1", "1,234,567", "2024/01/05", "3.14159265358979"] {
        assert_eq!(found(t), [], "{t:?}");
    }
}

#[test]
fn numbers_of_companies() {
    // 법인등록번호: the registry office and the kind of company (110111), a serial and a check digit
    let (a, b) = ("110111-1234569", "130111-1234565");
    for t in [
        "법인등록번호: 110111-1234569",
        "법인 등록번호 110111-1234569",
        "법인번호 110111-1234569",
        "사업자(법인)등록번호 110111-1234569",
        "등록번호 130111-1234565",
        "가나상사 110111-1234569",
        "가나상사 1101111234569",
    ] {
        assert_eq!(found(t), [], "{t:?}");
    }
    for h in ["법인등록번호", "법인번호", "법인(사업자)등록번호", "등록번호", "비고"] {
        assert_eq!(cell(a, h), [], "{h}");
        assert_eq!(cell(b, h), [], "{h}");
        assert_eq!(cell("1101111234569", h), [], "{h}");
    }
    // the resident numbers of the same words, and of the same first six digits
    for t in [
        "주민(법인)등록번호 900101-1234568",
        "법인(주민)등록번호 900101-1234567",
        "주민등록번호 110111-1234569",
        "등록번호 900101-1234567",
        "법인등록번호 110111-1234569, 대표자 주민등록번호 900101-1234567",
        "110111-3234561",
        "201115-3123456",
        // born in 2014, issued after 2020-10: its random digits may pass a company's check digit
        "140715-3123459",
        "김하늘 140715-3123459 010-1234-5678",
        "등록번호 140715-3123459",
    ] {
        assert_eq!(found(t).iter().filter(|f| f.0 == Kind::Rrn).count(), 1, "{t:?}");
    }
    println!("writing: the numbers of companies are left alone by their label, and without one those that would be of people born before 1929");
}
