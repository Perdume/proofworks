//! Tables: the header decides what bare cells are.
use kpii::{header_kind, mask, scan_cell, scan_csv, Kind, Options, Style};

#[test]
fn headers() {
    for (h, k) in [
        ("이름", Some(Kind::Name)),
        ("고객 성명", Some(Kind::Name)),
        ("받는사람", Some(Kind::Name)),
        ("상품명", None),
        ("파일 이름", None),
        ("주민등록번호", Some(Kind::Rrn)),
        ("휴대폰", Some(Kind::Phone)),
        ("연락처", Some(Kind::Phone)),
        ("E-mail", Some(Kind::Email)),
        ("이메일 주소", Some(Kind::Email)),
        ("배송지 주소", Some(Kind::Address)),
        ("IP", Some(Kind::Ip)),
        ("접속 IP 주소", Some(Kind::Ip)),
        ("환불계좌", Some(Kind::Account)),
        ("주문번호", None),
        ("메모", None),
    ] {
        assert_eq!(header_kind(h), k, "{h}");
    }
}

#[test]
fn table() {
    let t = "이름,주민번호,휴대폰,주소,주문번호,메모\n\
             홍길동,101013234567,1012345678,\"서울특별시 강남구 테헤란로 152, 101동 1001호\",2512091234567,문의 있음\n\
             김영희,900101-1234568,010-9876-5432,부산 해운대구 우동 123-4,2026120912345678,\"010-1111-2222로 연락\"\n";
    let (lay, f) = scan_csv(t, &Options { latest_birth_year: 2026, ..Options::default() });
    assert_eq!(lay.delimiter, b',');
    assert_eq!(lay.kinds, vec![Some(Kind::Name), Some(Kind::Rrn), Some(Kind::Phone), Some(Kind::Address), None, None]);
    let got: Vec<(Kind, &str)> = f.iter().map(|x| (x.kind, &t[x.start..x.end])).collect();
    assert_eq!(
        got,
        vec![
            (Kind::Name, "홍길동"),
            (Kind::Rrn, "101013234567"),
            (Kind::Phone, "1012345678"),
            (Kind::Address, "서울특별시 강남구 테헤란로 152, 101동 1001호"),
            (Kind::Name, "김영희"),
            (Kind::Rrn, "900101-1234568"),
            (Kind::Phone, "010-9876-5432"),
            (Kind::Address, "부산 해운대구 우동 123-4"),
            (Kind::Phone, "010-1111-2222"),
        ]
    );
    let m = mask(t, &f, Style::Partial);
    assert!(m.text.contains("홍*동,101013******,10****5678,\"서울특별시 강남구 테헤란로 ***, **** *****\",2512091234567"), "{}", m.text);
    // one cell for a spreadsheet integration
    let c = scan_cell(" 김철수 ", "담당자", &Options::default());
    assert_eq!((c[0].kind, c[0].start, c[0].end), (Kind::Name, 1, 10));
    println!("csv: header kinds, bare cells, zero-dropped numbers, order numbers left alone");
}
