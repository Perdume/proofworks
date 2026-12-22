//! What could not be read out of a file is said, and the result is never clean: a page that does
//! not decode, letters of a font that does not say which they are, a damaged .hwp, an archive
//! with nothing in it, a file that did not open.
mod common;

use common::pdfw::*;
use common::*;
use copycheck::{Check, Input, LoadError, Options, check, input, json, xlsx};

/// The file beside another essay.
fn beside(name: &str, bytes: &[u8]) -> Check {
    let other = random_text(&mut Rng(77), 400);
    check(&[Input::new(name, bytes), Input::new("다른 글.txt", other.as_bytes())], &[], &Options::default())
}

/// What is said of a file read in part.
fn in_part(name: &str, bytes: &[u8]) -> String {
    let c = beside(name, bytes);
    let d = c.docs.iter().find(|d| d.name == name).unwrap_or_else(|| panic!("{name}: {:?}", c.skipped));
    assert!(!c.ok(), "{name} is taken for read");
    let line = json::line(&c, &[], false);
    assert!(json_ok(&line) && line.contains("\"rule\":\"copycheck/partly-read\""), "{line}");
    d.unread.clone().unwrap()
}

#[test]
fn pages_that_do_not_decode() {
    let mut r = Rng(31);
    let page = |r: &mut Rng| column(60.0, 780.0, 11.0, 40, &random_text(r, 500));
    let (a, b, c) = (page(&mut r), page(&mut r), page(&mut r));
    let odd = "/Filter /BrotliDecode";
    let said = in_part("보고서.pdf", &pdf_coded(&[("", &a), (odd, &b), ("", &c)]));
    assert!(said.contains("3쪽 가운데 1쪽") && said.contains("2쪽째"), "{said}");
    // a file of nothing else is damaged, not empty
    let e = input::load(&pdf_coded(&[(odd, &a), (odd, &b)])).unwrap_err();
    assert_eq!(e.id(), "pdf-broken", "{e:?}");
    // a page longer than pdftext reads
    let short = pdftext::Options { max_glyphs: 200, ..pdftext::Options::default() };
    let got = copycheck::pdf::read_with(&pdf(&[a, "".into()]), &short).unwrap();
    assert_eq!((got.pages, got.cut), (2, vec![1]));
    // forms nested deeper than pdftext follows
    let line = |i: usize| show(60.0, 780.0 - 20.0 * i as f64, 11.0, &random_text(&mut Rng(40 + i as u64), 30));
    let nested = |n: usize| -> Vec<u8> {
        let form = |i: usize| line(i) + &if i + 1 < n { format!("/X{} Do\n", i + 1) } else { String::new() };
        pdf_shared(&["/X0 Do\n".into()], &(0..n).map(form).collect::<Vec<_>>(), "/Resources 5 0 R")
    };
    assert_eq!(input::load(&nested(8)).unwrap().unread, None);
    assert!(in_part("보고서.pdf", &nested(9)).contains("1쪽 가운데 1쪽"));
    println!("unread: a PDF page that does not decode or goes over a limit is said, alone it is a damaged file");
}

#[test]
fn letters_without_unicode() {
    let mut r = Rng(32);
    let text = random_text(&mut r, 300).replace('\n', "");
    let lines = |f: fn(f64, f64, f64, &str) -> String, top: f64, text: &str| -> String {
        let cs: Vec<char> = text.chars().filter(|c| !c.is_whitespace()).collect();
        let line = |(i, l): (usize, &[char])| f(60.0, top - i as f64 * 18.0, 11.0, &l.iter().collect::<String>());
        cs.chunks(40).enumerate().map(line).collect()
    };
    let unknown = lines(nameless, 780.0, &text);
    let logo = picture(500.0, 790.0, 40.0, 40.0);
    for page in [unknown.clone(), logo + &unknown] {
        let e = input::load(&pdf(&[page])).unwrap_err();
        // not "no letters at all", and not a scan because of the logo
        assert_eq!(e.id(), "pdf-unmapped", "{e:?}");
    }
    let known = lines(show, 400.0, &text);
    let n = text.chars().filter(|c| !c.is_whitespace()).count();
    let said = in_part("보고서.pdf", &pdf(&[unknown + &known]));
    assert!(said.contains(&format!("{}자 가운데 {n}자", 2 * n)), "{said}");
    // the bullets of a list are no missing text
    let bullets = known + &nameless(50.0, 400.0, 11.0, "가") + &nameless(50.0, 382.0, 11.0, "가");
    let l = input::load(&pdf(&[bullets])).unwrap();
    assert!(l.unread.is_none() && l.warnings.len() == 1, "{l:?}");
    println!("unread: letters of a font that does not name them are said: a whole file, half a page, two bullets");
}

#[test]
fn a_damaged_hwp() {
    use hwpw::*;
    let essay = random_text(&mut Rng(33), 6000);
    let mut w = W::default();
    for (i, line) in essay.lines().enumerate() {
        match i {
            0 => {
                para(&mut w, 0, &[T::C(2, b"secd"), T::S(line)], P::default());
                secd(&mut w, 1, 1);
            }
            _ => para(&mut w, 0, &[T::S(line)], P::default()),
        }
    }
    let mut parts = streams(&Info::default(), &[w.b.clone()], 0, true);
    let body = parts.get_mut("BodyText/Section0").unwrap();
    body.truncate(body.len() / 2);
    let said = in_part("보고서.hwp", &cfb(&parts, 9));
    assert!(said.contains("손상"), "{said}");
    let said = in_part("보고서.hwp", &cfb(&streams(&Info { sections: 3, ..Info::default() }, &[w.b], 0, true), 9));
    assert!(said.contains("본문 구역 2개"), "{said}");
    println!("unread: a .hwp cut off in the middle, and one with a section missing");
}

#[test]
fn an_archive_with_nothing_in_it() {
    let empty = zip(&[], true);
    let junk = zip(&[("__MACOSX/._독후감.hwp".into(), vec![1, 2]), (".DS_Store".into(), vec![0])], true);
    for bytes in [empty, junk] {
        let c = beside("20101 김하나.zip", &bytes);
        assert_eq!(c.skipped.len(), 1, "a student's archive with no file in it is not said");
        assert_eq!((c.skipped[0].name.as_str(), &c.skipped[0].error), ("20101 김하나.zip", &LoadError::ZipEmpty));
        assert!(!c.ok());
    }
    println!("unread: an archive with no file in it is said");
}

/// The page hands on what the browser could not open.
#[test]
fn files_that_did_not_open() {
    let mut r = Rng(34);
    let (a, b) = (random_text(&mut r, 400), random_text(&mut r, 400));
    let inputs = [
        Input::new("김하나.txt", a.as_bytes()),
        Input::new("이두리.txt", b.as_bytes()),
        Input::failed("박세찬.hwp", LoadError::Unopened),
        Input::failed("2반/", LoadError::Unopened),
        // nobody's file, whether it opens or not
        Input::failed("반/.DS_Store", LoadError::Unopened),
    ];
    let c = check(&inputs, &[Input::failed("안내문.hwp", LoadError::Unopened)], &Options::default());
    assert_eq!((c.docs.len(), c.ignored, c.ok()), (2, 1, false));
    let names: Vec<&str> = c.skipped.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(names, ["2반/", "박세찬.hwp"]);
    assert!(c.skipped.iter().chain(&c.handouts_skipped).all(|s| s.error == LoadError::Unopened));
    // they are not "the same file"
    assert!(c.same_files.is_empty());
    let line = json::line(&c, &[], false);
    assert!(json_ok(&line) && line.matches("\"reason\":\"unopened\"").count() == 6, "{line}");
    // the workbook names the text that was not left out
    let book = entries(&xlsx::workbook(&c));
    let sheet = book.iter().map(|(_, d)| String::from_utf8_lossy(d)).find(|s| s.contains("찾는 기준")).unwrap();
    assert!(sheet.contains("안내문.hwp"), "{sheet}");
    println!("unread: files and folders that did not open are said, in the line and in the workbook");
}

/// A package under a password is locked, not damaged; a page put into a Word file whole (as web
/// editors save .docx) is said, and alone it is not an empty document.
#[test]
fn packages_with_closed_parts() {
    let manifest = "META-INF/manifest.xml";
    let odt = class_file("s01", "odt");
    let lock = "<manifest:encryption-data manifest:checksum=\"AAAA\"/></manifest:file-entry>";
    let entry = "<manifest:file-entry manifest:full-path=\"content.xml\" manifest:media-type=\"text/xml\"";
    let locked = with_edit(&odt, manifest, &format!("{entry}/>"), &format!("{entry}>{lock}"));
    // its parts are noise: no XML
    let noise = String::from_utf8(entries(&odt).into_iter().find(|(n, _)| n == "content.xml").unwrap().1).unwrap();
    let locked = with_edit(&locked, "content.xml", &noise, "\u{1}\u{2}\u{3}");
    assert_eq!(input::load(&locked).unwrap_err(), LoadError::Encrypted);
    assert!(input::load(&odt).unwrap().unread.is_none());

    let rels = "word/_rels/document.xml.rels";
    let kind = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/aFChunk";
    let link = format!("<Relationship Id=\"page\" Type=\"{kind}\" Target=\"afchunk.mht\"/></Relationships>");
    let page = |typed: &str| {
        let docx =
            with_edit(&docx_from_text(typed), "word/document.xml", "<w:sectPr", "<w:altChunk r:id=\"page\"/><w:sectPr");
        with_entry(&with_edit(&docx, rels, "</Relationships>", &link), "word/afchunk.mht", b"MIME-Version: 1.0")
    };
    let said = in_part("보고서.docx", &page("2학년 3반 김하나의 독후감"));
    assert!(said.contains("1곳"), "{said}");
    assert_eq!(input::load(&page("")).unwrap_err(), LoadError::Packed);
    println!("unread: a locked .odt, a .docx that holds its text as a web page");
}

#[test]
fn broken_letters_in_a_text() {
    let essay = random_text(&mut Rng(35), 400);
    let mut bytes = essay.clone().into_bytes();
    for at in [300, 600] {
        // half a letter
        let i = (at..).find(|&i| bytes[i] >= 0xE0).unwrap();
        bytes.remove(i + 1);
    }
    let l = input::load(&bytes).unwrap();
    assert!(l.warnings.len() == 1 && l.warnings[0].contains("글자 2개"), "{:?}", l.warnings);
    assert!(input::load(essay.as_bytes()).unwrap().warnings.is_empty());
    println!("unread: letters of a text file that are cut in half are counted");
}
