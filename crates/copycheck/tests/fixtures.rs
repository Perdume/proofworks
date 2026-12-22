//! The test class (eight essays with planted copies, the assignment sheet) in every format
//! copycheck reads: every format, every mix of formats, an archive of them, refused files in
//! between and both outputs give the same six pairs (tests/data/class/expected.tsv).

mod common;
use common::*;
use copycheck::{Format, Input, Options, check, input, json, xlsx};
use std::collections::BTreeMap;

/// `.hwp` fixtures are hwp5read's format writer's output (COPYCHECK_WRITE_HWP=1 writes them).
#[test]
fn hwp_fixtures_are_the_writers() {
    let write = std::env::var_os("COPYCHECK_WRITE_HWP").is_some();
    for name in std::iter::once("handout").chain(STUDENTS) {
        let made = hwp_from_text(&text(&format!("class/{name}.txt")));
        let path = data(&format!("class/{name}.hwp"));
        if write {
            std::fs::write(&path, &made).unwrap();
        }
        assert_eq!(std::fs::read(&path).unwrap(), made, "{name}.hwp is stale: COPYCHECK_WRITE_HWP=1 rewrites it");
    }
}

const EXTRA: [&str; 3] = ["docxwrite", "hwpxwrite", "utf16.txt"];

#[test]
fn every_format_gives_the_expected_pairs() {
    let want = expected();
    assert_eq!(want.len(), 6);
    let o = Options::default();
    let mut n = 0;
    for ext in FORMATS.iter().chain(&EXTRA) {
        let c = class_check(ext, Some(ext), &o);
        assert_eq!(c.docs.len(), 8, "{ext}: {:?}", c.skipped);
        assert!(c.skipped.is_empty() && c.handouts_skipped.is_empty(), "{ext}");
        assert_eq!(canon(&c), want, "{ext}");
        // the assignment sheet in another format than the essays
        for h in ["pdf", "hwp", "txt"] {
            assert_eq!(canon(&class_check(ext, Some(h), &o)), want, "{ext} with handout.{h}");
        }
        n += 1;
    }
    println!("fixtures: {n} formats x 8 essays, the assignment sheet in 4 formats: the 6 expected pairs every time");
}

#[test]
fn the_handout_makes_the_difference() {
    let o = Options::default();
    let plain = canon(&class_check("txt", None, &o));
    // everyone repeats the prompt line; five also copy the whole instruction
    assert_eq!(plain.len(), 15, "{plain:#?}");
    for ext in FORMATS.iter().chain(&EXTRA) {
        assert_eq!(canon(&class_check(ext, None, &o)), plain, "{ext}");
    }
    // every match shown, even one fingerprint: still none from the sheet when it is left out
    let all = Options { min_shared: 1, ..o };
    let with = canon(&class_check("hwp", Some("docx"), &all));
    assert!(with.len() >= 6 && expected().iter().all(|e| with.contains(e)), "{with:#?}");
    println!("handout: {} pairs without the assignment sheet, 6 with it ({} at min_shared 1)", plain.len(), with.len());
}

/// The class as an LMS hands it out: one archive, a folder per student, formats mixed,
/// macOS leftovers; with UTF-8 names and with CP949 names.
#[test]
fn an_archive_of_the_class() {
    let formats = ["hwp", "hwpx", "docx", "pdf", "odt", "cp949.txt", "hwp", "docxwrite"];
    let mut entries: Vec<(String, Vec<u8>)> = Vec::new();
    for (i, s) in STUDENTS.iter().enumerate() {
        let ext = formats[i].replace("docxwrite", "docx").replace("cp949.txt", "txt");
        entries.push((format!("2학년 3반/{:02}번 학생({s})/기후 위기 {s}.{ext}", i + 1), class_file(s, formats[i])));
    }
    let junk = ["__MACOSX/2학년 3반/._기후.hwp", "2학년 3반/.DS_Store", "2학년 3반/Thumbs.db"];
    for j in junk {
        entries.push((j.to_string(), b"\x00\x05\x16\x07junk".to_vec()));
    }
    let sheet = class_file("handout", "hwpx");
    let o = Options::default();
    for utf8 in [true, false] {
        let z = zip(&entries, utf8);
        let c = check(&[Input::new("3반.zip", &z)], &[Input::new("안내문.hwpx", &sheet)], &o);
        assert_eq!(canon(&c), expected(), "utf8 names: {utf8}");
        assert_eq!(c.ignored, junk.len());
        assert!(
            c.docs.iter().all(|d| d.name.starts_with("3반.zip/2학년 3반/")),
            "{:?}",
            c.docs.iter().map(|d| &d.name).collect::<Vec<_>>()
        );
        assert_eq!(c.docs[3].name, "3반.zip/2학년 3반/04번 학생(s04)/기후 위기 s04.pdf");
        assert!(c.same_files.is_empty());
    }
    // the archive and one of its files dropped again: both are kept and said to be the same
    let z = zip(&entries, true);
    let again = class_file("s01", "hwp");
    let loose = "2학년 3반/01번 학생(s01)/기후 위기 s01.hwp";
    let c = check(&[Input::new("3반.zip", &z), Input::new(loose, &again)], &[Input::new("안내문.hwpx", &sheet)], &o);
    assert_eq!(c.docs.len(), 9);
    assert_eq!(c.same_files, [[loose.to_string(), format!("3반.zip/{loose}")]]);
    // the same name with other bytes is another file, named apart
    let other = class_file("s02", "hwp");
    let c = check(
        &[Input::new("3반.zip", &z), Input::new(loose, &again), Input::new(loose, &other)],
        &[Input::new("안내문.hwpx", &sheet)],
        &o,
    );
    assert_eq!(c.docs.len(), 10);
    assert!(c.docs.iter().any(|d| d.name == format!("{loose} (2)")));
    println!(
        "archive: a folder per student in 6 formats, UTF-8 and CP949 names, 3 macOS/Windows leftovers left out: the 6 pairs"
    );
}

/// Files that cannot be compared, each with its reason, among the class.
fn refused() -> Vec<(&'static str, Vec<u8>, &'static str)> {
    let mut cfb_doc = BTreeMap::new();
    cfb_doc.insert(String::from("WordDocument"), vec![0u8; 600]);
    let mut cfb_enc = BTreeMap::new();
    cfb_enc.insert(String::from("EncryptedPackage"), vec![1u8; 600]);
    cfb_enc.insert(String::from("EncryptionInfo"), vec![2u8; 100]);
    let xlsx = zip(
        &[
            (String::from("[Content_Types].xml"), b"<Types/>".to_vec()),
            (String::from("xl/workbook.xml"), b"<workbook/>".to_vec()),
        ],
        true,
    );
    let pptx = zip(&[(String::from("ppt/presentation.xml"), b"<p/>".to_vec())], true);
    let mut broken = class_file("s01", "docx");
    broken.truncate(broken.len() / 2);
    let mut locked_hwp = {
        use hwpw::*;
        let mut w = W::default();
        para(&mut w, 0, &[T::C(2, b"secd"), T::S("암호")], P { last: true, ..P::default() });
        secd(&mut w, 1, 1);
        cfb(&streams(&Info::default(), &[w.b], 0x2, true), 9)
    };
    locked_hwp.truncate(locked_hwp.len());
    // a PDF file cut short, bare, in a saved mail and in plain text
    let half = class_file("s01", "pdf")[..9000].to_vec();
    let mailed = [b"Content-Type: application/pdf\r\n\r\n", &half[..]].concat();
    let typed = b"\xEF\xBB\xBF%PDF-1.4\n1 0 obj\n<< /Length 30 >>\nstream\nBT (essay) Tj ET\n".to_vec();
    let mut rng = Rng(7);
    let blob: Vec<u8> = (0..4000).map(|_| rng.next() as u8).collect();
    vec![
        ("scan.pdf", read("class/scan.pdf"), "pdf-scanned"),
        ("photo.jpg", b"\xFF\xD8\xFF\xE0\x00\x10JFIF\x00\x01".to_vec(), "image"),
        ("photo.png", b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR".to_vec(), "image"),
        ("photo.gif", b"GIF89a\x10\x00\x10\x00\x80\x00\x00".to_vec(), "image"),
        ("photo.bmp", b"BM\x46\x00\x00\x00\x00\x00\x00\x00\x36\x00\x00\x00".to_vec(), "image"),
        ("photo.heic", b"\x00\x00\x00\x18ftypheic\x00\x00\x00\x00".to_vec(), "image"),
        ("photo.tif", b"II*\x00\x08\x00\x00\x00".to_vec(), "image"),
        ("old.hwp", b"HWP Document File V3.00 \x1a\x01\x02\x03\x04\x05".to_vec(), "hwp3"),
        ("old.doc", hwpw::cfb(&cfb_doc, 9), "doc"),
        ("locked.docx", hwpw::cfb(&cfb_enc, 9), "encrypted"),
        ("locked.hwp", locked_hwp, "locked"),
        ("marks.xlsx", xlsx, "spreadsheet"),
        ("slides.pptx", pptx, "presentation"),
        ("essay.rtf", b"{\\rtf1\\ansi \\b hello\\b0}".to_vec(), "rtf"),
        ("essay.hwp.lnk", b"L\0\0\0\x01\x14\x02\0\0\0\0\0\xC0\0\0\0\0\0\0F".to_vec(), "link"),
        ("blob.bin", blob, "binary"),
        ("blank.docx", docx_from_text(""), "empty"),
        ("blank.txt", b" \n\t ... !!\n".to_vec(), "empty"),
        ("half.docx", broken, "broken"),
        ("half.pdf", half, "pdf-broken"),
        ("mailed.pdf", mailed, "pdf-broken"),
        ("typed.pdf", typed, "pdf-broken"),
    ]
}

/// The first letters of an essay may be those a picture or a PDF file starts with.
#[test]
fn a_text_is_told_by_all_of_it() {
    for t in [
        "BMI와 건강의 관계를 조사하였다. 몸무게를 키의 제곱으로 나눈 값이다.",
        "BMW 공장 견학 보고서",
        "GIF89a 형식은 1989년에 나왔다.",
        "특징ftyp이라는 말이 다섯째 글자부터 온다.",
        "파일 형식 보고서\nPDF 파일은 %PDF-1.7로 시작한다.",
        "%PDF- 라는 글자로 시작하는 파일을 조사하였다.",
    ] {
        for (what, bytes) in [("utf-8", t.as_bytes().to_vec()), ("cp949", cp949(t)), ("utf-16", utf16(t))] {
            let l = input::load(&bytes).unwrap_or_else(|e| panic!("{what} {t}: {}", e.id()));
            assert_eq!((l.format, l.text.as_str()), (Format::Txt, t), "{what}");
        }
    }
    println!("fixtures: essays that start with BMI, GIF89a or %PDF- are texts");
}

/// An archive whose second entry has the encryption flag (ZipCrypto / AES) set.
fn archive_with_a_locked_entry() -> Vec<u8> {
    let mut z = zip(&[(String::from("a.txt"), b"x".to_vec()), (String::from("b.txt"), b"y".to_vec())], true);
    let mut seen = 0;
    for sig in [b"PK\x03\x04", b"PK\x01\x02"] {
        let off = if sig == b"PK\x03\x04" { 6 } else { 8 };
        let mut k = 0;
        let mut i = 0;
        while let Some(p) = z[i..].windows(4).position(|w| w == sig) {
            let at = i + p;
            if k == 1 {
                z[at + off] |= 1;
                seen += 1;
            }
            k += 1;
            i = at + 4;
        }
    }
    assert_eq!(seen, 2);
    z
}

#[test]
fn refused_files_do_not_stop_the_class() {
    let cases = refused();
    let class: Vec<(String, Vec<u8>)> = STUDENTS.iter().map(|s| (format!("{s}.hwp"), class_file(s, "hwp"))).collect();
    let inner = zip(&[(String::from("x/s01.txt"), class_file("s01", "txt"))], true);
    let outer = zip(&[(String::from("묶음/안의 압축.zip"), inner)], true);
    let locked = archive_with_a_locked_entry();
    let mut inputs: Vec<Input> = class.iter().map(|(n, b)| Input::new(n, b)).collect();
    inputs.extend(cases.iter().map(|(n, b, _)| Input::new(n, b)));
    inputs.push(Input::new("outer.zip", &outer));
    inputs.push(Input::new("locked.zip", &locked));
    let sheet = class_file("handout", "hwp");
    let c = check(&inputs, &[Input::new("handout.hwp", &sheet)], &Options::default());
    assert_eq!(canon(&c), expected());
    let got: BTreeMap<String, &str> = c.skipped.iter().map(|s| (s.name.clone(), s.error.id())).collect();
    let mut want: BTreeMap<String, &str> = cases.iter().map(|(n, _, r)| (n.to_string(), *r)).collect();
    want.insert(String::from("outer.zip/묶음/안의 압축.zip"), "nested-zip");
    want.insert(String::from("locked.zip/b.txt"), "zip-encrypted");
    assert_eq!(got, want);
    // one finding per refused file; every message says what to do in Korean
    let line = json::line(&c, &[], false);
    assert!(json_ok(&line));
    assert_eq!(line.matches("\"rule\":\"copycheck/unreadable\"").count(), want.len());
    for s in &c.skipped {
        let m = s.error.message_ko();
        assert!(m.chars().any(|ch| ('가'..='힣').contains(&ch)) && m.len() > 20, "{}: {m}", s.name);
    }
    // a refused assignment sheet: said, and the class is compared with nothing left out
    let photo = b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR".to_vec();
    let class_inputs: Vec<Input> = class.iter().map(|(n, b)| Input::new(n, b)).collect();
    let c = check(&class_inputs, &[Input::new("안내문.png", &photo)], &Options::default());
    assert_eq!(c.handouts_skipped.len(), 1);
    assert_eq!(canon(&c).len(), 15);
    assert!(json::line(&c, &[], false).contains("\"rule\":\"copycheck/handout-unreadable\""));
    println!(
        "refusals: {} files refused, each with its reason, the class around them still gives the 6 pairs",
        want.len()
    );
}

#[test]
fn json_and_excel_agree() {
    let c = class_check("hwp", Some("hwp"), &Options::default());
    let names: Vec<String> = STUDENTS.iter().map(|s| format!("{s}.hwp")).collect();
    let line = json::line(&c, &names, true);
    assert!(json_ok(&line), "{line}");
    assert!(line.starts_with("{\"input\":[\"s01.hwp\""));
    assert_eq!(line.matches("\"rule\":\"copycheck/shared-passage\"").count(), 5);
    assert_eq!(line.matches("\"rule\":\"copycheck/shared-via-other\"").count(), 1);
    assert!(line.contains("\"texts\":[") && !json::line(&c, &names, false).contains("\"texts\""));
    // the UTF-16 offsets point at the passage in the texts (JavaScript slices them)
    let p = &c.pairs[0];
    let s = &p.spans[0];
    let t: Vec<u16> = c.corpus.text(p.a).encode_utf16().collect();
    let a16s = c.corpus.text(p.a)[..s.a.start].encode_utf16().count();
    let a16e = a16s + c.corpus.text(p.a)[s.a.clone()].encode_utf16().count();
    assert_eq!(String::from_utf16(&t[a16s..a16e]).unwrap(), &c.corpus.text(p.a)[s.a.clone()]);
    assert!(line.contains(&format!("\"a16\":[{a16s},{a16e}]")));

    // the workbook: the same bytes twice, and an independent reader finds the pairs in it
    let book = xlsx::workbook(&c);
    assert_eq!(book, xlsx::workbook(&c));
    let archive = zipkit::read::Archive::open(&book[..]).unwrap();
    let parts: BTreeMap<String, Vec<u8>> = archive
        .entries
        .iter()
        .map(|e| (String::from_utf8(e.name.clone()).unwrap(), archive.extract(&book[..], e, 1 << 24).unwrap()))
        .collect();
    let get = |n: &str| parts.get(n).map(|v| v.as_slice());
    let wb = xlsxread::Workbook::open(&get).unwrap();
    let sheets: Vec<String> = wb.sheets().iter().map(|s| s.name.clone()).collect();
    assert_eq!(sheets, ["같은 구간이 있는 짝", "같은 구간", "과제 파일", "비교 기준"]);
    let cell = |t: &xlsxread::Table, r: usize, col: usize| t.get(r, col).map(|c| c.display.clone()).unwrap_or_default();
    let pairs = wb.read(0).unwrap();
    assert_eq!(pairs.rows.len(), 1 + c.pairs.len());
    for (k, p) in c.pairs.iter().enumerate() {
        assert_eq!(cell(&pairs, k + 1, 1), c.docs[p.a].name);
        assert_eq!(cell(&pairs, k + 1, 2), c.docs[p.b].name);
        assert_eq!(cell(&pairs, k + 1, 3), p.shared_chars.to_string());
    }
    assert!(cell(&pairs, 5, 9).contains("s04.hwp"), "{}", cell(&pairs, 5, 9));
    let spans = wb.read(1).unwrap();
    assert_eq!(spans.rows.len(), 1 + c.pairs.iter().map(|p| p.spans.len()).sum::<usize>());
    let files = wb.read(2).unwrap();
    assert_eq!(files.rows.len(), 1 + 8);
    println!(
        "outputs: JSON line valid with 6 findings and UTF-16 offsets; the workbook (4 sheets) reads back with xlsxread"
    );
}
