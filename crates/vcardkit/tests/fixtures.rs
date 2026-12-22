//! The fixture files (research/vcardkit/make_fixtures.py) give exactly the
//! reviewed findings in tests/data/*/NAME.expected, and the exporter files
//! read to the contacts their apps show.
mod common;

use common::*;
use vcardkit::{Check, PhoneClass, Severity};

fn findings_text(r: &vcardkit::Report) -> String {
    r.findings.iter().map(|f| format!("{} {} {} {}\n", f.severity().as_str(), f.check.id(), f.line, f.count)).collect()
}

fn read(name: &str) -> vcardkit::Report {
    vcardkit::read(&std::fs::read(data(name)).unwrap())
}

#[test]
fn every_fixture_gives_its_reviewed_findings() {
    let mut n = 0;
    let mut rules = std::collections::BTreeSet::new();
    for dir in ["export", "lint"] {
        for p in files_in(&data(dir), "vcf") {
            let r = vcardkit::read(&std::fs::read(&p).unwrap());
            let want = std::fs::read_to_string(p.with_extension("expected")).unwrap();
            assert_eq!(findings_text(&r), want, "{}", p.display());
            rules.extend(r.findings.iter().map(|f| f.check));
            n += 1;
        }
    }
    // Every check is shown by some fixture, except huge-photo, which needs a
    // photo over 1 MB (huge_photos_are_counted_and_reported below).
    let missing: Vec<&str> = Check::ALL.iter().filter(|c| !rules.contains(c)).map(|c| c.id()).collect();
    assert_eq!(missing, ["huge-photo"], "checks no fixture shows");
    println!(
        "fixtures: {n} files give their reviewed findings; {} of {} checks shown, huge-photo by a generated 1.5 MB photo",
        Check::ALL.len() - 1,
        Check::ALL.len()
    );
}

#[test]
fn apple_export_reads_as_contacts_shows_it() {
    let r = read("export/apple.vcf");
    assert_eq!(r.contacts.len(), 3);
    let c = &r.contacts[0];
    assert_eq!(c.version.as_deref(), Some("3.0"));
    assert_eq!(c.full_name.as_deref(), Some("홍길동"));
    let n = c.name.as_ref().unwrap();
    assert_eq!((n.family.as_str(), n.given.as_str()), ("홍", "길동"));
    // item1.TEL + item1.X-ABLabel: the label goes with its number.
    assert_eq!((c.tels[0].value.as_str(), c.tels[0].label.as_deref()), ("010-1234-5678", Some("학교")));
    assert_eq!(c.tels[0].group.as_deref(), Some("item1"));
    assert_eq!(c.tels[1].types, ["CELL", "VOICE"]);
    assert_eq!(c.tels[2].phone.as_ref().unwrap().class, PhoneClass::Seoul);
    assert_eq!(c.emails[0].types, ["INTERNET", "PREF", "WORK"]);
    assert_eq!(c.org, ["가람초등학교", "교무부"]);
    assert_eq!(c.title.as_deref(), Some("교사"));
    // A folded note with an escaped comma and newline.
    assert_eq!(
        c.notes,
        ["학부모 상담은 화요일, 목요일 오후 3시~5시에 합니다.\n교무실 내선 123. 급한 일은 문자로 남겨 주세요."]
    );
    assert_eq!(c.categories, ["학교", "동료"]);
    assert_eq!(c.urls, ["https://garam.es.kr"]);
    let a = &c.adrs[0];
    assert_eq!((a.street.as_str(), a.locality.as_str(), a.region.as_str()), ("세종대로 110", "중구", "서울특별시"));
    assert_eq!((a.code.as_str(), a.country.as_str()), ("04524", "대한민국"));
    // A folded base64 photo is skipped but counted.
    assert_eq!((c.photos, c.photo_bytes), (1, 160));
    // Apple writes year 1604 for a birthday without a year.
    assert_eq!(c.bday.as_deref(), Some("1604-05-15"));

    let c = &r.contacts[1];
    assert_eq!(c.full_name.as_deref(), Some("남궁민수"));
    assert_eq!(c.name.as_ref().unwrap().family, "남궁");
    assert_eq!(c.nickname.as_deref(), Some("하늘이 아빠"));
    assert_eq!(c.tels[0].value, "+82 10-9876-5432");
    assert_eq!(c.tels[0].phone.as_ref().unwrap().domestic(), "010-9876-5432");
    // Apple's built-in label _$!<Other>!$_.
    assert_eq!((c.emails[1].value.as_str(), c.emails[1].label.as_deref()), ("minsu@example.org", Some("Other")));

    // A company card: N is empty, the name is the organization.
    let c = &r.contacts[2];
    assert_eq!(c.display_name(), "가람초등학교 행정실");
    assert!(c.name.as_ref().unwrap().is_empty());
}

#[test]
fn google_export_reads_as_contacts_shows_it() {
    let r = read("export/google.vcf");
    assert_eq!(r.contacts.len(), 3);
    let c = &r.contacts[0];
    assert_eq!(c.full_name.as_deref(), Some("김민지"));
    assert_eq!(c.tels[1].value, "031-123-4567");
    assert_eq!(c.tels[1].label.as_deref(), Some("학원"));
    assert_eq!(c.tels[1].phone.as_ref().unwrap().class, PhoneClass::Area);
    assert_eq!(c.title.as_deref(), Some("2학년 3반 담임"));
    assert_eq!(c.categories, ["myContacts", "학교"]);
    assert_eq!(c.bday.as_deref(), Some("1985-11-03"));
    assert_eq!(c.adrs[0].street, "판교역로 235 에이치스퀘어 N동 8층");
    assert_eq!(r.contacts[1].emails[0].label.as_deref(), Some("회사"));
    let john = &r.contacts[2];
    assert_eq!(john.display_name(), "John Smith");
    let n = john.name.as_ref().unwrap();
    assert_eq!((n.family.as_str(), n.given.as_str()), ("Smith", "John"));
    let ph = john.tels[0].phone.as_ref().unwrap();
    assert_eq!((ph.class, ph.domestic()), (PhoneClass::Foreign, "+12025550123".to_string()));
}

#[test]
fn samsung_export_reads_as_contacts_shows_it() {
    // Android's vCard 2.1: quoted-printable with soft breaks that cut
    // characters, CHARSET=UTF-8, bare TYPE parameters, a BASE64 photo whose
    // lines start with spaces and end with a blank line.
    let r = read("export/samsung.vcf");
    assert_eq!(r.contacts.len(), 3);
    let c = &r.contacts[0];
    assert_eq!(c.version.as_deref(), Some("2.1"));
    assert_eq!(c.full_name.as_deref(), Some("박지우"));
    assert_eq!(c.tels[0].types, ["CELL", "PREF"]);
    assert_eq!(c.tels[1].types, ["HOME"]);
    assert_eq!(c.org, ["다솜고등학교"]);
    assert_eq!(c.title.as_deref(), Some("교감"));
    assert_eq!(
        c.notes,
        ["3학년 2반 박서연 학생 어머니.\n상담 가능 시간: 평일 저녁 7시 이후, 주말은 오전만 가능하다고 하셨음."]
    );
    assert_eq!((c.photos, c.photo_bytes), (1, 160));
    assert_eq!(r.contacts[1].tels[1].phone.as_ref().unwrap().class, PhoneClass::Internet);
    let bank = &r.contacts[2];
    assert_eq!(bank.display_name(), "우리은행 고객센터");
    assert_eq!(bank.tels[0].phone.as_ref().unwrap().class, PhoneClass::Service);
    // The only findings are the low ones every Android export has.
    assert!(r.findings.iter().all(|f| f.severity() == Severity::Low));
}

#[test]
fn outlook_export_reads_as_contacts_shows_it() {
    let r = read("export/outlook.vcf");
    let c = &r.contacts[0];
    assert_eq!(c.version.as_deref(), Some("2.1"));
    assert_eq!(c.full_name.as_deref(), Some("최영희"));
    assert_eq!(c.org, ["한빛상사", "영업부"]);
    assert_eq!(c.title.as_deref(), Some("과장"));
    assert_eq!(c.tels[2].types, ["FAX", "WORK"]);
    assert_eq!(c.urls, ["https://www.hanbit.example"]);
    assert_eq!(c.adrs[0].street, "테헤란로 152");
    assert!(r.findings.iter().all(|f| f.severity() == Severity::Low));
}

#[test]
fn split_utf8_file_still_reads_its_text() {
    let r = read("lint/split-utf8.vcf");
    let c = &r.contacts[0];
    assert_eq!(c.full_name.as_deref(), Some("이수아"));
    assert_eq!(
        c.notes,
        ["학부모 총회 안내: 3월 9일 오후 3시 본관 3층 시청각실에서 열립니다. 참석 여부를 알려 주세요."]
    );
}

#[test]
fn utf16_files_are_read_and_reported() {
    // Old macOS Address Book exports and Notepad's "유니코드" are UTF-16.
    let r = read("lint/utf16.vcf");
    let names: Vec<String> = r.contacts.iter().map(|c| c.display_name()).collect();
    assert_eq!(names, ["송하은", "Jisoo Kim"]);
    assert_eq!(r.contacts[0].tels[0].value, "010-2468-1357");
    assert_eq!(r.contacts[0].org, ["다솜피아노학원"]);
    assert_eq!(r.contacts[1].emails[0].value, "jisoo.kim@example.com");
    // Little-endian without a byte order mark, and an odd last octet.
    let text = "BEGIN:VCARD\r\nVERSION:3.0\r\nN:홍;길동;;;\r\nFN:홍길동\r\nEND:VCARD\r\n";
    let mut le: Vec<u8> = text.encode_utf16().flat_map(u16::to_le_bytes).collect();
    le.push(b'x');
    let r = vcardkit::read(&le);
    assert_eq!(r.contacts[0].full_name.as_deref(), Some("홍길동"));
    let f: Vec<_> = r.findings.iter().map(|f| (f.check, f.line)).collect();
    assert_eq!(f[0], (Check::Utf16, 1));
    // UTF-8 text with NUL octets is not taken for UTF-16.
    assert!(
        vcardkit::read(b"BEGIN:VCARD\r\nFN:a\0b\r\nEND:VCARD\r\n").findings.iter().all(|f| f.check != Check::Utf16)
    );
}

#[test]
fn legacy_charsets_go_to_the_callers_decoder() {
    // The engine has no EUC-KR table; the caller (hanenc, an app) passes one.
    // This one knows just the syllables of the fixture.
    let table: &[(&[u8], char)] = &[
        (b"\xc3\xd6", '최'),
        (b"\xbf\xb5", '영'),
        (b"\xc8\xf1", '희'),
        (b"\xc7\xd1", '한'),
        (b"\xba\xfb", '빛'),
        (b"\xbb\xf3", '상'),
        (b"\xbb\xe7", '사'),
        (b"\xbe\xf7", '업'),
        (b"\xba\xce", '부'),
        (b"\xc5\xd7", '테'),
        (b"\xc7\xec", '헤'),
        (b"\xb6\xf5", '란'),
        (b"\xb7\xce", '로'),
    ];
    let seen = std::cell::RefCell::new(Vec::<String>::new());
    let decode = |cs: &str, b: &[u8]| -> Option<String> {
        seen.borrow_mut().push(cs.to_string());
        let mut out = String::new();
        let mut i = 0;
        while i < b.len() {
            if b[i].is_ascii() {
                out.push(b[i] as char);
                i += 1;
            } else {
                let (_, c) = table.iter().find(|(k, _)| b[i..].starts_with(k))?;
                out.push(*c);
                i += 2;
            }
        }
        Some(out)
    };
    let bytes = std::fs::read(data("lint/outlook-cp949.vcf")).unwrap();
    let r = vcardkit::read_with(&bytes, &decode);
    let c = &r.contacts[0];
    assert_eq!(c.full_name.as_deref(), Some("최영희"));
    let n = c.name.as_ref().unwrap();
    assert_eq!((n.family.as_str(), n.given.as_str()), ("최", "영희"));
    assert_eq!(c.org, ["한빛상사", "영업부"]);
    assert!(seen.borrow().iter().all(|cs| cs == "KS_C_5601-1987"), "{:?}", seen.borrow());
    // The finding stays: phones still read the file as UTF-8.
    assert!(r.findings.iter().any(|f| f.check == Check::LegacyCharset && f.severity() == Severity::High));
    // Without a decoder the text keeps U+FFFD where the octets were.
    let plain = vcardkit::read(&bytes);
    assert!(plain.contacts[0].full_name.as_deref().unwrap().contains('\u{FFFD}'));
    assert_eq!(findings_text(&plain), findings_text(&r));
}

#[test]
fn octets_that_are_not_utf8_go_to_the_decoder_with_no_charset() {
    let bytes = std::fs::read(data("lint/not-utf8.vcf")).unwrap();
    let seen = std::cell::RefCell::new(Vec::<String>::new());
    let decode = |cs: &str, _: &[u8]| -> Option<String> {
        seen.borrow_mut().push(cs.to_string());
        Some("(decoded)".to_string())
    };
    let r = vcardkit::read_with(&bytes, &decode);
    assert!(!seen.borrow().is_empty());
    assert!(seen.borrow().iter().all(String::is_empty));
    assert!(r.contacts.iter().any(|c| c.full_name.as_deref() == Some("(decoded)")));
}

#[test]
fn cp949_that_is_valid_utf8_goes_to_the_decoder() {
    let card = |fn_value: &[u8]| [b"BEGIN:VCARD\r\nVERSION:4.0\r\nFN:", fn_value, b"\r\nEND:VCARD\r\n"].concat();
    let decode = |_: &str, b: &[u8]| -> Option<String> {
        Some(match b {
            b"\xc8\xab\xc3\xa2\xc8\xa3" => String::from("홍창호"),
            b"\xc8\xab \xc3\xa2\xc8\xa3 (A\xc8\xa3)" => String::from("홍 창호 (A호)"),
            other => panic!("{other:x?}"),
        })
    };
    // 홍창호 in CP949 is `ȫâȣ` in UTF-8.
    for (value, name) in
        [(&b"\xc8\xab\xc3\xa2\xc8\xa3"[..], "홍창호"), (b"\xc8\xab \xc3\xa2\xc8\xa3 (A\xc8\xa3)", "홍 창호 (A호)")]
    {
        let r = vcardkit::read_with(&card(value), &decode);
        assert_eq!(r.contacts[0].full_name.as_deref(), Some(name));
        assert_eq!(findings_text(&r), "high not-utf8 3 1\n");
    }
    // Text that is UTF-8 stays as it is, whatever its accents and signs.
    let names =
        ["José Núñez", "Müller", "Dương Thị Ánh", "Đỗ Phương", "홍창호", "é", "öö", "···", "25° ± 1°", "£½ · ß", "ȫ ȣ"];
    for name in names {
        let r = vcardkit::read_with(&card(name.as_bytes()), &decode);
        assert_eq!(r.contacts[0].full_name.as_deref(), Some(name));
        assert!(r.findings.is_empty(), "{name}: {:?}", r.findings);
    }
    // So does anything in a file with other UTF-8 text.
    let r = vcardkit::read_with(&card("ȫâȣ\r\nNOTE:김민수".as_bytes()), &decode);
    assert_eq!(r.contacts[0].full_name.as_deref(), Some("ȫâȣ"));
    assert!(r.findings.is_empty(), "{:?}", r.findings);
    // And a file that says what it is.
    let vcf = String::from_utf8(card("ȫâȣ".as_bytes())).unwrap();
    let with_bom = format!("\u{feff}{vcf}");
    let utf16: Vec<u8> = with_bom.encode_utf16().flat_map(u16::to_le_bytes).collect();
    for (bytes, check) in [(with_bom.as_bytes(), Check::Bom), (&utf16, Check::Utf16)] {
        let r = vcardkit::read_with(bytes, &decode);
        assert_eq!(r.contacts[0].full_name.as_deref(), Some("ȫâȣ"));
        assert_eq!(r.findings.iter().map(|f| f.check).collect::<Vec<_>>(), [check]);
    }
}

#[test]
fn huge_photos_are_counted_and_reported() {
    // 1.5 MB of photo, base64 folded at 75 octets, between two small cards.
    let b64: String = (0..2_000_000u32)
        .map(|i| b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/"[(i % 64) as usize] as char)
        .collect();
    let mut photo = String::from("PHOTO;ENCODING=b;TYPE=JPEG:");
    let mut first = true;
    let mut rest = b64.as_str();
    while !rest.is_empty() {
        let take = if first { 75 - photo.len() } else { 74 }.min(rest.len());
        if !first {
            photo.push_str("\r\n ");
        }
        photo.push_str(&rest[..take]);
        rest = &rest[take..];
        first = false;
    }
    let vcf = format!(
        "BEGIN:VCARD\r\nVERSION:3.0\r\nN:김;민수;;;\r\nFN:김민수\r\nEND:VCARD\r\n\
         BEGIN:VCARD\r\nVERSION:3.0\r\nN:이;서연;;;\r\nFN:이서연\r\n{photo}\r\nTEL;TYPE=CELL:010-1111-2222\r\nEND:VCARD\r\n\
         BEGIN:VCARD\r\nVERSION:3.0\r\nN:박;지우;;;\r\nFN:박지우\r\nEND:VCARD\r\n"
    );
    let r = vcardkit::read(vcf.as_bytes());
    assert_eq!(r.contacts.len(), 3);
    let c = &r.contacts[1];
    assert_eq!((c.photos, c.photo_bytes), (1, 1_500_000));
    assert_eq!(c.tels[0].value, "010-1111-2222");
    let f: Vec<_> = r.findings.iter().map(|f| (f.check, f.line, f.count)).collect();
    assert_eq!(f, [(Check::HugePhoto, 10, 1)]);
    assert!(r.findings[0].message.contains("1464KB"), "{}", r.findings[0].message);
    // vCard 4.0 puts the picture in a data: URI.
    let mut folded = String::new();
    vcardkit::fold(&mut folded, &format!("PHOTO:data:image/jpeg;base64,{b64}"));
    let folded = folded.trim_end();
    let vcf = format!("BEGIN:VCARD\r\nVERSION:4.0\r\nFN:이서연\r\n{folded}\r\nEND:VCARD\r\n");
    let r = vcardkit::read(vcf.as_bytes());
    assert_eq!((r.contacts[0].photos, r.contacts[0].photo_bytes), (1, 1_500_000));
    assert_eq!(r.findings.iter().map(|f| (f.check, f.line)).collect::<Vec<_>>(), [(Check::HugePhoto, 4)]);
}

#[test]
fn values_are_read_by_their_type() {
    let card = |version: &str, line: &str| {
        let vcf = format!("BEGIN:VCARD\r\nVERSION:{version}\r\nN:홍;길동;;;\r\nFN:홍길동\r\n{line}\r\nEND:VCARD\r\n");
        vcardkit::read(vcf.as_bytes())
    };
    // A birthday is a date unless it says VALUE=text (RFC 6350 6.2.5).
    for (version, line, bad) in [
        ("3.0", "BDAY:1990-02-30", true),
        ("3.0", "BDAY;VALUE=date:1990-05-15", false),
        ("3.0", "BDAY;VALUE=date:1990-02-30", true),
        ("3.0", "BDAY;value=DATE:5월 15일", true),
        ("3.0", "BDAY;VALUE=date-time:1990-05-15T00:00:00Z", false),
        ("4.0", "BDAY;VALUE=date-and-or-time:--0515", false),
        ("4.0", "BDAY;VALUE=date-and-or-time:--0532", true),
        ("4.0", "BDAY;VALUE=text:circa 1800", false),
        ("4.0", "BDAY;VALUE=text:음력 5월 15일", false),
    ] {
        let r = card(version, line);
        let f: Vec<_> = r.findings.iter().map(|f| (f.check, f.line)).collect();
        assert_eq!(f, if bad { vec![(Check::BadBday, 5)] } else { vec![] }, "{line}");
    }
    // A phone-number is a text value (RFC 2426 2.4.3); a link is not.
    let r = card("3.0", "TEL;VALUE=phone-number:02-123-4567\\,12\r\nURL;VALUE=uri:https://example.com/a,b;c");
    assert_eq!(r.contacts[0].tels[0].value, "02-123-4567,12");
    assert_eq!(r.contacts[0].urls, ["https://example.com/a,b;c"]);
    assert!(r.findings.is_empty(), "{:?}", r.findings);
}

#[test]
fn findings_of_one_kind_stop_at_fifty() {
    let mut vcf = String::new();
    for i in 0..120 {
        vcf.push_str(&format!(
            "BEGIN:VCARD\r\nVERSION:3.0\r\nN:김;민수{i};;;\r\nFN:김민수{i}\r\nTEL:010-{i}\r\nEND:VCARD\r\n"
        ));
    }
    let r = vcardkit::read(vcf.as_bytes());
    let bad: Vec<_> = r.findings.iter().filter(|f| f.check == Check::BadPhone).collect();
    assert_eq!(bad.len(), vcardkit::MAX_PER_CHECK + 1);
    let last = bad.iter().find(|f| f.message.starts_with("같은 문제가")).unwrap();
    assert_eq!(last.message, "같은 문제가 70건 더 있어요");
    assert_eq!((last.line, last.count), (5 + 6 * 50, 70));
    assert_eq!(r.contacts.len(), 120);
}

#[test]
fn json_is_one_line_with_balanced_brackets() {
    for dir in ["export", "lint"] {
        for p in files_in(&data(dir), "vcf") {
            let j = vcardkit::read(&std::fs::read(&p).unwrap()).to_json();
            assert!(!j.contains('\n'));
            assert!(balanced(&j), "{}: {j}", p.display());
        }
    }
}
