//! The package rule check notices broken packages (it is what the gate trusts).

use hwpxwrite::*;

/// The demo with a picture added.
fn parts() -> Vec<Part> {
    let mut d = demo::demo();
    let png = [
        0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52, 0x00, 0x00, 0x00,
        0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F, 0x15, 0xC4, 0x89,
    ];
    d.blocks.push(Block::Image(Image { data: png.to_vec(), width: 0, height: 0, alt: String::new() }));
    write(&d, &Options::basic())
}

fn edit(parts: &mut [Part], name: &str, from: &str, to: &str) {
    let p = parts.iter_mut().find(|p| p.name == name).unwrap();
    let s = String::from_utf8(p.data.clone()).unwrap();
    assert!(s.contains(from), "{from}");
    p.data = s.replacen(from, to, 1).into_bytes();
}

#[test]
fn clean_demo_passes() {
    assert_eq!(check::check(&parts()), Vec::<String>::new());
}

#[test]
fn each_broken_rule_is_reported() {
    type Breaker = Box<dyn Fn(&mut Vec<Part>)>;
    let cases: Vec<(&str, Breaker)> = vec![
        ("mimetype must be the first part", Box::new(|p| p.swap(0, 1))),
        ("mimetype must be stored", Box::new(|p| p[0].compress = true)),
        ("mimetype is", Box::new(|p| p[0].data = b"application/zip".to_vec())),
        ("missing part settings.xml", Box::new(|p| p.retain(|x| x.name != "settings.xml"))),
        (
            "appears twice",
            Box::new(|p| {
                let c = p[3].clone();
                p.push(c)
            }),
        ),
        ("not well-formed", Box::new(|p| edit(p, "Contents/section0.xml", "</hp:p>", "</hp:q>"))),
        ("standalone", Box::new(|p| edit(p, "settings.xml", r#" standalone="yes" "#, " "))),
        (
            "Hangul finds definitions by place",
            Box::new(|p| edit(p, "Contents/header.xml", r#"<hh:charPr id="1""#, r#"<hh:charPr id="7""#)),
        ),
        (
            "itemCnt",
            Box::new(|p| edit(p, "Contents/header.xml", r#"<hh:styles itemCnt="25""#, r#"<hh:styles itemCnt="24""#)),
        ),
        (
            "refers to nothing",
            Box::new(|p| edit(p, "Contents/header.xml", r#"type="BULLET" idRef="1""#, r#"type="BULLET" idRef="99""#)),
        ),
        (
            "missing shape or style",
            Box::new(|p| edit(p, "Contents/section0.xml", r#"styleIDRef="1""#, r#"styleIDRef="25""#)),
        ),
        (
            "run charPrIDRef out of range",
            Box::new(|p| {
                edit(p, "Contents/section0.xml", r#"<hp:run charPrIDRef="1">"#, r#"<hp:run charPrIDRef="4000">"#)
            }),
        ),
        ("must hold hp:secPr", Box::new(|p| edit(p, "Contents/section0.xml", "<hp:colPr ", "<hp:colPrX "))),
        ("paragraph id", Box::new(|p| edit(p, "Contents/section0.xml", r#"<hp:p id="1""#, r#"<hp:p id="0""#))),
        ("cell widths", Box::new(|p| edit(p, "Contents/section0.xml", "<hp:cellSz width=\"", "<hp:cellSz width=\"1"))),
        (
            "does not close",
            Box::new(|p| edit(p, "Contents/section0.xml", "<hp:fieldEnd beginIDRef=\"", "<hp:fieldEnd beginIDRef=\"9")),
        ),
        (
            "names a missing part",
            Box::new(|p| edit(p, "Contents/content.hpf", "href=\"settings.xml\"", "href=\"setting.xml\"")),
        ),
        (
            "spine does not start",
            Box::new(|p| {
                edit(p, "Contents/content.hpf", r#"<opf:itemref idref="header""#, r#"<opf:itemref idref="settings""#)
            }),
        ),
        ("secCnt", Box::new(|p| edit(p, "Contents/header.xml", r#"secCnt="1""#, r#"secCnt="2""#))),
        ("is not a picture in the manifest", Box::new(|p| edit(p, "Contents/section0.xml", r#"binaryItemIDRef="image1""#, r#"binaryItemIDRef="image9""#))),
        ("media-type", Box::new(|p| edit(p, "Contents/content.hpf", r#"media-type="image/png""#, r#"media-type="image/gif""#))),
        ("is not in the manifest", Box::new(|p| p.push(Part { name: "BinData/image7.png".into(), data: vec![0x89], compress: false }))),
        ("is not a picture", Box::new(|p| p.iter_mut().find(|x| x.name == "BinData/image1.png").unwrap().data = b"text".to_vec())),
        ("overlaps another cell", Box::new(|p| edit(p, "Contents/section0.xml", r#"<hp:cellSpan colSpan="1" rowSpan="1"/>"#, r#"<hp:cellSpan colSpan="2" rowSpan="1"/>"#))),
        ("marked stored", Box::new(|p| p.iter_mut().find(|x| x.name == "Contents/section0.xml").unwrap().compress = false)),
    ];
    for (want, f) in cases {
        let mut p = parts();
        f(&mut p);
        let bad = check::check(&p);
        assert!(bad.iter().any(|b| b.contains(want)), "{want}: {bad:?}");
    }
}

#[test]
fn xml_reader_refuses_what_is_not_xml() {
    for bad in [
        &b"<a>"[..],
        b"<a></b>",
        b"<a x='1' x='2'/>",
        b"<a x=1/>",
        b"<a>&nope;</a>",
        b"<a>&#0;</a>",
        b"<a>\x01</a>",
        b"<!DOCTYPE a><a/>",
        b"<a/><b/>",
        b"<a>]]></a>",
        b"<a x='<'/>",
        b"text",
        b"<a\xff/>",
    ] {
        assert!(xml::parse(bad).is_err(), "{:?}", String::from_utf8_lossy(bad));
    }
    let ok = xml::parse(b"<?xml version='1.0'?><!-- c --><a b=\"&lt;&#x1F680;\"><![CDATA[<x>]]>t&amp;</a>").unwrap();
    assert_eq!(ok.get("b"), Some("<🚀"));
    assert_eq!(ok.text(), "<x>t&");
}

#[test]
fn xml_reader_fuzz_without_panic() {
    let base = write(&demo::demo(), &Options::basic())[3].data.clone();
    let mut x: u64 = 7;
    for i in 0..20_000u64 {
        let mut b = base[..(base.len() * ((i % 97) as usize + 3) / 100).min(base.len())].to_vec();
        for _ in 0..3 {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            let p = (x as usize) % b.len().max(1);
            if !b.is_empty() {
                b[p] = (x >> 32) as u8;
            }
        }
        let _ = xml::parse(&b);
    }
    println!("check: 20,000 damaged section parts through the XML reader without a panic");
}
