//! The Korean rules, as tables: phone numbers as people type them, names
//! split into family and given names, spreadsheet headings, birthdays.
use vcardkit::{AddressKind, Column, PhoneClass, PhoneKind, column_of, parse_birthday, parse_phone, split_korean_name};

#[test]
fn phone_numbers_as_people_type_them() {
    use PhoneClass::*;
    let ok: &[(&str, &str, &str, PhoneClass)] = &[
        // typed, domestic, international, class
        ("010-1234-5678", "010-1234-5678", "+82-10-1234-5678", Mobile),
        ("01012345678", "010-1234-5678", "+82-10-1234-5678", Mobile),
        ("010 1234 5678", "010-1234-5678", "+82-10-1234-5678", Mobile),
        ("010.1234.5678", "010-1234-5678", "+82-10-1234-5678", Mobile),
        ("+82 10-1234-5678", "010-1234-5678", "+82-10-1234-5678", Mobile),
        ("+821012345678", "010-1234-5678", "+82-10-1234-5678", Mobile),
        ("+82 (0)10 1234 5678", "010-1234-5678", "+82-10-1234-5678", Mobile),
        ("0082-10-1234-5678", "010-1234-5678", "+82-10-1234-5678", Mobile),
        ("82-10-1234-5678", "010-1234-5678", "+82-10-1234-5678", Mobile),
        ("tel:+82-10-1234-5678", "010-1234-5678", "+82-10-1234-5678", Mobile),
        ("０１０－１２３４－５６７８", "010-1234-5678", "+82-10-1234-5678", Mobile),
        ("010–1234–5678", "010-1234-5678", "+82-10-1234-5678", Mobile),
        ("011-234-5678", "011-234-5678", "+82-11-234-5678", Mobile),
        ("016-1234-5678", "016-1234-5678", "+82-16-1234-5678", Mobile),
        ("02-123-4567", "02-123-4567", "+82-2-123-4567", Seoul),
        ("0212345678", "02-1234-5678", "+82-2-1234-5678", Seoul),
        ("02)123-4567", "02-123-4567", "+82-2-123-4567", Seoul),
        ("(02) 1234-5678", "02-1234-5678", "+82-2-1234-5678", Seoul),
        ("031-123-4567", "031-123-4567", "+82-31-123-4567", Area),
        ("0311234567", "031-123-4567", "+82-31-123-4567", Area),
        ("031-1234-5678", "031-1234-5678", "+82-31-1234-5678", Area),
        ("064 123 4567", "064-123-4567", "+82-64-123-4567", Area),
        ("070-1234-5678", "070-1234-5678", "+82-70-1234-5678", Internet),
        ("080-123-4567", "080-123-4567", "+82-80-123-4567", TollFree),
        ("060-123-4567", "060-123-4567", "+82-60-123-4567", Premium),
        ("0505-123-4567", "0505-123-4567", "+82-505-123-4567", Personal),
        ("1588-1234", "1588-1234", "1588-1234", Service),
        ("15881234", "1588-1234", "1588-1234", Service),
        ("119", "119", "119", Short),
        ("1330", "1330", "1330", Short),
        ("+1 202-555-0123", "+12025550123", "+12025550123", Foreign),
        ("+44 20 7946 0958", "+442079460958", "+442079460958", Foreign),
        ("02-123-4567 내선 12", "02-123-4567,12", "+82-2-123-4567,12", Seoul),
        ("02-123-4567 ext. 12", "02-123-4567,12", "+82-2-123-4567,12", Seoul),
        ("031-123-4567 (내선 205번)", "031-123-4567,205", "+82-31-123-4567,205", Area),
        ("02-123-4567 내선: 12", "02-123-4567,12", "+82-2-123-4567,12", Seoul),
        // RFC 6350's example of a TEL.
        ("tel:+1-555-555-5555;ext=5555", "+15555555555,5555", "+15555555555,5555", Foreign),
        // Special numbers are dialled with the area code from a mobile phone,
        // and from abroad.
        ("02-120", "02-120", "+82-2-120", Seoul),
        ("031-120", "031-120", "+82-31-120", Area),
        ("+82-2-1330", "02-1330", "+82-2-1330", Seoul),
    ];
    for (typed, domestic, intl, class) in ok {
        let p = parse_phone(typed).unwrap_or_else(|e| panic!("{typed}: {e}"));
        assert_eq!((p.domestic().as_str(), p.international().as_str(), p.class), (*domestic, *intl, *class), "{typed}");
    }
    let bad: &[(&str, &str)] = &[
        ("010-1234-567", "010 휴대폰 번호는 11자리여야 해요"),
        ("123-4567", "지역번호(02, 031 등)가 없어요"),
        ("1234-5678", "지역번호(02, 031 등)가 없어요"),
        ("모름", "숫자가 아닌 글자가 있어요"),
        ("010-1234-5678 엄마", "숫자가 아닌 글자가 있어요"),
        ("099-123-4567", "없는 지역번호예요"),
        ("02-12-345", "02 번호는 9~10자리여야 해요"),
        ("031-12-345", "지역번호가 있는 번호는 10~11자리여야 해요"),
        // The start of 02-1234-5678, not a special number.
        ("02-1234", "02 번호는 9~10자리여야 해요"),
        ("031-234", "지역번호가 있는 번호는 10~11자리여야 해요"),
        ("1012345678", "맨 앞의 0이 빠졌어요(엑셀은 숫자 칸의 앞 0을 지워요)"),
        ("311234567", "맨 앞의 0이 빠졌어요(엑셀은 숫자 칸의 앞 0을 지워요)"),
        ("158812345", "1로 시작하는 번호는 1588-1234처럼 8자리이거나 119처럼 짧아야 해요"),
        ("001-1-202-555-0123", "국제전화 접두사(00X)로 시작해요. '+국가번호' 형식으로 적어 주세요"),
        ("+82", "국가번호(+82) 뒤에 번호가 없어요"),
        ("", "비어 있어요"),
        ("--", "숫자가 없어요"),
    ];
    for (typed, why) in bad {
        assert_eq!(parse_phone(typed).err(), Some(*why), "{typed}");
    }
    println!("korean: {} numbers as people type them read, {} refused with the reason", ok.len(), bad.len());
}

#[test]
fn names_split_into_family_and_given() {
    // full name, (family, given, sure)
    type Split = Option<(&'static str, &'static str, bool)>;
    let table: &[(&str, Split)] = &[
        ("홍길동", Some(("홍", "길동", true))),
        ("김민수", Some(("김", "민수", true))),
        ("이 서연", Some(("이", "서연", true))),
        ("김수", Some(("김", "수", true))),
        ("남궁민수", Some(("남궁", "민수", true))),
        ("남궁 민수", Some(("남궁", "민수", true))),
        ("남궁민", Some(("남궁", "민", true))),
        ("제갈공명", Some(("제갈", "공명", true))),
        ("독고영재", Some(("독고", "영재", true))),
        ("황보민수", Some(("황보", "민수", true))),
        ("황보람", Some(("황", "보람", false))),
        ("서문희", Some(("서", "문희", false))),
        ("선우진", Some(("선", "우진", false))),
        ("선우은숙", Some(("선우", "은숙", true))),
        ("강전서", Some(("강", "전서", false))),
        ("탄지로", Some(("탄", "지로", false))),
        ("김수한무거북", None),
        ("John Smith", None),
        ("김민수 선생님", None),
        ("홍길동(아빠)", None),
        ("\u{1112}\u{1169}\u{11bc}", None),
        ("", None),
    ];
    for (full, want) in table {
        let got = split_korean_name(full).map(|p| (p.family, p.given, p.sure));
        let want = want.map(|(f, g, s)| (f.to_string(), g.to_string(), s));
        assert_eq!(got, want, "{full}");
    }
    println!("korean: {} names split (복성 남궁·제갈·독고 always; 황보·서문·선우 by the odds)", table.len());
}

#[test]
fn spreadsheet_headings_name_their_columns() {
    use Column::*;
    let table: &[(&str, Option<Column>)] = &[
        ("이름", Some(Name)),
        ("성명", Some(Name)),
        ("학생 이름", Some(Name)),
        ("성", Some(Family)),
        ("휴대폰", Some(Phone(PhoneKind::Cell))),
        ("핸드폰 번호", Some(Phone(PhoneKind::Cell))),
        ("보호자 연락처", Some(Phone(PhoneKind::Cell))),
        ("전화번호", Some(Phone(PhoneKind::Cell))),
        ("집 전화", Some(Phone(PhoneKind::Home))),
        ("자택전화", Some(Phone(PhoneKind::Home))),
        ("회사 전화", Some(Phone(PhoneKind::Work))),
        ("사무실 번호", Some(Phone(PhoneKind::Work))),
        ("집 번호", Some(Phone(PhoneKind::Home))),
        ("회사 대표번호", Some(Phone(PhoneKind::Work))),
        ("팩스", Some(Phone(PhoneKind::Fax))),
        ("이메일", Some(Email)),
        ("이메일 주소", Some(Email)),
        ("E-Mail", Some(Email)),
        ("회사", Some(Org)),
        ("소속", Some(Org)),
        ("학교명", Some(Org)),
        ("부서", Some(Department)),
        ("직책", Some(Title)),
        ("직위", Some(Title)),
        ("주소", Some(Address(AddressKind::Home))),
        ("집 주소", Some(Address(AddressKind::Home))),
        ("회사 주소", Some(Address(AddressKind::Work))),
        ("학교 주소", Some(Address(AddressKind::Work))),
        ("근무처 전화", Some(Phone(PhoneKind::Work))),
        ("학교 연락처", Some(Phone(PhoneKind::Work))),
        ("회사 휴대폰", Some(Phone(PhoneKind::Cell))),
        ("홈페이지 주소", Some(Url)),
        ("메모", Some(Note)),
        ("비고", Some(Note)),
        ("생일", Some(Birthday)),
        ("생년월일", Some(Birthday)),
        ("생일(양력)", Some(Birthday)),
        // BDAY is a solar date.
        ("음력 생일", None),
        ("생일(음)", None),
        ("생년월일 (음/양)", None),
        ("생 일\n(음 력)", None),
        ("그룹", Some(Groups)),
        ("구분", Some(Groups)),
        ("Mobile Phone", Some(Phone(PhoneKind::Cell))),
        ("First Name", Some(Given)),
        ("last_name", Some(Family)),
        ("\u{feff}이름", Some(Name)),
        ("주소(우편번호 포함)", Some(Address(AddressKind::Home))),
        // Numbers, but not phone numbers.
        ("번호", None),
        ("출석번호", None),
        ("우편번호", None),
        ("집 우편번호", None),
        ("회사 우편번호", None),
        ("학교 우편번호", None),
        ("회사 내선번호", None),
        ("회사 사업자등록번호", None),
        ("성별", None),
        ("좋아하는 음식", None),
    ];
    for (heading, want) in table {
        assert_eq!(column_of(heading), *want, "{heading}");
    }
    println!("korean: {} spreadsheet headings, in Korean and English", table.len());
}

#[test]
fn birthdays_as_people_write_them() {
    let ok: &[(&str, &str, &str)] = &[
        // written, vCard 3.0, vCard 4.0
        ("1990-05-15", "1990-05-15", "19900515"),
        ("1990.5.15", "1990-05-15", "19900515"),
        ("1990.05.15.", "1990-05-15", "19900515"),
        ("1990/5/15", "1990-05-15", "19900515"),
        ("19900515", "1990-05-15", "19900515"),
        ("1990년 5월 15일", "1990-05-15", "19900515"),
        ("5월 15일", "--05-15", "--0515"),
        ("05-15", "--05-15", "--0515"),
        ("--05-15", "--05-15", "--0515"),
        ("2000-02-29", "2000-02-29", "20000229"),
        ("2월 29일", "--02-29", "--0229"),
    ];
    for (written, v3, v4) in ok {
        let b = parse_birthday(written).unwrap_or_else(|| panic!("{written}"));
        assert_eq!((b.extended().as_str(), b.basic().as_str()), (*v3, *v4), "{written}");
    }
    for bad in ["1990-02-30", "1900-02-29", "90.5.15", "5월 32일", "13월 1일", "생일", "", "1990-5"] {
        assert_eq!(parse_birthday(bad), None, "{bad}");
    }
    // In a table, a birthday cell formatted as a number shows Excel's date
    // serial (1900 date system).
    let cols: Vec<Option<Column>> = ["이름", "생일"].iter().map(|h| column_of(h)).collect();
    for (cell, want) in
        [("33008", "1990-05-15"), ("25569", "1970-01-01"), ("10000", "1927-05-18"), ("45000", "2023-03-15")]
    {
        let c = vcardkit::contact_from_row(&cols, &["홍길동", cell]).unwrap();
        assert_eq!(c.birthday.unwrap().extended(), want, "{cell}");
    }
    assert!(vcardkit::contact_from_row(&cols, &["홍길동", "123456"]).is_err());
    // A lunar date is refused as one: written as BDAY it would show on the
    // wrong day.
    for cell in ["1990-05-15(음)", "음력 5월 15일", "음 5.15", "1990.5.15 (음력)"] {
        let errs = vcardkit::contact_from_row(&cols, &["홍길동", cell]).unwrap_err();
        assert_eq!(
            errs,
            [format!("음력 생일은 연락처 파일에 넣을 수 없어요(값: {cell}). 양력 날짜로 바꾸거나 메모에 적어 주세요")]
        );
    }
    let errs = vcardkit::contact_from_row(&cols, &["홍길동", "모르겠음"]).unwrap_err();
    assert!(errs[0].starts_with("생일을 읽을 수 없어요(값: 모르겠음)"), "{errs:?}");
    println!("korean: {} birthdays as people write them, 8 refused; Excel date serials in tables", ok.len());
}
