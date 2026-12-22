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
