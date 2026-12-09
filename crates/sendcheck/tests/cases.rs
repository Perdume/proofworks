//! The product gate: personal data counted exactly in every hidden place of
//! the cases (research/sendcheck/gen_cases.py), the recommended copy of every
//! case and every ooxmlscan fixture clean and with its visible cells
//! unchanged, the zip path equal to the unpacked path, refusals, and no panic
//! on damaged files.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use ooxmlscan::{Package, Report};
use sendcheck::{CopyOptions, MaskScope, Refusal, Settings};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn cases_dir() -> PathBuf {
    std::env::var_os("SENDCHECK_CASES").map(PathBuf::from).unwrap_or_else(|| root().join("research/sendcheck/cases"))
}

fn xlsx_in(dir: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir)
        .unwrap_or_else(|e| panic!("{}: {e}", dir.display()))
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|x| x == "xlsx"))
        .collect();
    v.sort();
    v
}

fn stem(p: &Path) -> String {
    p.file_stem().unwrap().to_string_lossy().into_owned()
}

fn settings() -> Settings {
    let mut s = Settings::default();
    s.pii.latest_birth_year = 2026;
    s
}

fn recommended() -> CopyOptions {
    let mut o = CopyOptions::recommended();
    o.settings = settings();
    o
}

/// (place, kind) -> count, `visible` for visible places.
fn counted(c: &sendcheck::Checked) -> BTreeMap<(String, String), u64> {
    let mut m = BTreeMap::new();
    for h in &c.hits {
        let t = &c.report.texts[h.text];
        let place = if t.place.is_hidden() { t.place.id() } else { "visible" };
        *m.entry((place.to_string(), h.found.kind.id().to_string())).or_insert(0) += 1;
    }
    m
}

#[test]
fn cases_counted_exactly() {
    let dir = cases_dir();
    let manifest = std::fs::read_to_string(dir.join("manifest.tsv")).unwrap();
    let mut expect: BTreeMap<String, BTreeMap<(String, String), u64>> = BTreeMap::new();
    for line in manifest.lines().filter(|l| !l.starts_with('#') && !l.is_empty()) {
        let f: Vec<&str> = line.split('\t').collect();
        let e = expect.entry(f[0].to_string()).or_default();
        if f[1] != "-" {
            e.insert((f[1].to_string(), f[2].to_string()), f[3].parse().unwrap());
        }
    }
    let files = xlsx_in(&dir);
    assert_eq!(files.len(), expect.len(), "every case file has a manifest entry");
    let (mut planted, mut hidden, mut visible) = (0u64, 0u64, 0u64);
    for p in &files {
        let name = stem(p);
        let bytes = std::fs::read(p).unwrap();
        let c = sendcheck::check(&bytes, &settings()).unwrap_or_else(|r| panic!("{name}: refused: {r:?}"));
        let got = counted(&c);
        let want = &expect[&name];
        assert_eq!(&got, want, "{name}: counted personal data differs from what was planted");
        planted += want.values().sum::<u64>();
        hidden += c.summary.hidden_pii as u64;
        visible += c.summary.visible_pii as u64;
        if want.keys().all(|(p, _)| p == "visible") {
            assert_eq!(c.summary.hidden_pii, 0, "{name}");
        }
    }
    println!(
        "cases: {} files, {planted} planted values, {hidden} found in hidden places and {visible} in visible ones, exactly as planted",
        files.len()
    );
}

/// Visible text as (location, text), sorted.
fn visible_texts(r: &Report) -> Vec<(String, String)> {
    let mut v: Vec<(String, String)> =
        r.texts.iter().filter(|t| !t.place.is_hidden()).map(|t| (r.location(t), t.text.clone())).collect();
    v.sort();
    v
}

fn package_of(bytes: &[u8]) -> Package {
    sendcheck::open::open(bytes, &Default::default()).unwrap().package
}

#[test]
fn recommended_copy_is_clean_and_keeps_what_is_visible() {
    let mut files = xlsx_in(&cases_dir());
    files.extend(xlsx_in(&root().join("research/ooxmlscan/fixtures")));
    let (mut removed, mut masked, mut kept) = (0usize, 0usize, 0usize);
    for p in &files {
        let name = stem(p);
        let bytes = std::fs::read(p).unwrap();
        let c = sendcheck::copy(&bytes, &recommended()).unwrap_or_else(|r| panic!("{name}: refused: {r:?}"));
        assert_eq!(c.after.hidden_pii, 0, "{name}: personal data left in hidden places");
        assert!(c.left.is_empty(), "{name}: left {:?}", c.left);
        assert!(c.problems.is_empty(), "{name}: problems {:?}", c.problems);
        let before = ooxmlscan::scan(&package_of(&bytes));
        let after = ooxmlscan::scan(&package_of(&c.bytes));
        assert_eq!(visible_texts(&before), visible_texts(&after), "{name}: visible text changed");
        let again = sendcheck::copy(&bytes, &recommended()).unwrap();
        assert!(again.bytes == c.bytes, "{name}: copy not deterministic");
        removed += c.before.removable;
        masked += c.masked;
        kept += c.kept_sheets.len();
    }
    println!(
        "copies: {} files, {removed} hidden places removed, {masked} texts masked, {kept} referenced hidden sheets kept, 0 personal data left in hidden places, visible text unchanged, deterministic",
        files.len()
    );
}

#[test]
fn zip_path_equals_unpacked_path() {
    let parts = root().join("crates/ooxmlscan/tests/fixtures");
    let mut n = 0;
    for p in xlsx_in(&root().join("research/ooxmlscan/fixtures")) {
        let name = stem(&p);
        let dir = parts.join(&name);
        let mut pkg = Package::new();
        load_dir(&dir, &dir, &mut pkg);
        let a = ooxmlscan::json::report(&ooxmlscan::scan(&pkg), true);
        let b = ooxmlscan::json::report(&ooxmlscan::scan(&package_of(&std::fs::read(&p).unwrap())), true);
        assert_eq!(a, b, "{name}: zip and unpacked reports differ");
        n += 1;
    }
    println!("zip path: {n} fixtures read through zipkit give the same report as unpacked");
}

fn load_dir(base: &Path, dir: &Path, pkg: &mut Package) {
    for e in std::fs::read_dir(dir).unwrap() {
        let p = e.unwrap().path();
        if p.is_dir() {
            load_dir(base, &p, pkg);
        } else {
            let rel = p.strip_prefix(base).unwrap().to_string_lossy().replace('\\', "/");
            pkg.insert(&rel, std::fs::read(&p).unwrap());
        }
    }
}

#[test]
fn copy_without_changes_keeps_every_part() {
    let mut o = recommended();
    o.remove = ooxmlscan::clean::Options::none();
    o.mask = MaskScope::Off;
    let mut n = 0;
    for p in xlsx_in(&cases_dir()) {
        let bytes = std::fs::read(&p).unwrap();
        let c = sendcheck::copy(&bytes, &o).unwrap();
        let a = package_of(&bytes);
        let b = package_of(&c.bytes);
        let pa: Vec<(&str, &[u8])> = a.iter().collect();
        let pb: Vec<(&str, &[u8])> = b.iter().collect();
        assert!(pa == pb, "{}: parts changed", stem(&p));
        n += 1;
    }
    println!("rewrite: {n} cases copied with nothing asked keep every part byte for byte");
}

#[test]
fn full_style_and_mask_all() {
    let p = cases_dir().join("filtered-rows.xlsx");
    let bytes = std::fs::read(p).unwrap();
    let mut o = recommended();
    o.style = kpii::Style::Full;
    o.mask = MaskScope::All;
    let c = sendcheck::copy(&bytes, &o).unwrap();
    assert_eq!((c.after.hidden_pii, c.after.visible_pii), (0, 0));
    let r = ooxmlscan::scan(&package_of(&c.bytes));
    assert!(r.texts.iter().any(|t| t.text == "[이름]"), "full style writes [이름]");
}

fn refused(bytes: &[u8], lim: sendcheck::Limits) -> Refusal {
    let mut s = settings();
    s.limits = lim;
    sendcheck::check(bytes, &s).expect_err("should be refused")
}

fn zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut w = zipkit::write::Writer::new();
    for (n, d) in entries {
        w.add_file(n.as_bytes(), d, &zipkit::write::FileOptions::default()).unwrap();
    }
    w.finish(b"")
}

#[test]
fn refusals() {
    let d = sendcheck::Limits::default();
    assert_eq!(refused(b"", d), Refusal::Empty);
    assert_eq!(refused(b"hello, not a zip", d), Refusal::NotZip);
    let mut cfb = vec![0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];
    cfb.resize(4096, 0);
    assert_eq!(refused(&cfb, d), Refusal::Legacy);
    let name: Vec<u8> = "EncryptedPackage".encode_utf16().flat_map(|u| u.to_le_bytes()).collect();
    cfb[1024..1024 + name.len()].copy_from_slice(&name);
    assert_eq!(refused(&cfb, d), Refusal::Encrypted);
    assert_eq!(refused(&zip(&[("a.txt", b"x")]), d), Refusal::NotOffice);
    let ct = br#"<?xml version="1.0"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/></Types>"#;
    let rels = br#"<?xml version="1.0"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/></Relationships>"#;
    let docx = zip(&[("[Content_Types].xml", ct), ("_rels/.rels", rels), ("word/document.xml", b"<w:document/>")]);
    assert_eq!(refused(&docx, d), Refusal::OtherKind(ooxmlscan::DocKind::Word));
    let dup = zip(&[("[Content_Types].xml", ct), ("xl/a.xml", b"1"), ("XL/A.xml", b"2")]);
    assert_eq!(refused(&dup, d), Refusal::Ambiguous);
    // Compression bomb shape and size caps.
    let zeros = vec![0u8; 3 << 20];
    let bomb = zip(&[("[Content_Types].xml", ct), ("xl/big.xml", &zeros)]);
    let tight = sendcheck::Limits { ratio_floor: 1 << 20, max_ratio: 100, ..d };
    assert_eq!(refused(&bomb, tight), Refusal::Bomb);
    let small = sendcheck::Limits { max_total: 1 << 20, ..d };
    assert!(matches!(refused(&bomb, small), Refusal::TooLarge(_)));
    let part = sendcheck::Limits { max_part: 1 << 20, ..d };
    assert!(matches!(refused(&bomb, part), Refusal::TooLarge(_)));
    let input = sendcheck::Limits { max_input: 100, ..d };
    assert!(matches!(refused(&bomb, input), Refusal::TooLarge(_)));
    // An encrypted entry (general-purpose bit 0 set in both headers).
    let mut enc = zip(&[("[Content_Types].xml", ct)]);
    enc[6] |= 1;
    let cd = enc.windows(4).position(|w| w == b"PK\x01\x02").unwrap();
    enc[cd + 8] |= 1;
    assert_eq!(refused(&enc, d), Refusal::Encrypted);
    // Real files pass with the default limits.
    let p = cases_dir().join("school-hidden-sheet.xlsx");
    assert!(sendcheck::check(&std::fs::read(p).unwrap(), &settings()).is_ok());
    println!(
        "refusals: empty, not zip, .xls, encrypted (compound file and zip entry), Word, duplicate names, bomb ratio, total, part and input caps"
    );
}

#[test]
fn options() {
    use sendcheck::opts::parse;
    let o = parse("").unwrap();
    assert_eq!(o.remove, CopyOptions::recommended().remove);
    assert_eq!(o.mask, MaskScope::Hidden);
    let o = parse("remove=remove-comments,clear-properties&mask=off&style=full&year=2026&min=high&kinds=rrn,phone")
        .unwrap();
    assert!(o.remove.remove_comments && o.remove.clear_properties && !o.remove.remove_hidden_sheets);
    assert_eq!((o.mask, o.style), (MaskScope::Off, kpii::Style::Full));
    assert_eq!(o.settings.pii.latest_birth_year, 2026);
    assert!(o.settings.pii.kinds.has(kpii::Kind::Rrn) && !o.settings.pii.kinds.has(kpii::Kind::Name));
    let o = parse("remove=all&keep=remove-hidden-sheets%2Cremove-comments").unwrap();
    assert!(!o.remove.remove_hidden_sheets && !o.remove.remove_comments && o.remove.clear_hidden_cells);
    for bad in ["remove=nope", "mask=maybe", "style=token", "year=x", "what=1", "kinds=zz"] {
        assert!(parse(bad).is_err(), "{bad}");
    }
}

#[test]
fn damaged_files_do_not_panic() {
    let files = xlsx_in(&cases_dir());
    let mut seed = 0x9E37_79B9_7F4A_7C15u64;
    let mut next = || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed
    };
    let mut n = 0;
    let mut opened = 0;
    let t = std::time::Instant::now();
    let mut inner = 0;
    for round in 0..1500 {
        let src = std::fs::read(&files[round % files.len()]).unwrap();
        let mut b = src.clone();
        match next() % 5 {
            // Damage inside a part, container intact: exercises the XML
            // scanner, the personal-data finder and the masker on broken text.
            3 | 4 => {
                let o = sendcheck::open::open(&src, &Default::default()).unwrap();
                let mut pkg = o.package.clone();
                let names: Vec<String> = pkg.names().map(String::from).collect();
                let name = &names[(next() % names.len() as u64) as usize];
                let mut data = pkg.get(name).unwrap().to_vec();
                for _ in 0..1 + next() % 6 {
                    if data.is_empty() {
                        break;
                    }
                    let i = (next() % data.len() as u64) as usize;
                    match next() % 3 {
                        0 => data[i] = b"<>&\"'=/x0 \xff\xea"[(next() % 12) as usize],
                        1 => {
                            data.remove(i);
                        }
                        _ => data.truncate(i),
                    }
                }
                pkg.insert(name, data);
                b = sendcheck::open::write(&pkg, &o.order);
                inner += 1;
            }
            0 => {
                for _ in 0..1 + next() % 8 {
                    let i = (next() % b.len() as u64) as usize;
                    b[i] ^= 1 << (next() % 8);
                }
            }
            1 => b.truncate((next() % b.len() as u64) as usize),
            _ => {
                let i = (next() % b.len() as u64) as usize;
                let len = (1 + next() % 64) as usize;
                let end = (i + len).min(b.len());
                b.drain(i..end);
            }
        }
        if sendcheck::check(&b, &settings()).is_ok() {
            opened += 1;
        }
        let _ = sendcheck::copy(&b, &recommended());
        n += 1;
    }
    println!(
        "damaged: {n} damaged cases ({inner} with a damaged part inside an intact container) checked and copied, {opened} still readable, no panic ({:.1} s)",
        t.elapsed().as_secs_f64()
    );
}
