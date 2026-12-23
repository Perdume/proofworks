//! Folding (3.0, 4.0) and quoted-printable soft line breaks (2.1) at every
//! boundary: no physical line over 75 octets, no character cut in two, and
//! the reader gives the value back. Every Hangul syllable is tried at every
//! one of the 75 offsets a fold or a soft line break can fall on.
use vcardkit::{MAX_OCTETS, fold, qp_decode, qp_line, unfold};

fn check_fold(line: &str) {
    let mut out = String::new();
    fold(&mut out, line);
    assert!(out.ends_with("\r\n"));
    let body = &out[..out.len() - 2];
    for (i, phys) in body.split("\r\n").enumerate() {
        assert!(phys.len() <= MAX_OCTETS, "physical line {i} has {} octets: {line:?}", phys.len());
        if i > 0 {
            assert!(phys.starts_with(' '), "continuation {i} does not start with a space");
            assert!(phys.len() > 1, "empty continuation line");
        }
        assert!(!phys.as_bytes().first().is_some_and(|b| (0x80..0xc0).contains(b)));
    }
    assert_eq!(unfold(&out), format!("{line}\r\n"), "unfold does not give the line back");
    let (lines, lay) = vcardkit::scan(out.as_bytes());
    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0].raw, line.as_bytes());
    assert_eq!((lay.split.n, lay.long.n), (0, 0));
}

/// The soft line breaks of `qp_line` fall between characters, every
/// physical line is at most 75 octets, and decoding gives the value back.
fn check_qp(head: &str, value: &str) {
    let mut out = String::new();
    qp_line(&mut out, head, value);
    assert!(out.ends_with("\r\n"));
    let body = &out[..out.len() - 2];
    let phys: Vec<&str> = body.split("\r\n").collect();
    let mut joined = Vec::new();
    for (i, p) in phys.iter().enumerate() {
        assert!(p.len() <= MAX_OCTETS, "physical line {i} has {} octets: {value:?}", p.len());
        assert!(p.is_ascii());
        let seg = if i == 0 { &p[head.len() + 1..] } else { p };
        // Not text that reads as a line of its own, or as a fold.
        assert!(i == 0 || p.starts_with('='), "line {i} starts with text: {p:?}");
        let last = i + 1 == phys.len();
        let seg = if last {
            seg
        } else {
            seg.strip_suffix('=').unwrap_or_else(|| panic!("line {i} has no soft line break: {p:?}"))
        };
        // Each segment decodes to whole characters.
        let d = qp_decode(seg.as_bytes());
        assert_eq!(d.bad, 0);
        assert!(std::str::from_utf8(&d.bytes).is_ok(), "segment {i} cuts a character: {seg:?}");
        joined.extend_from_slice(seg.as_bytes());
    }
    let d = qp_decode(&joined);
    let want = value.replace("\r\n", "\n").replace('\n', "\r\n");
    assert_eq!(String::from_utf8(d.bytes).unwrap(), want);
}

#[test]
fn every_hangul_syllable_at_every_offset() {
    let mut n = 0u64;
    let mut q = 0u64;
    for pad in 0..MAX_OCTETS {
        let prefix = format!("X:{}", "a".repeat(pad));
        let qp_pad = "b".repeat(pad);
        for cp in 0xAC00u32..=0xD7A3 {
            let c = char::from_u32(cp).unwrap();
            // Enough of the syllable to cross two folds.
            let line: String = prefix.chars().chain(std::iter::repeat_n(c, 60)).collect();
            check_fold(&line);
            n += 1;
            // A soft line break can fall after any of the 25 =XX of a line:
            // 9 octets a syllable, padding at every offset.
            if cp % 7 == pad as u32 % 7 {
                let value: String = qp_pad.chars().chain(std::iter::repeat_n(c, 20)).collect();
                check_qp("NOTE;CHARSET=UTF-8;ENCODING=QUOTED-PRINTABLE", &value);
                q += 1;
            }
        }
    }
    println!(
        "fold: {n} lines (11,172 Hangul syllables x 75 offsets) fold within 75 octets and unfold exactly; {q} quoted-printable values break between characters"
    );
}

#[test]
fn every_character_width_at_every_offset() {
    let samples =
        ["a", "é", "가", "😀", "\u{1112}\u{1161}\u{11ab}", "👨\u{200d}👩\u{200d}👧", "\u{FEFF}", "\\,", "\t", "="];
    let mut n = 0u64;
    for pad in 0..=3 * MAX_OCTETS {
        for s in samples {
            for reps in [1usize, 25, 26, 80] {
                let line = format!("NOTE:{}{}", "b".repeat(pad), s.repeat(reps));
                check_fold(&line);
                check_qp(
                    "NOTE;CHARSET=UTF-8;ENCODING=QUOTED-PRINTABLE",
                    &format!("{}{}", "c".repeat(pad), s.repeat(reps)),
                );
                n += 2;
            }
        }
    }
    // Every scalar value once, in long lines.
    let all: Vec<char> = (0u32..=0x10FFFF).filter_map(char::from_u32).filter(|c| *c != '\r' && *c != '\n').collect();
    for chunk in all.chunks(997) {
        let line: String = "NOTE:".chars().chain(chunk.iter().copied()).collect();
        check_fold(&line);
        let value: String = chunk.iter().collect();
        check_qp("NOTE;CHARSET=UTF-8;ENCODING=QUOTED-PRINTABLE", &value);
        n += 2;
    }
    println!(
        "fold: {n} lines and values of 1- to 4-octet characters and every Unicode scalar value fold and break exactly"
    );
}

#[test]
fn written_soft_breaks_read_back_with_no_finding() {
    // A 2.1 card whose note breaks at every offset reads back exactly.
    for pad in 0..MAX_OCTETS {
        let note: String = "가".repeat(pad % 9) + &"x".repeat(pad) + &"한글😀\n".repeat(12);
        let mut card = String::from("BEGIN:VCARD\r\nVERSION:2.1\r\nN:Kim;A;;;\r\nFN:A Kim\r\n");
        qp_line(&mut card, "NOTE;CHARSET=UTF-8;ENCODING=QUOTED-PRINTABLE", &note);
        card.push_str("END:VCARD\r\n");
        let r = vcardkit::read(card.as_bytes());
        assert!(r.findings.is_empty(), "{:?}", r.findings);
        assert_eq!(r.contacts[0].notes, vec![note]);
    }
}

#[test]
fn a_soft_break_does_not_end_the_card() {
    // A note that quotes a card, broken at every offset. Readers that split a
    // file at its END:VCARD lines must find one per contact.
    for pad in 0..MAX_OCTETS {
        let mut c = vcardkit::NewContact::new("홍길동");
        c.note = format!("가{}END:VCARD BEGIN:VCARD {}END:VCARD", "x".repeat(pad), "y".repeat(pad));
        let mut cards = vcardkit::NewCards::new(vcardkit::Version::V21);
        cards.contacts.push(c.clone());
        let vcf = vcardkit::write(&cards).unwrap();
        for line in ["BEGIN:VCARD", "END:VCARD"] {
            assert_eq!(vcf.split("\r\n").filter(|l| l.starts_with(line)).count(), 1, "{pad}: {vcf}");
        }
        assert_eq!(vcardkit::read(vcf.as_bytes()).contacts[0].notes, [c.note]);
    }
}

#[test]
fn short_lines_are_not_folded() {
    for len in 0..=MAX_OCTETS {
        let line = "x".repeat(len);
        let mut out = String::new();
        fold(&mut out, &line);
        assert_eq!(out, format!("{line}\r\n"));
    }
}

#[test]
fn unfold_handles_every_line_break() {
    assert_eq!(unfold("A:b\r\n c\n d\r e\r\n\tf"), "A:bcdef");
    assert_eq!(unfold("A:b\r\nB:c"), "A:b\r\nB:c");
    assert_eq!(unfold(""), "");
}

#[test]
fn soft_breaks_from_other_writers() {
    // Android: a soft line break inside a character, transport padding
    // after `=`, lower-case hex; the reader still gives the text back.
    let card = "BEGIN:VCARD\r\nVERSION:2.1\r\nN;CHARSET=UTF-8;ENCODING=QUOTED-PRINTABLE:=ED=99=8D;=EA=B8=\r\n=B8=eb=8f=99;;;\r\n\
FN;CHARSET=UTF-8;ENCODING=QUOTED-PRINTABLE:=ED=99=8D=EA=B8=B8= \t\r\n=EB=8F=99\r\nEND:VCARD\r\n";
    let r = vcardkit::read(card.as_bytes());
    let c = &r.contacts[0];
    assert_eq!(c.full_name.as_deref(), Some("홍길동"));
    assert_eq!(c.name.as_ref().unwrap().given, "길동");
    let ids: Vec<&str> = r.findings.iter().map(|f| f.check.id()).collect();
    assert_eq!(ids, vec!["qp-split-char"]);
}
