//! What a file holds beside the text its reader gives, and files that no reader opens: read
//! as well, or said to be unread. Never counted as read when they were not.

#[allow(dead_code)]
mod common;
#[allow(dead_code)]
#[path = "../../hwp5read/tests/common/mod.rs"]
mod hwpw;

use common::*;
use piscan::{FileReport, Kind, Settings, Why, scan_file, skip_by_name};

/// Read or not, why, sure finds (files inside included), something left unread.
fn state(r: &FileReport) -> (&'static str, &'static str, usize, bool) {
    (r.status.id(), r.why.map_or("", Why::id), rrns(r).0, r.incomplete())
}

const PROSE: &str =
    "이번 달 모임은 셋째 주 토요일 오후 세 시에 마을 회관 이 층에서 열고 회비와 다음 행사 준비를 함께 이야기해요";

#[test]
fn files_no_reader_opens() {
    let at = |n: usize, sig: &[u8]| [&vec![0u8; n][..], sig, &[0; 300]].concat();
    let noise: Vec<u8> = (0..600u32).map(|k| (k * 7919 % 251) as u8).collect();
    let xlsb =
        zip(&[("[Content_Types].xml", b"<Types/>"), ("xl/workbook.bin", &noise), ("xl/worksheets/sheet1.bin", &noise)]);
    let numbers = zip(&[("Index/Document.iwa", &noise), ("preview.jpg", b"\xFF\xD8\xFF\xE0")]);
    let utf16: Vec<u8> = "주민등록번호 명단".encode_utf16().flat_map(u16::to_le_bytes).collect();
    let files: Vec<(&str, Vec<u8>, &str, &str)> = vec![
        ("명단.xlsb", xlsb.clone(), "unread", "unsupported"),
        ("명단.zip", xlsb, "unread", "unsupported"),
        ("명단.numbers", numbers, "unread", "unsupported"),
        ("명단.db", at(0, b"SQLite format 3\0"), "unread", "unsupported"),
        ("명단.mdb", at(4, b"Standard Jet DB\0"), "unread", "unsupported"),
        ("명단.accdb", at(4, b"Standard ACE DB\0"), "unread", "unsupported"),
        ("편지함.pst", at(0, b"!BDN"), "unread", "unsupported"),
        ("명단.tar", at(257, b"ustar\x0000"), "unread", "archive"),
        ("명단.tar.bz2", at(0, b"BZh91AY&SY"), "unread", "archive"),
        ("명단.tar.xz", at(0, b"\xFD7zXZ\0"), "unread", "archive"),
        ("명단.zst", at(0, b"\x28\xB5\x2F\xFD"), "unread", "archive"),
        ("명단.lzh", at(2, b"-lh5-"), "unread", "archive"),
        ("명단.cab", at(0, b"MSCF\0\0\0\0"), "unread", "archive"),
        ("명단.iso", at(0x8001, b"CD001"), "unread", "archive"),
        ("명단.hwp", at(0, b"SCDSA002\0\x01"), "unread", "protected"),
        ("명단.xlsx", at(2, b"DRMONE  This Document is encrypted"), "unread", "protected"),
        ("명단.xlsx", noise.clone(), "unread", "damaged"),
        ("명단.pdf", noise.clone(), "unread", "damaged"),
        ("자료.dat", noise.clone(), "unread", "unknown"),
        ("자료", noise.clone(), "unread", "unknown"),
        // text without a mark of its encoding
        ("명단.txt", utf16, "unread", "unknown"),
        // programs, sound and film by their first bytes, and what programs leave behind
        ("설치", at(0, b"MZ\x90\0"), "skipped", "not-document"),
        ("프로그램", at(0, b"\x7FELF"), "skipped", "not-document"),
        ("영상", at(4, b"ftypisom"), "skipped", "not-document"),
        ("노래", at(0, b"ID3\x04\0"), "skipped", "not-document"),
        ("글꼴", at(0, b"OTTO\0\x0B"), "skipped", "not-document"),
        ("~$명단.xlsx", at(0, b"\x03Kim"), "skipped", "not-document"),
        ("._명단.xlsx", at(0, b"\0\x05\x16\x07\0\x02\0\0Mac OS X"), "skipped", "not-document"),
        ("Thumbs.db", at(0, b"\xD0\xCF\x11\xE0"), "skipped", "not-document"),
        (".DS_Store", at(0, b"\0\0\0\x01Bud1"), "skipped", "not-document"),
    ];
    for (name, bytes, status, why) in &files {
        let r = skip_by_name(name, bytes.len() as u64).unwrap_or_else(|| scan(name, bytes));
        assert_eq!((r.status.id(), r.why.map_or("", Why::id)), (*status, *why), "{name}: {r:?}");
        // the same inside an archive
        let r = scan("묶음.zip", &zip(&[("안내.txt", PROSE.as_bytes()), (name, bytes)]));
        assert_eq!(r.incomplete(), *status == "unread", "{name} in a ZIP: {r:?}");
    }
}

#[test]
fn members_packed_another_way() {
    // LZMA: the file is not damaged, and the password is not wrong
    let member = piscan::lock::Member { name: "명단.csv", data: b"900101-1234568", mtime: None };
    let locked = piscan::lock::lock(&[member], "1234", &[3; 64]).unwrap();
    let old = std::fs::read("../../research/piscan/cases/18-암호묶음.zip").unwrap();
    for (mut z, aes) in [(zip(&[("명단.csv", b"900101-1234568")]), false), (locked, true), (old, false)] {
        for (sig, method) in [(b"PK\x03\x04", 8), (b"PK\x01\x02", 10)] {
            for i in (0..z.len() - 46).filter(|&i| z[i..i + 4] == sig[..]).collect::<Vec<_>>() {
                // AES members say it in the field that names the encryption
                let field = z[i..].windows(2).position(|w| w == b"\x01\x99").filter(|_| aes);
                let at = i + field.map_or(method, |f| f + 9);
                z[at..at + 2].copy_from_slice(&14u16.to_le_bytes());
            }
        }
        let r = scan_file("묶음.zip", &z, &Settings { password: Some("1234".into()), ..Settings::default() });
        assert!(!r.entries.is_empty() && r.entries.iter().all(|e| e.1.why == Some(Why::Unsupported)), "{r:?}");
    }
}

const CT: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
const DML: &str = "http://schemas.openxmlformats.org/drawingml/2006/main";
const WML: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";

/// A drawing of one text box; the number is typed in two runs.
fn text_box(front: &str, back: &str) -> String {
    format!(
        r#"<xdr:wsDr xmlns:xdr="http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing" xmlns:a="{DML}"><xdr:sp><xdr:nvSpPr><xdr:cNvPr id="2" name="글상자"/></xdr:nvSpPr><xdr:txBody><a:bodyPr/><a:p><a:r><a:rPr lang="ko-KR"/><a:t>보호자 {front}</a:t></a:r><a:r><a:rPr b="1"/><a:t>{back}</a:t></a:r></a:p></xdr:txBody></xdr:sp></xdr:wsDr>"#
    )
}

#[test]
fn comments_and_boxes_in_office_files() {
    let n = rrn("900101123456");
    let (front, back) = (&n[..7], &n[7..]);
    let comment = format!(
        r#"<comments xmlns="{CT}"><authors><author>김민준</author></authors><commentList><comment ref="A1" authorId="0"><text><r><rPr><b/></rPr><t>확인: </t></r><r><t xml:space="preserve">{front}</t></r><r><t>{back}</t></r></text></comment></commentList></comments>"#
    );
    let thread = format!(
        r#"<ThreadedComments xmlns="http://schemas.microsoft.com/office/spreadsheetml/2018/threadedcomments"><threadedComment ref="A1"><text>확인 {n}</text></threadedComment></ThreadedComments>"#
    );
    let drawing = text_box(front, back);
    let chart = format!(
        r#"<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" xmlns:a="{DML}"><c:chart><c:title><c:tx><c:rich><a:p><a:r><a:t>{n}</a:t></a:r></a:p></c:rich></c:tx></c:title></c:chart></c:chartSpace>"#
    );
    let core = format!(
        r#"<cp:coreProperties xmlns:cp="http://schemas.openxmlformats.org/package/2006/metadata/core-properties" xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:title>{n}</dc:title></cp:coreProperties>"#
    );
    let custom = format!("<자료><사람><이름>김민준</이름><번호>{n}</번호></사람></자료>");
    let linked = format!(
        r#"<externalLink xmlns="{CT}"><externalBook><sheetDataSet><sheetData><row><cell r="A1" t="str"><v>{n}</v></cell></row></sheetData></sheetDataSet></externalBook></externalLink>"#
    );
    let margins = format!(
        r#"<worksheet xmlns="{CT}"><sheetData><row>{}</row></sheetData><headerFooter><oddHeader>&amp;C{n}</oddHeader></headerFooter></worksheet>"#,
        text(&["비고"])
    );
    for (name, part) in [
        ("xl/comments1.xml", &comment),
        ("xl/threadedComments/threadedComment1.xml", &thread),
        ("xl/drawings/drawing1.xml", &drawing),
        ("xl/charts/chart1.xml", &chart),
        ("docProps/core.xml", &core),
        ("customXml/item1.xml", &custom),
        ("xl/externalLinks/externalLink1.xml", &linked),
        ("xl/worksheets/sheet1.xml", &margins),
    ] {
        let r = scan("명단.xlsx", &xlsx(&[], &[&text(&["비고"])], &[(name, part.as_bytes())]));
        assert_eq!(state(&r), ("read", "", 1, false), "{name}: {r:?}");
        assert_eq!(r.hits[0].masked, "900101-1******", "{name}");
    }
    // a sheet named after a person
    let book = format!(
        r#"<workbook xmlns="{CT}" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><sheets><sheet name="김민준 {n}" sheetId="1" r:id="r1"/></sheets></workbook>"#
    );
    let r = scan("명단.xlsx", &xlsx(&[], &[&text(&["비고"])], &[("xl/workbook.xml", book.as_bytes())]));
    assert_eq!(state(&r), ("read", "", 1, false), "{r:?}");

    let comment = format!(
        r#"<w:comments xmlns:w="{WML}"><w:comment w:id="0"><w:p><w:r><w:t>확인 {front}</w:t></w:r><w:r><w:rPr><w:b/></w:rPr><w:t>{back}</w:t></w:r></w:p></w:comment></w:comments>"#
    );
    let art =
        format!(r#"<dgm:dataModel xmlns:dgm="d" xmlns:a="{DML}"><a:p><a:r><a:t>{n}</a:t></a:r></a:p></dgm:dataModel>"#);
    for (name, part) in [
        ("word/comments.xml", &comment),
        ("word/diagrams/data1.xml", &art),
        ("word/charts/chart1.xml", &chart),
        ("docProps/core.xml", &core),
        ("customXml/item1.xml", &custom),
    ] {
        let r = scan("안내.docx", &docx(PROSE, &[(name, part.as_bytes())]));
        assert_eq!(state(&r), ("read", "", 1, false), "{name}: {r:?}");
    }

    let slide = format!(r#"<p:sld xmlns:p="p" xmlns:a="{DML}"><a:p><a:r><a:t>{PROSE}</a:t></a:r></a:p></p:sld>"#);
    let comment = format!(r#"<p:cmLst xmlns:p="p"><p:cm authorId="0"><p:text>확인 {n}</p:text></p:cm></p:cmLst>"#);
    let slides = zip(&[
        ("ppt/presentation.xml", b"<p:presentation xmlns:p=\"p\"/>"),
        ("ppt/slides/slide1.xml", slide.as_bytes()),
        ("ppt/comments/comment1.xml", comment.as_bytes()),
    ]);
    let r = scan("발표.pptx", &slides);
    assert_eq!(state(&r), ("read", "", 1, false), "{r:?}");
}

#[test]
fn what_the_reader_judged_stays_judged() {
    // an order number under its own header is no find, and none either when the parts are read again
    let order = bare("900101123456");
    let row = |c: &[&str]| -> String {
        let cells: String = c.iter().map(|t| format!("<w:tc><w:p><w:r><w:t>{t}</w:t></w:r></w:p></w:tc>")).collect();
        format!("<w:tr>{cells}</w:tr>")
    };
    let doc = format!(
        r#"<w:document xmlns:w="{WML}"><w:body><w:tbl>{}{}</w:tbl></w:body></w:document>"#,
        row(&["품목", "주문번호"]),
        row(&["연필", &order])
    );
    let r = scan("주문.docx", &zip(&[("word/document.xml", doc.as_bytes())]));
    assert_eq!((r.status.id(), r.counts()), ("read", (0, 0)), "{r:?}");
    let r = scan("주문.xlsx", &sheet(&[&["품목", "주문번호"], &["연필", &order]]));
    assert_eq!((r.status.id(), r.counts()), ("read", (0, 0)), "{r:?}");
}

#[test]
fn a_pivot_table_keeps_its_source() {
    // the sheet it was made from is gone, the numbers are still in the file
    let young = "2011053123456"; // issued after 2020-10: only the field's name says what it is
    let n = rrn("900101123456");
    let fields = format!(
        r#"<pivotCacheDefinition xmlns="{CT}"><cacheFields count="3"><cacheField name="이름"><sharedItems/></cacheField><cacheField name="주민등록번호"><sharedItems count="1"><s v="{n}"/></sharedItems></cacheField><cacheField name="주문번호"><sharedItems/></cacheField></cacheFields></pivotCacheDefinition>"#
    );
    let order = bare("830512123456");
    let records = format!(
        r#"<pivotCacheRecords xmlns="{CT}"><r><s v="김민준"/><x v="0"/><n v="{order}"/></r><r><s v="이서연"/><n v="{young}"/><n v="{order}"/></r></pivotCacheRecords>"#
    );
    let r = scan(
        "집계.xlsx",
        &xlsx(
            &[],
            &[&text(&["합계"])],
            &[
                ("xl/pivotCache/pivotCacheDefinition1.xml", fields.as_bytes()),
                ("xl/pivotCache/pivotCacheRecords1.xml", records.as_bytes()),
            ],
        ),
    );
    assert_eq!((state(&r), r.counts()), (("read", "", 2, false), (2, 0)), "{r:?}");
}

#[test]
fn memos_in_hangul_files() {
    let n = rrn("900101123456");
    let p = |inner: &str| format!("<hp:p><hp:run>{inner}</hp:run></hp:p>");
    let list = format!("<hp:subList>{}</hp:subList>", p(&format!("<hp:t>보호자 {n}</hp:t>")));
    let memo = format!(r#"<hp:ctrl><hp:fieldBegin type="MEMO">{list}</hp:fieldBegin></hp:ctrl><hp:t>본문</hp:t>"#);
    let hidden = format!("<hp:ctrl><hp:hiddenComment>{list}</hp:hiddenComment></hp:ctrl><hp:t>본문</hp:t>");
    let hwpx = |inner: &str| {
        let sec = format!(
            r#"<hs:sec xmlns:hs="http://www.hancom.co.kr/hwpml/2011/section" xmlns:hp="http://www.hancom.co.kr/hwpml/2011/paragraph">{}{}</hs:sec>"#,
            p(&format!("<hp:t>{PROSE}</hp:t>")),
            p(inner)
        );
        scan("통신문.hwpx", &zip(&[("mimetype", b"application/hwp+zip"), ("Contents/section0.xml", sec.as_bytes())]))
    };
    assert_eq!(state(&hwpx("<hp:t>본문</hp:t>")), ("read", "", 0, false));
    for inner in [memo, hidden] {
        let r = hwpx(&inner);
        assert_eq!(state(&r), ("read", "", 1, false), "{inner}: {r:?}");
    }

    let content = format!(
        r#"<office:document-content xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0" xmlns:dc="http://purl.org/dc/elements/1.1/"><office:body><office:text><text:p>{PROSE}<office:annotation><dc:creator>김민준</dc:creator><text:p>보호자 <text:span>{n}</text:span></text:p></office:annotation></text:p></office:text></office:body></office:document-content>"#
    );
    let odt = zip(&[("mimetype", b"application/vnd.oasis.opendocument.text"), ("content.xml", content.as_bytes())]);
    let r = scan("통신문.odt", &odt);
    assert_eq!(state(&r), ("read", "", 1, false), "{r:?}");

    // Hangul 5.0: a memo stands behind the last paragraph of its section, a hidden comment
    // (숨은 설명) under a control in the text
    use hwpw::*;
    let hwp = |compress: bool, build: &dyn Fn(&mut W)| {
        let mut w = W::default();
        para(&mut w, 0, &[T::C(2, b"secd"), T::S(PROSE)], P::default());
        secd(&mut w, 1, 1);
        build(&mut w);
        let s = streams(&Info::default(), &[w.b], 0, compress);
        scan("통신문.hwp", &cfb(&s, 9))
    };
    for compress in [true, false] {
        let r = hwp(compress, &|w| para(w, 0, &[T::S("본문")], P { last: true, ..P::default() }));
        assert_eq!(state(&r), ("read", "", 0, false), "{r:?}");
        let r = hwp(compress, &|w| {
            para(w, 0, &[T::S("본문")], P { last: true, ..P::default() });
            w.rec(93, 1, &1u32.to_le_bytes());
            w.rec(72, 2, &list_header(1, &[0; 26]));
            para(w, 2, &[T::S("보호자 "), T::Tab, T::S(&n)], P { last: true, ..P::default() });
        });
        assert_eq!(state(&r), ("read", "", 1, false), "memo: {r:?}");
        let r = hwp(compress, &|w| {
            para(w, 0, &[T::C(15, b"tcmt"), T::S("본문")], P { last: true, ..P::default() });
            list_ctrl(w, 1, b"tcmt", 0, &[&format!("보호자 {n}")]);
        });
        assert_eq!(state(&r), ("read", "", 1, false), "hidden comment: {r:?}");
    }
}

/// An Excel 97-2003 workbook: a sheet, `명단`, with these records.
fn xls(records: &[(u16, Vec<u8>)]) -> Vec<u8> {
    fn put(out: &mut Vec<u8>, typ: u16, data: &[u8]) {
        out.extend(typ.to_le_bytes());
        out.extend((data.len() as u16).to_le_bytes());
        out.extend(data);
    }
    let bof = |kind: u8| [&[0, 6, kind, 0][..], &[0; 12]].concat();
    let name: Vec<u8> = "명단".encode_utf16().flat_map(u16::to_le_bytes).collect();
    let mut globals = Vec::new();
    put(&mut globals, 0x0809, &bof(5));
    put(&mut globals, 0x0042, &1200u16.to_le_bytes());
    let at = globals.len() as u32 + 4 + 12 + 4;
    put(&mut globals, 0x0085, &[&at.to_le_bytes()[..], &[0, 0, 2, 1], &name].concat());
    put(&mut globals, 0x000A, &[]);
    assert_eq!(globals.len() as u32, at);
    put(&mut globals, 0x0809, &bof(0x10));
    for (typ, data) in records {
        put(&mut globals, *typ, data);
    }
    put(&mut globals, 0x000A, &[]);
    cfbkit::write(&[("Workbook", globals)]).unwrap()
}

#[test]
fn comments_in_old_excel_files() {
    let n = rrn("900101123456");
    let wide = |s: &str| -> Vec<u8> { s.encode_utf16().flat_map(u16::to_le_bytes).collect() };
    let label = |s: &str| {
        let head = [0u16, 0, 0, s.encode_utf16().count() as u16];
        (0x0204u16, [&head.iter().flat_map(|x| x.to_le_bytes()).collect::<Vec<u8>>()[..], &[1], &wide(s)].concat())
    };
    assert_eq!(state(&scan("명단.xls", &xls(&[label(&n)]))), ("read", "", 1, false));
    // the text of a comment or a text box follows its TXO record, two bytes a letter or one,
    // and goes on in a further record when it is long
    let txo = |s: &str| {
        let mut d = vec![0u8; 18];
        d[10..12].copy_from_slice(&(s.encode_utf16().count() as u16).to_le_bytes());
        d[12] = 16;
        (0x01B6u16, d)
    };
    let runs = (0x003Cu16, vec![0u8; 16]);
    let typed = format!("보호자 {n}");
    let (a, b) = typed.split_at("보호자 900101".len());
    for records in [
        vec![txo(&typed), (0x003C, [&[1][..], &wide(&typed)].concat()), runs.clone()],
        vec![txo(&n), (0x003C, [&[0][..], n.as_bytes()].concat()), runs.clone()],
        vec![txo(&typed), (0x003C, [&[1][..], &wide(a)].concat()), (0x003C, [&[0][..], b.as_bytes()].concat()), runs],
        // the page header
        vec![(0x0014, [&(typed.encode_utf16().count() as u16).to_le_bytes()[..], &[1], &wide(&typed)].concat())],
    ] {
        let r = scan("명단.xls", &xls(&[&[label("비고")], &records[..]].concat()));
        assert_eq!(state(&r), ("read", "", 1, false), "{records:?}: {r:?}");
    }
}

#[test]
fn files_inside_documents() {
    let n = rrn("900101123456");
    let list = sheet(&[&["성명", "주민등록번호"], &["김민준", &n]]);
    let r = scan("안내.docx", &docx(PROSE, &[("word/embeddings/Microsoft_Excel_Sheet1.xlsx", &list)]));
    assert_eq!(state(&r), ("read", "", 1, false), "{r:?}");
    assert_eq!((r.hits.len(), r.entries.len()), (0, 1), "the find belongs to the file inside: {r:?}");
    // an object: a compound file around the workbook, or around a file as it was dropped in
    let package = cfbkit::write(&[("Package", &list[..])]).unwrap();
    let native = |name: &str, data: &[u8]| {
        let name: Vec<u8> = name
            .chars()
            .flat_map(|c| {
                let (b, n) = hanenc::cp949::encode_char(c).unwrap();
                b[..n].to_vec()
            })
            .collect();
        let path = [b"C:\\", &name[..], b"\0"].concat();
        let mut v = [&2u16.to_le_bytes()[..], &name, b"\0", &path, &[0, 0, 3, 0]].concat();
        v.extend((path.len() as u32).to_le_bytes());
        v.extend(&path);
        v.extend((data.len() as u32).to_le_bytes());
        v.extend(data);
        let whole = [&(v.len() as u32).to_le_bytes()[..], &v].concat();
        cfbkit::write(&[("\u{1}Ole10Native", whole)]).unwrap()
    };
    let dropped = native("명단.csv", &csv(&[&["성명", "주민등록번호"], &["김민준", &n]]));
    for (part, object) in [("word/embeddings/oleObject1.bin", &package), ("word/embeddings/oleObject1.bin", &dropped)] {
        let r = scan("안내.docx", &docx(PROSE, &[(part, object)]));
        assert_eq!(state(&r), ("read", "", 1, false), "{r:?}");
    }
    // one that cannot be opened is said to be unread
    let other = cfbkit::write(&[("CONTENTS", &b"some program's own data"[..])]).unwrap();
    for object in [&other[..], b"\x01\x02\x03\0\0\0\0\0", &native("명단.7z", b"7z\xBC\xAF\x27\x1C\0\x04")] {
        let r = scan("안내.docx", &docx(PROSE, &[("word/embeddings/oleObject1.bin", object)]));
        assert_eq!(state(&r), ("read", "", 0, true), "{r:?}");
    }
    // a workbook's data model holds whole tables
    let r = scan("집계.xlsx", &xlsx(&[], &[&text(&["합계"])], &[("xl/model/item.data", b"\0\x01\x02\x03")]));
    assert!(r.incomplete(), "{r:?}");
}

#[test]
fn files_that_hold_only_pictures() {
    let scanned = ("unread", "scanned", 0, true);
    let n = rrn("900101123456");
    let picture = |part: &'static str| (part, PNG);
    // a word or two beside the picture is its title, not the text
    for (name, bytes) in [
        ("사본.docx", docx("", &[picture("word/media/image1.png")])),
        ("사본.docx", docx("신분증 사본", &[picture("word/media/image1.png")])),
        ("사본.xlsx", xlsx(&[], &[&text(&["신분증"])], &[picture("xl/media/image1.png")])),
    ] {
        let r = scan(name, &bytes);
        assert_eq!(state(&r), scanned, "{name}: {r:?}");
    }
    // beside enough text the pictures are only mentioned
    let r = scan("안내.docx", &docx(PROSE, &[picture("word/media/image1.png")]));
    assert_eq!(state(&r), ("read", "", 0, false), "{r:?}");
    assert!(r.notes.iter().any(|n| n.contains("그림 1개")), "{:?}", r.notes);
    // what was found is kept
    let r = scan("사본.docx", &docx(&n, &[picture("word/media/image1.png")]));
    assert_eq!(state(&r), ("read", "", 1, true), "{r:?}");

    let hwpx = |t: &str| {
        let sec = format!(
            r#"<hs:sec xmlns:hs="http://www.hancom.co.kr/hwpml/2011/section" xmlns:hp="http://www.hancom.co.kr/hwpml/2011/paragraph"><hp:p><hp:run><hp:t>{t}</hp:t><hp:pic/></hp:run></hp:p></hs:sec>"#
        );
        zip(&[
            ("mimetype", b"application/hwp+zip"),
            ("Contents/section0.xml", sec.as_bytes()),
            ("BinData/image1.png", PNG),
        ])
    };
    assert_eq!(state(&scan("사본.hwpx", &hwpx("신분증"))), scanned);
    assert_eq!(state(&scan("안내.hwpx", &hwpx(PROSE))), ("read", "", 0, false));

    let hwp = |t: &str| {
        use hwpw::*;
        let mut w = W::default();
        para(&mut w, 0, &[T::C(2, b"secd"), T::S(t), T::C(11, b"gso ")], P { last: true, ..P::default() });
        secd(&mut w, 1, 1);
        picture(&mut w, 1, 1, 9000, 6000, None);
        cfb(&streams(&Info::default(), &[w.b], 0, true), 9)
    };
    assert_eq!(state(&scan("사본.hwp", &hwp("신분증"))), scanned);
    assert_eq!(state(&scan("안내.hwp", &hwp(PROSE))), ("read", "", 0, false));

    // slides: a page of the talk that is a picture, beside pages of text
    let words = format!(r#"<p:sld xmlns:p="p" xmlns:a="{DML}"><a:p><a:r><a:t>{PROSE}</a:t></a:r></a:p></p:sld>"#);
    let photo =
        format!(r#"<p:sld xmlns:p="p" xmlns:a="{DML}"><p:pic><p:blipFill><a:blip/></p:blipFill></p:pic></p:sld>"#);
    let talk = |slides: &[&str]| {
        let names: Vec<String> = (1..=slides.len()).map(|k| format!("ppt/slides/slide{k}.xml")).collect();
        let mut parts: Vec<(&str, &[u8])> =
            vec![("ppt/presentation.xml", b"<p:presentation xmlns:p=\"p\"/>"), ("ppt/media/image1.png", PNG)];
        parts.extend(names.iter().zip(slides).map(|(n, s)| (n.as_str(), s.as_bytes())));
        scan("발표.pptx", &zip(&parts))
    };
    assert_eq!(state(&talk(&[&photo])), scanned);
    let r = talk(&[&words, &photo]);
    assert_eq!(state(&r), ("read", "", 0, true), "{r:?}");
    assert_eq!(state(&talk(&[&words])), ("read", "", 0, false));

    // an archive of pictures was not looked into, just as a folder of them
    let r = scan("신분증.zip", &zip(&[("앞.jpg", b"\xFF\xD8\xFF\xE0"), ("뒤.png", PNG)]));
    assert_eq!((r.status.id(), r.why), ("skipped", Some(Why::Image)), "{r:?}");
    let r = scan("보관.zip", &zip(&[("앞.jpg", b"\xFF\xD8\xFF\xE0"), ("안내.txt", PROSE.as_bytes())]));
    assert_eq!(state(&r), ("read", "", 0, false), "{r:?}");
    // one that is no picture, whatever its name says
    let r = scan("보관.zip", &zip(&[("앞.jpg", b"\xFF\xD8\xFF\xE0"), ("명단.jpg", format!("보호자 {n}").as_bytes())]));
    assert_eq!(state(&r), ("read", "", 1, false), "{r:?}");
}

#[test]
fn text_in_a_wrapping() {
    let n = rrn("900101123456");
    let (front, back) = n.split_once('-').unwrap();
    // a web page: tags and entities inside the number
    let page = format!("<html><body><p>{front}<b>-</b>{back}</p></body></html>");
    let entity = format!("<html><body><p>{front}&#45;{back}</p></body></html>");
    for t in [&page, &entity] {
        let r = scan("명단.html", t.as_bytes());
        assert_eq!(state(&r), ("read", "", 1, false), "{t}: {r:?}");
    }
    // letters are packed (base64, quoted-printable) or cut up by formatting: part of it was not read
    let mail = "From: a@example.com\r\nMIME-Version: 1.0\r\nContent-Type: text/plain; charset=\"utf-8\"\r\nContent-Transfer-Encoding: base64\r\n\r\n7KO866+865Ox66Gd67KI7Zi4\r\n";
    let web = "MIME-Version: 1.0\r\nContent-Type: text/html\r\nContent-Transfer-Encoding: Quoted-Printable\r\n\r\n<p>=EA=B0=80</p>\r\n";
    let rich = format!("{{\\rtf1\\ansi\\ansicpg949\\deff0 {front}\\f1 -\\f0 {back}\\par}}");
    for (name, t) in [("편지.eml", mail), ("쪽.mht", web), ("명단.rtf", &rich)] {
        let r = scan(name, t.as_bytes());
        assert!(r.incomplete() && !r.notes.is_empty(), "{name}: {r:?}");
    }
    let r = scan("편지.eml", "From: a@example.com\r\nContent-Type: text/plain\r\n\r\n잘 지내요?\r\n".as_bytes());
    assert_eq!(state(&r), ("read", "", 0, false), "{r:?}");
}

#[test]
fn a_password_reaches_the_files_inside() {
    let locked = zip(&[("안내.txt", PROSE.as_bytes())]);
    let m = [piscan::lock::Member { name: "명단.csv", data: b"900101-1234568", mtime: None }];
    let inner = piscan::lock::lock(&m, "1234", &[3; 64]).unwrap();
    assert!(!scan("묶음.zip", &locked).incomplete());
    let doc = docx(PROSE, &[("word/embeddings/oleObject1.bin", &inner)]);
    let r = scan("안내.docx", &doc);
    assert_eq!(r.unread_entries().first().map(|e| e.1), Some(Why::Locked), "{r:?}");
    let r =
        scan_file("안내.docx", &doc, &Settings { year: 2026, password: Some("1234".into()), ..Settings::default() });
    assert_eq!((r.kind_counts(Kind::Rrn), r.incomplete()), ((1, 0), false), "{r:?}");
}

#[test]
fn locks_that_no_password_opens_here() {
    // OpenDocument and HWPX lock their parts one by one and say so in the manifest. Locked bytes can
    // start like a text
    let locked: Vec<u8> = [&b"\xFF\xFE"[..], &(0..900u32).map(|k| (k * 7919 % 251) as u8).collect::<Vec<_>>()].concat();
    let manifest = |part: &str| {
        format!(
            r#"<m:manifest xmlns:m="urn:oasis:names:tc:opendocument:xmlns:manifest:1.0"><m:file-entry m:full-path="{part}" m:size="1200"><m:encryption-data m:checksum="x"/></m:file-entry></m:manifest>"#
        )
    };
    let odf = |part: &str| {
        let m = manifest(part);
        zip(&[
            ("mimetype", b"application/vnd.oasis.opendocument.text"),
            (part, &locked),
            ("META-INF/manifest.xml", m.as_bytes()),
        ])
    };
    let section = manifest("Contents/section0.xml");
    let hwpx = zip(&[
        ("mimetype", b"application/hwp+zip"),
        ("Contents/content.hpf", b"<opf:package/>"),
        ("Contents/header.xml", &locked),
        ("Contents/section0.xml", &locked),
        ("META-INF/manifest.xml", section.as_bytes()),
    ]);
    let hwp = hwpw::cfb(&hwpw::streams(&hwpw::Info::default(), &[locked.clone()], 1 << 1, true), 9);
    let book = [&[9, 8, 16, 0, 0, 6, 5, 0][..], &[0; 12], &[0x2F, 0, 54, 0, 1, 0, 1, 0, 1, 0], &locked[..48]].concat();
    let xls = cfbkit::write(&[("Workbook", book)]).unwrap();
    let files = [
        ("명단.odt", odf("content.xml")),
        // LibreOffice 24.8 and later: the whole document is one part
        ("명단.odt", odf("encrypted-package")),
        ("명단.hwpx", hwpx),
        ("명단.hwp", hwp),
        ("명단.xls", xls),
    ];
    for (name, bytes) in &files {
        let r = scan(name, bytes);
        assert_eq!(state(&r), ("unread", "locked", 0, true), "{name}: {r:?}");
        let r = scan_file(name, bytes, &Settings { password: Some("1234".into()), ..Settings::default() });
        assert_eq!(state(&r), ("unread", "wrong-password", 0, true), "{name}: {r:?}");
        assert!(r.detail.contains("풀지 못해요"), "{name}: {r:?}");
    }
}
