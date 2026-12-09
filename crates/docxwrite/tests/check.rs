//! The rule check finds what Word would refuse: each kind of broken package
//! is reported, and damaged parts never make `check` or `readback` panic.

mod common;

use common::Rng;
use docxwrite::*;
use std::time::Instant;

fn demo_parts() -> Vec<Part> {
    write(&demo::demo(), &Options::report())
}

fn edit(parts: &mut [Part], name: &str, from: &str, to: &str) {
    let p = parts.iter_mut().find(|p| p.name == name).unwrap();
    let s = String::from_utf8(p.data.clone()).unwrap();
    assert!(s.contains(from), "{name} has no {from:?}");
    p.data = s.replacen(from, to, 1).into_bytes();
}

#[test]
fn each_broken_rule_is_reported() {
    assert!(check::check(&demo_parts()).is_empty());
    type Break = (&'static str, &'static str, fn(&mut Vec<Part>));
    let cases: Vec<Break> = vec![
        ("missing part", "missing part word/document.xml", |p| p.retain(|x| x.name != "word/document.xml")),
        ("part twice", "twice", |p| {
            let x = p[4].clone();
            p.push(x)
        }),
        ("not well-formed", "XML", |p| edit(p, "word/styles.xml", "</w:styles>", "</w:style>")),
        ("content type", "content type", |p| edit(p, "[Content_Types].xml", "document.main+xml", "document.mian+xml")),
        ("no content type", "no content type", |p| {
            edit(p, "[Content_Types].xml", r#"<Default Extension="xml" ContentType="application/xml"/>"#, "");
            edit(
                p,
                "[Content_Types].xml",
                r#"<Override PartName="/word/settings.xml""#,
                r#"<Override PartName="/word/setting.xml""#,
            )
        }),
        ("office document rel", "officeDocument", |p| {
            edit(p, "_rels/.rels", "Target=\"word/document.xml\"", "Target=\"word/doc.xml\"")
        }),
        ("internal rel target", "target word/", |p| {
            edit(p, "word/_rels/document.xml.rels", "Target=\"styles.xml\"", "Target=\"style.xml\"")
        }),
        ("hyperlink rel missing", "has no external hyperlink relationship", |p| {
            edit(p, "word/document.xml", "r:id=\"rId4\"", "r:id=\"rId99\"")
        }),
        ("hyperlink rel unused", "never used", |p| {
            edit(
                p,
                "word/_rels/document.xml.rels",
                "</Relationships>",
                r#"<Relationship Id="rId98" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink" Target="https://x/" TargetMode="External"/></Relationships>"#,
            )
        }),
        ("target not a URI", "not a URI", |p| edit(p, "word/_rels/document.xml.rels", "a%20b", "a b")),
        ("undefined paragraph style", "not a defined paragraph style", |p| {
            edit(p, "word/document.xml", "w:val=\"Quote\"", "w:val=\"Quotation\"")
        }),
        ("character style used as paragraph style", "not a defined paragraph style", |p| {
            edit(p, "word/document.xml", "<w:pStyle w:val=\"Code\"/>", "<w:pStyle w:val=\"Hyperlink\"/>")
        }),
        ("style twice", "style Quote twice", |p| {
            edit(p, "word/styles.xml", "w:styleId=\"Code\"", "w:styleId=\"Quote\"")
        }),
        ("heading without outline level", "outline level", |p| {
            edit(p, "word/styles.xml", "<w:outlineLvl w:val=\"2\"/>", "")
        }),
        ("undefined numId", "numId 2 not defined", |p| {
            edit(p, "word/numbering.xml", "<w:num w:numId=\"2\">", "<w:num w:numId=\"999\">")
        }),
        ("num names missing abstract", "missing abstractNum", |p| {
            edit(p, "word/numbering.xml", "<w:abstractNumId w:val=\"1\"/>", "<w:abstractNumId w:val=\"77\"/>")
        }),
        ("abstractNum after num", "out of schema order", |p| {
            edit(p, "word/numbering.xml", "</w:numbering>", "<w:abstractNum w:abstractNumId=\"500\"/></w:numbering>")
        }),
        ("start out of range", "out of Word's range", |p| {
            edit(p, "word/numbering.xml", "<w:start w:val=\"3\"/>", "<w:start w:val=\"40000\"/>")
        }),
        ("ilvl out of range", "ilvl out of", |p| {
            edit(p, "word/document.xml", "<w:ilvl w:val=\"1\"/>", "<w:ilvl w:val=\"9\"/>")
        }),
        ("pPr order", "out of schema order", |p| {
            edit(p, "word/document.xml", "<w:pStyle w:val=\"ListParagraph\"/><w:numPr>", "<w:numPr>");
            edit(p, "word/document.xml", "</w:numPr>", "</w:numPr><w:pStyle w:val=\"ListParagraph\"/>")
        }),
        ("rPr order", "out of schema order", |p| {
            edit(p, "word/document.xml", "<w:b/><w:bCs/>", "<w:u w:val=\"single\"/><w:b/>")
        }),
        ("unknown element in rPr", "not allowed", |p| edit(p, "word/document.xml", "<w:b/><w:bCs/>", "<w:bold/>")),
        ("tables touch", "two tables touch", |p| {
            edit(p, "word/document.xml", "</w:tbl><w:p></w:p><w:tbl>", "</w:tbl><w:tbl>")
        }),
        ("body ends with a table", "ends with a table", |p| {
            edit(p, "word/document.xml", "</w:tbl><w:p></w:p><w:sectPr>", "</w:tbl><w:sectPr>")
        }),
        ("sectPr not last", "does not end with w:sectPr", |p| {
            edit(p, "word/document.xml", "</w:body>", "<w:p></w:p></w:body>")
        }),
        ("cell without paragraph", "cell does not end with a paragraph", |p| {
            edit(p, "word/document.xml", "<w:tc><w:tcPr><w:tcW w:w=\"", "<w:tc><w:tcPr><w:tcW w:w=\"");
            let d = p.iter_mut().find(|x| x.name == "word/document.xml").unwrap();
            let s = String::from_utf8(d.data.clone()).unwrap();
            let i = s.find("</w:tcPr><w:p>").unwrap() + "</w:tcPr>".len();
            let j = i + s[i..].find("</w:tc>").unwrap();
            d.data = format!("{}{}", &s[..i], &s[j..]).into_bytes();
        }),
        ("row shorter than grid", "cells in a grid", |p| {
            let d = p.iter_mut().find(|x| x.name == "word/document.xml").unwrap();
            let s = String::from_utf8(d.data.clone()).unwrap();
            let i = s.find("<w:tc>").unwrap();
            let j = i + s[i..].find("</w:tc>").unwrap() + "</w:tc>".len();
            d.data = format!("{}{}", &s[..i], &s[j..]).into_bytes();
        }),
        ("space without preserve", "xml:space", |p| {
            edit(p, "word/document.xml", "<w:t xml:space=\"preserve\">이 문서는 </w:t>", "<w:t>이 문서는 </w:t>")
        }),
        ("hyperlink with both targets", "exactly one", |p| {
            edit(p, "word/document.xml", "w:anchor=\"schedule\"", "w:anchor=\"schedule\" r:id=\"rId4\"")
        }),
        ("created not W3CDTF", "W3CDTF", |p| {
            edit(
                p,
                "docProps/core.xml",
                "</cp:coreProperties>",
                "<dcterms:created xsi:type=\"dcterms:W3CDTF\">2026-13-01</dcterms:created></cp:coreProperties>",
            )
        }),
        ("lastModifiedBy written", "lastModifiedBy", |p| {
            edit(
                p,
                "docProps/core.xml",
                "</cp:coreProperties>",
                "<cp:lastModifiedBy>누군가</cp:lastModifiedBy></cp:coreProperties>",
            )
        }),
        ("style numId undefined", "styles.xml: numId", |p| {
            edit(p, "word/styles.xml", "<w:numId w:val=\"1\"/>", "<w:numId w:val=\"5000\"/>")
        }),
    ];
    for (what, expect, f) in &cases {
        let mut parts = demo_parts();
        f(&mut parts);
        let bad = check::check(&parts);
        assert!(bad.iter().any(|b| b.contains(expect)), "{what}: want a report containing {expect:?}, got {bad:?}");
    }
    println!("check: {} kinds of broken package each reported", cases.len());
}

#[test]
fn xml_reader_refuses_what_is_not_well_formed() {
    for bad in [
        &b""[..],
        b"<a>",
        b"<a></b>",
        b"<a b='1' b='2'/>",
        b"<a>&nope;</a>",
        b"<a>&#0;</a>",
        b"<a>\x01</a>",
        b"<!DOCTYPE a><a/>",
        b"<a/><b/>",
        b"text<a/>",
        b"<a>]]></a>",
        b"<a x=1/>",
        b"<a>\xff</a>",
        b"<a><b><c></a>",
    ] {
        assert!(xml::parse(bad).is_err(), "{:?}", String::from_utf8_lossy(bad));
    }
    let deep = "<a>".repeat(10_000);
    assert!(xml::parse(deep.as_bytes()).is_err());
    let e = xml::parse(
        "<?xml version=\"1.0\"?><!--c--><w:a x=\"&lt;&#x41;&#9;\">t&amp;<![CDATA[<b>]]><b/></w:a>".as_bytes(),
    )
    .unwrap();
    assert_eq!(e.attr("x"), Some("<A\t"));
    assert_eq!(e.text(), "t&<b>");
}

#[test]
fn damaged_parts_never_panic() {
    let t = Instant::now();
    let base = demo_parts();
    // DOCXWRITE_FUZZ sets the count (verify-full runs 100,000)
    let n: usize = std::env::var("DOCXWRITE_FUZZ").ok().and_then(|v| v.parse().ok()).unwrap_or(3_000);
    let mut r = Rng(std::env::var("DOCXWRITE_SEED").ok().and_then(|v| v.parse().ok()).unwrap_or(0xBAD_DA7A));
    let mut reported = 0;
    for _ in 0..n {
        let mut parts = base.clone();
        let k = r.below(parts.len() as u64) as usize;
        let d = &mut parts[k].data;
        for _ in 0..1 + r.below(3) {
            if d.is_empty() {
                break;
            }
            let at = r.below(d.len() as u64) as usize;
            match r.below(4) {
                0 => d[at] = r.next() as u8,
                1 => {
                    d.remove(at);
                }
                2 => d.insert(at, *r.pick(b"<>/&\"'=;#x0 w:")),
                _ => d.truncate(at),
            }
        }
        if !check::check(&parts).is_empty() {
            reported += 1;
        }
        let _ = readback::read(&parts);
        let _ = zip::read_stored(&zip::stored_zip(&parts));
    }
    // damaged ZIPs too
    let z = zip::stored_zip(&base);
    for i in 0..z.len().min(4000) {
        let mut b = z.clone();
        b[i] ^= 0x55;
        let _ = zip::read_stored(&b);
        let _ = zip::read_stored(&z[..i]);
    }
    println!(
        "check: {n} damaged parts ({reported} reported) and 8,000 damaged ZIPs without a panic, {:.1} s",
        t.elapsed().as_secs_f64()
    );
}
