//! piscan against files made by other programs (research/piscan/gen_cases.py:
//! openpyxl, reportlab, pypdf, Info-ZIP, LibreOffice), files built here
//! (Hangul 5.0, an encrypted workbook, the locked ZIP copy), and damaged ones.

use std::path::{Path, PathBuf};

use piscan::lock::{self, LockError, Member};
use piscan::{FileReport, Kind, Settings, Status, Why, scan_file, skip_by_name};

#[allow(dead_code)]
#[path = "../../hwp5read/tests/common/mod.rs"]
mod hwpw;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// The cases folder: `PISCAN_CASES` (a fresh run of gen_cases.py) or the committed one.
fn cases_dir() -> PathBuf {
    std::env::var_os("PISCAN_CASES").map(PathBuf::from).unwrap_or_else(|| root().join("research/piscan/cases"))
}

fn settings(password: Option<&str>) -> Settings {
    Settings { year: 2026, password: password.map(str::to_string), ..Settings::default() }
}

fn read(name: &str) -> Vec<u8> {
    let p = cases_dir().join(name);
    std::fs::read(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

/// Distinct registration numbers (resident and foreigner) at each tier, and other kinds.
fn tally(r: &FileReport) -> (usize, usize, usize) {
    let (rs, rc) = r.kind_counts(Kind::Rrn);
    let (fs, fc) = r.kind_counts(Kind::Frn);
    let (s, c) = r.counts();
    (rs + fs, rc + fc, s + c - rs - fs - rc - fc)
}

struct Row {
    file: String,
    status: String,
    why: String,
    sure: usize,
    check: usize,
    other: usize,
    incomplete: bool,
}

fn manifest() -> Vec<Row> {
    let text = std::fs::read_to_string(cases_dir().join("manifest.tsv")).expect("manifest.tsv");
    text.lines()
        .skip(1)
        .filter(|l| !l.is_empty())
        .map(|l| {
            let f: Vec<&str> = l.split('\t').collect();
            Row {
                file: f[0].to_string(),
                status: f[1].to_string(),
                why: f[2].to_string(),
                sure: f[3].parse().unwrap(),
                check: f[4].parse().unwrap(),
                other: f[5].parse().unwrap(),
                incomplete: f[6] == "1",
            }
        })
        .collect()
}

#[test]
fn cases_match_the_manifest() {
    let rows = manifest();
    assert!(rows.len() >= 29, "{} cases", rows.len());
    let s = settings(None);
    let (mut sure, mut check, mut other, mut unread, mut skipped, mut negatives) = (0, 0, 0, 0, 0, 0);
    let mut bad = Vec::new();
    for row in &rows {
        let bytes = read(&row.file);
        // the page and the command line first look at the name and size
        let r = skip_by_name(&row.file, bytes.len() as u64).unwrap_or_else(|| scan_file(&row.file, &bytes, &s));
        let (rs, rc, ro) = tally(&r);
        let have = (r.status.id(), r.why.map_or("-", Why::id), rs, rc, ro, r.incomplete());
        let want = (row.status.as_str(), row.why.as_str(), row.sure, row.check, row.other, row.incomplete);
        if have != want {
            bad.push(format!("{}: {have:?}, expected {want:?}", row.file));
        }
        // a file the name check passes on is read the same way by content alone
        let by_content = scan_file(&row.file, &bytes, &s);
        if by_content.status != Status::Skipped && by_content != r {
            bad.push(format!("{}: read differently by name and by content", row.file));
        }
        sure += rs;
        check += rc;
        other += ro;
        unread += usize::from(r.status == Status::Unread);
        skipped += usize::from(r.status == Status::Skipped);
        negatives += usize::from(row.status == "read" && !row.incomplete && row.sure + row.check + row.other == 0);
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
    println!(
        "cases: {} files match the manifest: {sure} sure and {check} to-check registration numbers, {other} other values, {unread} not read with the reason, {skipped} skipped; 0 false alarms in {negatives} files without any",
        rows.len()
    );
}

#[test]
fn passwords_open_only_what_they_fit() {
    let pdf = read("15-잠긴.pdf");
    let zip = read("18-암호묶음.zip");
    let r = scan_file("15-잠긴.pdf", &pdf, &settings(Some("1234")));
    assert_eq!((r.status, tally(&r), r.incomplete()), (Status::Read, (2, 0, 0), false), "{r:?}");
    assert!(r.notes.iter().any(|n| n.contains("암호")));
    let r = scan_file("15-잠긴.pdf", &pdf, &settings(Some("12345")));
    assert_eq!((r.status, r.why), (Status::Unread, Some(Why::WrongPassword)));
    let r = scan_file("18-암호묶음.zip", &zip, &settings(Some("1234")));
    assert_eq!((tally(&r), r.incomplete(), r.entries.len()), ((2, 0, 0), false, 2), "{r:?}");
    let r = scan_file("18-암호묶음.zip", &zip, &settings(Some("abcd")));
    assert!(r.entries.iter().all(|(_, e)| e.why == Some(Why::WrongPassword)), "{r:?}");
    // the empty user password of a PDF is tried without asking
    let r = scan_file("14-빈암호.pdf", &read("14-빈암호.pdf"), &settings(None));
    assert_eq!(tally(&r), (2, 0, 0));
    println!(
        "passwords: a locked PDF (AES-256) and a ZipCrypto archive open with 1234 only; a PDF with an empty user password opens without one"
    );
}

fn office_locked(plain: &[u8], pw: &str) -> Vec<u8> {
    let mut rng = lockkit::mac::Rng::new(&[9; 32]).unwrap();
    let e = lockkit::office::encrypt_with(plain, pw, &mut rng, 100).unwrap();
    let mut streams: Vec<(String, Vec<u8>)> =
        vec![("EncryptionInfo".into(), e.info.clone()), ("EncryptedPackage".into(), e.package.clone())];
    streams.extend(e.dataspaces.iter().map(|(p, d)| (p.to_string(), d.clone())));
    cfbkit::write(&streams).unwrap()
}

#[test]
fn encrypted_office_files() {
    let xlsx = office_locked(&read("01-명단.xlsx"), "학교1234");
    let r = scan_file("명단.xlsx", &xlsx, &settings(None));
    assert_eq!((r.status, r.why), (Status::Unread, Some(Why::Locked)), "{r:?}");
    let r = scan_file("명단.xlsx", &xlsx, &settings(Some("학교1234")));
    assert_eq!((r.status, r.format, tally(&r)), (Status::Read, "xlsx", (6, 0, 0)), "{r:?}");
    let r = scan_file("명단.xlsx", &xlsx, &settings(Some("학교")));
    assert_eq!(r.why, Some(Why::WrongPassword));
    let docx = office_locked(&read("11-안내문.docx"), "pw12");
    let r = scan_file("안내문.docx", &docx, &settings(Some("pw12")));
    assert_eq!((r.format, tally(&r)), ("docx", (4, 0, 0)), "{r:?}");
    println!(
        "office: workbooks and documents encrypted with Agile AES-256 open with their password only (Korean and ASCII)"
    );
}

fn hwp(lines: &str, preview: Option<&str>) -> Vec<u8> {
    use hwpw::*;
    let mut w = W::default();
    let all: Vec<&str> = lines.lines().collect();
    for (i, l) in all.iter().enumerate() {
        let last = i + 1 == all.len();
        if l.contains('\t') {
            let rows: Vec<Vec<&str>> = l.split('|').map(|r| r.split('\t').collect()).collect();
            let cells: Vec<C> = rows
                .iter()
                .enumerate()
                .flat_map(|(r, row)| {
                    row.iter().enumerate().map(move |(k, t)| c(r as u16, k as u16, &[*t])).collect::<Vec<_>>()
                })
                .collect();
            para(&mut w, 0, &[T::C(11, b"tbl ")], P { last, ..P::default() });
            table(&mut w, 1, rows.len() as u16, rows[0].len() as u16, &cells, None);
        } else if i == 0 {
            para(&mut w, 0, &[T::C(2, b"secd"), T::S(l)], P { last, ..P::default() });
            secd(&mut w, 1, 1);
        } else {
            para(&mut w, 0, &[T::S(l)], P { last, ..P::default() });
        }
    }
    let mut s = streams(&Info::default(), &[w.b], 0, true);
    if let Some(p) = preview {
        s.insert("PrvText".into(), p.encode_utf16().flat_map(u16::to_le_bytes).collect());
    }
    cfb(&s, 9)
}

#[test]
fn hangul_files() {
    let doc = hwp(
        "가정통신문\n보호자 주민등록번호 830512-1234563\n성명\t주민등록번호|김민준\t1001013234567",
        Some("830512-1234563"),
    );
    let r = scan_file("통신문.hwp", &doc, &settings(None));
    assert_eq!((r.status, r.format, tally(&r)), (Status::Read, "hwp", (2, 0, 0)), "{r:?}");
    assert!(r.hits.iter().any(|h| h.place.starts_with("표 1")), "{:?}", r.hits);
    let clean = hwp("회의록\n참석 12명", None);
    assert_eq!(tally(&scan_file("회의록.hwp", &clean, &settings(None))), (0, 0, 0));
    // damaged: cut short
    let r = scan_file("통신문.hwp", &doc[..doc.len() / 2], &settings(None));
    assert_eq!(r.status, Status::Unread, "{r:?}");
    println!(
        "hwp: Hangul 5.0 paragraphs, a table under 주민등록번호 and the preview text read; a cut file is reported"
    );
}

#[test]
fn locked_copy_round_trip() {
    let csv = "이름,주민등록번호\n김민준,900101-1234568\n이서연,020304-4123456\n".as_bytes();
    let files = [
        Member { name: "2024/명단.csv", data: csv, mtime: Some(1_767_225_600) },
        Member { name: "../보관/메모.txt", data: b"no personal data here", mtime: None },
        Member { name: "2024/명단.csv", data: b"second file of the same name", mtime: None },
    ];
    let seed = [7u8; 64];
    let z = lock::lock(&files, "pa55word", &seed).unwrap();
    assert_eq!(z, lock::lock(&files, "pa55word", &seed).unwrap(), "same seed, same bytes");
    assert_ne!(z, lock::lock(&files, "pa55word", &[8u8; 64]).unwrap());
    let a = zipkit::read::Archive::open(&z[..]).unwrap();
    let names: Vec<String> = a.entries.iter().map(|e| String::from_utf8_lossy(&e.name).into_owned()).collect();
    assert_eq!(names, ["2024/명단.csv", "보관/메모.txt", "2024/명단 (2).csv"]);
    assert!(a.entries.iter().all(|e| e.is_encrypted() && e.method == 99));
    let r = scan_file("사본.zip", &z, &settings(None));
    assert!(r.entries.iter().all(|(_, e)| e.why == Some(Why::Locked)) && r.incomplete(), "{r:?}");
    let r = scan_file("사본.zip", &z, &settings(Some("pa55word")));
    assert_eq!((tally(&r), r.incomplete()), ((2, 0, 0), false), "{r:?}");
    let r = scan_file("사본.zip", &z, &settings(Some("pa55wore")));
    assert!(r.entries.iter().all(|(_, e)| e.why == Some(Why::WrongPassword)), "{r:?}");
    assert_eq!(lock::lock(&files, "abc", &seed), Err(LockError::ShortPassword));
    assert_eq!(lock::lock(&[], "pa55word", &seed), Err(LockError::NoFiles));
    assert_eq!(lock::lock(&files, "pa55word", &[1; 8]), Err(LockError::BadSeed));
    println!(
        "lock: AES-256 copies are deterministic per seed, keep safe distinct names, and reopen with the password only"
    );
}

#[test]
fn times_in_the_locked_copy() {
    // 2026-03-02 09:15:30 in Korea, 00:15:30 UTC. A ZIP time has no zone: programs show it as
    // it stands, so it is Korean time; the extra field holds the moment itself.
    let t = 1_772_410_530;
    let m = [
        Member { name: "명단.csv", data: b"x", mtime: Some(t) },
        Member { name: "모름.csv", data: b"x", mtime: None },
        Member { name: "옛날.csv", data: b"x", mtime: Some(0) },
    ];
    let z = lock::lock(&m, "pa55word", &[7; 64]).unwrap();
    let a = zipkit::read::Archive::open(&z[..]).unwrap();
    let e = &a.entries[0];
    assert_eq!((e.dos_date, e.dos_time), ((46 << 9) | (3 << 5) | 2, (9 << 11) | (15 << 5) | 15));
    assert_eq!(e.mtime_unix(), Some(t as u32));
    assert_eq!((a.entries[1].dos_date, a.entries[1].dos_time), (0x21, 0), "1980-01-01 when unknown");
    assert_eq!((a.entries[2].dos_date, a.entries[2].dos_time), (0x21, 0));
}

#[test]
fn result_workbook_holds_no_personal_data() {
    let s = settings(None);
    let mut records = String::new();
    let (mut n, mut files) = (0, 0);
    for row in manifest() {
        files += 1;
        let r = scan_file(&row.file, &read(&row.file), &s);
        records.push_str(&piscan::out::record(&row.file, &r));
        records.push('\n');
        n += 1 + r.entries.len();
    }
    let book = piscan::xlsx::workbook(&records).unwrap();
    assert_eq!(book, piscan::xlsx::workbook(&records).unwrap(), "same records, same bytes");
    let rows = piscan::xlsx::rows(&records).unwrap();
    assert_eq!(rows[0], piscan::xlsx::HEADER);
    assert_eq!(rows.len(), 1 + n);
    let back =
        scan_file("결과.xlsx", &book, &Settings { kinds: piscan::kinds_of(&[Kind::Rrn, Kind::Frn, Kind::Card]), ..s });
    assert_eq!((back.status, back.counts()), (Status::Read, (0, 0)), "{:?}", back.hits);
    println!(
        "workbook: {} rows for {files} files and {} archive members, values masked (piscan finds nothing in it), same bytes twice",
        rows.len(),
        n - files
    );
}

#[test]
fn names_that_are_not_read() {
    for (name, size, why) in [
        ("사진.JPG", 10, Some(Why::Image)),
        ("a/b/영상.mp4", 10, Some(Why::NotDocument)),
        ("큰파일.xlsx", piscan::MAX_FILE + 1, Some(Why::TooBig)),
        ("명단.xlsx", 10, None),
        (".bashrc", 10, None),
        ("확장자없음", 10, None),
    ] {
        assert_eq!(skip_by_name(name, size).and_then(|r| r.why), why, "{name}");
    }
}

#[test]
fn damaged_files_never_panic() {
    let rows = manifest();
    let mut inputs: Vec<(String, Vec<u8>)> = rows.iter().map(|r| (r.file.clone(), read(&r.file))).collect();
    inputs.push(("통신문.hwp".into(), hwp("보호자 830512-1234563", Some("x"))));
    inputs.push(("잠긴.xlsx".into(), office_locked(&read("01-명단.xlsx"), "1234")));
    let m = [Member { name: "a.csv", data: b"900101-1234568", mtime: None }];
    inputs.push(("사본.zip".into(), lock::lock(&m, "1234", &[3; 64]).unwrap()));
    let s = settings(Some("1234"));
    let mut x: u64 = 0x9E37_79B9_7F4A_7C15;
    let mut next = || {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        x
    };
    let mut runs = 0;
    let mut failed = Vec::new();
    for (name, b) in &inputs {
        let mut variants: Vec<Vec<u8>> = Vec::new();
        for k in 1..=12 {
            variants.push(b[..b.len() * k / 13].to_vec());
        }
        for _ in 0..40 {
            let mut v = b.clone();
            if !v.is_empty() {
                for _ in 0..1 + next() % 4 {
                    let i = (next() % v.len() as u64) as usize;
                    v[i] ^= 1 << (next() % 8);
                }
            }
            variants.push(v);
        }
        for v in variants {
            runs += 1;
            if std::panic::catch_unwind(|| scan_file(name, &v, &s)).is_err() {
                failed.push(format!("{name} ({} bytes)", v.len()));
            }
        }
    }
    assert!(failed.is_empty(), "panics: {}", failed.join(", "));
    println!("damaged: {runs} cut or bit-flipped files read without a panic");
}
