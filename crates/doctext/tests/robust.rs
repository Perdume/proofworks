//! Hostile input: damaged and rearranged parts never panic, deep nesting stays
//! inside a small stack, cycles end, and repeat counts cannot blow up the output.
//!
//! `DOCTEXT_FUZZ=N` sets the number of damaged inputs (default 4,000) and
//! `DOCTEXT_SEED=S` the seed (default fixed), as in `make fuzz`.

mod common;

use common::{Rng, env_u64, fixtures, load_dir};
use doctext::*;
use std::time::{Duration, Instant};

const W: &str = r#"xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main""#;
const ODF: &str = r#"xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0" xmlns:table="urn:oasis:names:tc:opendocument:xmlns:table:1.0" xmlns:style="urn:oasis:names:tc:opendocument:xmlns:style:1.0""#;
const HP: &str =
    r#"xmlns:hp="http://www.hancom.co.kr/hwpml/2011/paragraph" xmlns:hs="http://www.hancom.co.kr/hwpml/2011/section""#;

fn docx(body: &str) -> String {
    format!("<w:document {W}><w:body>{body}</w:body></w:document>")
}
fn odt(body: &str) -> String {
    format!(
        "<office:document-content {ODF}><office:body><office:text>{body}</office:text></office:body></office:document-content>"
    )
}
fn hwpx(body: &str) -> String {
    format!("<hs:sec {HP}>{body}</hs:sec>")
}

fn run(kind: Kind, parts: &[(&str, &str)]) -> Result<Doc, Error> {
    let p: Parts = parts.iter().map(|(k, v)| (*k, v.as_bytes())).collect();
    extract(&p, kind)
}

fn main_part(kind: Kind) -> &'static str {
    match kind {
        Kind::Docx => "word/document.xml",
        Kind::Hwpx => "Contents/section0.xml",
        Kind::Odt => "content.xml",
        Kind::Txt => "t.txt",
    }
}

fn one(kind: Kind, xml: &str) -> Result<Doc, Error> {
    run(kind, &[(main_part(kind), xml)])
}

fn count(blocks: &[Block]) -> (usize, usize) {
    let (mut cells, mut chars) = (0, 0);
    for b in blocks {
        match b {
            Block::Para(p) => chars += p.text.len() + p.list_label.len(),
            Block::Table(t) => {
                for r in &t.rows {
                    cells += r.len();
                    chars += r.iter().map(String::len).sum::<usize>();
                }
            }
            Block::Note(n) => {
                let (c, h) = count(&n.blocks);
                cells += c;
                chars += h;
            }
        }
    }
    (cells, chars)
}

/// Runs `f` on a thread with a 256 KiB stack.
fn small_stack<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> T {
    std::thread::Builder::new().stack_size(256 << 10).spawn(f).unwrap().join().unwrap()
}

#[test]
fn deep_nesting_on_a_small_stack() {
    small_stack(|| {
        // within the XML depth limit (512): the walkers' own nesting cap keeps the stack small
        let n = 160;
        let tables = docx(&format!(
            "{}<w:p><w:r><w:t>안</w:t></w:r></w:p>{}",
            "<w:tbl><w:tr><w:tc>".repeat(n),
            "</w:tc></w:tr></w:tbl>".repeat(n)
        ));
        assert!(one(Kind::Docx, &tables).is_ok());
        let inline = docx(&format!(
            "<w:p>{}<w:r><w:t>x</w:t></w:r>{}</w:p>",
            "<w:sdt><w:sdtContent><w:hyperlink><w:ins>".repeat(120),
            "</w:ins></w:hyperlink></w:sdtContent></w:sdt>".repeat(120)
        ));
        assert!(one(Kind::Docx, &inline).is_ok());
        let lists = odt(&format!(
            "{}<text:p>x</text:p>{}",
            "<text:list><text:list-item>".repeat(250),
            "</text:list-item></text:list>".repeat(250)
        ));
        assert!(one(Kind::Odt, &lists).is_ok());
        let spans = odt(&format!("<text:p>{}x{}</text:p>", "<text:span>".repeat(500), "</text:span>".repeat(500)));
        assert!(one(Kind::Odt, &spans).is_ok());
        let notes = odt(&format!(
            "<text:p>{}x{}</text:p>",
            "<text:note><text:note-body><text:p>".repeat(160),
            "</text:p></text:note-body></text:note>".repeat(160)
        ));
        assert!(one(Kind::Odt, &notes).is_ok());
        let ht = hwpx(&format!(
            "{}<hp:t>x</hp:t>{}",
            "<hp:p><hp:run><hp:tbl><hp:tr><hp:tc><hp:subList>".repeat(80),
            "</hp:subList></hp:tc></hp:tr></hp:tbl></hp:run></hp:p>".repeat(80)
        ));
        assert!(one(Kind::Hwpx, &ht).is_ok());
        // past the XML depth limit: refused, not a stack overflow
        let deep = docx(&"<w:sdt>".repeat(100_000));
        assert!(matches!(one(Kind::Docx, &deep), Err(Error::Xml { .. })));
        let deep = odt(&format!("<text:p>{}</text:p>", "<text:span>".repeat(100_000)));
        assert!(matches!(one(Kind::Odt, &deep), Err(Error::Xml { .. })));
    });
}

#[test]
fn cycles_end() {
    small_stack(|| {
        // a footnote that refers to itself
        let doc = docx(r#"<w:p><w:r><w:footnoteReference w:id="1"/></w:r></w:p>"#);
        let notes = format!(
            r#"<w:footnotes {W}><w:footnote w:id="1"><w:p><w:r><w:t>a</w:t></w:r><w:r><w:footnoteReference w:id="1"/></w:r></w:p></w:footnote></w:footnotes>"#
        );
        let d = run(Kind::Docx, &[("word/document.xml", &doc), ("word/footnotes.xml", &notes)]).unwrap();
        assert!(count(&d.blocks).1 < 10_000);
        // styles based on each other, a numbering level whose style points back
        let styles = format!(
            r#"<w:styles {W}><w:style w:type="paragraph" w:styleId="A"><w:basedOn w:val="B"/></w:style><w:style w:type="paragraph" w:styleId="B"><w:basedOn w:val="A"/><w:pPr><w:numPr><w:numId w:val="1"/></w:numPr></w:pPr></w:style><w:style w:type="character" w:styleId="C"><w:basedOn w:val="C"/></w:style></w:styles>"#
        );
        let numbering = format!(
            r#"<w:numbering {W}><w:abstractNum w:abstractNumId="0"><w:lvl w:ilvl="0"><w:pStyle w:val="A"/><w:lvlText w:val="%1%2%3%4%5%6%7%8%9%10%0%"/></w:lvl></w:abstractNum><w:num w:numId="1"><w:abstractNumId w:val="0"/></w:num></w:numbering>"#
        );
        let doc = docx(
            r#"<w:p><w:pPr><w:pStyle w:val="A"/></w:pPr><w:r><w:rPr><w:rStyle w:val="C"/></w:rPr><w:t>x</w:t></w:r></w:p>"#,
        );
        let d = run(
            Kind::Docx,
            &[("word/document.xml", &doc), ("word/styles.xml", &styles), ("word/numbering.xml", &numbering)],
        )
        .unwrap();
        assert_eq!(plain(&d).lines().last().unwrap().chars().last(), Some('x'));
        // ODF styles whose parents loop
        let content = format!(
            r#"<office:document-content {ODF}><office:automatic-styles><style:style style:name="P1" style:parent-style-name="P2"/><style:style style:name="P2" style:parent-style-name="P1"/></office:automatic-styles><office:body><office:text><text:p text:style-name="P1">x</text:p></office:text></office:body></office:document-content>"#
        );
        assert_eq!(plain(&one(Kind::Odt, &content).unwrap()), "x\n");
    });
}

#[test]
fn repeat_counts_are_capped() {
    let t = Instant::now();
    let big = odt(
        r#"<table:table><table:table-row table:number-rows-repeated="4000000000"><table:table-cell table:number-columns-repeated="4000000000"><text:p>칸</text:p></table:table-cell></table:table-row></table:table><text:p>a<text:s text:c="4000000000"/>b</text:p>"#,
    );
    let d = one(Kind::Odt, &big).unwrap();
    let (cells, chars) = count(&d.blocks);
    assert!(cells <= 1 << 21 && chars < 64 << 20, "{cells} cells, {chars} bytes");
    let wide = docx(
        r#"<w:tbl><w:tr><w:trPr><w:gridBefore w:val="4000000000"/><w:gridAfter w:val="99999999999"/></w:trPr><w:tc><w:tcPr><w:gridSpan w:val="4000000000"/></w:tcPr><w:p/></w:tc></w:tr></w:tbl>"#,
    );
    let (cells, _) = count(&one(Kind::Docx, &wide).unwrap().blocks);
    assert!(cells <= 1 << 21, "{cells} cells");
    let grid = hwpx(
        r#"<hp:p><hp:run><hp:tbl hp:rowCnt="4000000000" rowCnt="4000000000" colCnt="4000000000"><hp:tr><hp:tc><hp:subList><hp:p><hp:run><hp:t>x</hp:t></hp:run></hp:p></hp:subList><hp:cellAddr colAddr="3999999999" rowAddr="3999999999"/><hp:cellSpan colSpan="4000000000" rowSpan="4000000000"/></hp:tc></hp:tr></hp:tbl></hp:run></hp:p>"#,
    );
    let (cells, _) = count(&one(Kind::Hwpx, &grid).unwrap().blocks);
    assert!(cells <= 1 << 21, "{cells} cells");
    assert!(t.elapsed() < Duration::from_secs(10), "{:?}", t.elapsed());
}

/// The byte range of a whole element starting at the `<` at `s` (naive tag matching).
fn element(x: &[u8], s: usize) -> Option<usize> {
    let mut depth = 0i32;
    let mut i = s;
    while i < x.len() {
        if x[i] != b'<' {
            i += 1;
            continue;
        }
        let end = i + x[i..].iter().position(|&c| c == b'>')?;
        match x.get(i + 1) {
            Some(b'/') => depth -= 1,
            Some(b'?' | b'!') => {}
            _ if x[end - 1] == b'/' => {}
            _ => depth += 1,
        }
        i = end + 1;
        if depth <= 0 {
            return Some(i);
        }
    }
    None
}

const VALUES: &[&str] = &[
    "",
    "0",
    "-1",
    "1",
    "9",
    "10",
    "65535",
    "4294967296",
    "99999999999999999999",
    "abc",
    "%1%2%3%4%5%6%7%8%9%10",
    "^1^2^3^10",
    "true",
    "none",
    "NONE",
    "OUTLINE",
    "NUMBER",
    "BULLET",
    "decimal",
    "ganada",
    "bullet",
    "upperRoman",
    "lowerLetter",
    "1.1",
    "가",
    "&#xD800;",
    "&amp;",
    "<",
    "\"",
    "restart",
    "continue",
];

fn mutate(rng: &mut Rng, x: &mut Vec<u8>) {
    let tags: Vec<usize> = x.iter().enumerate().filter(|(_, c)| **c == b'<').map(|(i, _)| i).collect();
    let n = x.len().max(1) as u64;
    match rng.below(14) {
        0 => {
            for _ in 0..1 + rng.below(8) {
                let i = rng.below(n) as usize;
                if i < x.len() {
                    x[i] = rng.next() as u8;
                }
            }
        }
        1 => {
            let a = rng.below(n) as usize;
            let b = (a + 1 + rng.below(64) as usize).min(x.len());
            x.drain(a.min(b)..b);
        }
        2 => x.truncate(rng.below(n) as usize),
        3 => {
            let a = rng.below(n) as usize;
            let b = (a + rng.below(256) as usize).min(x.len());
            let piece = x[a.min(b)..b].to_vec();
            let at = rng.below(n) as usize;
            x.splice(at.min(x.len())..at.min(x.len()), piece);
        }
        // structural: copy, move or drop a whole element; values of attributes
        4..=10 if !tags.is_empty() => {
            let s = tags[rng.below(tags.len() as u64) as usize];
            let Some(e) = element(x, s) else { return };
            let piece = x[s..e].to_vec();
            let at = tags[rng.below(tags.len() as u64) as usize];
            match rng.below(3) {
                0 => {
                    x.splice(at..at, piece);
                }
                1 => {
                    x.drain(s..e);
                }
                _ => {
                    for _ in 0..1 + rng.below(4) {
                        let at = tags[rng.below(tags.len() as u64) as usize].min(x.len());
                        x.splice(at..at, piece.clone());
                    }
                }
            }
        }
        _ => {
            let quotes: Vec<usize> = x.iter().enumerate().filter(|(_, c)| **c == b'"').map(|(i, _)| i).collect();
            for _ in 0..1 + rng.below(6) {
                if quotes.len() < 2 {
                    return;
                }
                let q = rng.below(quotes.len() as u64 - 1) as usize;
                let (a, b) = (quotes[q] + 1, quotes[q + 1]);
                if b < a || b > x.len() || x[a..b].contains(&b'<') {
                    continue;
                }
                let v = VALUES[rng.below(VALUES.len() as u64) as usize].as_bytes();
                x.splice(a..b, v.iter().copied());
                return;
            }
        }
    }
}

#[test]
fn damaged_parts_never_panic() {
    let n = env_u64("DOCTEXT_FUZZ", 4000);
    let seed = env_u64("DOCTEXT_SEED", 20261209);
    type Files = Vec<(String, Vec<u8>)>;
    let sets: Vec<(String, Files)> =
        fixtures().iter().map(|d| (d.file_name().unwrap().to_string_lossy().into_owned(), load_dir(d))).collect();
    let mut rng = Rng(seed);
    let (mut ok, mut err) = (0u64, 0u64);
    let mut slowest = Duration::ZERO;
    let t = Instant::now();
    for i in 0..n {
        let (name, files) = &sets[rng.below(sets.len() as u64) as usize];
        let mut files = files.clone();
        let xml: Vec<usize> = (0..files.len())
            .filter(|&k| files[k].0.ends_with(".xml") || files[k].0.ends_with(".rels") || files[k].0.ends_with(".hpf"))
            .collect();
        for _ in 0..1 + rng.below(3) {
            // the main part most of the time
            let main = files
                .iter()
                .position(|(k, _)| k == "word/document.xml" || k == "content.xml" || k == "Contents/section0.xml");
            let k = match main {
                Some(m) if rng.below(3) > 0 => m,
                _ => xml[rng.below(xml.len() as u64) as usize],
            };
            mutate(&mut rng, &mut files[k].1);
        }
        let parts: Parts = files.iter().map(|(k, v)| (k.as_str(), v.as_slice())).collect();
        let opts = Options {
            revisions: [Revisions::Accept, Revisions::Reject, Revisions::Show][rng.below(3) as usize],
            hidden: if rng.below(2) == 0 { Hidden::Keep } else { Hidden::Drop },
            notes: rng.below(4) > 0,
            headers: rng.below(4) > 0,
        };
        let kind = detect(&parts).unwrap_or(Kind::Txt);
        let s = Instant::now();
        let r = std::panic::catch_unwind(|| extract_with(&parts, kind, &opts).map(|d| (plain(&d), json::to_json(&d))));
        slowest = slowest.max(s.elapsed());
        match r {
            Ok(Ok(_)) => ok += 1,
            Ok(Err(_)) => err += 1,
            Err(_) => panic!("panic on input {i} (seed {seed}, fixture {name})"),
        }
    }
    println!(
        "robust: {n} damaged packages (seed {seed}): {ok} read, {err} refused, no panic; slowest {:.1} ms, all {:.1} s",
        slowest.as_secs_f64() * 1e3,
        t.elapsed().as_secs_f64()
    );
}

#[test]
fn xml_reader_limits() {
    use doctext::xml::Dom;
    assert!(
        Dom::parse(&format!("<a {}/>", (0..2000).map(|i| format!("a{i}=\"\"")).collect::<Vec<_>>().join(" "))).is_err()
    );
    assert!(Dom::parse("<a/><b/>").is_err());
    assert!(Dom::parse("<a>&unknown;</a>").is_err());
    assert!(Dom::parse("<a>&#0;</a>").is_err());
    assert!(Dom::parse("<a>&#xD800;</a>").is_err());
    assert!(Dom::parse("<a></b>").is_err());
    // an undeclared prefix is read (as an unknown namespace), as office programs do with stray markup
    let d = Dom::parse("<p:a/>").unwrap();
    assert!(d.is(d.root(), doctext::xml::Ns::Unbound, "a"));
    assert!(Dom::parse("<a x='1' x='2'/>").is_err());
    assert!(Dom::parse("<a><![CDATA[x]]></a>").is_ok());
    assert!(Dom::parse("\u{feff}<?xml version=\"1.0\"?><!-- c --><a>&lt;&#x41;&#66;</a>").is_ok());
    let d = Dom::parse("<a>x&amp;<![CDATA[<y>]]>\r\nz</a>").unwrap();
    assert_eq!(d.text(d.root()), "x&<y>\nz");
}
