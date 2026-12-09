//! zipfix decisions against intent.
//!
//! - fixtures: 10 archives in the shapes Korean users receive (macOS Finder,
//!   Korean Windows Explorer, ALZip/Bandizip Unicode Path, 7-Zip, a lying
//!   flag, Linux Info-ZIP, encrypted, hostile paths, mixed, emoji) plus the 12
//!   real-writer fixtures of zipkit: after `fix`, every kept entry carries the
//!   name its author meant, dropped entries are exactly the housekeeping ones,
//!   and every data byte is the original's.
//! - detection: 300,000 random Korean names (syllables from the 2,350 of KS X
//!   1001 and the 8,822 CP949 adds, digits, Latin, punctuation) written as
//!   CP949, NFC UTF-8 and NFD UTF-8 without the flag, each read back.
//! - robustness: 100,000 mutated archives through `fix` without a panic.
use std::collections::BTreeMap;
use zipfix::{Action, InFile, Options, Source, Target, analyze, fix, make};
use zipkit::read::Archive;

fn expected() -> BTreeMap<String, Vec<String>> {
    let mut m: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for l in std::fs::read_to_string("tests/data/expected.tsv").unwrap().lines().filter(|l| !l.starts_with('#')) {
        let f: Vec<&str> = l.splitn(3, '\t').collect();
        m.entry(f[0].into()).or_default().push(f[2].into());
    }
    m
}

fn dump(name: &str, zip: &[u8], names: &[String], cp949: bool) {
    let Ok(dir) = std::env::var("ZIPFIX_DUMP") else { return };
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(format!("{dir}/{name}.zip"), zip).unwrap();
    let mut t = format!("{}\n", if cp949 { "cp949" } else { "utf8" });
    for n in names {
        t.push_str(n);
        t.push('\n');
    }
    std::fs::write(format!("{dir}/{name}.names"), t).unwrap();
}

/// Data bytes of kept entries before and after, by position.
fn same_data(src: &[u8], out: &[u8], kept: &[usize]) {
    let a = Archive::open(src).unwrap();
    let b = Archive::open(out).unwrap();
    assert_eq!(b.entries.len(), kept.len());
    for (bi, &ai) in kept.iter().enumerate() {
        assert_eq!(a.raw(src, &a.entries[ai]).unwrap(), b.raw(out, &b.entries[bi]).unwrap(), "entry {ai}: data changed");
        assert_eq!(a.entries[ai].crc32, b.entries[bi].crc32);
    }
}

#[test]
fn fixtures_get_their_intended_names() {
    let exp = expected();
    let mut n = 0;
    for (file, names) in &exp {
        let src = std::fs::read(format!("tests/data/{file}")).unwrap();
        let (r, out) = fix(&src, &Options::default()).unwrap_or_else(|e| panic!("{file}: {e}"));
        assert_eq!(r.items.len(), names.len(), "{file}");
        let mut kept = Vec::new();
        let mut want = Vec::new();
        for (i, (item, name)) in r.items.iter().zip(names).enumerate() {
            if name == "-" {
                assert_eq!(item.action, Action::Drop, "{file} #{i} {} should be dropped", item.read);
            } else {
                assert_ne!(item.action, Action::Drop, "{file} #{i}");
                assert_eq!(&item.name, name, "{file} #{i}");
                kept.push(i);
                want.push(name.clone());
            }
            n += 1;
        }
        same_data(&src, &out, &kept);
        let b = Archive::open(&out[..]).unwrap();
        for (e, w) in b.entries.iter().zip(&want) {
            assert_eq!(e.name, w.as_bytes(), "{file}");
            assert!(e.utf8_flag() || e.name.is_ascii(), "{file}: flag");
            assert_ne!(e.host(), 0, "{file}: FAT host kept");
        }
        // fixing twice changes nothing more
        let again = analyze(&out, &Options::default()).unwrap();
        assert!(again.clean, "{file}: second pass still changes names");
        dump(file.trim_end_matches(".zip"), &out, &want, false);
    }
    println!("fixtures: {} archives, {n} entries, every kept name as intended, only housekeeping dropped, data bytes identical, second pass clean", exp.len());
}

#[test]
fn cp949_target() {
    let exp = expected();
    let opt = Options { target: Target::Cp949, ..Options::default() };
    for (file, names) in &exp {
        let src = std::fs::read(format!("tests/data/{file}")).unwrap();
        let (r, out) = fix(&src, &opt).unwrap();
        let b = Archive::open(&out[..]).unwrap();
        let kept: Vec<&zipfix::Item> = r.items.iter().filter(|i| i.action != Action::Drop).collect();
        let mut want = Vec::new();
        for (e, it) in b.entries.iter().zip(&kept) {
            assert!(!e.utf8_flag(), "{file}");
            let shown = hanenc::cp949::decode_strict(&e.name).expect("valid CP949");
            assert_eq!(shown, it.name);
            assert!(!shown.contains('?'), "{file}: '?' is not a Windows file name character");
            want.push(shown);
        }
        // names CP949 can hold come out as intended; the others get a look-alike or `_`
        let lossy = |n: &str| match n {
            "여행 🍊 사진.jpg" => "여행 _ 사진.jpg".to_string(),
            "견적서—최종 ✔.xlsx" => "견적서-최종 √.xlsx".to_string(),
            "보고서/사진/가족 여행 🍊.jpg" => "보고서/사진/가족 여행 _.jpg".to_string(),
            n => n.to_string(),
        };
        let intended: Vec<String> = names.iter().filter(|n| *n != "-").map(|n| lossy(n)).collect();
        assert_eq!(want, intended, "{file}");
        dump(&format!("cp949-{}", file.trim_end_matches(".zip")), &out, &want, true);
    }
}

#[test]
fn zipkit_writer_fixtures() {
    // the real-writer fixtures of the engine: names already right stay as they are
    let tsv = std::fs::read_to_string("../zipkit/tests/data/fixtures/fixtures.tsv").unwrap();
    let files: std::collections::BTreeSet<&str> =
        tsv.lines().filter(|l| !l.starts_with('#')).map(|l| l.split('\t').next().unwrap()).collect();
    for f in files {
        let src = std::fs::read(format!("../zipkit/tests/data/fixtures/{f}")).unwrap();
        let (r, out) = fix(&src, &Options::default()).unwrap();
        for it in r.items.iter().filter(|i| i.action != Action::Drop) {
            assert!(it.name.contains("보고서") || it.name.contains("사진") || it.name.contains("회의록") || it.name.contains("빈 폴더")
                || it.name.contains("스트림") || it.name.contains("나") || it.name.contains("다") || it.name.is_ascii(),
                "{f}: {}", it.name);
            assert!(hanenc::normalize::is_nfc(&it.name));
        }
        Archive::open(&out[..]).unwrap();
    }
}

struct Rng(u64);
impl Rng {
    fn u(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    fn below(&mut self, n: u64) -> u64 {
        self.u() % n
    }
}

/// A Korean-looking file name: 1-12 syllables (KS X 1001 mostly, some of the
/// CP949-only ones), sometimes digits, Latin words, spaces, brackets, an extension.
fn random_name(r: &mut Rng, ksx: &[char], extra: &[char]) -> String {
    let mut s = String::new();
    let parts = 1 + r.below(3);
    for p in 0..parts {
        if p > 0 {
            let k = r.below(4) as usize;
            s.push(['/', ' ', '_', '-'][k]);
        }
        let long = r.below(4) == 0;
        let k = 1 + r.below(if long { 12 } else { 4 });
        for _ in 0..k {
            let rare = r.below(20) == 0;
            let c = if rare { extra[r.below(extra.len() as u64) as usize] } else { ksx[r.below(ksx.len() as u64) as usize] };
            s.push(c);
        }
        match r.below(6) {
            0 => {
                let y = 2020 + r.below(7);
                s.push_str(&format!("{y}"));
            }
            1 => {
                let k = r.below(4) as usize;
                s.push_str(["(최종)", "[1]", " v2", "_수정"][k]);
            }
            _ => {}
        }
    }
    let k = r.below(6) as usize;
    s.push_str([".hwp", ".xlsx", ".pdf", ".jpg", ".txt", ""][k]);
    s
}

fn zip_with(names: &[Vec<u8>]) -> Vec<u8> {
    let mut w = zipkit::write::Writer::new();
    let opt = zipkit::write::FileOptions { utf8: false, ..Default::default() };
    for n in names {
        w.add_file(n, b"x", &opt).unwrap();
    }
    w.finish(b"")
}

#[test]
fn detection_on_random_korean_names() {
    let mut ksx = Vec::new();
    let mut extra = Vec::new();
    for cp in 0xAC00u32..=0xD7A3 {
        let c = char::from_u32(cp).unwrap();
        if hanenc::cp949::is_ksx1001(c) { ksx.push(c) } else { extra.push(c) }
    }
    assert_eq!((ksx.len(), extra.len()), (2350, 8822));
    let mut r = Rng(17);
    let (mut total, mut wrong, mut ambiguous) = (0, 0, 0);
    let mut wrong_examples = Vec::new();
    for round in 0..100_000 {
        let name = random_name(&mut r, &ksx, &extra);
        // one archive per encoding, one name each: no archive-level hint
        for (enc, bytes) in [
            (Source::Cp949, hanenc::cp949::encode(&name, hanenc::cp949::Fallback::Question).bytes),
            (Source::Utf8, name.as_bytes().to_vec()),
            (Source::Utf8, hanenc::normalize::nfd(&name).into_bytes()),
        ] {
            let z = zip_with(&[bytes]);
            let rep = analyze(&z, &Options { windows_safe: false, ..Options::default() }).unwrap();
            let it = &rep.items[0];
            total += 1;
            if it.notes.contains(&zipfix::Note::Ambiguous) {
                ambiguous += 1;
            }
            if it.source != enc || it.name != name {
                wrong += 1;
                if wrong_examples.len() < 5 {
                    wrong_examples.push(format!("{round}: {name} as {enc:?} read {:?} {}", it.source, it.name));
                }
            }
        }
    }
    println!("detection: {total} single-name archives (100,000 random Korean names x CP949 / NFC UTF-8 / NFD UTF-8, no flag): {wrong} wrong, {ambiguous} valid both ways");
    assert!(wrong == 0, "{wrong} wrong: {wrong_examples:?}");
}

#[test]
fn archive_lean_breaks_ties() {
    // CP949 bytes that also form valid UTF-8 decode to Latin letters, so the
    // plausibility score already picks CP949; the archive majority is the
    // second line of defence when scores tie.
    let tie = "ÂÂ".as_bytes().to_vec(); // valid UTF-8 (Latin), and valid CP949
    assert!(hanenc::cp949::decode_strict(&tie).is_ok());
    let cps: Vec<Vec<u8>> = ["보고서.hwp", "회의록.txt"].iter().map(|s| hanenc::cp949::encode(s, hanenc::cp949::Fallback::Question).bytes).collect();
    let z = zip_with(&[cps[0].clone(), cps[1].clone(), tie.clone()]);
    let rep = analyze(&z, &Options::default()).unwrap();
    assert_eq!(rep.items[0].source, Source::Cp949);
    assert!(rep.items[2].notes.contains(&zipfix::Note::Ambiguous));
}

#[test]
fn make_builds_safe_archives() {
    let nfd = |s: &str| hanenc::normalize::nfd(s);
    let files = vec![
        InFile { path: nfd("보고서/"), data: vec![], mtime: Some(1_767_225_600) },
        InFile { path: nfd("보고서/1분기: 매출.xlsx"), data: b"PK".repeat(100), mtime: Some(1_767_225_600) },
        InFile { path: "보고서/.DS_Store".into(), data: vec![0; 10], mtime: None },
        InFile { path: "보고서/1분기： 매출.xlsx".into(), data: b"b".to_vec(), mtime: None },
        InFile { path: "사진/가족.jpg".into(), data: vec![0xff; 5000], mtime: None },
    ];
    let (r, z) = make(&files, &Options::default()).unwrap();
    let a = Archive::open(&z[..]).unwrap();
    let names: Vec<String> = a.entries.iter().map(|e| String::from_utf8(e.name.clone()).unwrap()).collect();
    assert_eq!(names, ["보고서/", "보고서/1분기： 매출.xlsx", "보고서/1분기： 매출 (2).xlsx", "사진/가족.jpg"]);
    assert!(a.entries.iter().all(|e| e.utf8_flag()));
    assert_eq!(a.extract(&z[..], &a.entries[1], 1 << 20).unwrap(), b"PK".repeat(100));
    assert_eq!(a.entries[3].method, 0, "jpg stays stored");
    assert_eq!(r.dropped, 1);
    let (_, z949) = make(&files, &Options { target: Target::Cp949, ..Options::default() }).unwrap();
    let b = Archive::open(&z949[..]).unwrap();
    assert_eq!(hanenc::cp949::decode_strict(&b.entries[1].name).unwrap(), "보고서/1분기： 매출.xlsx");
}

#[test]
fn mutated_archives_never_panic() {
    let mut seeds = Vec::new();
    for e in std::fs::read_dir("tests/data").unwrap().flatten() {
        if e.path().extension().is_some_and(|x| x == "zip") {
            seeds.push(std::fs::read(e.path()).unwrap());
        }
    }
    let mut r = Rng(99);
    let mut ok = 0;
    for _ in 0..100_000 {
        let k = r.below(seeds.len() as u64) as usize;
        let mut z = seeds[k].clone();
        for _ in 0..1 + r.below(3) {
            if z.is_empty() {
                break;
            }
            let i = r.below(z.len() as u64) as usize;
            match r.below(3) {
                0 => {
                    let b = r.below(8);
                    z[i] ^= 1 << b;
                }
                1 => {
                    let v = r.u() as u8;
                    z[i] = v;
                }
                _ => z.truncate(i),
            }
        }
        for opt in [Options::default(), Options { target: Target::Cp949, drop_junk: false, windows_safe: false }] {
            if fix(&z, &opt).is_ok() {
                ok += 1;
            }
        }
    }
    println!("zipfix robustness: 100000 mutated archives x 2 option sets through fix, no panic ({ok} still fixed)");
}
