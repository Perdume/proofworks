//! Rows of a contact table: 성 and 이름 in columns of their own, two columns
//! of one kind, headings that are not what they look like. What a table holds
//! goes into the contact, or the caller hears about it.
use vcardkit::{Column, NewCards, NewContact, Version, column_of, contact_from_row};

/// One row under `head`.
fn row(head: &[&str], cells: &[&str]) -> Result<NewContact, Vec<String>> {
    let cols: Vec<Option<Column>> = head.iter().map(|h| column_of(h)).collect();
    contact_from_row(&cols, cells)
}

/// The contact as a phone reads it from the written card.
fn read_back(c: NewContact) -> vcardkit::Contact {
    let mut cards = NewCards::new(Version::V30);
    cards.contacts.push(c);
    let vcf = vcardkit::write(&cards).unwrap();
    let mut r = vcardkit::read(vcf.as_bytes());
    assert!(r.findings.is_empty(), "{:?}\n{vcf}", r.findings);
    r.contacts.remove(0)
}

#[test]
fn a_name_beside_its_family_name() {
    // 성, 이름; then FN and the family and given names of N.
    let table = [
        // 이름 is the given name, also when it starts like the family name.
        ("김", "민수", "김민수", "김", "민수"),
        ("유", "유진", "유유진", "유", "유진"),
        ("이", "이슬", "이이슬", "이", "이슬"),
        ("선", "선우", "선선우", "선", "선우"),
        ("남궁", "민수", "남궁민수", "남궁", "민수"),
        ("황보", "보람", "황보보람", "황보", "보람"),
        // Given names of one syllable.
        ("김", "진", "김진", "김", "진"),
        ("남궁", "민", "남궁민", "남궁", "민"),
        // Three syllables or more that start with 성 are the whole name.
        ("김", "김민수", "김민수", "김", "민수"),
        ("남궁", "남궁민수", "남궁민수", "남궁", "민수"),
        ("남궁", "남궁민", "남궁민", "남궁", "민"),
        // 성 says where 선우진 and 황보람 split.
        ("선우", "선우진", "선우진", "선우", "진"),
        ("선", "선우진", "선우진", "선", "우진"),
        ("황보", "황보람", "황보람", "황보", "람"),
        ("황", "황보람", "황보람", "황", "보람"),
        // A space sets the family name apart, however short the name.
        ("김", "김 진", "김 진", "김", "진"),
        ("김", "김 민수", "김 민수", "김", "민수"),
        // 이름 that only repeats 성 is not a given name.
        ("김", "김", "김", "김", ""),
        ("가람상사", "가람상사", "가람상사", "가람상사", ""),
        ("Smith", "Smith", "Smith", "Smith", ""),
        // No 성 in this row: 이름 is the whole name.
        ("", "김민수", "김민수", "김", "민수"),
        // Names in Latin letters have no syllables to count.
        ("Kim", "Kimberly", "Kimberly Kim", "Kim", "Kimberly"),
        ("Kim", "Kim Minsu", "Kim Minsu", "Kim", "Minsu"),
        ("Smith", "John", "John Smith", "Smith", "John"),
        ("Smith", "John Smith", "John Smith", "Smith", "John"),
    ];
    for (family, name, full, f, g) in table {
        let c = read_back(row(&["성", "이름"], &[family, name]).unwrap());
        let n = c.name.as_ref().unwrap();
        let got = (c.full_name.as_deref().unwrap(), n.family.as_str(), n.given.as_str());
        assert_eq!(got, (full, f, g), "성 {family}, 이름 {name}");
    }
    // Next to a given-name column, Name is the whole name.
    let table3 = [
        ("김민수", "민수", "김", "민수"),
        ("김진", "", "김", "진"),
        ("김", "", "김", ""),
        ("Kimberly Kim", "", "Kim", "Kimberly"),
        ("Kim, Kimberly", "", "Kim", "Kimberly"),
    ];
    for (name, given, family, g) in table3 {
        let c = read_back(row(&["Name", "Given Name", "Family Name"], &[name, given, family]).unwrap());
        let n = c.name.as_ref().unwrap();
        let got = (c.full_name.as_deref().unwrap(), n.family.as_str(), n.given.as_str());
        assert_eq!(got, (name, family, g), "Name {name}, Given Name {given}");
    }
    println!("table: {} rows with 성 and 이름 in two columns", table.len());
}

#[test]
fn several_columns_of_one_kind() {
    // A card holds any number of these: every column is written, a workplace's
    // as WORK.
    let table = [
        ("이름", "홍길동"),
        ("휴대폰", "010-1234-5678"),
        ("휴대폰2", "010-2222-3333"),
        ("학교 전화", "02-123-4567"),
        ("이메일", "gildong@example.com"),
        ("회사 이메일", "hong@example.org"),
        ("주소", "가람시 나래로 1"),
        ("회사 주소", "다솜시 마루로 2"),
        ("홈페이지", "https://example.com/hong"),
        ("회사 홈페이지", "https://example.org"),
        ("메모", "오전에만 통화"),
        ("비고", "2026년 입학"),
        ("그룹", "학부모"),
        ("분류", "1반"),
    ];
    let (head, cells): (Vec<&str>, Vec<&str>) = table.iter().copied().unzip();
    let c = read_back(row(&head, &cells).unwrap());
    let tels: Vec<(String, &str)> = c.tels.iter().map(|t| (t.types.join(","), t.value.as_str())).collect();
    let of = |t: &str| String::from(t);
    assert_eq!(tels, [(of("CELL"), "010-1234-5678"), (of("CELL"), "010-2222-3333"), (of("WORK"), "02-123-4567")]);
    let emails: Vec<&str> = c.emails.iter().map(|e| e.value.as_str()).collect();
    assert_eq!(emails, ["gildong@example.com", "hong@example.org"]);
    let adrs: Vec<(String, &str)> = c.adrs.iter().map(|a| (a.types.join(","), a.street.as_str())).collect();
    assert_eq!(adrs, [(of("HOME"), "가람시 나래로 1"), (of("WORK"), "다솜시 마루로 2")]);
    assert_eq!(c.urls, ["https://example.com/hong", "https://example.org"]);
    assert_eq!(c.notes, ["오전에만 통화\n2026년 입학"]);
    assert_eq!(c.categories, ["학부모", "1반"]);

    // It holds these once: the first filled column counts.
    let table = [
        ("이름", "홍길동"),
        ("보호자 이름", "홍판서"),
        ("회사", ""),
        ("소속 기관", "가람초등학교"),
        ("직책", "교사"),
        ("직급", "1급"),
        ("생일", "1990-05-15"),
        ("생년월일", "1991-06-16"),
        ("UID", "hong-1"),
        ("uid", "hong-2"),
    ];
    let (head, cells): (Vec<&str>, Vec<&str>) = table.iter().copied().unzip();
    let c = read_back(row(&head, &cells).unwrap());
    assert_eq!((c.full_name.as_deref(), c.title.as_deref()), (Some("홍길동"), Some("교사")));
    assert_eq!(c.org, ["가람초등학교"]);
    assert_eq!((c.bday.as_deref(), c.uid.as_deref()), (Some("1990-05-15"), Some("hong-1")));
    println!("table: numbers, addresses, links, notes, groups of 2 columns kept; the first of names, birthdays, ...");
}

#[test]
fn a_mobile_number_gets_back_its_zero() {
    // 01012345678 typed into a spreadsheet is the number 1012345678.
    let head = ["이름", "휴대폰"];
    for (cell, want) in [
        ("1012345678", "010-1234-5678"),
        ("111234567", "011-123-4567"),
        ("1012345678 / 1022223333", "010-1234-5678 010-2222-3333"),
    ] {
        let c = read_back(row(&head, &["홍길동", cell]).unwrap());
        let tels: Vec<&str> = c.tels.iter().map(|t| t.value.as_str()).collect();
        assert_eq!(tels.join(" "), want, "{cell}");
    }
    // 212345678 may be 02-1234-5678, and 15881234 is a number of its own.
    assert!(row(&head, &["홍길동", "212345678"]).unwrap_err()[0].contains("맨 앞의 0이 빠졌어요"));
    assert_eq!(read_back(row(&head, &["홍길동", "15881234"]).unwrap()).tels[0].value, "1588-1234");
}

#[test]
fn a_bracket_beside_a_number_goes_into_the_note() {
    let head = ["이름", "휴대폰", "집전화", "메모"];
    for (mobile, home, memo, tels, note) in [
        // Whose number it is, after what 메모 says.
        ("010-1234-5678(모)", "", "", "010-1234-5678", "010-1234-5678(모)"),
        ("010-1234-5678（모）", "", "", "010-1234-5678", "010-1234-5678（모）"),
        (
            "010-1234-5678(모), 010-2222-3333 (부)",
            "02-123-4567",
            "상담은 화요일",
            "010-1234-5678 010-2222-3333 02-123-4567",
            "상담은 화요일\n010-1234-5678(모), 010-2222-3333 (부)",
        ),
        // Part of the number, or nothing.
        ("", "(02) 1234-5678", "", "02-1234-5678", ""),
        ("", "（０２）１２３４－５６７８", "", "02-1234-5678", ""),
        ("", "02-123-4567 (내선 205번)", "", "02-123-4567,205", ""),
        ("010-1234-5678()", "(없음)", "", "010-1234-5678", ""),
    ] {
        let c = read_back(row(&head, &["홍길동", mobile, home, memo]).unwrap());
        let got: Vec<&str> = c.tels.iter().map(|t| t.value.as_str()).collect();
        assert_eq!((got.join(" ").as_str(), c.notes.join("|").as_str()), (tels, note), "{mobile} {home}");
    }
}
