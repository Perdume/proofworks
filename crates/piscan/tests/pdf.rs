//! PDF files built here object by object: what a page can hold beside letters with a
//! character behind them, and what a file can hold beside its pages.

#[allow(dead_code)]
mod common;
use common::*;
use piscan::{FileReport, Why};

/// The file of `objects` (the first is the catalog), with its cross-reference table.
fn pdf(objects: &[Vec<u8>]) -> Vec<u8> {
    let mut out = b"%PDF-1.7\n".to_vec();
    let mut table = format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1);
    for (i, o) in objects.iter().enumerate() {
        table.push_str(&format!("{:010} 00000 n \n", out.len()));
        out.extend(format!("{} 0 obj\n", i + 1).bytes());
        out.extend(o);
        out.extend(b"\nendobj\n");
    }
    let start = out.len();
    let end = format!("{table}trailer\n<</Size {}/Root 1 0 R>>\nstartxref\n{start}\n%%EOF\n", objects.len() + 1);
    out.extend(end.bytes());
    out
}

fn stream(dict: &str, data: &[u8]) -> Vec<u8> {
    let mut v = format!("<<{dict}/Length {}>>\nstream\n", data.len()).into_bytes();
    v.extend(data);
    v.extend(b"\nendstream");
    v
}

/// Number of the first object of `more` in [`file`].
const MORE: usize = 7;

/// A page for each of `contents` (entries of the stream's dictionary, and its data). The pages
/// know the fonts `/H` (Helvetica) and `/C` (letters by their number in the font only: no
/// character is given for them), the picture `/I` and the first of `more` as `/X`. `catalog` and
/// `page` are further entries of those dictionaries, `more` the objects they refer to, from
/// number [`MORE`] on.
fn file(contents: &[(&str, &[u8])], catalog: &str, page: &str, more: &[Vec<u8>]) -> Vec<u8> {
    let first = MORE + more.len();
    let kids: String = (0..contents.len()).map(|i| format!("{} 0 R ", first + 2 * i)).collect();
    let mut o: Vec<Vec<u8>> = vec![
        format!("<</Type/Catalog/Pages 2 0 R{catalog}>>").into_bytes(),
        format!("<</Type/Pages/Kids[{kids}]/Count {}>>", contents.len()).into_bytes(),
        b"<</Type/Font/Subtype/Type1/BaseFont/Helvetica/Encoding/WinAnsiEncoding>>".to_vec(),
        b"<</Type/Font/Subtype/Type0/BaseFont/AAAAAA+Batang/Encoding/Identity-H/DescendantFonts[5 0 R]>>".to_vec(),
        b"<</Type/Font/Subtype/CIDFontType2/BaseFont/AAAAAA+Batang/CIDSystemInfo<</Registry(Adobe)/Ordering(Identity)/Supplement 0>>/DW 1000>>".to_vec(),
        stream("/Type/XObject/Subtype/Image/Width 1/Height 1/ColorSpace/DeviceGray/BitsPerComponent 8", &[0]),
    ];
    o.extend_from_slice(more);
    for (i, (dict, data)) in contents.iter().enumerate() {
        let at = first + 2 * i + 1;
        o.push(
            format!(
                "<</Type/Page/Parent 2 0 R/MediaBox[0 0 595 842]/Resources<</Font<</H 3 0 R/C 4 0 R>>/XObject<</I 6 0 R/X {MORE} 0 R>>>>/Contents {at} 0 R{page}>>"
            )
            .into_bytes(),
        );
        o.push(stream(dict, data));
    }
    pdf(&o)
}

/// Pages of plain content streams.
fn pages(contents: &[&str]) -> Vec<u8> {
    file(&contents.iter().map(|c| ("", c.as_bytes())).collect::<Vec<_>>(), "", "", &[])
}

fn read(bytes: &[u8]) -> FileReport {
    scan("문서.pdf", bytes)
}

/// Read or not, why, sure finds (files inside included), something left unread.
fn state(r: &FileReport) -> (&'static str, &'static str, usize, bool) {
    (r.status.id(), r.why.map_or("", Why::id), rrns(r).0, r.incomplete())
}

/// A line of letters that have characters.
fn line(y: u32, s: &str) -> String {
    format!("BT /H 11 Tf 72 {y} Td ({s}) Tj ET\n")
}

/// Thirteen letters with no character behind them.
const GLYPHS: &str = "BT /C 11 Tf 72 500 Td <0012001300140015001600170018001200130014001500160017> Tj ET\n";
/// The picture over the whole page, and in a corner.
const PAGE_PICTURE: &str = "q 595 0 0 842 0 0 cm /I Do Q\n";
const LOGO: &str = "q 80 0 0 40 72 780 cm /I Do Q\n";

/// Thirteen digits drawn as shapes, as a page looks when its letters were turned into outlines.
fn shapes() -> String {
    (0..13).map(|k| format!("{0} 500 m {0} 508 {1} 512 {1} 520 c {1} 500 l f\n", 72 + 8 * k, 78 + 8 * k)).collect()
}

/// Thirteen digits drawn with a pen, each of straight strokes.
fn strokes() -> String {
    (0..13).map(|k| format!("{0} 510 m {1} 510 l {1} 500 l S\n", 72 + 8 * k, 77 + 8 * k)).collect()
}

const PROSE: &str = "Notice of the spring meeting at the town hall, second floor, at three";

#[test]
fn letters_without_a_character() {
    let n = rrn("900101123456");
    assert_eq!(state(&read(&pages(&[&line(700, &n)]))), ("read", "", 1, false));
    // nothing but such letters: the file was not read
    let r = read(&pages(&[GLYPHS]));
    assert_eq!(state(&r), ("unread", "no-text", 0, true), "{r:?}");
    // some of them beside letters that were read, on the same page and on another
    for pages in [pages(&[&(line(700, &n) + GLYPHS)]), pages(&[&line(700, &n), GLYPHS])] {
        let r = read(&pages);
        assert_eq!(state(&r), ("read", "", 1, true), "{r:?}");
        assert!(r.notes.iter().any(|n| n.contains("13개")), "{:?}", r.notes);
    }
}

#[test]
fn pages_that_are_pictures() {
    let n = rrn("900101123456");
    // whole files: a scan, a scan with its page number typed on it, letters turned into shapes
    let scans = [
        PAGE_PICTURE.to_string(),
        PAGE_PICTURE.to_string() + &line(30, "- 2 -"),
        shapes(),
        shapes() + &line(30, "- 2 -"),
        strokes(),
    ];
    for page in &scans {
        let r = read(&pages(&[page]));
        assert_eq!(state(&r), ("unread", "scanned", 0, true), "{page}: {r:?}");
        // the same page behind one that was read
        let r = read(&pages(&[&(line(700, &n) + &line(600, PROSE)), page]));
        assert_eq!(state(&r), ("read", "", 1, true), "{page}: {r:?}");
        assert!(r.notes.iter().any(|n| n.contains("2쪽 가운데 1쪽")), "{:?}", r.notes);
    }
    // a page that was read in full: a logo, ruled lines, a grey bar, nothing at all
    let ruled = "72 600 m 500 600 l S 72 560 428 20 re f\n";
    for page in [
        LOGO.to_string() + &line(700, &n),
        ruled.to_string() + &line(700, &n),
        PAGE_PICTURE.to_string() + &line(700, &n) + &line(650, PROSE),
    ] {
        let r = read(&pages(&[&page]));
        assert_eq!(state(&r), ("read", "", 1, false), "{page}: {r:?}");
    }
    for page in ["", ruled] {
        let r = read(&pages(&[page]));
        assert_eq!(state(&r), ("read", "", 0, false), "{page:?}: {r:?}");
    }
}

#[test]
fn damaged_pages() {
    let n = rrn("900101123456");
    let good = line(700, &n);
    let long = (0..400).map(|k| format!("% {k} {PROSE}\n")).collect::<String>() + &good;
    let mut z = zlib(long.as_bytes());
    assert_eq!(state(&read(&file(&[("/Filter/FlateDecode", &z)], "", "", &[]))), ("read", "", 1, false));
    z.truncate(z.len() / 2);
    // a page whose stream breaks off: alone, and behind a good one
    let r = read(&file(&[("/Filter/FlateDecode", &z)], "", "", &[]));
    assert!(r.incomplete(), "{r:?}");
    let r = read(&file(&[("", good.as_bytes()), ("/Filter/FlateDecode", &z)], "", "", &[]));
    assert_eq!(state(&r), ("read", "", 1, true), "{r:?}");
    // a filter that does not exist
    let r = read(&file(&[("", good.as_bytes()), ("/Filter/Secret", b"abcdefghijkl")], "", "", &[]));
    assert_eq!(state(&r), ("read", "", 1, true), "{r:?}");
    // a file that was cut: the pages found in what is left are not all of them
    let whole = pages(&[&good, &line(700, PROSE), &line(700, PROSE)]);
    let r = read(&whole[..whole.len() * 6 / 10]);
    assert!(r.incomplete(), "{r:?}");
}

fn zlib(data: &[u8]) -> Vec<u8> {
    let mut v = vec![0x78, 0x9C];
    v.extend(zipkit::deflate::deflate(data, 6));
    let (mut a, mut b) = (1u32, 0u32);
    for &x in data {
        a = (a + u32::from(x)) % 65521;
        b = (b + a) % 65521;
    }
    v.extend((b << 16 | a).to_be_bytes());
    v
}

fn utf16(s: &str) -> String {
    let hex: String = s.encode_utf16().map(|u| format!("{u:04X}")).collect();
    format!("<FEFF{hex}>")
}

#[test]
fn beside_the_pages() {
    let n = rrn("900101123456");
    let young = "2011053123456"; // issued after 2020-10: only its label says what it is
    let notice = line(700, PROSE);
    let page = &[("", notice.as_bytes())];
    // a form that was filled in: the values are not part of the page
    let form = |name: &str, value: &str| {
        let field = format!("<</Type/Annot/Subtype/Widget/FT/Tx/T{}/V{}/Rect[0 0 9 9]>>", utf16(name), utf16(value));
        file(page, "/AcroForm<</Fields[7 0 R]>>", "/Annots[7 0 R]", &[field.into_bytes()])
    };
    for (name, value) in [("성명", n.as_str()), ("주민등록번호", young)] {
        let r = read(&form(name, value));
        assert_eq!(state(&r), ("read", "", 1, false), "{name}: {r:?}");
    }
    // a note on the page, in the encodings a PDF text can have
    for text in [format!("({n})"), utf16(&format!("보호자 {n}"))] {
        let note = format!("<</Type/Annot/Subtype/Text/Contents {text}/Rect[0 0 9 9]>>");
        let r = read(&file(page, "", "/Annots[7 0 R]", &[note.into_bytes()]));
        assert_eq!(state(&r), ("read", "", 1, false), "{text}: {r:?}");
    }
    // the document's own title
    let r = read(&replace(
        &file(page, "", "", &[format!("<</Title({n})>>").into_bytes()]),
        "/Root 1 0 R",
        "/Root 1 0 R/Info 7 0 R",
    ));
    assert_eq!(state(&r), ("read", "", 1, false), "{r:?}");
    // attached files: one that is read, one that is not
    let attach = |name: &str, data: &[u8]| {
        let spec = format!("<</Type/Filespec/F(a)/UF{}/EF<</F 8 0 R>>>>", utf16(name)).into_bytes();
        file(page, "/Names<</EmbeddedFiles<</Names[(a) 7 0 R]>>>>", "", &[spec, stream("/Type/EmbeddedFile", data)])
    };
    let r = read(&attach("명단.csv", &csv(&[&["성명", "주민등록번호"], &["김민준", &n]])));
    assert_eq!((state(&r), r.hits.len(), r.entries.len()), (("read", "", 1, false), 0, 1), "{r:?}");
    assert_eq!((r.entries[0].0.as_str(), r.counts()), ("명단.csv", (1, 0)), "{r:?}");
    let r = read(&attach("명단.7z", b"7z\xBC\xAF\x27\x1C\0\x04"));
    assert!(r.incomplete(), "{r:?}");
}

#[test]
fn a_form_of_many_fields() {
    // every field is a part of the same one, which lists them all
    let n = 40_000;
    let kids: String = (1..=n).map(|k| format!("{} 0 R ", MORE + k)).collect();
    let mut objects = vec![format!("<</T{}/Kids[{kids}]>>", utf16("주민등록번호")).into_bytes()];
    let numbers = (0..n).map(|k| bare(&format!("9001011{k:05}")));
    objects.extend(numbers.map(|v| format!("<</Parent {MORE} 0 R/V({v})>>").into_bytes()));
    let bytes = file(&[("", line(700, PROSE).as_bytes())], "/AcroForm<</Fields[7 0 R]>>", "", &objects);
    let start = std::time::Instant::now();
    assert_eq!(rrns(&read(&bytes)), (n, 0));
    assert!(start.elapsed().as_secs() < 5, "{:?}", start.elapsed());
}

/// Forms that name the dictionary with all fonts and forms of the file as their own, as FPDF,
/// TCPDF and the tools that import pages with them write it.
#[test]
fn forms_that_share_their_resources() {
    let n = 10;
    let form = |content: &str| {
        let dict = format!("/Type/XObject/Subtype/Form/BBox[0 0 595 842]/Resources {} 0 R", MORE + 1);
        stream(&dict, content.as_bytes())
    };
    let draw: String = (0..n).map(|k| format!("/X{k} Do\n")).collect();
    let names: String = (0..n).map(|k| format!("/X{k} {} 0 R", MORE + 2 + k)).collect();
    let mut objects = vec![form(&draw), format!("<</Font<</H 3 0 R>>/XObject<<{names}>>>>").into_bytes()];
    objects.extend((0..n).map(|k| form(&line(780 - 30 * k as u32, &rrn(&format!("9001011{k:05}"))))));
    // on a page, and as the looks of a stamp
    let on_page = file(&[("", b"/X Do")], "", "", &objects);
    objects.push(format!("<</Type/Annot/Subtype/Stamp/Rect[0 0 9 9]/AP<</N {MORE} 0 R>>>>").into_bytes());
    let notes = format!("/Annots[{} 0 R]", MORE + 2 + n);
    let as_stamp = file(&[("", line(700, PROSE).as_bytes())], "", &notes, &objects);
    for bytes in [on_page, as_stamp] {
        let start = std::time::Instant::now();
        let r = read(&bytes);
        assert_eq!(state(&r), ("read", "", n, false), "{r:?}");
        assert!(start.elapsed().as_secs() < 2, "{:?}", start.elapsed());
    }
    // a form that draws itself through another ends
    let (a, b) = (form("/X0 Do"), form(&(line(700, &rrn("900101123456")) + "/X1 Do")));
    let names = format!("<</Font<</H 3 0 R>>/XObject<</X0 {} 0 R/X1 {MORE} 0 R>>>>", MORE + 2).into_bytes();
    let r = read(&file(&[("", b"/X Do")], "", "", &[a, names, b]));
    assert_eq!((state(&r).0, state(&r).2), ("read", 1), "{r:?}");
}

/// `from` written over by the longer `to` in the trailer (nothing follows that an offset points to).
fn replace(bytes: &[u8], from: &str, to: &str) -> Vec<u8> {
    let at = bytes.windows(from.len()).rposition(|w| w == from.as_bytes()).unwrap();
    [&bytes[..at], to.as_bytes(), &bytes[at + from.len()..]].concat()
}
