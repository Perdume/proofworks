//! Display-limit (표시제한) shapes. The guideline examples (ISMS-P 3.2.3 notes
//! on 표시제한: 홍*동, 010-****-1234, ma******@abcd.com, 4558-12**-****-3872,
//! IPv4 bits 17-24 / IPv6 bits 113-128, 서울 영등포구 영등포로3길 ****) and the
//! common practice for the rest (registration numbers: last 6 digits).
use kpii::{mask, mask_one, scan, Kind, KindSet, Options, Style};

#[test]
fn partial_shapes() {
    let cases: &[(Kind, &str, &str)] = &[
        (Kind::Name, "홍길동", "홍*동"),
        (Kind::Name, "홍길", "홍*"),
        (Kind::Name, "남궁민수", "남궁*수"),
        (Kind::Name, "김수한무", "김**무"),
        (Kind::Phone, "010-1234-5678", "010-****-5678"),
        (Kind::Phone, "01012345678", "010****5678"),
        (Kind::Phone, "02-123-4567", "02-***-4567"),
        (Kind::Phone, "(031) 123-4567", "(031) ***-4567"),
        (Kind::Phone, "0505-1234-5678", "0505-****-5678"),
        (Kind::Phone, "+82 10-1234-5678", "+82 10-****-5678"),
        (Kind::Phone, "+821012345678", "+8210****5678"),
        (Kind::Email, "marketing@abcd.com", "ma*******@abcd.com"),
        (Kind::Email, "ab@x.kr", "a*@x.kr"),
        (Kind::Card, "4558-1234-5678-3872", "4558-12**-****-3872"),
        (Kind::Card, "4558123456783872", "455812******3872"),
        (Kind::Rrn, "900101-1234568", "900101-1******"),
        (Kind::Rrn, "9001011234568", "9001011******"),
        (Kind::Frn, "900101-5234567", "900101-5******"),
        (Kind::Ip, "123.123.123.123", "123.123.***.123"),
        (Kind::Ip, "2001:db8::8a2e:370:7334", "2001:db8::8a2e:370:****"),
        (Kind::Account, "123456-78-901234", "123***-**-***234"),
        (Kind::Passport, "M12345678", "M1234****"),
        (Kind::Passport, "M123A4567", "M123A****"),
        (Kind::License, "11-12-345678-90", "11-12-******-90"),
        (Kind::Plate, "12가 3456", "12가 ****"),
        (Kind::BizNo, "220-81-62517", "220-81-*****"),
    ];
    for (k, v, want) in cases {
        assert_eq!(&mask_one(*k, v, 0, Style::Partial), want, "{k:?} {v}");
    }
    // addresses keep the units and the road, hide the building number on
    let t = "주소: 서울 영등포구 영등포로3길 12, 101동 1001호";
    let f = scan(t, &Options::default());
    assert_eq!(mask(t, &f, Style::Partial).text, "주소: 서울 영등포구 영등포로3길 **, **** *****");
    println!("documented: {} display-limit shapes match", cases.len() + 1);
}

#[test]
fn full_and_token_labels() {
    let t = "고객 홍길동님 010-1234-5678 / hong@ex.com";
    let o = Options { kinds: KindSet::all(), ..Options::default() };
    let f = scan(t, &o);
    assert_eq!(mask(t, &f, Style::Full).text, "고객 [이름]님 [전화번호] / [이메일]");
    assert_eq!(mask(t, &f, Style::Token).text, "고객 [이름_1]님 [전화번호_1] / [이메일_1]");
    // the same value gets the same token; existing token-like text is skipped
    let t = "[이름_1] 메모: 홍길동님, 홍길동님 그리고 김철수님";
    let m = mask(t, &scan(t, &o), Style::Token);
    assert_eq!(m.text, "[이름_1] 메모: [이름_2]님, [이름_2]님 그리고 [이름_3]님");
    assert_eq!(kpii::restore(&m.text, &m.table).text, t);
}

#[test]
fn a_continued_table_keeps_earlier_pseudonyms() {
    let o = Options::default();
    let a = "고객 홍길동님 010-1234-5678";
    let b = "고객 김철수님 010-9999-0000, 담당 홍길동 과장";
    let ma = mask(a, &scan(a, &o), Style::Token);
    assert_eq!(ma.text, "고객 [이름_1]님 [전화번호_1]");
    let mb = kpii::mask_with(b, &scan(b, &o), Style::Token, &ma.table);
    // 홍길동 keeps 1, the new values take the next numbers
    assert_eq!(mb.text, "고객 [이름_2]님 [전화번호_2], 담당 [이름_1] 과장");
    assert_eq!(mb.table.entries.len(), 4);
    assert_eq!(&mb.table.entries[..2], &ma.table.entries[..]);
    // the grown table still restores the first text, and both together
    assert_eq!(kpii::restore(&ma.text, &mb.table).text, a);
    assert_eq!(kpii::restore(&mb.text, &mb.table).text, b);
    // masking the same text again with its own table changes nothing
    let again = kpii::mask_with(b, &scan(b, &o), Style::Token, &mb.table);
    assert_eq!(again.text, mb.text);
    assert_eq!(again.table, mb.table);
    // other styles neither use nor return a table
    let p = kpii::mask_with(b, &scan(b, &o), Style::Partial, &mb.table);
    assert!(p.table.entries.is_empty());
}
