//! Files made by LibreOffice and by an independent Python writer: cfbkit lists
//! the same streams, sizes and SHA-256 as LibreOffice's own reader recorded in
//! tests/data/expected.tsv, and reading then writing again keeps the map.

mod common;
use cfbkit::Cfb;
use common::*;
use std::collections::BTreeMap;

fn data(name: &str) -> Vec<u8> {
    std::fs::read(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data").join(name)).unwrap()
}

fn expected() -> BTreeMap<String, Vec<String>> {
    let text = String::from_utf8(data("expected.tsv")).unwrap();
    let mut m: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for line in text.lines().filter(|l| !l.starts_with('#') && !l.is_empty()) {
        let (file, rest) = line.split_once('\t').unwrap();
        m.entry(file.to_string()).or_default().push(rest.to_string());
    }
    for v in m.values_mut() {
        v.sort();
    }
    m
}

#[test]
fn fixtures() {
    let want = expected();
    assert_eq!(want.len(), 5);
    let mut streams = 0;
    for (file, rows) in &want {
        let bytes = data(file);
        let cfb = Cfb::open(&bytes).unwrap_or_else(|e| panic!("{file}: {e}"));
        assert_eq!(&listing(&cfb), rows, "{file}");
        streams += rows.iter().filter(|r| !r.ends_with("\t-\t-")).count();
        let v4 = file.contains("v4");
        assert_eq!((cfb.version(), cfb.sector_size()), if v4 { (4, 4096) } else { (3, 512) }, "{file}");

        // Read, write, read: the same map (storages included); writing is canonical.
        let again = cfbkit::rewrite(&bytes).unwrap();
        let reopened = Cfb::open(&again).unwrap();
        assert_eq!(&listing(&reopened), rows, "{file} rewritten");
        assert_eq!(cfbkit::rewrite(&again).unwrap(), again, "{file}: rewrite of a rewrite is the same bytes");
        assert_eq!(cfbkit::read_all(&again).unwrap(), cfbkit::read_all(&bytes).unwrap());
        // Root class id is kept (Office uses it to tell a workbook from a document).
        assert_eq!(reopened.entries()[0].clsid(), cfb.entries()[0].clsid());
    }
    let doc = data("lo-letter.doc");
    let mini_only = Cfb::open(&doc).unwrap();
    assert!(mini_only.entries().iter().skip(1).all(|e| e.in_mini_stream()), "the .doc has small streams only");
    println!(
        "fixtures: {} files, {streams} streams match LibreOffice's listing (path, size, SHA-256); rewrite keeps them",
        want.len()
    );
}
