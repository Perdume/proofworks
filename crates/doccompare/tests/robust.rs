//! Random documents and random edits through every format, file kinds that are refused,
//! damaged files, and speed.
//!
//! - properties: 600 random contract-like documents, each edited at random (amounts, dates,
//!   periods, ratios, words, inserted, deleted and moved paragraphs, table cells), written
//!   as .docx, .hwpx, .odt, .hwp and text; every old-format × new-format pair gives the change
//!   list that text against text gives, and the views and the report hold together.
//! - refusals: .hwp 3.0, .doc, .xls, encrypted packages, scanned, locked, blank and broken
//!   PDFs, images, spreadsheets, archives and binary junk get the right reason.
//! - scans: a line stamped on a scanned page is not its text; what was left out is said.
//! - damage: 6,000 mutated packages and texts: no panic.
//! - speed: 100 pages against an edited copy, views and report included; a PDF whose forms name
//!   the dictionary of all of them.
mod common;

use common::*;
use doccompare::{Input, Options, compare, csv, json, report, view};
use std::time::Instant;

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
    fn pick<'a, T>(&mut self, v: &'a [T]) -> &'a T {
        &v[self.below(v.len())]
    }
}

#[derive(Clone, Debug)]
enum B {
    P(String),
    T(Vec<Vec<String>>),
}

const WORDS: [&str; 24] = [
    "갑은",
    "을에게",
    "용역을",
    "맡기고",
    "대금을",
    "지급한다",
    "계약",
    "기간",
    "동안",
    "성실히",
    "수행하며",
    "결과물을",
    "납품한다",
    "다만",
    "서면으로",
    "알린",
    "경우에는",
    "그러하지",
    "아니하다",
    "상대방의",
    "동의",
    "없이",
    "제3자에게",
    "양도할",
];

fn sentence(r: &mut Rng) -> String {
    let n = 4 + r.below(8);
    let mut s: Vec<String> = (0..n).map(|_| r.pick(&WORDS).to_string()).collect();
    match r.below(5) {
        0 => s.insert(r.below(n), format!("금 {},000원을", 100 + r.below(9000))),
        1 => s.insert(r.below(n), format!("{}일 이내에", 1 + r.below(90))),
        2 => s.insert(r.below(n), format!("2026년 {}월 {}일까지", 1 + r.below(12), 1 + r.below(28))),
        3 => s.insert(r.below(n), format!("{}%를", 1 + r.below(99))),
        _ => {}
    }
    s.join(" ") + "."
}

fn document(r: &mut Rng, articles: usize) -> Vec<B> {
    let mut v = vec![B::P("용역 계약서".into())];
    for k in 1..=articles {
        v.push(B::P(format!("제{k}조({})", r.pick(&["목적", "대금", "기간", "검수", "해지", "비밀 유지"]))));
        for _ in 0..1 + r.below(3) {
            v.push(B::P(sentence(r)));
        }
        if r.below(6) == 0 {
            let rows = 2 + r.below(3);
            let t = (0..rows)
                .map(|i| {
                    (0..3)
                        .map(|j| {
                            if i == 0 {
                                ["회차", "시기", "금액"][j].to_string()
                            } else {
                                format!("{},000원", r.below(900) + i * 10 + j)
                            }
                        })
                        .collect()
                })
                .collect();
            v.push(B::T(t));
        }
    }
    v
}

fn edit(r: &mut Rng, doc: &[B]) -> Vec<B> {
    let mut v = doc.to_vec();
    for _ in 0..1 + r.below(5) {
        let i = 1 + r.below(v.len() - 1);
        match r.below(6) {
            0 => v.insert(i, B::P(sentence(r))),
            1 if v.len() > 4 => {
                v.remove(i);
            }
            2 if v.len() > 6 => {
                let x = v.remove(i);
                let j = 1 + r.below(v.len() - 1);
                v.insert(j, x);
            }
            3 => {
                if let B::T(t) = &mut v[i] {
                    let (a, b) = (r.below(t.len()), r.below(3));
                    t[a][b] = format!("{},000원", 5000 + r.below(999));
                }
            }
            _ => {
                if let B::P(p) = &mut v[i] {
                    let mut w: Vec<String> = p.split(' ').map(str::to_string).collect();
                    let k = r.below(w.len());
                    w[k] = sentence(r).trim_end_matches('.').split(' ').next().unwrap().to_string();
                    *p = w.join(" ");
                }
            }
        }
    }
    v
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

fn zip(parts: &[(&str, String)]) -> Vec<u8> {
    let mut w = zipkit::write::Writer::new();
    let o = zipkit::write::FileOptions::default();
    for (n, d) in parts {
        w.add_file(n.as_bytes(), d.as_bytes(), &o).unwrap();
    }
    w.finish(b"")
}

fn txt(d: &[B]) -> String {
    let mut s = String::new();
    for b in d {
        match b {
            B::P(p) => s += &format!("{p}\n"),
            B::T(t) => {
                for row in t {
                    s += &format!("{}\n", row.join("\t"));
                }
                s += "\n";
            }
        }
    }
    s
}

fn docx(d: &[B]) -> Vec<u8> {
    let p = |t: &str| format!("<w:p><w:r><w:t xml:space=\"preserve\">{}</w:t></w:r></w:p>", esc(t));
    let mut body = String::new();
    for b in d {
        match b {
            B::P(t) => body += &p(t),
            B::T(t) => {
                body += "<w:tbl><w:tblPr/>";
                for row in t {
                    body += "<w:tr>";
                    for c in row {
                        body += &format!("<w:tc><w:tcPr/>{}</w:tc>", p(c));
                    }
                    body += "</w:tr>";
                }
                body += "</w:tbl>";
            }
        }
    }
    let doc = format!(
        "<?xml version=\"1.0\"?><w:document xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\"><w:body>{body}<w:sectPr/></w:body></w:document>"
    );
    zip(&[("[Content_Types].xml", "<Types/>".into()), ("word/document.xml", doc)])
}

fn hwpx(d: &[B]) -> Vec<u8> {
    let p = |t: &str| {
        format!(
            "<hp:p paraPrIDRef=\"0\" styleIDRef=\"0\"><hp:run charPrIDRef=\"0\"><hp:t>{}</hp:t></hp:run></hp:p>",
            esc(t)
        )
    };
    let mut body = String::new();
    for b in d {
        match b {
            B::P(t) => body += &p(t),
            B::T(t) => {
                body += "<hp:p><hp:run><hp:tbl>";
                for row in t {
                    body += "<hp:tr>";
                    for c in row {
                        body += &format!("<hp:tc><hp:subList>{}</hp:subList></hp:tc>", p(c));
                    }
                    body += "</hp:tr>";
                }
                body += "</hp:tbl></hp:run></hp:p>";
            }
        }
    }
    let sec = format!(
        "<?xml version=\"1.0\"?><hs:sec xmlns:hs=\"http://www.hancom.co.kr/hwpml/2011/section\" xmlns:hp=\"http://www.hancom.co.kr/hwpml/2011/paragraph\">{body}</hs:sec>"
    );
    zip(&[("mimetype", "application/hwp+zip".into()), ("Contents/section0.xml", sec)])
}

fn odt(d: &[B]) -> Vec<u8> {
    let p = |t: &str| {
        // runs of spaces as ODF writes them
        let mut out = String::new();
        let mut spaces = 0;
        for ch in esc(t).chars() {
            if ch == ' ' {
                spaces += 1;
                continue;
            }
            if spaces > 0 {
                out.push(' ');
                if spaces > 1 {
                    out += &format!("<text:s text:c=\"{}\"/>", spaces - 1);
                }
                spaces = 0;
            }
            out.push(ch);
        }
        format!("<text:p>{out}</text:p>")
    };
    let mut body = String::new();
    for b in d {
        match b {
            B::P(t) => body += &p(t),
            B::T(t) => {
                body += "<table:table>";
                for row in t {
                    body += "<table:table-row>";
                    for c in row {
                        body += &format!("<table:table-cell>{}</table:table-cell>", p(c));
                    }
                    body += "</table:table-row>";
                }
                body += "</table:table>";
            }
        }
    }
    let content = format!(
        "<?xml version=\"1.0\"?><office:document-content xmlns:office=\"urn:oasis:names:tc:opendocument:xmlns:office:1.0\" xmlns:text=\"urn:oasis:names:tc:opendocument:xmlns:text:1.0\" xmlns:table=\"urn:oasis:names:tc:opendocument:xmlns:table:1.0\"><office:body><office:text>{body}</office:text></office:body></office:document-content>"
    );
    zip(&[("mimetype", "application/vnd.oasis.opendocument.text".into()), ("content.xml", content)])
}

fn formats(d: &[B]) -> Vec<(&'static str, Vec<u8>)> {
    let t = txt(d);
    vec![
        ("txt", t.clone().into_bytes()),
        ("docx", docx(d)),
        ("hwpx", hwpx(d)),
        ("odt", odt(d)),
        ("hwp", hwp_from_text(&t)),
    ]
}

#[test]
fn random_documents_in_every_format() {
    let mut r = Rng(0x9E37_79B9_7F4A_7C15);
    let n: usize = std::env::var("DOCCOMPARE_DOCS").ok().and_then(|v| v.parse().ok()).unwrap_or(600);
    let o = Options::default();
    let (mut pairs, mut changes, mut key) = (0usize, 0usize, 0usize);
    for _ in 0..n {
        let articles = 3 + r.below(8);
        let v1 = document(&mut r, articles);
        let v2 = edit(&mut r, &v1);
        let f1 = formats(&v1);
        let f2 = formats(&v2);
        let base = compare(&Input::file("a.txt", &f1[0].1), &Input::file("b.txt", &f2[0].1), &o).unwrap();
        let want = canon(&base);
        changes += want.len();
        key += base.key_changes().count();
        // a random old format against a random new format (all of them every 10th document)
        let all = pairs % 10 == 0;
        for (ka, (fa, ba)) in f1.iter().enumerate() {
            for (kb, (fb, bb)) in f2.iter().enumerate() {
                if !all && (ka + kb + pairs) % 7 != 0 {
                    continue;
                }
                let c =
                    compare(&Input::file(&format!("a.{fa}"), ba), &Input::file(&format!("b.{fb}"), bb), &o).unwrap();
                assert_eq!(canon(&c), want, "{fa} vs {fb}\n{}\n---\n{}", txt(&v1), txt(&v2));
                assert_eq!(wheres(&c), wheres(&base), "{fa} vs {fb}: places");
                pairs += 1;
            }
        }
        // views and outputs hold together
        let side = view::side(&base);
        let inline = view::inline(&base, true);
        for ch in &base.changes {
            let tag = format!("data-c=\"{}\"", ch.n);
            assert!(side.contains(&tag) && inline.contains(&tag));
        }
        let rows = view::rows(&base);
        assert_eq!(
            rows.last().map(|r| (r.0.end, r.1.end)).unwrap_or((0, 0)),
            (base.a.lin.units.len(), base.b.lin.units.len())
        );
        let rep = report::html(&base, None);
        assert!(!rep.contains("http:") && !rep.contains("https:") && !rep.contains("<script"));
        assert_eq!(String::from_utf8(csv::changes(&base)).unwrap().matches("\r\n").count(), base.changes.len() + 1);
        assert!(json::meta(&base, true).starts_with("{\"a\":"));
    }
    println!(
        "properties: {n} random documents, {pairs} format pairs (txt, docx, hwpx, odt, hwp) equal to text vs text; {changes} changes ({key} key terms); views, report and CSV consistent"
    );
}

#[test]
fn refused_files_say_why() {
    let cfb = |name: &str| {
        let mut v = b"\xD0\xCF\x11\xE0\xA1\xB1\x1A\xE1".to_vec();
        v.resize(512, 0);
        v.extend(name.encode_utf16().flat_map(|u| u.to_le_bytes()));
        v.resize(2048, 0);
        v
    };
    let cases: Vec<(&str, Vec<u8>, &str)> = vec![
        ("old.hwp", b"HWP Document File V3.00 \x1a\x01\x02\x03\x04\x05".to_vec(), "hwp3"),
        ("old.doc", cfb("WordDocument"), "doc"),
        ("old.xls", cfb("Workbook"), "spreadsheet"),
        ("locked.docx", cfb("EncryptedPackage"), "encrypted"),
        ("scan.pdf", read("contract-scan.pdf"), "pdf-scanned"),
        ("locked.pdf", read("contract-locked.pdf"), "pdf-locked"),
        ("blank.pdf", blank_pdf(), "pdf-empty"),
        ("a.pdf", b"%PDF-1.7\n%\xe2\xe3\n1 0 obj".to_vec(), "pdf-broken"),
        ("a.png", b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec(), "image"),
        ("a.jpg", b"\xFF\xD8\xFF\xE0\0\x10JFIF".to_vec(), "image"),
        ("a.rtf", b"{\\rtf1\\ansi hello}".to_vec(), "rtf"),
        ("a.xlsx", zip(&[("xl/workbook.xml", "<workbook/>".into())]), "spreadsheet"),
        ("a.pptx", zip(&[("ppt/presentation.xml", "<p/>".into())]), "presentation"),
        ("a.zip", zip(&[("hello.txt", "hi".into())]), "zip"),
        ("bad.docx", b"PK\x03\x04garbage".to_vec(), "broken"),
        ("a.bin", (0u8..=255).cycle().take(4096).collect(), "binary"),
    ];
    for (name, bytes, want) in &cases {
        let e = doccompare::read_side(&Input::file(name, bytes), &Options::default()).unwrap_err();
        assert_eq!(e.id(), *want, "{name}");
        assert!(!e.message_ko().is_empty());
    }
    // which side failed is reported
    let ok = b"text".to_vec();
    let e = compare(&Input::file("a.txt", &ok), &Input::file("b.pdf", &cases[4].1), &Options::default()).unwrap_err();
    assert_eq!(e.side, 'b');
    assert!(e.message_ko().starts_with("새 판: 쪽이 모두 그림인 PDF"), "{}", e.message_ko());
    // text in other encodings and an empty file are documents
    for (bytes, enc) in [
        (hanenc::cp949::encode("계약 금액은 금 100원", hanenc::cp949::Fallback::Question).bytes, "cp949"),
        (
            [&[0xFFu8, 0xFE][..], &"계약".encode_utf16().flat_map(|u| u.to_le_bytes()).collect::<Vec<u8>>()].concat(),
            "utf-16le",
        ),
        (Vec::new(), "ascii"),
    ] {
        let s = doccompare::read_side(&Input::file("t.txt", &bytes), &Options::default()).unwrap();
        assert_eq!(s.encoding, Some(enc));
    }
    println!("refusals: {} kinds of file refused with their reason; CP949, UTF-16 and empty text read", cases.len());
}

#[test]
fn damaged_files_do_not_panic() {
    let mut r = Rng(0x1234_5678_9ABC_DEF1);
    let v1 = document(&mut Rng(7), 6);
    let mut seeds: Vec<Vec<u8>> = formats(&v1).into_iter().map(|x| x.1).collect();
    for f in [
        "contract-v1.docx",
        "contract-v2.hwpx",
        "contract-v1.odt",
        "contract-tracked.docx",
        "contract-v1.hwp",
        "contract-v1.pdf",
        "contract-v2-paged.pdf",
        "contract-scan.pdf",
    ] {
        seeds.push(read(f));
    }
    // the XML inside a package, damaged and zipped again (so the damage reaches the reader)
    let xml_seeds: Vec<(&str, String)> = vec![
        ("docx", String::from_utf8(zipkit_extract(&docx(&v1), "word/document.xml")).unwrap()),
        ("hwpx", String::from_utf8(zipkit_extract(&hwpx(&v1), "Contents/section0.xml")).unwrap()),
        ("odt", String::from_utf8(zipkit_extract(&odt(&v1), "content.xml")).unwrap()),
    ];
    let n: usize = std::env::var("DOCCOMPARE_FUZZ").ok().and_then(|v| v.parse().ok()).unwrap_or(6000);
    let good = txt(&v1).into_bytes();
    let mut read_ok = 0;
    for i in 0..n {
        let bytes = if i % 2 == 0 {
            let mut b = r.pick(&seeds).clone();
            for _ in 0..1 + r.below(8) {
                match r.below(4) {
                    0 if !b.is_empty() => {
                        let k = r.below(b.len());
                        b[k] = r.next() as u8;
                    }
                    1 if !b.is_empty() => {
                        let k = r.below(b.len());
                        b.truncate(k);
                    }
                    2 => {
                        let k = r.below(b.len() + 1);
                        b.insert(k, r.next() as u8);
                    }
                    _ if b.len() > 8 => {
                        let k = r.below(b.len() - 4);
                        b.drain(k..k + 4);
                    }
                    _ => {}
                }
            }
            b
        } else {
            let (kind, x) = r.pick(&xml_seeds);
            let mut s: Vec<char> = x.chars().collect();
            for _ in 0..1 + r.below(6) {
                let k = r.below(s.len());
                match r.below(5) {
                    0 => s.insert(k, *r.pick(&['<', '>', '&', '"', '/', ';', '#'])),
                    1 => {
                        s.remove(k);
                    }
                    2 => s.truncate(k.max(1)),
                    3 => {
                        let deep: Vec<char> = "<w:p><hp:p><text:p><w:tbl><hp:tbl>".repeat(200).chars().collect();
                        s.splice(k..k, deep);
                    }
                    _ => s.insert(k, char::from_u32(r.below(0x3000) as u32).unwrap_or('?')),
                }
            }
            let s: String = s.into_iter().collect();
            match *kind {
                "docx" => zip(&[("word/document.xml", s)]),
                "hwpx" => zip(&[("mimetype", "application/hwp+zip".into()), ("Contents/section0.xml", s)]),
                _ => zip(&[("mimetype", "application/vnd.oasis.opendocument.text".into()), ("content.xml", s)]),
            }
        };
        if let Ok(c) = compare(&Input::file("a", &good), &Input::file("b", &bytes), &Options::default()) {
            read_ok += 1;
            let _ = view::side(&c);
            let _ = view::inline(&c, true);
            let _ = report::html(&c, None);
        }
    }
    println!("damage: {n} mutated files and packages, no panic ({read_ok} still readable)");
}

/// A PDF of one page with nothing on it.
fn blank_pdf() -> Vec<u8> {
    mini_pdf(&[("", "<< >>")], &[])
}

/// A PDF with these pages (content stream, resources) and extra objects (numbered from
/// `3 + 2 * pages`).
fn mini_pdf(pages: &[(&str, &str)], extra: &[&[u8]]) -> Vec<u8> {
    mini_pdf_coded(&pages.iter().map(|&(content, res)| ("", content, res)).collect::<Vec<_>>(), extra)
}

/// [`mini_pdf`] with entries for the dictionary of each content stream (a `/Filter`).
fn mini_pdf_coded(pages: &[(&str, &str, &str)], extra: &[&[u8]]) -> Vec<u8> {
    let first = 3;
    let kids: Vec<String> = (0..pages.len()).map(|i| format!("{} 0 R", first + 2 * i)).collect();
    let mut objs: Vec<Vec<u8>> = vec![
        b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
        format!("<< /Type /Pages /Kids [{}] /Count {} >>", kids.join(" "), pages.len()).into_bytes(),
    ];
    for (i, (coding, content, res)) in pages.iter().enumerate() {
        objs.push(
            format!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Contents {} 0 R /Resources {res} >>",
                first + 2 * i + 1
            )
            .into_bytes(),
        );
        objs.push(format!("<< {coding} /Length {} >>\nstream\n{content}\nendstream", content.len()).into_bytes());
    }
    objs.extend(extra.iter().map(|x| x.to_vec()));
    let mut out = b"%PDF-1.7\n".to_vec();
    let mut at = Vec::new();
    for (i, o) in objs.iter().enumerate() {
        at.push(out.len());
        out.extend(format!("{} 0 obj\n", i + 1).bytes());
        out.extend(o);
        out.extend(b"\nendobj\n");
    }
    let xref = out.len();
    out.extend(format!("xref\n0 {}\n0000000000 65535 f \n", objs.len() + 1).bytes());
    for a in at {
        out.extend(format!("{a:010} 00000 n \n").bytes());
    }
    out.extend(format!("trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n", objs.len() + 1).bytes());
    out
}

#[test]
fn pdf_pages_without_text_are_left_out_and_said() {
    // page 1: text in Helvetica; page 2: a picture over the page (a scan)
    let font = b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>";
    let mut image = b"<< /Type /XObject /Subtype /Image /Width 8 /Height 8 /ColorSpace /DeviceGray /BitsPerComponent 8 /Length 64 >>\nstream\n".to_vec();
    image.extend([0x80u8; 64]);
    image.extend(b"\nendstream");
    let pdf = mini_pdf(
        &[
            ("BT /F1 12 Tf 72 700 Td (Payment is due in 30 days.) Tj ET", "<< /Font << /F1 7 0 R >> >>"),
            ("q 595 0 0 842 0 0 cm /Im1 Do Q", "<< /XObject << /Im1 8 0 R >> >>"),
        ],
        &[font, &image],
    );
    let s = doccompare::read_side(&Input::file("mixed.pdf", &pdf), &Options::default()).unwrap();
    assert_eq!(s.format.id(), "pdf");
    assert!(s.warnings.iter().any(|w| w.starts_with("2쪽 가운데 1쪽은")), "{:?}", s.warnings);
    let text =
        doccompare::read_side(&Input::file("t.txt", b"Payment is due in 30 days."), &Options::default()).unwrap();
    let c = doccompare::compare_sides(text, s, &Options::default());
    assert!(c.changes.is_empty(), "{:?}", canon(&c));
}

/// A form or a picture for [`mini_pdf`].
fn xobject(dict: &str, data: &[u8]) -> Vec<u8> {
    let mut v = format!("<< /Type /XObject {dict} /Length {} >>\nstream\n", data.len()).into_bytes();
    v.extend(data);
    v.extend(b"\nendstream");
    v
}

const HELVETICA: &[u8] = b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>";

fn grey(shade: u8) -> Vec<u8> {
    xobject("/Subtype /Image /Width 8 /Height 8 /ColorSpace /DeviceGray /BitsPerComponent 8", &[shade; 64])
}

/// A line of text at `(x, y)`.
fn typed(x: u32, y: u32, size: u32, text: &str) -> String {
    format!("BT /F1 {size} Tf {x} {y} Td ({text}) Tj ET\n")
}

/// A picture over the whole page.
const SCAN: &str = "q 595 0 0 842 0 0 cm /Im1 Do Q\n";
const MARK: &str = "Scanned with CamScanner";

/// A PDF of these pages, which know the font `/F1` and the picture `/Im1`.
fn typed_pdf(pages: &[String], shade: u8) -> Vec<u8> {
    let first = 3 + 2 * pages.len();
    let res = format!("<< /Font << /F1 {first} 0 R >> /XObject << /Im1 {} 0 R >> >>", first + 1);
    let pages: Vec<(&str, &str)> = pages.iter().map(|p| (p.as_str(), res.as_str())).collect();
    mini_pdf(&pages, &[HELVETICA, &grey(shade)])
}

#[test]
fn a_line_stamped_on_a_scan_is_not_the_contract() {
    let load = |pdf: &[u8]| doccompare::read_side(&Input::file("a.pdf", pdf), &Options::default());
    // two scans of different contracts: only what the scanner program or the fax put on them is text
    let fax = "2026-12-20 14:03  FROM 02-0000-0000  TO 02-0000-0001  P. 1/1";
    for stamp in [
        typed(420, 12, 9, MARK),
        typed(40, 822, 9, fax),
        typed(40, 822, 9, fax) + &typed(420, 12, 9, MARK) + &typed(290, 24, 9, "- 1 -"),
    ] {
        let page = SCAN.to_string() + &stamp;
        let (a, b) = (typed_pdf(std::slice::from_ref(&page), 0x80), typed_pdf(std::slice::from_ref(&page), 0x90));
        assert_eq!(load(&a).unwrap_err().id(), "pdf-scanned", "{page}");
        let e = compare(&Input::file("a.pdf", &a), &Input::file("b.pdf", &b), &Options::default()).unwrap_err();
        assert_eq!(e.side, 'a', "{page}");
    }
    // behind a typed page: the picture is said, and a change in the line on it is a change
    let body = typed(72, 700, 12, "Payment is due in 30 days.");
    let annex = |year: &str| {
        let title = typed(60, 800, 12, &format!("Annex 1. Site plan of {year}"));
        typed_pdf(&[body.clone(), SCAN.to_string() + &title], 0x80)
    };
    let (a, b) = (annex("2025"), annex("2026"));
    let c = compare(&Input::file("a.pdf", &a), &Input::file("b.pdf", &b), &Options::default()).unwrap();
    assert_eq!(c.changes.len(), 1, "{:?}", canon(&c));
    for s in [&c.a, &c.b] {
        assert!(s.warnings.iter().any(|w| w.starts_with("2쪽 가운데 1쪽은 그림")), "{:?}", s.warnings);
    }
    // text over a picture is text: a background under every page, large letters on a picture, a logo
    let words =
        (0..20).map(|i| typed(72, 760 - 20 * i, 12, "The supplier delivers the goods in time.")).collect::<String>();
    for (pages, last) in [
        (vec![SCAN.to_string() + &words, SCAN.to_string() + &body], "Payment is due in 30 days."),
        (
            vec![SCAN.to_string() + &typed(60, 500, 40, "Payment is due") + &typed(60, 440, 40, "in 30 days.")],
            "in 30 days.",
        ),
        (vec![format!("q 80 0 0 40 72 780 cm /Im1 Do Q\n{body}")], "Payment is due in 30 days."),
    ] {
        let s = load(&typed_pdf(&pages, 0x80)).unwrap();
        assert!(s.warnings.is_empty(), "{:?}", s.warnings);
        assert!(s.lin.text.contains(last), "{}", s.lin.text);
    }
    println!(
        "scans: a scanner's mark or a fax header on a picture of a page is no text to compare; text over a picture is"
    );
}

#[test]
fn a_page_that_does_not_unpack_is_said() {
    let load = |pdf: &[u8]| doccompare::read_side(&Input::file("a.pdf", pdf), &Options::default());
    let body = typed(72, 700, 12, "Payment is due in 30 days.");
    let res = "<< /Font << /F1 7 0 R >> >>";
    let two = |coding: &str| mini_pdf_coded(&[("", &body, res), (coding, &body, res)], &[HELVETICA]);
    assert!(load(&two("")).unwrap().warnings.is_empty());
    let s = load(&two("/Filter /Secret")).unwrap();
    assert!(s.warnings.iter().any(|w| w.starts_with("2쪽 가운데 1쪽은") && w.contains("끝까지")), "{:?}", s.warnings);
    // no page unpacks: nothing was read
    let e = load(&mini_pdf_coded(&[("/Filter /Secret", &body, res)], &[HELVETICA])).unwrap_err();
    assert_eq!(e.id(), "pdf-broken");
}

/// Forms that name the dictionary with all fonts and forms of the file as their own, as FPDF,
/// TCPDF and the tools that import pages with them write it.
#[test]
fn forms_that_share_their_resources() {
    let lines: Vec<String> =
        (0..10).map(|i| format!("Article {i}: the supplier delivers item {i} in {} days.", 10 + i)).collect();
    let draw: String = (0..10).map(|i| format!("q /X{i} Do Q\n")).collect();
    let names: String = (0..10).map(|i| format!("/X{i} {} 0 R ", 7 + i)).collect();
    let dictionary = format!("<< /Font << /F1 5 0 R >> /XObject << {names}>> >>").into_bytes();
    let forms: Vec<Vec<u8>> = lines
        .iter()
        .enumerate()
        .map(|(i, l)| {
            let content = typed(72, 760 - 40 * i as u32, 12, l);
            xobject("/Subtype /Form /BBox [0 0 595 842] /Resources 6 0 R", content.as_bytes())
        })
        .collect();
    let mut extra: Vec<&[u8]> = vec![HELVETICA, &dictionary];
    extra.extend(forms.iter().map(Vec::as_slice));
    let pdf = mini_pdf(&[(&draw, "6 0 R")], &extra);
    let t = Instant::now();
    let c =
        compare(&Input::file("a.txt", lines.join("\n").as_bytes()), &Input::file("b.pdf", &pdf), &Options::default());
    let ms = t.elapsed().as_secs_f64() * 1e3;
    let c = c.unwrap();
    assert!(c.changes.is_empty() && c.b.warnings.is_empty(), "{:?} {:?}", canon(&c), c.b.warnings);
    assert!(ms < 2_000.0, "ten forms that share a dictionary took {ms:.0} ms");
    println!("speed: a PDF of ten forms that name the dictionary of all of them {ms:.0} ms");
}

fn zipkit_extract(z: &[u8], name: &str) -> Vec<u8> {
    let a = zipkit::read::Archive::open(z).unwrap();
    let i = a.find(name.as_bytes()).unwrap();
    a.extract(z, &a.entries[i], 1 << 30).unwrap()
}

#[test]
fn hundred_pages() {
    // about 100 pages: 2,300 articles with one to three sentences and some tables
    let mut r = Rng(42);
    let v1 = document(&mut r, 2300);
    let mut v2 = v1.clone();
    for _ in 0..12 {
        v2 = edit(&mut r, &v2);
    }
    let (a, b) = (docx(&v1), hwpx(&v2));
    let chars = txt(&v1).chars().filter(|c| !c.is_whitespace()).count();
    let t = Instant::now();
    let c = compare(&Input::file("a.docx", &a), &Input::file("b.hwpx", &b), &Options::default()).unwrap();
    let t_cmp = t.elapsed();
    let t = Instant::now();
    let meta = json::meta(&c, true);
    let rep = report::html(&c, None);
    let t_out = t.elapsed();
    assert!(!c.changes.is_empty());
    let limit = if cfg!(debug_assertions) { 20.0 } else { 2.0 };
    assert!(t_cmp.as_secs_f64() + t_out.as_secs_f64() < limit, "too slow: {t_cmp:?} + {t_out:?}");
    println!(
        "speed: {} paragraphs ({chars} characters, about {} pages), {} changes: read + compare {:.0} ms, views + report {:.0} ms ({} KB JSON, {} KB report)",
        c.a.lin.paragraphs,
        chars / 1800,
        c.changes.len(),
        t_cmp.as_secs_f64() * 1e3,
        t_out.as_secs_f64() * 1e3,
        meta.len() / 1024,
        rep.len() / 1024
    );
}
