//! Documents written by the fixture writer (tests/common) from the format
//! description, read back block by block.

mod common;
use common::*;
use hwp5read::{Align, Block, Error, MarginKind, NoteKind, Options, Pages, PuaTable, Side};

fn section0() -> Vec<u8> {
    let mut w = W::default();
    // 0: section definition + runs, centred, style 본문
    para(
        &mut w,
        0,
        &[
            T::C(2, b"secd"),
            T::S("첫 문단 "),
            T::Shape(1),
            T::S("굵게"),
            T::Shape(2),
            T::S("기울임"),
            T::Shape(0),
            T::S(" 보통"),
        ],
        P { shape: 1, style: 1, ..P::default() },
    );
    secd(&mut w, 1, 1);
    // 1..5: outline numbering 1. 가. 나. 2. 가.
    for (ps, t) in [(2u16, "개요 하나"), (3, "개요 둘"), (3, "개요 셋"), (2, "개요 넷"), (3, "개요 다섯")]
    {
        para(&mut w, 0, &[T::S(t)], P { shape: ps, style: 2, ..P::default() });
    }
    // 6: bullet, 7..9: numbering 2 (starts at 3, circled)
    para(&mut w, 0, &[T::S("글머리")], P { shape: 4, ..P::default() });
    para(&mut w, 0, &[T::S("번호 하나")], P { shape: 5, ..P::default() });
    para(&mut w, 0, &[T::S("번호 둘째 수준")], P { shape: 6, ..P::default() });
    para(&mut w, 0, &[T::S("번호 둘")], P { shape: 5, ..P::default() });
    // 10: text, table with caption and merged cells, text
    para(&mut w, 0, &[T::S("표 앞"), T::C(11, b"tbl "), T::S("표 뒤")], P::default());
    table(
        &mut w,
        1,
        3,
        3,
        &[
            C { row: 0, col: 0, rs: 1, cs: 2, paras: vec!["가로 합침"] },
            c(0, 2, &["C0"]),
            C { row: 1, col: 0, rs: 2, cs: 1, paras: vec!["세로", "합침"] },
            c(1, 1, &["B1"]),
            c(1, 2, &["C1"]),
            c(2, 1, &["B2"]),
            c(2, 2, &["C2"]),
        ],
        Some(("표 캡션", 2)),
    );
    // 11: header (odd pages) and footer in an otherwise empty paragraph
    para(&mut w, 0, &[T::C(16, b"head"), T::C(16, b"foot")], P::default());
    list_ctrl(&mut w, 1, b"head", 2, &["머리말 글"]);
    list_ctrl(&mut w, 1, b"foot", 0, &["꼬리말 글"]);
    // 12: footnote and endnote
    para(
        &mut w,
        0,
        &[T::S("각주 붙은 문장"), T::C(17, b"fn  "), T::S(" 그리고 미주"), T::C(17, b"en  ")],
        P::default(),
    );
    list_ctrl(&mut w, 1, b"fn  ", 0, &["각주 내용"]);
    list_ctrl(&mut w, 1, b"en  ", 0, &["미주 내용", "둘째 줄"]);
    // 13: picture, 14: text box
    para(&mut w, 0, &[T::C(11, b"gso ")], P::default());
    picture(&mut w, 1, 2, 7200, 3600, Some("로고"));
    para(&mut w, 0, &[T::S("상자 앞"), T::C(11, b"gso ")], P::default());
    text_box(&mut w, 1, &["글상자 하나", "글상자 둘"]);
    // 15: tab, line break, hyphen, non-breaking and fixed-width spaces
    para(
        &mut w,
        0,
        &[
            T::S("가"),
            T::Tab,
            T::S("나"),
            T::Br,
            T::S("다"),
            T::U(&[24]),
            T::S("라"),
            T::U(&[30]),
            T::S("마"),
            T::U(&[31]),
            T::S("바"),
        ],
        P::default(),
    );
    // 16: PUA old Hangul, 17: astral character
    para(&mut w, 0, &[T::U(&[0xF53A]), T::S("글 옛한글")], P::default());
    para(&mut w, 0, &[T::S("𠀀 확장 한자")], P::default());
    // 18: auto number (table 7), ruby, field, hidden comment, equation, unknown control
    para(
        &mut w,
        0,
        &[
            T::S("표 "),
            T::C(18, b"atno"),
            T::S(", "),
            T::C(23, b"tdut"),
            T::S(", "),
            T::C(3, b"%hlk"),
            T::S("링크"),
            T::C(4, b"\0\0\0\0"),
            T::C(15, b"tcmt"),
            T::C(11, b"eqed"),
            T::C(21, b"xyzw"),
            T::S(" 끝"),
        ],
        P::default(),
    );
    let mut a = id(b"atno").to_le_bytes().to_vec();
    a.extend_from_slice(&4u32.to_le_bytes());
    a.extend_from_slice(&7u16.to_le_bytes());
    a.extend_from_slice(&[0u8; 6]);
    w.rec(71, 1, &a);
    let mut t = id(b"tdut").to_le_bytes().to_vec();
    t.extend_from_slice(&wstr("본말"));
    t.extend_from_slice(&wstr("덧말"));
    w.rec(71, 1, &t);
    let mut h = id(b"%hlk").to_le_bytes().to_vec();
    h.extend_from_slice(&[0u8; 5]);
    h.extend_from_slice(&wstr("https://example.org/;1;0;0;"));
    w.rec(71, 1, &h);
    list_ctrl(&mut w, 1, b"tcmt", 0, &["숨은 설명 글"]);
    w.rec(71, 1, &common(b"eqed", true, 100, 100, None));
    w.rec(88, 2, &[0u8; 10]);
    w.rec(71, 1, &id(b"xyzw").to_le_bytes());
    // 19: nested table: one cell whose paragraph holds a 1x2 table
    para(&mut w, 0, &[T::C(11, b"tbl ")], P::default());
    w.rec(71, 1, &common(b"tbl ", true, 1000, 1000, None));
    w.rec(77, 2, &table_rec(1, 1, &[1]));
    w.rec(72, 2, &cell_header(1, 0, 0, 1, 1));
    para(&mut w, 2, &[T::S("바깥"), T::C(11, b"tbl ")], P { last: true, ..P::default() });
    table(&mut w, 3, 1, 2, &[c(0, 0, &["안1"]), c(0, 1, &["안2"])], None);
    // 20: right aligned, last paragraph
    para(&mut w, 0, &[T::S("오른쪽")], P { shape: 7, last: true, ..P::default() });
    w.b
}

fn section1() -> Vec<u8> {
    let mut w = W::default();
    para(&mut w, 0, &[T::S("둘째 구역")], P { last: true, ..P::default() });
    w.b
}

fn paras(blocks: &[Block]) -> Vec<&hwp5read::Para> {
    blocks.iter().filter_map(|b| if let Block::Para(p) = b { Some(p) } else { None }).collect()
}

fn read(compress: bool) -> hwp5read::Document {
    let m = streams(&Info { sections: 2, ..Info::default() }, &[section0(), section1()], 0, compress);
    read_map(&m).expect("fixture reads")
}

#[test]
fn blocks_in_order() {
    let doc = read(false);
    let b = &doc.blocks;
    assert_eq!(doc.info.sections, 2);
    assert_eq!(doc.info.version, [5, 1, 1, 1]);
    assert_eq!(doc.info.bin_data, vec![(1, "BIN0001.png".to_string()), (2, "BIN0002.jpg".to_string())]);

    // runs, alignment, style
    let Block::Para(p0) = &b[0] else { panic!("{:?}", b[0]) };
    assert_eq!(p0.text, "첫 문단 굵게기울임 보통");
    assert_eq!(p0.align, Align::Center);
    assert_eq!(p0.style, "본문");
    let runs: Vec<(&str, bool, bool, u32, &str)> =
        p0.runs.iter().map(|r| (r.text.as_str(), r.bold, r.italic, r.size, r.font.as_str())).collect();
    assert_eq!(
        runs,
        vec![
            ("첫 문단 ", false, false, 1000, "함초롬바탕"),
            ("굵게", true, false, 1000, "함초롬바탕"),
            ("기울임", false, true, 1200, "맑은 고딕"),
            (" 보통", false, false, 1000, "함초롬바탕"),
        ]
    );

    // outline, bullet and numbering labels
    let labels: Vec<(&str, u8, &str)> =
        paras(&b[1..10]).iter().map(|p| (p.list_label.as_str(), p.style_level, p.text.as_str())).collect();
    assert_eq!(
        labels,
        vec![
            ("1.", 1, "개요 하나"),
            ("가.", 2, "개요 둘"),
            ("나.", 2, "개요 셋"),
            ("2.", 1, "개요 넷"),
            ("가.", 2, "개요 다섯"),
            ("●", 0, "글머리"),
            ("③)", 0, "번호 하나"),
            ("③-A", 0, "번호 둘째 수준"),
            ("④)", 0, "번호 둘"),
        ]
    );
    assert_eq!(paras(&b[1..2])[0].style, "개요 1");

    // paragraph split around the table
    let Block::Para(before) = &b[10] else { panic!() };
    assert_eq!(before.text, "표 앞");
    let Block::Table(t) = &b[11] else { panic!("{:?}", b[11]) };
    assert_eq!(
        t.rows,
        vec![
            vec!["가로 합침".to_string(), String::new(), "C0".into()],
            vec!["세로\n합침".into(), "B1".into(), "C1".into()],
            vec![String::new(), "B2".into(), "C2".into()],
        ]
    );
    assert_eq!((t.cells[0].row_span, t.cells[0].col_span), (1, 2));
    assert_eq!((t.cells[2].row_span, t.cells[2].col_span), (2, 1));
    assert_eq!(t.caption_side, Side::Top);
    assert_eq!(paras(&t.caption)[0].text, "표 캡션");
    let Block::Para(after) = &b[12] else { panic!() };
    assert_eq!(after.text, "표 뒤");

    // header and footer replace their empty paragraph
    let Block::HeaderFooter(hd) = &b[13] else { panic!("{:?}", b[13]) };
    assert_eq!((hd.kind, hd.pages), (MarginKind::Header, Pages::Odd));
    assert_eq!(paras(&hd.blocks)[0].text, "머리말 글");
    let Block::HeaderFooter(ft) = &b[14] else { panic!() };
    assert_eq!((ft.kind, ft.pages), (MarginKind::Footer, Pages::Both));

    // notes follow their paragraph, numbered 1)
    let Block::Para(np) = &b[15] else { panic!() };
    assert_eq!(np.text, "각주 붙은 문장 그리고 미주");
    let Block::Note(n1) = &b[16] else { panic!("{:?}", b[16]) };
    assert_eq!((n1.kind, n1.label.as_str(), n1.text.as_str()), (NoteKind::Footnote, "1)", "각주 내용"));
    let Block::Note(n2) = &b[17] else { panic!() };
    assert_eq!((n2.kind, n2.label.as_str(), n2.text.as_str()), (NoteKind::Endnote, "1)", "미주 내용\n둘째 줄"));

    // picture with size and description, then text box paragraphs
    let Block::Image(im) = &b[18] else { panic!("{:?}", b[18]) };
    assert_eq!(
        (im.bin_id, im.name.as_str(), im.width, im.height, im.alt.as_str()),
        (2, "BIN0002.jpg", 7200, 3600, "로고")
    );
    let rest: Vec<&str> = paras(&b[19..22]).iter().map(|p| p.text.as_str()).collect();
    assert_eq!(rest, vec!["상자 앞", "글상자 하나", "글상자 둘"]);

    let tail: Vec<&str> = paras(&b[22..]).iter().map(|p| p.text.as_str()).collect();
    assert_eq!(tail[0], "가\t나\n다-라 마 바");
    assert_eq!(tail[1], "\u{F53A}글 옛한글");
    assert_eq!(tail[2], "𠀀 확장 한자");
    assert_eq!(tail[3], "표 7, 본말, 링크 끝");

    // nested table
    let Block::Table(outer) = b.iter().rev().find(|x| matches!(x, Block::Table(_))).unwrap() else { panic!() };
    let cell = &outer.cells[0].blocks;
    assert_eq!(paras(cell)[0].text, "바깥");
    let Block::Table(inner) = &cell[1] else { panic!("{:?}", cell) };
    assert_eq!(inner.rows, vec![vec!["안1".to_string(), "안2".into()]]);
    assert_eq!(outer.rows[0][0], "바깥\n안1\t안2");

    let last = paras(b);
    let n = last.len();
    assert_eq!((last[n - 2].text.as_str(), last[n - 2].align), ("오른쪽", Align::Right));
    assert_eq!(last[n - 1].text, "둘째 구역");

    // warnings: PUA kept, skipped objects, unknown control
    let codes: Vec<(&str, usize)> = doc.warnings.iter().map(|w| (w.code, w.count)).collect();
    assert_eq!(codes, vec![("pua", 1), ("equation", 1), ("hidden_comment", 1), ("unknown_control", 1)]);
    assert!(doc.warnings[3].message.contains("xyzw"), "{}", doc.warnings[3].message);
    assert_eq!(doc.stats.tables, 3);
    assert_eq!(doc.stats.images, 1);
    assert_eq!(doc.stats.notes, 2);
    assert_eq!(doc.stats.headers_footers, 2);
    assert_eq!(doc.stats.text_boxes, 1);
    assert_eq!(doc.stats.skipped, 2);
    println!("synthetic: {} blocks, {} warnings, every block as written", b.len(), doc.warnings.len());
}

#[test]
fn compressed_equals_plain() {
    let a = read(false);
    let b = read(true);
    assert!(b.info.compressed);
    assert_eq!(a.blocks, b.blocks);
    assert_eq!(hwp5read::plain(&a), hwp5read::plain(&b));
}

#[test]
fn plain_text_shape() {
    let doc = read(true);
    let p = hwp5read::plain(&doc);
    assert!(p.starts_with("첫 문단 굵게기울임 보통\n1. 개요 하나\n가. 개요 둘\n"), "{p}");
    assert!(p.contains("표 앞\n표 캡션\n가로 합침\t\tC0\n세로 합침\tB1\tC1\n\tB2\tC2\n표 뒤\n"), "{p}");
    assert!(
        p.contains("머리말 글\n꼬리말 글\n각주 붙은 문장 그리고 미주\n1) 각주 내용\n1) 미주 내용\n둘째 줄\n"),
        "{p}"
    );
    let j = hwp5read::to_json(&doc);
    assert!(j.starts_with("{\"version\":\"5.1.1.1\",\"compressed\":true,\"sections\":2,"), "{}", &j[..80]);
    assert!(j.contains("\"type\":\"table\""));
    println!("plain: {} lines, json {} bytes", p.lines().count(), j.len());
}

#[test]
fn pua_table_maps_old_hangul() {
    let m = streams(&Info::default(), &[section0()], 0, false);
    let f = |name: &str| m.get(name).map(|v| v.as_slice());
    let table = PuaTable::parse("# 시험 표\nU+F53A  U+1112 U+119E U+11AB\n").unwrap();
    let doc = hwp5read::open_with(&f, &Options { pua: Some(table), ..Options::default() }).unwrap();
    assert!(hwp5read::plain(&doc).contains("\u{1112}\u{119E}\u{11AB}글 옛한글"));
    assert_eq!(doc.warnings[0].code, "pua_mapped");
    assert_eq!(PuaTable::parse("F53A 1112\nzz 11\nE000\n"), Err(vec![2, 3]));
    assert_eq!(PuaTable::parse("0041 1100\n"), Err(vec![1]), "only PUA characters may be mapped");
}

#[test]
fn restricted_documents_are_refused() {
    for (bit, want) in [
        (1u32 << 1, Error::Encrypted),
        (1 << 2, Error::Distribution),
        (1 << 4, Error::Drm),
        (1 << 8, Error::Encrypted),
        (1 << 10, Error::Drm),
    ] {
        let m = streams(&Info::default(), &[section1()], bit, true);
        assert_eq!(read_map(&m).unwrap_err(), want);
        assert!(want.message().contains("한글에서"));
    }
    assert_eq!(hwp5read::open_bytes(b"HWP Document File V3.00 \x1a\x01\x02\x03\x04\x05").unwrap_err(), Error::Hwp3);
    assert_eq!(hwp5read::open_bytes(b"PK\x03\x04rest").unwrap_err(), Error::Hwpx);
    assert_eq!(hwp5read::open_bytes(b"plain text").unwrap_err(), Error::NotHwp);
    let mut m = streams(&Info::default(), &[section1()], 0, true);
    m.remove("BodyText/Section0");
    assert_eq!(read_map(&m).unwrap_err(), Error::Missing("BodyText/Section0"));
    let mut m = streams(&Info::default(), &[section1()], 0, true);
    m.insert("FileHeader".into(), b"HWP Document Fil_".to_vec());
    assert_eq!(read_map(&m).unwrap_err(), Error::NotHwp);
}

#[test]
fn missing_middle_section_is_reported() {
    let mut m = streams(&Info { sections: 3, ..Info::default() }, &[section1(), section1(), section1()], 0, false);
    m.remove("BodyText/Section1");
    let doc = read_map(&m).unwrap();
    assert_eq!(doc.info.sections, 2);
    assert_eq!(doc.warnings[0].code, "missing_section");
}

#[test]
fn compound_file_round_trip() {
    for shift in [9, 12] {
        let m = streams(&Info { sections: 2, ..Info::default() }, &[section0(), section1()], 0, true);
        let file = cfb(&m, shift);
        let got = hwp5read::cfb::read_streams(&file).unwrap();
        let want: Vec<(String, Vec<u8>)> = m.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
        assert_eq!(got, want, "sector shift {shift}");
        let doc = hwp5read::open_bytes(&file).unwrap();
        assert_eq!(doc.blocks, read(true).blocks);
    }
    // A big section (regular sectors, not the mini stream).
    let mut w = W::default();
    for k in 0..400 {
        text(&mut w, 0, &format!("문단 {k} 가나다라마바사아자차카타파하"));
    }
    let m = streams(&Info::default(), &[w.b], 0, false);
    assert!(m["BodyText/Section0"].len() > 4096);
    let doc = hwp5read::open_bytes(&cfb(&m, 9)).unwrap();
    assert_eq!(doc.blocks.len(), 400);
    println!("cfb: version 3 and 4 containers, mini and regular streams");
}

#[test]
fn underline_and_strike_shapes() {
    // underline kind bits 2-3, shape 4-7; strikeout bits 18-20, shape 26-29.
    let ul = |kind: u32, shape: u32| (kind << 2) | (shape << 4);
    let st = |on: u32, shape: u32| (on << 18) | (shape << 26);
    let cases: [(&str, u32, bool, bool); 7] = [
        ("없음", 0, false, false),
        ("한글이 쓰는 선 없음", ul(2, 15) | st(1, 15), false, false),
        ("아래 밑줄", ul(1, 0), true, false),
        ("위 밑줄", ul(3, 0), true, false),
        ("취소선", st(1, 0), false, true),
        ("둘 다", ul(1, 0) | st(1, 0), true, true),
        ("모양 15 밑줄", ul(1, 15), false, false),
    ];
    let mut info = Info::default();
    let base = info.char_shapes.len() as u32;
    let mut items = Vec::new();
    for (k, (t, prop, _, _)) in cases.iter().enumerate() {
        info.char_shapes.push(char_shape(1000, *prop, 0));
        items.push(T::Shape(base + k as u32));
        items.push(T::S(t));
    }
    let mut w = W::default();
    para(&mut w, 0, &items, P { last: true, ..P::default() });
    let doc = read_map(&streams(&info, &[w.b], 0, false)).unwrap();
    let Block::Para(p) = &doc.blocks[0] else { panic!("{:?}", doc.blocks[0]) };
    let got: Vec<(&str, bool, bool)> = p.runs.iter().map(|r| (r.text.as_str(), r.underline, r.strike)).collect();
    let want: Vec<(&str, bool, bool)> = cases.iter().map(|(t, _, u, s)| (*t, *u, *s)).collect();
    assert_eq!(got, want);
}
