// Helpers shared by the integration tests: fixtures, a roster with awkward
// values, tiny pictures, and an independent reader for the filled files.
#![allow(dead_code)]

use std::collections::BTreeSet;
use tplfill::{Images, Kind, Parts, Record, Template};

pub fn data(name: &str) -> String {
    format!("{}/tests/data/{name}", env!("CARGO_MANIFEST_DIR"))
}

pub const TEMPLATES: [&str; 19] = [
    "word-split.docx",
    "word-links.docx",
    "word-merge.docx",
    "word-controls.docx",
    "word-boxes.docx",
    "word-picture.docx",
    "word-sections.docx",
    "lo-split.docx",
    "lo-links.docx",
    "lo-merge.docx",
    "lo-controls.docx",
    "lo-boxes.docx",
    "lo-picture.docx",
    "lo-sections.docx",
    "hangul-split.hwpx",
    "hangul-click.hwpx",
    "hangul-boxes.hwpx",
    "hangul-picture.hwpx",
    "hangul-sections.hwpx",
];

pub fn unzip(z: &[u8]) -> Parts {
    let a = zipkit::read::Archive::open(z).expect("zip");
    a.entries
        .iter()
        .filter(|e| !e.name.ends_with(b"/"))
        .map(|e| (String::from_utf8(e.name.clone()).unwrap(), a.extract(z, e, 1 << 28).unwrap()))
        .collect()
}

pub fn zip(parts: &Parts) -> Vec<u8> {
    let mut w = zipkit::write::Writer::new();
    let o = zipkit::write::FileOptions::default();
    for (n, d) in parts {
        w.add_file(n.as_bytes(), d, &o).unwrap();
    }
    w.finish(b"")
}

pub fn parts_of(name: &str) -> Parts {
    unzip(&std::fs::read(data(name)).unwrap())
}

pub fn kind_of(name: &str) -> Kind {
    if name.ends_with(".hwpx") { Kind::Hwpx } else { Kind::Docx }
}

pub fn open(name: &str) -> Template {
    Template::open(parts_of(name), kind_of(name)).unwrap_or_else(|e| panic!("{name}: {e}"))
}

/// One person of a 300-person roster. Names carry XML specials and quotes,
/// some guardians two lines, some addresses a tab and an emoji.
pub fn person(i: usize) -> Record {
    let mut r = Record::new();
    let name = match i % 10 {
        3 => format!("O'Neil & <주>{i:03}"),
        7 => format!("\"김{i:03}\""),
        _ => format!("학생{i:03}"),
    };
    r.insert("이름".into(), name);
    r.insert("학년".into(), (i % 6 + 1).to_string());
    r.insert("반".into(), (i % 12 + 1).to_string());
    r.insert("번호".into(), (i % 35 + 1).to_string());
    let g = if i % 9 == 4 { format!("보호자{i:03}\n(조부모)") } else { format!("보호자{i:03}") };
    r.insert("보호자".into(), g);
    r.insert("연락처".into(), format!("010-{:04}-{:04}", 1000 + i, (i * 37) % 10000));
    r.insert("금액".into(), (i as u64 * 12345 + 1000).to_string());
    r.insert("생일".into(), format!("2012-{:02}-{:02}", i % 12 + 1, i % 28 + 1));
    let a = if i % 5 == 2 {
        format!("서울시\t강남구 {i}번지 🏫")
    } else {
        format!("부산시 해운대구 {i}번지")
    };
    r.insert("주소".into(), a);
    r
}

pub fn people(n: usize) -> Vec<Record> {
    (0..n).map(person).collect()
}

fn adler32(d: &[u8]) -> u32 {
    let (mut a, mut b) = (1u32, 0u32);
    for &x in d {
        a = (a + x as u32) % 65521;
        b = (b + a) % 65521;
    }
    (b << 16) | a
}

fn chunk(out: &mut Vec<u8>, ty: &[u8], body: &[u8]) {
    out.extend_from_slice(&(body.len() as u32).to_be_bytes());
    let mut c = ty.to_vec();
    c.extend_from_slice(body);
    out.extend_from_slice(&c);
    out.extend_from_slice(&zipkit::crc32::crc32(&c).to_be_bytes());
}

/// A distinct w×h PNG for `seed` (RGB, stored deflate blocks).
pub fn png(seed: u32, w: u32, h: u32) -> Vec<u8> {
    let mut raw = Vec::new();
    for y in 0..h {
        raw.push(0);
        for x in 0..w {
            let v = seed.wrapping_mul(2654435761).wrapping_add(x * 7 + y * 13);
            raw.extend_from_slice(&[(v >> 16) as u8, (v >> 8) as u8, v as u8]);
        }
    }
    let mut z = vec![0x78, 0x01];
    let mut rest: &[u8] = &raw;
    loop {
        let n = rest.len().min(65535);
        let last = n == rest.len();
        z.push(last as u8);
        z.extend_from_slice(&(n as u16).to_le_bytes());
        z.extend_from_slice(&(!(n as u16)).to_le_bytes());
        z.extend_from_slice(&rest[..n]);
        rest = &rest[n..];
        if last {
            break;
        }
    }
    z.extend_from_slice(&adler32(&raw).to_be_bytes());
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut ihdr = Vec::new();
    ihdr.extend_from_slice(&w.to_be_bytes());
    ihdr.extend_from_slice(&h.to_be_bytes());
    ihdr.extend_from_slice(&[8, 2, 0, 0, 0]);
    chunk(&mut out, b"IHDR", &ihdr);
    chunk(&mut out, b"IDAT", &z);
    chunk(&mut out, b"IEND", &[]);
    out
}

/// Pictures for person `i`: 사진 portrait, 도장 square.
pub fn pictures(i: usize) -> Images {
    let mut m = Images::new();
    m.insert("사진".into(), png(i as u32, 30, 40));
    m.insert("도장".into(), png(10_000 + i as u32, 16, 16));
    m
}

/// Whitespace runs (spaces, tabs, line breaks) as one space.
pub fn norm(s: &str) -> String {
    let mut out = String::new();
    let mut sp = false;
    for c in s.chars() {
        if c.is_whitespace() {
            sp = true;
        } else {
            if sp && !out.is_empty() {
                out.push(' ');
            }
            sp = false;
            out.push(c);
        }
    }
    out
}

/// The text a reader sees (doctext: tracked changes accepted, notes, headers
/// and footers included), whitespace normalized.
pub fn text(parts: &Parts, kind: Kind) -> String {
    let mut p = doctext::Parts::new();
    for (n, d) in parts {
        p.insert(n, d);
    }
    let k = match kind {
        Kind::Docx => doctext::Kind::Docx,
        Kind::Hwpx => doctext::Kind::Hwpx,
    };
    let doc = doctext::extract(&p, k).unwrap_or_else(|e| panic!("doctext: {e:?}"));
    norm(&doctext::plain(&doc))
}

pub fn is_xml(name: &str) -> bool {
    name.ends_with(".xml") || name.ends_with(".rels") || name.ends_with(".hpf") || name.ends_with(".rdf")
}

/// Every XML part well-formed and free of `{{`.
pub fn check_xml(parts: &Parts, what: &str) {
    for (n, d) in parts {
        if !is_xml(n) {
            continue;
        }
        if let Err(e) = tplfill::xml::check(d) {
            panic!("{what}: {n} not well-formed at byte {}: {}", e.offset, e.msg);
        }
        assert!(!d.windows(2).any(|w| w == b"{{"), "{what}: {n} still holds {{{{");
    }
    let mut seen = BTreeSet::new();
    for (n, _) in parts {
        assert!(seen.insert(n.as_str()), "{what}: part {n} twice");
    }
}

pub fn get<'a>(parts: &'a Parts, name: &str) -> Option<&'a [u8]> {
    parts.iter().find(|(n, _)| n == name).map(|(_, d)| d.as_slice())
}

/// OPC rules a Word reader needs: every internal relationship target exists,
/// every part has a content type, the main document is related from the root.
pub fn check_opc(parts: &Parts, what: &str) {
    let ct = String::from_utf8(get(parts, "[Content_Types].xml").expect("content types").to_vec()).unwrap();
    for (n, _) in parts {
        if n == "[Content_Types].xml" {
            continue;
        }
        let ext = n.rsplit('.').next().unwrap().to_ascii_lowercase();
        let over = ct.contains(&format!("PartName=\"/{n}\""));
        let def = ct.to_ascii_lowercase().contains(&format!("extension=\"{ext}\""));
        assert!(over || def, "{what}: no content type for {n}");
    }
    for (n, d) in parts {
        if !n.ends_with(".rels") {
            continue;
        }
        let (dir, file) = n.rsplit_once("_rels/").unwrap();
        let owner = format!("{dir}{}", file.trim_end_matches(".rels"));
        assert_eq!(tplfill::package::rels_name(&owner), *n);
        for rel in tplfill::package::read_rels(d) {
            if rel.external {
                continue;
            }
            let target = tplfill::package::resolve(&owner, &rel.target);
            assert!(get(parts, &target).is_some(), "{what}: {n} points to missing {target}");
        }
    }
}

/// HWPX package rules (hwpxwrite's checker) and unique object ids over every
/// section. Paragraph ids may repeat: Hangul itself writes `id="0"` and
/// `id="2147483648"` on many paragraphs, so only that rule of the checker
/// (written for hwpxwrite's own output) is left out.
pub fn check_hwpx(parts: &Parts, what: &str) {
    let hp: Vec<hwpxwrite::Part> = parts
        .iter()
        .map(|(n, d)| hwpxwrite::Part { name: n.clone(), data: d.clone(), compress: n != "mimetype" })
        .collect();
    let bad: Vec<String> =
        hwpxwrite::check::check(&hp).into_iter().filter(|m| !m.starts_with("paragraph id")).collect();
    assert!(bad.is_empty(), "{what}: {bad:?}");
    let mut ids = BTreeSet::new();
    let mut inst = BTreeSet::new();
    for (n, d) in parts {
        if !(n.starts_with("Contents/section") && n.ends_with(".xml")) {
            continue;
        }
        let toks = tplfill::xml::tokenize(d).unwrap();
        for t in &toks {
            if !t.is_open() {
                continue;
            }
            let local = tplfill::xml::local_name(t.name(d));
            if matches!(local, b"p" | b"subList" | b"secPr" | b"colPr") {
                continue;
            }
            if let Some(id) = tplfill::xml::attr_str(d, t, b"id").filter(|v| !v.is_empty()) {
                assert!(ids.insert(id.clone()), "{what}: {n} object id {id} twice");
            }
            if let Some(id) = tplfill::xml::attr_str(d, t, b"instid").filter(|v| !v.is_empty()) {
                assert!(inst.insert(id.clone()), "{what}: {n} instid {id} twice");
            }
        }
    }
}
