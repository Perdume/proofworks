//! Refusals with their reasons, file names, many files in one zip, and damaged
//! files converted without a panic.
mod common;
use common::*;
use docxwrite::json::{Value, parse};
use hwpconv::{Error, Format, bundle, convert, describe, locked, open, stem};

#[test]
fn locked_and_foreign_files_refused() {
    let cases: [(u32, Error, &str); 3] = [
        (1 << 1, Error::Encrypted, "암호"),
        (1 << 2, Error::Distribution, "배포용"),
        (1 << 10, Error::Drm, "DRM"),
    ];
    for (bit, want, word) in cases {
        let f = fixture_with(bit);
        let e = open(&f).err().expect("locked documents are refused");
        assert_eq!(e, want);
        assert!(locked(&e));
        let m = hwpconv::report::message(&e);
        assert!(m.contains(word) && m.contains("주세요"), "{m}");
        let v = parse(describe("잠김.hwp", &f).as_bytes()).unwrap();
        assert_eq!(v.get("ok"), Some(&Value::Bool(false)));
        assert_eq!(v.get("locked"), Some(&Value::Bool(true)));
    }
    let mut hwpx = b"PK\x03\x04".to_vec();
    hwpx.extend_from_slice(&[0; 26]);
    hwpx.extend_from_slice(b"mimetypeapplication/hwp+zip");
    let foreign: [(&[u8], Error); 5] = [
        (b"", Error::NotHwp),
        (b"hello, world", Error::NotHwp),
        (
            b"HWP Document File V3.00 \x1a\x01\x02\x03\x04\x05",
            Error::Hwp3,
        ),
        (&hwpx, Error::Hwpx),
        (
            b"PK\x03\x04\x14\x00\x00\x00\x08\x00word/document.xml",
            Error::NotHwp,
        ),
    ];
    for (bytes, want) in foreign {
        let e = open(bytes).err().expect("refused");
        assert_eq!(e, want);
        assert!(!locked(&e));
        let v = parse(describe("x.hwp", bytes).as_bytes()).unwrap();
        assert_eq!(v.get("locked"), Some(&Value::Bool(false)));
    }
    println!(
        "refusals: password, distribution, DRM (locked) and empty, text, HWP 3, HWPX, other zip with their reasons"
    );
}

#[test]
fn file_names() {
    for (name, want) in [
        ("보도자료.hwp", "보도자료"),
        ("C:\\문서\\계약서.HWP", "계약서"),
        ("a/b/c.hwp", "c"),
        ("이름.hwpx", "이름.hwpx"),
        (".hwp", ".hwp"),
        ("", "문서"),
        ("  .hwp", "문서"),
        ("a:b*c?\"<>|\u{7}.hwp", "a_b_c______"),
        ("끝에 점..hwp", "끝에 점"),
    ] {
        assert_eq!(stem(name), want, "{name:?}");
    }
    assert_eq!(stem(&"가".repeat(300)).chars().count(), 120);
    assert_eq!(Format::Pictures.file_name("보고서"), "보고서-그림.zip");
    assert_eq!(Format::Markdown.file_name("보고서"), "보고서.md");
    for f in [
        Format::Hwpx,
        Format::Docx,
        Format::Markdown,
        Format::Text,
        Format::Pictures,
    ] {
        assert_eq!(Format::from_name(f.name()), Some(f));
    }
}

#[test]
fn many_files_in_one_zip() {
    let good = fixture(true);
    let inputs = vec![
        ("보고서.hwp".to_string(), good.clone()),
        ("다른 곳/보고서.hwp".to_string(), good.clone()),
        ("깨짐.hwp".to_string(), b"not a document".to_vec()),
        ("잠김.hwp".to_string(), fixture_with(1 << 2)),
    ];
    let names = |z: &[u8]| -> Vec<String> { unzip(z).into_iter().map(|(n, _, _)| n).collect() };
    let o = open(&good).unwrap();
    for (f, want) in [
        (Format::Docx, vec!["보고서.docx", "보고서 (2).docx"]),
        (Format::Hwpx, vec!["보고서.hwpx", "보고서 (2).hwpx"]),
        (Format::Text, vec!["보고서.txt", "보고서 (2).txt"]),
        (
            Format::Markdown,
            vec![
                "보고서/보고서.md",
                "보고서/그림/BIN0001.png",
                "보고서/그림/BIN0002.jpg",
                "보고서 (2)/보고서 (2).md",
                "보고서 (2)/그림/BIN0001.png",
                "보고서 (2)/그림/BIN0002.jpg",
            ],
        ),
        (
            Format::Pictures,
            vec![
                "보고서/그림/BIN0001.png",
                "보고서/그림/BIN0002.jpg",
                "보고서 (2)/그림/BIN0001.png",
                "보고서 (2)/그림/BIN0002.jpg",
            ],
        ),
    ] {
        let (zip, outcome) = bundle(&inputs, f);
        assert_eq!(names(&zip), want, "{}", f.name());
        assert!(outcome[0].is_ok() && outcome[1].is_ok());
        assert_eq!(outcome[2], Err(Error::NotHwp));
        assert_eq!(outcome[3], Err(Error::Distribution));
        // the files in the zip are the single conversions
        let entries = unzip(&zip);
        let first = &entries[0].2;
        if !matches!(f, Format::Pictures) {
            assert_eq!(first, &convert(&o, "보고서", f).0, "{}", f.name());
        }
        // converted documents are stored (they are zips already)
        if matches!(f, Format::Docx | Format::Hwpx) {
            assert!(entries.iter().all(|e| e.1 == 0), "{}", f.name());
        }
    }
    println!(
        "bundle: 2 of 4 files per format, same names numbered, damaged and locked reported, entries = single conversions"
    );
}

/// Small xorshift generator (no dependencies).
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
}

#[test]
fn damaged_files_without_panic() {
    let t = std::time::Instant::now();
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    let bases = [fixture(true), fixture(false)];
    // the streams as well, so mutations reach the records and not only the container
    let streams = fixture_streams(true, 0);
    let (mut read, mut refused) = (0, 0);
    for k in 0..3000 {
        let file = if k % 3 == 2 {
            // mutate one stream, then rebuild a valid container around it
            let mut m = streams.clone();
            let keys: Vec<String> = m.keys().cloned().collect();
            let key = &keys[rng.below(keys.len())];
            let s = m.get_mut(key).unwrap();
            for _ in 0..1 + rng.below(8) {
                if !s.is_empty() {
                    let i = rng.below(s.len());
                    s[i] ^= 1 << rng.below(8);
                }
            }
            if rng.below(4) == 0 {
                let n = rng.below(s.len() + 1);
                s.truncate(n);
            }
            cfb(&m, 9)
        } else {
            let mut f = bases[k % 2].clone();
            for _ in 0..1 + rng.below(16) {
                let i = rng.below(f.len());
                f[i] = rng.next() as u8;
            }
            if rng.below(5) == 0 {
                let n = rng.below(f.len());
                f.truncate(n);
            }
            f
        };
        match open(&file) {
            Ok(o) => {
                read += 1;
                for f in [
                    Format::Hwpx,
                    Format::Docx,
                    Format::Markdown,
                    Format::Text,
                    Format::Pictures,
                ] {
                    let _ = convert(&o, "x", f);
                }
                let _ = hwpconv::preview::preview(&o);
            }
            Err(_) => refused += 1,
        }
        let _ = describe("x.hwp", &file);
    }
    println!(
        "damage: 3000 mutated files, {read} converted to all 5 formats, {refused} refused, no panic ({:.1?})",
        t.elapsed()
    );
}
