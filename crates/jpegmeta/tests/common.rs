//! Shared by the integration tests: the recorded fixtures and their facts.
#![allow(dead_code)]
use std::path::PathBuf;

/// tests/data/fixtures, or JPEGMETA_FIXTURES (verify-full points it at fixtures rebuilt by today's Pillow).
pub fn dir() -> PathBuf {
    match std::env::var_os("JPEGMETA_FIXTURES") {
        Some(d) => PathBuf::from(d),
        None => PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data/fixtures"),
    }
}

/// One row of tests/data/fixtures/facts.tsv (what Pillow read when the fixtures were made).
#[derive(Clone, Debug)]
pub struct Fact {
    pub name: String,
    pub format: String,
    pub width: u32,
    pub height: u32,
    pub orientation: Option<u16>,
    pub dpi: Option<(f64, f64)>,
    pub exif_gps: bool,
    pub expect_gps: bool,
    pub pos: Option<(f64, f64)>,
    /// ISO 8601, as `Taken::iso` writes it.
    pub taken: Option<String>,
    pub taken_tag: Option<String>,
    pub subsec_ms: Option<u16>,
    pub make: Option<String>,
    pub model: Option<String>,
    pub data: Vec<u8>,
}

fn opt<T: std::str::FromStr>(s: &str) -> Option<T> {
    if s == "-" { None } else { s.parse().ok() }
}

pub fn facts() -> Vec<Fact> {
    let tsv = std::fs::read_to_string(dir().join("facts.tsv")).unwrap();
    tsv.lines()
        .filter(|l| !l.starts_with('#') && !l.is_empty())
        .map(|l| {
            let c: Vec<&str> = l.split('\t').collect();
            let data = std::fs::read(dir().join(c[0])).unwrap();
            Fact {
                name: c[0].into(),
                format: c[1].into(),
                width: c[2].parse().unwrap(),
                height: c[3].parse().unwrap(),
                orientation: opt(c[4]),
                dpi: opt::<f64>(c[5]).map(|x| (x, opt(c[6]).unwrap())),
                exif_gps: c[7] == "1",
                expect_gps: c[8] == "1",
                pos: opt::<f64>(c[9]).map(|x| (x, opt(c[10]).unwrap())),
                taken: opt(c[11]),
                taken_tag: opt(c[12]),
                subsec_ms: opt(c[13]),
                make: opt(c[14]),
                model: opt(c[15]),
                data,
            }
        })
        .collect()
}

pub fn editable() -> Vec<Fact> {
    facts().into_iter().filter(|f| matches!(f.format.as_str(), "jpeg" | "png" | "webp")).collect()
}

/// JPEG: bytes from the first SOS marker to the end of EOI (the brief's definition of "the pixels").
pub fn sos_to_eoi(d: &[u8]) -> Vec<u8> {
    let i = jpegmeta::inspect(d).unwrap();
    let first = i.segments.iter().find(|s| s.id == jpegmeta::Id::Marker(0xDA)).unwrap();
    let eoi = i.segments.iter().find(|s| s.id == jpegmeta::Id::Marker(0xD9)).unwrap();
    d[first.offset..eoi.offset + eoi.len].to_vec()
}

/// PNG: the IDAT chunk data, concatenated.
pub fn idat(d: &[u8]) -> Vec<u8> {
    let i = jpegmeta::inspect(d).unwrap();
    let mut v = Vec::new();
    for s in i.segments.iter().filter(|s| s.id == jpegmeta::Id::Chunk(*b"IDAT")) {
        v.extend_from_slice(&d[s.offset + 8..s.offset + s.len - 4]);
    }
    v
}

/// Where tests write outputs for the live Pillow oracle (`make verify` sets it).
pub fn dump(name: &str, data: &[u8]) {
    if let Ok(d) = std::env::var("JPEGMETA_DUMP") {
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(PathBuf::from(d).join(name), data).unwrap();
    }
}
