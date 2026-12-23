//! Any bytes: no panic, findings in order and inside the file, JSON that
//! stays one balanced line; any text a person types: the writer either says
//! which contact it cannot write or writes a file that reads back clean; and
//! time linear in the input, also on inputs built to be slow.
mod common;

use common::*;
use std::time::Instant;
use vcardkit::{AddressKind, Check, Column, NewCards, NewContact, PhoneKind, PhoneStyle, Version, left_out};

fn invariants(input: &[u8]) {
    let r = vcardkit::read(input);
    for w in r.findings.windows(2) {
        let (a, b) = (&w[0], &w[1]);
        assert!(
            a.severity() > b.severity() || (a.severity() == b.severity() && a.line <= b.line),
            "findings out of order"
        );
    }
    for f in &r.findings {
        assert!(f.line <= r.layout.lines, "finding on line {} of {}", f.line, r.layout.lines);
        assert!(f.count >= 1 && !f.message.is_empty());
        assert!(f.rule().starts_with("vcardkit/"));
    }
    let per = r.findings.iter().fold(std::collections::BTreeMap::new(), |mut m, f| {
        *m.entry(f.check).or_insert(0usize) += 1;
        m
    });
    assert!(per.values().all(|n| *n <= vcardkit::MAX_PER_CHECK + 1));
    let j = r.to_json();
    assert!(!j.contains('\n') && !j.contains('\r'));
    assert!(balanced(&j), "{j}");
    for c in &r.contacts {
        let _ = c.display_name();
        for t in &c.tels {
            if let Some(p) = &t.phone {
                let _ = (p.domestic(), p.international());
            }
        }
    }
}

fn seeds() -> Vec<Vec<u8>> {
    let mut v: Vec<Vec<u8>> = Vec::new();
    for dir in ["export", "lint", "oracle"] {
        for p in files_in(&data(dir), "vcf") {
            v.push(std::fs::read(p).unwrap());
        }
    }
    let mut rng = Rng(99);
    for i in 0..20 {
        v.push(vcardkit::write(&cards(&mut rng, i)).unwrap().into_bytes());
    }
    v
}

const TOKENS: &[&[u8]] = &[
    b"BEGIN:VCARD\r\n",
    b"END:VCARD\r\n",
    b"VERSION:2.1\r\n",
    b"VERSION:3.0\r\n",
    b"VERSION:4.0\r\n",
    b"N:",
    b"FN:",
    b"TEL;CELL:",
    b"TEL;TYPE=CELL:010-1234-5678\r\n",
    b"item1.",
    b"X-ABLabel:",
    b";CHARSET=UTF-8",
    b";CHARSET=EUC-KR",
    b";ENCODING=QUOTED-PRINTABLE:",
    b";ENCODING=BASE64:",
    b"PHOTO;ENCODING=b:",
    b"=\r\n",
    b"=EA=B0",
    b"=80",
    b"=",
    b"\r\n ",
    b"\r\n\t",
    b"\r\n\r\n",
    b"\n",
    b"\r",
    b":",
    b";",
    b"\"",
    b",",
    b"\\",
    b"\\n",
    b"^",
    b"\xea\xb0",
    b"\x80",
    b"\xff",
    b"\xc3\xd6",
    b"\xef\xbb\xbf",
    b"+82",
    b"010-",
    b"9",
    b"@",
    b"BDAY:",
    b"--",
    b"\x00",
    b"\x7f",
];

#[test]
fn random_and_mutated_inputs_never_panic() {
    let n: usize = std::env::var("VCARDKIT_FUZZ").ok().and_then(|v| v.parse().ok()).unwrap_or(40_000);
    let seeds = seeds();
    let mut rng = Rng(7);
    for i in 0..n {
        let mut b: Vec<u8> = if i % 4 == 0 {
            (0..rng.below(400)).flat_map(|_| rng.pick(TOKENS).to_vec()).collect()
        } else {
            rng.pick(&seeds).clone()
        };
        for _ in 0..1 + rng.below(8) {
            if b.is_empty() {
                b.extend_from_slice(rng.pick(TOKENS));
                continue;
            }
            let at = rng.below(b.len() as u64 + 1) as usize;
            match rng.below(6) {
                0 => {
                    let at = at.min(b.len() - 1);
                    b[at] = rng.next() as u8;
                }
                1 => b.splice(at..at, rng.pick(TOKENS).iter().copied()).for_each(drop),
                2 => b.truncate(at),
                3 => {
                    let end = (at + rng.below(200) as usize).min(b.len());
                    b.drain(at..end);
                }
                4 => {
                    let end = (at + rng.below(300) as usize).min(b.len());
                    let chunk = b[at..end].to_vec();
                    b.splice(at..at, chunk).for_each(drop);
                }
                _ => b.splice(at..at, std::iter::repeat_n(b' ', 1 + rng.below(3) as usize)).for_each(drop),
            }
        }
        invariants(&b);
    }
    println!(
        "robustness: {n} random and mutated inputs without a panic, findings ordered and capped, JSON one balanced line"
    );
}

/// Any Unicode scalar value, with more of the ones that break writers.
fn any_text(rng: &mut Rng, max: u64) -> String {
    let mut s = String::new();
    for _ in 0..rng.below(max + 1) {
        let c = match rng.below(10) {
            0 => char::from_u32(rng.below(0x20) as u32).unwrap(),
            1 => *rng.pick(&['\u{7f}', '\u{85}', '\u{2028}', '\u{2029}', '\u{feff}', '\u{200b}', '\u{fffd}', '\u{a0}']),
            2 => *rng.pick(&['\\', ';', ',', ':', '"', '=', '^', '\'', '<', '>', '|', ' ']),
            3..=5 => char::from_u32(0xac00 + rng.below(11_172) as u32).unwrap(),
            6 => char::from_u32(0x1100 + rng.below(0x100) as u32).unwrap(),
            7 => char::from_u32(0x1f300 + rng.below(0x300) as u32).unwrap(),
            _ => loop {
                if let Some(c) = char::from_u32(rng.below(0x11_0000) as u32) {
                    break c;
                }
            },
        };
        s.push(c);
    }
    s
}

fn any_contact(rng: &mut Rng, i: usize) -> NewContact {
    let mut c = NewContact::new(&any_text(rng, 12));
    if rng.chance(200) {
        c.family = Some(any_text(rng, 4));
        c.given = Some(any_text(rng, 6));
    }
    for _ in 0..rng.below(4) {
        let kind = *rng.pick(&[PhoneKind::Cell, PhoneKind::Home, PhoneKind::Work, PhoneKind::Fax, PhoneKind::Other]);
        let p = if rng.chance(950) { phone(rng) } else { any_text(rng, 14) };
        c.phones.push((kind, p));
    }
    for k in 0..rng.below(3) {
        c.emails.push(if rng.chance(950) { format!("u{i}.{k}@example.com") } else { any_text(rng, 10) });
    }
    if rng.chance(500) {
        c.org = any_text(rng, 10);
        c.department = any_text(rng, 6);
    }
    if rng.chance(400) {
        c.title = any_text(rng, 8);
    }
    if rng.chance(400) {
        c.addresses.push((*rng.pick(&[AddressKind::Home, AddressKind::Work]), any_text(rng, 40)));
    }
    if rng.chance(600) {
        c.note = any_text(rng, 200);
    }
    for _ in 0..rng.below(3) {
        c.groups.push(any_text(rng, 6));
    }
    if rng.chance(100) {
        c.urls.push(any_text(rng, 20));
    }
    if rng.chance(200) {
        c.uid = Some(any_text(rng, 20));
    }
    c
}

#[test]
fn any_text_is_written_clean_or_refused_by_contact() {
    let n: usize = std::env::var("VCARDKIT_FUZZ").ok().and_then(|v| v.parse::<usize>().ok()).map_or(4_000, |v| v / 10);
    let mut rng = Rng(11);
    let (mut written, mut refused) = (0usize, 0usize);
    for i in 0..n {
        let version = *rng.pick(&[Version::V21, Version::V30, Version::V40]);
        let mut cards = NewCards::new(version);
        if rng.chance(300) {
            cards.phone_style = PhoneStyle::International;
        }
        cards.contacts = (0..1 + rng.below(4)).map(|k| any_contact(&mut rng, i * 10 + k as usize)).collect();
        match vcardkit::write(&cards) {
            Ok(vcf) => {
                written += 1;
                let r = vcardkit::read(vcf.as_bytes());
                let other: Vec<_> = r.findings.iter().filter(|f| f.check != Check::DuplicateContact).collect();
                assert!(other.is_empty(), "case {i}: {other:?}\n{vcf}");
                assert_eq!(r.contacts.len(), cards.contacts.len(), "case {i}");
                for l in vcf.split("\r\n") {
                    assert!(l.len() <= 75, "case {i}: {l}");
                }
                assert_eq!(vcardkit::write(&cards).unwrap(), vcf);
            }
            Err(errs) => {
                refused += 1;
                assert!(!errs.is_empty());
                for e in &errs {
                    assert!(e.contact < cards.contacts.len() && !e.message.is_empty());
                }
                for w in errs.windows(2) {
                    assert!(w[0].contact <= w[1].contact);
                }
            }
        }
    }
    println!(
        "robustness: {n} files of any text (controls, U+2028, BOMs, lone jamo, emoji, every escape): {written} written and read back clean, {refused} refused with the contact and the reason"
    );
}

/// Every filled cell of a row is in its contact, or `left_out` names it.
fn nothing_is_lost(cols: &[Option<Column>], cells: &[&str], c: &NewContact) {
    let out = left_out(cols, cells);
    let digits = |s: &str| s.chars().filter(char::is_ascii_digit).count();
    // Pieces of a cell; the ones that say "none" hold nothing.
    let all_in = |v: &str, seps: &[char], held: &[String]| {
        let none = |p: &str| matches!(p, "" | "-" | "--" | "없음" | "x" | "X" | "N/A" | "n/a");
        v.split(seps).map(str::trim).all(|p| none(p) || held.iter().any(|h| h == p))
    };
    for (i, v) in cells.iter().map(|v| v.trim()).enumerate().filter(|(_, v)| !v.is_empty()) {
        let col = cols.get(i).copied().flatten();
        let held = match (out.iter().find(|u| u.0 == i), col) {
            (Some((_, None)), None) => true,
            (Some((_, Some(used))), Some(_)) => cols[*used] == col && *used < i && cells[*used].trim() != v,
            (Some(_), _) | (None, None) => false,
            (None, Some(col)) => match col {
                Column::Name => c.name == v || c.given.as_deref() == Some(v),
                Column::Family => c.family.as_deref() == Some(v),
                Column::Given => c.given.as_deref() == Some(v),
                Column::Phone(kind) => {
                    digits(v) <= c.phones.iter().filter(|p| p.0 == kind).map(|p| digits(&p.1)).sum::<usize>()
                }
                Column::Email => all_in(v, &[',', ';', ' ', '\n'], &c.emails),
                Column::Org => c.org == v,
                Column::Department => c.department == v,
                Column::Title => c.title == v,
                Column::Address(kind) => c.addresses.iter().any(|a| a.0 == kind && a.1 == v),
                Column::Url => c.urls.iter().any(|u| u == v),
                Column::Uid => c.uid.as_deref() == Some(v),
                Column::Note => c.note.contains(&v.replace("\\n", "\n")),
                Column::Birthday => c.birthday.is_some(),
                Column::Groups => all_in(v, &[',', '/', ';', '\n'], &c.groups),
            },
        };
        assert!(held, "cell {i} ({col:?}) of {cells:?} is not in {c:?}, and left_out says {out:?}");
    }
}

#[test]
fn table_rows_of_any_text_never_panic() {
    let headings = [
        "이름",
        "성",
        "이름(성 제외)",
        "휴대폰",
        "전화번호",
        "집 전화",
        "회사 전화",
        "팩스",
        "이메일",
        "회사",
        "부서",
        "직책",
        "주소",
        "메모",
        "생일",
        "그룹",
        "홈페이지",
        "UID",
        "비고",
        "Name",
        "Mobile",
        "E-mail",
        "Birthday",
        "무엇",
    ];
    let mut rng = Rng(13);
    let mut ok = 0;
    for i in 0..2_000 {
        let cols: Vec<Option<vcardkit::Column>> =
            (0..1 + rng.below(8)).map(|_| vcardkit::column_of(rng.pick(&headings))).collect();
        let cells: Vec<String> = (0..rng.below(10))
            .map(|_| match rng.below(4) {
                0 => phone(&mut rng),
                1 => text(&mut rng, 6),
                2 => any_text(&mut rng, 10),
                _ => String::new(),
            })
            .collect();
        let cells: Vec<&str> = cells.iter().map(String::as_str).collect();
        if let Ok(c) = vcardkit::contact_from_row(&cols, &cells) {
            nothing_is_lost(&cols, &cells, &c);
            let mut cards = NewCards::new(Version::V30);
            cards.contacts.push(c);
            if let Ok(vcf) = vcardkit::write(&cards) {
                ok += 1;
                assert!(vcardkit::read(vcf.as_bytes()).findings.is_empty(), "row {i}: {vcf}");
            }
        }
    }
    println!(
        "robustness: 2000 table rows of any text without a panic; {ok} became clean contacts that hold every cell but the ones left_out names"
    );
}

fn per_mb(build: &dyn Fn(usize) -> Vec<u8>, small: usize, big: usize) -> (f64, f64) {
    let time = |b: &[u8]| {
        let mut best = f64::MAX;
        for _ in 0..3 {
            let t = Instant::now();
            let r = vcardkit::read(b);
            std::hint::black_box(&r);
            best = best.min(t.elapsed().as_secs_f64());
        }
        best
    };
    let (a, b) = (build(small), build(big));
    (time(&a) / (a.len() as f64 / 1e6), time(&b) / (b.len() as f64 / 1e6))
}

#[test]
fn time_is_linear_in_the_input() {
    // Sizes past the caches, best of three, and a generous bound: a runner
    // that is busy for a moment must not fail the gate (GAPS A1).
    let contacts = |n: usize| {
        let mut rng = Rng(5);
        let mut s = String::new();
        let mut i = 0;
        while s.len() < n {
            s.push_str(&vcardkit::write(&cards(&mut rng, i)).unwrap());
            i += 1;
        }
        s.into_bytes()
    };
    let utf16 = |n: usize| {
        let text = String::from_utf8(contacts(n / 2)).unwrap();
        let mut b = vec![0xff, 0xfe];
        b.extend(text.encode_utf16().flat_map(u16::to_le_bytes));
        b
    };
    let shared = |n: usize| {
        // Every number shared by two contacts: one duplicate finding each.
        let mut s = String::new();
        let mut i = 0u64;
        while s.len() < n {
            let num = format!("010-{:04}-{:04}", (i / 2 / 10_000) % 10_000, (i / 2) % 10_000);
            s.push_str(&format!("BEGIN:VCARD\r\nVERSION:3.0\r\nFN:김{i}\r\nN:김;{i};;;\r\nTEL:{num}\r\nEND:VCARD\r\n"));
            i += 1;
        }
        s.into_bytes()
    };
    let one_line = |n: usize| {
        let mut s = b"BEGIN:VCARD\r\nVERSION:3.0\r\nX-LONG;A=\"".to_vec();
        s.extend(std::iter::repeat_n(b'a', n));
        s.extend_from_slice(b"\":v\r\nEND:VCARD\r\n");
        s
    };
    let folds = |n: usize| {
        let mut s = b"BEGIN:VCARD\r\nVERSION:3.0\r\nFN:x\r\nNOTE:".to_vec();
        while s.len() < n {
            s.extend_from_slice("\r\n \\,가\\n".as_bytes());
        }
        s.extend_from_slice(b"\r\nEND:VCARD\r\n");
        s
    };
    let soft_breaks = |n: usize| {
        let mut s = b"BEGIN:VCARD\r\nVERSION:2.1\r\nN:x\r\nNOTE;CHARSET=UTF-8;ENCODING=QUOTED-PRINTABLE:".to_vec();
        while s.len() < n {
            s.extend_from_slice(b"=EA=B0=80=EA=\r\n=B0=80=20=\r\n");
        }
        s.extend_from_slice(b"x\r\nEND:VCARD\r\n");
        s
    };
    let base64 = |n: usize| {
        let mut s = b"BEGIN:VCARD\r\nVERSION:2.1\r\nN:x\r\nPHOTO;ENCODING=BASE64;TYPE=JPEG:".to_vec();
        while s.len() < n {
            s.extend_from_slice(
                b"\r\n/9j/4AAQSkZJRgABAQEASABIAAD/2wBDAAMCAgICAgMCAgIDAwMDBAYEBAQEBAgGBgUGCQgKCgkICQkKDA8M",
            );
        }
        s.extend_from_slice(b"\r\n\r\nEND:VCARD\r\n");
        s
    };
    let nesting = |n: usize| {
        let mut s = Vec::new();
        while s.len() < n {
            s.extend_from_slice(b"BEGIN:VCARD\r\n");
        }
        s
    };
    let ends = |n: usize| {
        let mut s = Vec::new();
        while s.len() < n {
            s.extend_from_slice(b"END:VCARD\r\nTEL:1\r\n");
        }
        s
    };
    let params = |n: usize| {
        let mut s = b"BEGIN:VCARD\r\nVERSION:3.0\r\nTEL".to_vec();
        while s.len() < n {
            s.extend_from_slice(b";TYPE=CELL,VOICE;X=\"a:b\"");
        }
        s.extend_from_slice(b":010-1234-5678\r\nEND:VCARD\r\n");
        s
    };
    let mut worst: f64 = 0.0;
    for (name, f) in [
        ("contacts", &contacts as &dyn Fn(usize) -> Vec<u8>),
        ("UTF-16", &utf16),
        ("shared numbers", &shared),
        ("one 16 MB line", &one_line),
        ("folds", &folds),
        ("soft line breaks", &soft_breaks),
        ("base64 lines", &base64),
        ("nested BEGIN", &nesting),
        ("unpaired END", &ends),
        ("parameters", &params),
    ] {
        let (small, big) = per_mb(f, 2 << 20, 16 << 20);
        let ratio = big / small;
        worst = worst.max(ratio);
        println!(
            "linear time: {name}: {:.1} ms/MB at 2 MB, {:.1} ms/MB at 16 MB ({ratio:.2}x)",
            small * 1e3,
            big * 1e3
        );
        assert!(ratio < 3.0, "{name}: {ratio:.2}x per MB at 8 times the size");
    }
    println!("linear time: 16 MB inputs cost at most {worst:.2}x per MB of 2 MB ones");
}
