//! The public API: part lookup, format detection, plain text, options, marks,
//! JSON offsets, errors; and invariants over every fixture in every reading.

mod common;

use common::{Json, fixtures, load_dir, parse};
use doctext::*;

fn para(text: &str) -> Block {
    Block::Para(Para { text: text.into(), ..Para::default() })
}

#[test]
fn parts_lookup_and_detect() {
    let mut p = Parts::new();
    assert!(p.is_empty());
    p.insert("/word/document.xml", b"<w:document/>");
    p.insert("word\\styles.xml", b"<w:styles/>");
    assert_eq!(p.len(), 2);
    assert_eq!(p.get("word/document.xml"), Some(&b"<w:document/>"[..]));
    assert_eq!(p.get("WORD/Styles.XML"), Some(&b"<w:styles/>"[..]));
    assert_eq!(p.names().collect::<Vec<_>>(), ["word/document.xml", "word/styles.xml"]);
    assert_eq!(detect(&p), Some(Kind::Docx));

    let hwpx: Parts = [("Contents/content.hpf", &b""[..]), ("Contents/section0.xml", b"")].into_iter().collect();
    assert_eq!(detect(&hwpx), Some(Kind::Hwpx));
    let odt: Parts =
        [("mimetype", &b"application/vnd.oasis.opendocument.text"[..]), ("content.xml", b"")].into_iter().collect();
    assert_eq!(detect(&odt), Some(Kind::Odt));
    let txt: Parts = [("memo.txt", &b"x"[..])].into_iter().collect();
    assert_eq!(detect(&txt), Some(Kind::Txt));
    let other: Parts = [("a.png", &b""[..]), ("b.png", b"")].into_iter().collect();
    assert_eq!(detect(&other), None);
    // a document part named by _rels/.rels, not at word/document.xml
    let rels = br#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="r1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="/doc/main.xml"/></Relationships>"#;
    let moved: Parts = [("_rels/.rels", &rels[..]), ("doc/main.xml", b"")].into_iter().collect();
    assert_eq!(detect(&moved), Some(Kind::Docx));
    for k in [Kind::Docx, Kind::Hwpx, Kind::Odt, Kind::Txt] {
        assert_eq!(Kind::from_name(k.name()), Some(k));
    }
    assert_eq!(Kind::from_name("hwp"), None);
}

#[test]
fn txt_lines() {
    let cases: [(&[u8], &[&str]); 7] = [
        (b"", &[]),
        (b"\n", &[""]),
        (b"a\nb\n", &["a", "b"]),
        (b"a\r\nb\r\n\r\n", &["a", "b", ""]),
        (b"a\rb", &["a", "b"]),
        ("\u{feff}가\n\n나".as_bytes(), &["가", "", "나"]),
        (b"bad \xff byte", &["bad \u{fffd} byte"]),
    ];
    for (src, want) in cases {
        let parts: Parts = [("t.txt", src)].into_iter().collect();
        let doc = extract(&parts, Kind::Txt).unwrap();
        let got: Vec<&str> = doc
            .blocks
            .iter()
            .map(|b| match b {
                Block::Para(p) => p.text.as_str(),
                _ => unreachable!(),
            })
            .collect();
        assert_eq!(got, want, "{src:?}");
    }
}

#[test]
fn plain_text_format() {
    let doc = Doc {
        blocks: vec![
            Block::Note(Note { kind: NoteKind::Header, label: String::new(), blocks: vec![para("머리")] }),
            Block::Note(Note { kind: NoteKind::Header, label: "first".into(), blocks: vec![para("첫")] }),
            Block::Note(Note { kind: NoteKind::Footer, label: "even".into(), blocks: vec![para("짝")] }),
            Block::Para(Para {
                style_level: 1, list_label: "제1조".into(), text: "목적".into(), ..Para::default()
            }),
            Block::Para(Para { list_level: 1, list_label: "1.".into(), text: "항목¹".into(), ..Para::default() }),
            Block::Para(Para::default()),
            Block::Table(Table { rows: vec![vec!["a".into(), "b\nc".into()], vec![String::new(), "d".into()]] }),
            Block::Note(Note {
                kind: NoteKind::Footnote,
                label: "1".into(),
                blocks: vec![para("각주 글"), para("둘째")],
            }),
            Block::Note(Note { kind: NoteKind::Endnote, label: "i".into(), blocks: vec![para("미주")] }),
            Block::Note(Note { kind: NoteKind::Footer, label: "odd".into(), blocks: vec![para("홀")] }),
        ],
        ..Doc::default()
    };
    assert_eq!(
        plain(&doc),
        "[머리말] 머리\n[머리말 첫 쪽] 첫\n[꼬리말 짝수 쪽] 짝\n제1조 목적\n1. 항목¹\n\na\tb c\n\td\n\
         [각주 1] 각주 글\n둘째\n[미주 i] 미주\n[꼬리말 홀수 쪽] 홀\n"
    );
    assert_eq!(plain(&Doc::default()), "");
}

#[test]
fn json_offsets_are_utf16() {
    let doc = Doc {
        blocks: vec![Block::Para(Para {
            text: "😀가\"\n\u{2028}x".into(),
            marks: vec![
                Mark { start: 4, end: 7, kind: MarkKind::Hidden },
                Mark { start: 9, end: 12, kind: MarkKind::NoteRef },
            ],
            ..Para::default()
        })],
        has_hidden: true,
        ..Doc::default()
    };
    let j = json::to_json(&doc);
    assert!(j.contains(r#""text":"😀가\"\n\u2028x""#), "{j}");
    let Json::Obj(o) = parse(&j) else { panic!() };
    let Some(Json::Arr(b)) = o.get("blocks") else { panic!() };
    let Json::Obj(p) = &b[0] else { panic!() };
    let Some(Json::Arr(m)) = p.get("marks") else { panic!() };
    let span = |m: &Json| {
        let Json::Obj(m) = m else { panic!() };
        (m["kind"].clone(), m["start"].clone(), m["end"].clone())
    };
    // "😀" is 4 bytes and 2 UTF-16 units; "가" 3 bytes, 1 unit; '"' and '\n' 1 each; U+2028 3 bytes, 1 unit
    assert_eq!(span(&m[0]), (Json::Str("hidden".into()), Json::Num(2.0), Json::Num(3.0)));
    assert_eq!(span(&m[1]), (Json::Str("note-ref".into()), Json::Num(5.0), Json::Num(6.0)));
    assert_eq!(o["has_hidden"], Json::Bool(true));
}

#[test]
fn errors() {
    let empty = Parts::new();
    assert!(matches!(extract(&empty, Kind::Docx), Err(Error::Missing(_))));
    assert!(matches!(extract(&empty, Kind::Hwpx), Err(Error::Missing(_))));
    assert!(matches!(extract(&empty, Kind::Odt), Err(Error::Missing(_))));
    assert_eq!(extract(&empty, Kind::Txt).unwrap().blocks.len(), 0);

    let broken: Parts = [("content.xml", &b"<office:document-content><a></b>"[..])].into_iter().collect();
    let e = extract(&broken, Kind::Odt).unwrap_err();
    assert!(matches!(&e, Error::Xml { part, .. } if part == "content.xml"), "{e}");
    assert!(e.to_string().starts_with("content.xml: not well-formed XML at byte"), "{e}");

    let latin1: Parts = [("word/document.xml", &b"<w:document>caf\xe9</w:document>"[..])].into_iter().collect();
    assert!(matches!(extract(&latin1, Kind::Docx), Err(Error::Encoding(_))));

    // an entity defined in a DOCTYPE is not expanded (no "billion laughs")
    let bomb = br#"<?xml version="1.0"?><!DOCTYPE d [<!ENTITY a "aaaaaaaaaa"><!ENTITY b "&a;&a;&a;&a;&a;&a;&a;&a;&a;&a;">]>
<office:document-content xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0"><office:body><office:text><text:p>&b;</text:p></office:text></office:body></office:document-content>"#;
    let p: Parts = [("content.xml", &bomb[..])].into_iter().collect();
    assert!(matches!(extract(&p, Kind::Odt), Err(Error::Xml { .. })));

    assert_eq!(
        Error::Unsupported(Sniff::Hwp5).to_string(),
        "옛 한글 파일(.hwp)이에요. 한글에서 [파일 → 다른 이름으로 저장]으로 파일 형식을 HWPX(*.hwpx)로 골라 저장한 뒤 다시 넣어 주세요."
    );
}

#[test]
fn sniff_old_and_other_formats() {
    let cfb = |names: &[&str]| {
        let mut b = vec![0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];
        b.resize(512, 0);
        for n in names {
            let mut e: Vec<u8> = n.encode_utf16().flat_map(|u| u.to_le_bytes()).collect();
            e.resize(128, 0);
            b.extend(e);
        }
        b
    };
    assert_eq!(sniff(&cfb(&["Root Entry", "FileHeader", "DocInfo", "BodyText"])), Sniff::Hwp5);
    assert_eq!(sniff(&cfb(&["Root Entry", "\u{5}HwpSummaryInformation"])), Sniff::Hwp5);
    assert_eq!(sniff(&cfb(&["Root Entry", "WordDocument", "1Table"])), Sniff::Doc);
    assert_eq!(sniff(&cfb(&["Root Entry", "EncryptionInfo", "EncryptedPackage"])), Sniff::Encrypted);
    assert_eq!(sniff(&cfb(&["Root Entry", "Workbook"])), Sniff::Cfb);
    assert_eq!(sniff(b"HWP Document File V3.00 \x1a\x01\x02"), Sniff::Hwp3);
    assert_eq!(sniff(b"PK\x03\x04\x14\0"), Sniff::Zip);
    assert_eq!(sniff(b"{\\rtf1\\ansi"), Sniff::Rtf);
    assert_eq!(sniff(b"%PDF-1.4\n"), Sniff::Pdf);
    assert_eq!(sniff("\u{feff}  <?xml version=\"1.0\"?><a/>".as_bytes()), Sniff::Xml);
    assert_eq!(sniff(b"\xff\xfe<\0?\0"), Sniff::Xml);
    assert_eq!(sniff("메모\r\n".as_bytes()), Sniff::Text);
    assert_eq!(sniff(b"\xb0\xa1\xb3\xaa"), Sniff::Text); // CP949 "가나"
    assert_eq!(sniff(b"\x89PNG\r\n\x1a\n\0\0"), Sniff::Unknown);
    for s in [Sniff::Hwp5, Sniff::Hwp3, Sniff::Doc, Sniff::Encrypted, Sniff::Cfb, Sniff::Rtf, Sniff::Pdf, Sniff::Xml] {
        assert!(!s.readable());
        assert!(!s.message().is_empty());
    }
    assert!(Sniff::Doc.message().contains("*.docx"));
    assert!(Sniff::Hwp3.message().contains("HWPX"));
    assert!(Sniff::Text.readable() && Sniff::Zip.readable());
}

/// Paragraph text of a reading, in order, with notes inside, joined without
/// separators (paragraph merges change where breaks fall, not the text). Tables
/// are left out: cells carry no marks.
fn flat(blocks: &[Block], drop: Option<MarkKind>, out: &mut String) {
    for b in blocks {
        match b {
            Block::Para(p) => {
                let mut i = 0;
                for m in p.marks.iter().filter(|m| Some(m.kind) == drop) {
                    if m.start > i {
                        out.push_str(&p.text[i..m.start]);
                    }
                    i = i.max(m.end);
                }
                out.push_str(&p.text[i..]);
            }
            Block::Note(n) => flat(&n.blocks, drop, out),
            Block::Table(_) => {}
        }
    }
}

fn check_marks(blocks: &[Block], opts: &Options, name: &str) {
    for b in blocks {
        match b {
            Block::Para(p) => {
                let mut last: Option<&Mark> = None;
                for m in &p.marks {
                    assert!(m.start < m.end && m.end <= p.text.len(), "{name}: mark {m:?} in {:?}", p.text);
                    assert!(p.text.is_char_boundary(m.start) && p.text.is_char_boundary(m.end), "{name}: {m:?}");
                    if let Some(l) = last {
                        assert!((l.start, l.kind as u8) <= (m.start, m.kind as u8), "{name}: marks out of order");
                        if l.kind == m.kind {
                            assert!(l.end < m.start, "{name}: same-kind marks touch: {l:?} {m:?}");
                        }
                    }
                    last = Some(m);
                    match m.kind {
                        MarkKind::Inserted | MarkKind::Deleted => assert_eq!(opts.revisions, Revisions::Show, "{name}"),
                        MarkKind::Hidden => assert_eq!(opts.hidden, Hidden::Keep, "{name}"),
                        MarkKind::NoteRef => {}
                    }
                }
            }
            Block::Note(n) => {
                if matches!(n.kind, NoteKind::Footnote | NoteKind::Endnote) {
                    assert!(opts.notes, "{name}: a note with notes off");
                } else {
                    assert!(opts.headers, "{name}: a header with headers off");
                }
                check_marks(&n.blocks, opts, name);
            }
            Block::Table(t) => assert!(t.rows.iter().all(|r| !r.is_empty()), "{name}: empty row"),
        }
    }
}

#[test]
fn every_fixture_in_every_reading() {
    let mut readings = 0;
    for dir in fixtures() {
        let name = dir.file_name().unwrap().to_string_lossy().into_owned();
        let files = load_dir(&dir);
        let parts: Parts = files.iter().map(|(k, v)| (k.as_str(), v.as_slice())).collect();
        let kind = detect(&parts).unwrap();
        let mut texts = std::collections::HashMap::new();
        for rev in [Revisions::Accept, Revisions::Reject, Revisions::Show] {
            for hidden in [Hidden::Keep, Hidden::Drop] {
                for (notes, headers) in [(true, true), (false, true), (true, false), (false, false)] {
                    let opts = Options { revisions: rev, hidden, notes, headers };
                    let doc = extract_with(&parts, kind, &opts).unwrap();
                    check_marks(&doc.blocks, &opts, &name);
                    let _ = parse(&json::to_json(&doc));
                    let _ = plain(&doc);
                    if notes && headers {
                        let mut t = String::new();
                        flat(&doc.blocks, None, &mut t);
                        texts.insert((rev as u8, hidden as u8), (t, doc.blocks.clone()));
                    }
                    readings += 1;
                }
            }
        }
        // the Show reading without its deleted (inserted) text is the Accept (Reject) reading;
        // the Keep reading without its hidden text is the Drop reading
        let get = |r: Revisions, h: Hidden| &texts[&(r as u8, h as u8)];
        for h in [Hidden::Keep, Hidden::Drop] {
            let show = &get(Revisions::Show, h).1;
            let (mut a, mut r) = (String::new(), String::new());
            flat(show, Some(MarkKind::Deleted), &mut a);
            flat(show, Some(MarkKind::Inserted), &mut r);
            assert_eq!(a, get(Revisions::Accept, h).0, "{name}: show - deleted != accept");
            assert_eq!(r, get(Revisions::Reject, h).0, "{name}: show - inserted != reject");
        }
        for rev in [Revisions::Accept, Revisions::Reject, Revisions::Show] {
            let mut d = String::new();
            flat(&get(rev, Hidden::Keep).1, Some(MarkKind::Hidden), &mut d);
            assert_eq!(d, get(rev, Hidden::Drop).0, "{name}: keep - hidden != drop");
        }
    }
    println!("api: {readings} readings of {} fixtures keep marks, notes and readings consistent", fixtures().len());
}

#[test]
fn notes_off_keeps_the_reference_mark() {
    let doc = r#"<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body>
<w:p><w:r><w:t>본문</w:t></w:r><w:r><w:footnoteReference w:id="2"/></w:r></w:p></w:body></w:document>"#;
    let notes = r#"<w:footnotes xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
<w:footnote w:id="2"><w:p><w:r><w:footnoteRef/></w:r><w:r><w:t xml:space="preserve"> 설명</w:t></w:r></w:p></w:footnote></w:footnotes>"#;
    let parts: Parts =
        [("word/document.xml", doc.as_bytes()), ("word/footnotes.xml", notes.as_bytes())].into_iter().collect();
    let on = extract(&parts, Kind::Docx).unwrap();
    assert_eq!(plain(&on), "본문1\n[각주 1] 설명\n");
    let Block::Para(p) = &on.blocks[0] else { panic!() };
    assert_eq!(p.marks, [Mark { start: 6, end: 7, kind: MarkKind::NoteRef }]);
    let off = extract_with(&parts, Kind::Docx, &Options { notes: false, ..Options::default() }).unwrap();
    assert_eq!(plain(&off), "본문1\n");
}
