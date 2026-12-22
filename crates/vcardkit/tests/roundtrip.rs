//! Contacts written by vcardkit read back exactly, with no finding, in every
//! version; the same input gives the same bytes; UIDs stay when contacts are
//! added.
mod common;

use common::*;
use vcardkit::{AddressKind, NewCards, NewContact, PhoneKind, Version, parse_phone, split_korean_name, stable_uid};

/// What the writer does to a one-line value.
fn one_line(s: &str) -> String {
    let c: String = s.chars().filter(|c| !c.is_control() || matches!(c, '\n' | '\r' | '\t')).collect();
    c.chars().map(|c| if c.is_control() { ' ' } else { c }).collect::<String>().trim().to_string()
}

/// What the writer does to a note or an address.
fn multi_line(s: &str) -> String {
    let c: String = s.chars().filter(|c| !c.is_control() || matches!(c, '\n' | '\r' | '\t')).collect();
    c.replace("\r\n", "\n").replace('\r', "\n").trim().to_string()
}

fn hangul(s: &str) -> bool {
    s.chars().any(|c| ('\u{ac00}'..='\u{d7a3}').contains(&c))
}

fn check_contact(seed: u64, cards: &NewCards, want: &NewContact, got: &vcardkit::Contact) {
    let name = one_line(&want.name);
    let (family, given) = match (want.family.as_deref().map(one_line), want.given.as_deref().map(one_line)) {
        (None, None) => match split_korean_name(&name) {
            Some(p) => (p.family, p.given),
            None => (String::new(), name.clone()),
        },
        (f, g) => (f.unwrap_or_default(), g.unwrap_or_default()),
    };
    let org = one_line(&want.org);
    let full = if !name.is_empty() {
        name.clone()
    } else if !family.is_empty() || !given.is_empty() {
        if hangul(&family) || hangul(&given) || family.is_empty() || given.is_empty() {
            format!("{family}{given}")
        } else {
            format!("{given} {family}")
        }
    } else {
        org.clone()
    };
    assert_eq!(got.version.as_deref(), Some(cards.version.as_str()), "seed {seed}");
    assert_eq!(got.full_name.as_deref(), Some(full.as_str()), "seed {seed}");
    let n = got.name.as_ref().unwrap();
    assert_eq!((n.family.as_str(), n.given.as_str()), (family.as_str(), given.as_str()), "seed {seed}");
    let phones: Vec<(String, Vec<String>)> = want
        .phones
        .iter()
        .filter(|(_, p)| !one_line(p).is_empty())
        .map(|(k, p)| {
            let ph = parse_phone(&one_line(p)).unwrap();
            let types: &[&str] = match k {
                PhoneKind::Cell => &["CELL"],
                PhoneKind::Home => &["HOME"],
                PhoneKind::Work => &["WORK"],
                PhoneKind::Fax => &["FAX", "WORK"],
                PhoneKind::Other => &[],
            };
            (ph.format(cards.phone_style), types.iter().map(|t| t.to_string()).collect())
        })
        .collect();
    let got_phones: Vec<(String, Vec<String>)> = got.tels.iter().map(|t| (t.value.clone(), t.types.clone())).collect();
    assert_eq!(got_phones, phones, "seed {seed}");
    for t in &got.tels {
        assert!(t.phone.is_some(), "seed {seed}: {}", t.value);
    }
    let emails: Vec<String> = want.emails.iter().map(|e| one_line(e)).filter(|e| !e.is_empty()).collect();
    let got_emails: Vec<String> = got.emails.iter().map(|e| e.value.clone()).collect();
    assert_eq!(got_emails, emails, "seed {seed}");
    let dept = one_line(&want.department);
    let mut org_parts = vec![org.clone(), dept.clone()];
    while org_parts.last().is_some_and(String::is_empty) {
        org_parts.pop();
    }
    assert_eq!(got.org, org_parts, "seed {seed}");
    let title = one_line(&want.title);
    assert_eq!(got.title.clone(), (!title.is_empty()).then_some(title), "seed {seed}");
    let note = multi_line(&want.note);
    assert_eq!(got.notes, if note.is_empty() { vec![] } else { vec![note] }, "seed {seed}");
    let addresses: Vec<(String, String)> = want
        .addresses
        .iter()
        .map(|(k, a)| (String::from(if *k == AddressKind::Home { "HOME" } else { "WORK" }), multi_line(a)))
        .filter(|(_, a)| !a.is_empty())
        .collect();
    let got_addresses: Vec<(String, String)> =
        got.adrs.iter().map(|a| (a.types.join(","), a.street.clone())).collect();
    assert_eq!(got_addresses, addresses, "seed {seed}");
    let bday = want.birthday.map(|b| if cards.version == Version::V40 { b.basic() } else { b.extended() });
    assert_eq!(got.bday, bday, "seed {seed}");
    let mut groups: Vec<String> = Vec::new();
    for g in &want.groups {
        let g = one_line(g);
        if !g.is_empty() && !groups.contains(&g) {
            groups.push(g);
        }
    }
    assert_eq!(got.categories, groups, "seed {seed}");
    let urls: Vec<String> = want.urls.iter().map(|u| one_line(u)).filter(|u| !u.is_empty()).collect();
    assert_eq!(got.urls, urls, "seed {seed}");
    match &want.uid {
        Some(u) => assert_eq!(got.uid.as_deref(), Some(one_line(u).as_str()), "seed {seed}"),
        None if cards.uids => assert!(got.uid.is_some(), "seed {seed}"),
        None => assert_eq!(got.uid, None, "seed {seed}"),
    }
}

/// How many sets of contacts share a mobile number, worked out from what went
/// in rather than from what was read.
fn shared_mobiles(cards: &NewCards) -> usize {
    let mut by: std::collections::BTreeMap<(String, String), Vec<usize>> = Default::default();
    for (i, c) in cards.contacts.iter().enumerate() {
        for (_, p) in &c.phones {
            let p = one_line(p);
            if p.is_empty() {
                continue;
            }
            let ph = parse_phone(&p).unwrap();
            if ph.class == vcardkit::PhoneClass::Mobile {
                let v = by.entry((ph.digits, ph.ext)).or_default();
                if !v.contains(&i) {
                    v.push(i);
                }
            }
        }
    }
    let mut sets: Vec<Vec<usize>> = by.into_values().filter(|v| v.len() > 1).collect();
    sets.sort();
    sets.dedup();
    sets.len()
}

#[test]
fn random_contacts_read_back_exactly() {
    let seeds: u64 = std::env::var("VCARDKIT_SEEDS").ok().and_then(|v| v.parse().ok()).unwrap_or(3000);
    let mut contacts = 0usize;
    let mut octets = 0usize;
    let mut shared = 0usize;
    let mut per_version = [0usize; 3];
    for seed in 0..seeds {
        let mut rng = Rng(seed);
        let cards = cards(&mut rng, seed as usize);
        let vcf = vcardkit::write(&cards).unwrap_or_else(|e| panic!("seed {seed}: {e:?}"));
        octets += vcf.len();
        per_version[cards.version as usize] += 1;
        // Byte level: CRLF only, 75 octets, UTF-8 on every physical line.
        assert!(!vcf.replace("\r\n", "").contains(['\r', '\n']), "seed {seed}: a bare CR or LF");
        for l in vcf.split("\r\n") {
            assert!(l.len() <= 75, "seed {seed}: {} octets: {l}", l.len());
            if cards.version == Version::V21 {
                assert!(l.is_ascii(), "seed {seed}: 8-bit text in 2.1: {l}");
            }
        }
        let r = vcardkit::read(vcf.as_bytes());
        // The only finding allowed is the one about the contacts themselves:
        // two of them sharing a mobile number, once per set of contacts.
        let dups = r.findings.iter().filter(|f| f.check == vcardkit::Check::DuplicateContact).count();
        assert_eq!(dups, shared_mobiles(&cards), "seed {seed}: {:?}\n{vcf}", r.findings);
        assert_eq!(dups, r.findings.len(), "seed {seed}: {:?}\n{vcf}", r.findings);
        shared += dups;
        assert_eq!(r.contacts.len(), cards.contacts.len(), "seed {seed}");
        for (want, got) in cards.contacts.iter().zip(&r.contacts) {
            check_contact(seed, &cards, want, got);
        }
        contacts += r.contacts.len();
        // The same input gives the same bytes.
        assert_eq!(vcardkit::write(&cards).unwrap(), vcf, "seed {seed}");
    }
    println!(
        "roundtrip: {seeds} files ({} vCard 2.1, {} 3.0, {} 4.0; {contacts} contacts, {} KB) read back exactly, the same bytes every time; the only findings were the {shared} mobile numbers the generator gave to more than one contact",
        per_version[0],
        per_version[1],
        per_version[2],
        octets / 1024
    );
}

#[test]
fn uids_stay_when_contacts_are_added() {
    let mut cards = NewCards::new(Version::V30);
    let mut a = NewContact::new("홍길동");
    a.phones.push((PhoneKind::Cell, String::from("010-1234-5678")));
    cards.contacts.push(a.clone());
    cards.contacts.push(NewContact::new("김민수"));
    let uids = |cards: &NewCards| -> Vec<String> {
        let vcf = vcardkit::write(cards).unwrap();
        vcardkit::read(vcf.as_bytes()).contacts.iter().map(|c| c.uid.clone().unwrap()).collect()
    };
    let before = uids(&cards);
    cards.contacts.insert(0, NewContact::new("이서연"));
    cards.contacts.push(a.clone()); // the same person twice gets a second UID
    let after = uids(&cards);
    assert_eq!(&after[1..3], &before[..]);
    assert_ne!(after[3], after[1]);
    assert_eq!(after[1], stable_uid(&["홍길동", "01012345678", "", "0"]));
    // 4.0 writes the same UUID as a URN.
    cards.version = Version::V40;
    assert_eq!(uids(&cards)[1], format!("urn:uuid:{}", after[1]));
    println!("roundtrip: UIDs stay when contacts are added before or after");
}

#[test]
fn contacts_that_cannot_be_written_are_all_reported() {
    let mut cards = NewCards::new(Version::V30);
    let mut a = NewContact::new("홍길동");
    a.phones.push((PhoneKind::Cell, String::from("모름")));
    a.emails.push(String::from("hong at example.com"));
    cards.contacts.push(a);
    cards.contacts.push(NewContact::new(""));
    let mut c = NewContact::new("김민수");
    c.urls = vec![String::from("https://example.com/a"), String::from("https://example.com/a b")];
    cards.contacts.push(c);
    cards.contacts.push(NewContact::new("이서연"));
    let errs = vcardkit::write(&cards).unwrap_err();
    let at: Vec<usize> = errs.iter().map(|e| e.contact).collect();
    assert_eq!(at, vec![0, 0, 1, 2]);
    assert!(errs[0].message.contains("모름"));
    assert!(errs[2].message.contains("이름이 없어요"));
}

#[test]
fn every_version_has_its_own_shape() {
    let mut c = NewContact::new("황보민수");
    c.phones = vec![
        (PhoneKind::Cell, String::from("01012345678")),
        (PhoneKind::Fax, String::from("02-123-4567")),
        (PhoneKind::Work, String::from("02-987-6543 내선 12")),
    ];
    c.emails.push(String::from("minsu@example.com"));
    c.addresses = vec![
        (AddressKind::Home, String::from("서울특별시 중구 세종대로 110")),
        (AddressKind::Work, String::from("Room 3, Example Building")),
    ];
    c.birthday = vcardkit::parse_birthday("5월 15일");
    c.uid = Some(String::from("x-1"));
    let write = |v: Version| {
        let mut cards = NewCards::new(v);
        cards.contacts.push(c.clone());
        vcardkit::write(&cards).unwrap()
    };
    let v21 = write(Version::V21);
    for want in [
        "VERSION:2.1\r\n",
        "N;CHARSET=UTF-8;ENCODING=QUOTED-PRINTABLE:=ED=99=A9=EB=B3=B4;=EB=AF=BC=\r\n=EC=88=98;;;\r\n",
        "TEL;CELL:010-1234-5678\r\n",
        "TEL;WORK;FAX:02-123-4567\r\n",
        "TEL;WORK:02-987-6543,12\r\n",
        "EMAIL;INTERNET:minsu@example.com\r\n",
        "ADR;HOME;CHARSET=UTF-8;ENCODING=QUOTED-PRINTABLE:;;=EC=84=9C",
        "ADR;WORK:;;Room 3, Example Building;;;;\r\n",
        "BDAY:--05-15\r\n",
    ] {
        assert!(v21.contains(want), "2.1 lacks {want:?}:\n{v21}");
    }
    assert!(!v21.contains("PRODID"));
    let v30 = write(Version::V30);
    for want in [
        "N:황보;민수;;;\r\n",
        "TEL;TYPE=WORK,FAX:02-123-4567\r\n",
        "TEL;TYPE=WORK:02-987-6543\\,12\r\n",
        "EMAIL;TYPE=INTERNET:minsu@example.com\r\n",
        "ADR;TYPE=HOME:;;서울특별시 중구 세종대로 110;;;;\r\n",
        "ADR;TYPE=WORK:;;Room 3\\, Example Building;;;;\r\n",
        "UID:x-1\r\n",
    ] {
        assert!(v30.contains(want), "3.0 lacks {want:?}:\n{v30}");
    }
    let v40 = write(Version::V40);
    for want in [
        "VERSION:4.0\r\n",
        "TEL;TYPE=cell:010-1234-5678\r\n",
        "TEL;TYPE=work:02-987-6543\\,12\r\n",
        "EMAIL:minsu@example.com\r\n",
        "BDAY:--0515\r\n",
    ] {
        assert!(v40.contains(want), "4.0 lacks {want:?}:\n{v40}");
    }
    for v in [&v21, &v30, &v40] {
        let r = vcardkit::read(v.as_bytes());
        assert!(r.findings.is_empty());
        assert_eq!(r.contacts[0].tels[2].value, "02-987-6543,12");
    }
}

#[test]
fn an_address_is_written_as_people_mail_to_it() {
    let written = |address: &str| {
        let mut cards = NewCards::new(Version::V30);
        let mut c = NewContact::new("홍길동");
        c.emails.push(String::from(address));
        cards.contacts.push(c);
        vcardkit::write(&cards).map(|vcf| vcardkit::read(vcf.as_bytes()).contacts[0].emails[0].value.clone())
    };
    for (typed, want) in [
        ("gildong.hong+note@mail.example.co.kr", "gildong.hong+note@mail.example.co.kr"),
        ("홍길동@회사.한국", "홍길동@회사.한국"),
        ("mailto:gildong@example.com", "gildong@example.com"),
    ] {
        assert_eq!(written(typed).as_deref(), Ok(want));
    }
    // No part of an address: `\n` in one would read back as a line break, and
    // nobody could mail to the last two.
    for typed in ["corp\\new@example.com", "gildong@example.com(회사)", "E-mail:gildong@example.com"] {
        let why = "주소에 쓸 수 없는 글자(, ; : < > \" \\ 또는 괄호)가 있어요";
        let errs = written(typed).unwrap_err();
        assert_eq!(errs[0].message, format!("이메일 주소가 아니에요(값: {typed}): {why}"));
    }
}
