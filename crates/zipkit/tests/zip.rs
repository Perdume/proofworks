//! Reader, writer and name-only rewriter.
//!
//! - fixtures: archives from Python zipfile, Info-ZIP, Java, Go and hand-built
//!   macOS / Korean Windows / Unicode Path / self-extractor shapes
//!   (research/zipkit/make_fixtures.py); names, CRCs and sizes must equal what
//!   Python's zipfile recorded, every entry must extract with a good CRC, and a
//!   rename-everything rewrite must keep every data byte.
//! - writer and rewriter outputs are dumped (ZIPKIT_ZIPDUMP=<dir>) for
//!   research/zipkit/check_zips.py, which reads them with Python zipfile and
//!   Info-ZIP unzip.
//! - robustness: 200,000 mutated archives through open, extract and rewrite.
use zipkit::Error;
use zipkit::read::{Archive, Limits};
use zipkit::rewrite::{Edit, Host, RewriteOptions, rewrite};
use zipkit::write::{FileOptions, Method, Writer};

mod common;
use common::Rng;

fn unhex(s: &str) -> Vec<u8> {
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
        .collect()
}

fn dump(name: &str, zip: &[u8], expect: &[(Vec<u8>, bool, Vec<u8>)]) {
    let Ok(dir) = std::env::var("ZIPKIT_ZIPDUMP") else {
        return;
    };
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(format!("{dir}/{name}.zip"), zip).unwrap();
    // expected listing: utf8-flag, name hex, crc of contents
    let mut t = String::new();
    for (n, utf8, data) in expect {
        let h: String = n.iter().map(|b| format!("{b:02x}")).collect();
        t.push_str(&format!(
            "{}\t{h}\t{:08x}\t{}\n",
            *utf8 as u8,
            zipkit::crc32::crc32(data),
            data.len()
        ));
    }
    std::fs::write(format!("{dir}/{name}.tsv"), t).unwrap();
}

/// Data bytes of every entry, raw (as stored).
fn raws(zip: &[u8], a: &Archive) -> Vec<Vec<u8>> {
    a.entries.iter().map(|e| a.raw(zip, e).unwrap()).collect()
}

#[test]
fn fixtures_from_real_writers() {
    let tsv = std::fs::read_to_string("tests/data/fixtures/fixtures.tsv").unwrap();
    let mut by_file: std::collections::BTreeMap<String, Vec<Vec<&str>>> = Default::default();
    for l in tsv.lines().filter(|l| !l.starts_with('#')) {
        let f: Vec<&str> = l.split('\t').collect();
        by_file.entry(f[0].to_string()).or_default().push(f);
    }
    let mut entries = 0;
    for (file, rows) in &by_file {
        let zip = std::fs::read(format!("tests/data/fixtures/{file}")).unwrap();
        let a = Archive::open(&zip[..]).unwrap_or_else(|e| panic!("{file}: {e}"));
        assert_eq!(a.entries.len(), rows.len(), "{file}");
        for (e, r) in a.entries.iter().zip(rows) {
            assert_eq!(format!("{:04x}", e.flags), r[2], "{file} flags");
            assert_eq!(e.method.to_string(), r[3], "{file} method");
            assert_eq!(format!("{:08x}", e.crc32), r[4], "{file} crc");
            assert_eq!(e.uncompressed_size.to_string(), r[5], "{file} size");
            assert_eq!(e.name, unhex(r[6]), "{file} name");
            a.extract(&zip[..], e, 1 << 20)
                .unwrap_or_else(|err| panic!("{file} {}: {err}", r[1]));
            entries += 1;
        }
        // rename everything (prefix "x/"; UTF-8 flag when the bytes are UTF-8)
        let edits: Vec<Edit> = a
            .entries
            .iter()
            .map(|e| Edit::Rename {
                name: [b"x/".as_slice(), &e.name].concat(),
                utf8: std::str::from_utf8(&e.name).is_ok(),
            })
            .collect();
        let opt = RewriteOptions {
            host: Host::Unix,
            ..RewriteOptions::default()
        };
        let out = rewrite(&a, &edits, &opt)
            .unwrap()
            .assemble(&zip[..])
            .unwrap();
        let b = Archive::open(&out[..]).unwrap();
        assert_eq!(raws(&zip, &a), raws(&out, &b), "{file}: data bytes changed");
        assert!(
            b.entries
                .iter()
                .all(|e| e.host() != 0 && e.external_attr >> 16 != 0),
            "{file}: host not relabelled"
        );
        let plain = rewrite(&a, &edits, &RewriteOptions::default())
            .unwrap()
            .assemble(&zip[..])
            .unwrap();
        let c = Archive::open(&plain[..]).unwrap();
        for (x, y) in a.entries.iter().zip(&c.entries) {
            assert_eq!(
                (x.version_made_by, x.external_attr),
                (y.version_made_by, y.external_attr)
            );
        }
        for (x, y) in a.entries.iter().zip(&b.entries) {
            assert_eq!(y.name, [b"x/".as_slice(), &x.name].concat());
            assert_eq!(y.utf8_flag(), std::str::from_utf8(&y.name).is_ok());
            assert_eq!(y.local_name, y.name);
            assert_eq!(y.unicode_path(), None, "stale Unicode Path kept");
            assert_eq!(
                b.extract(&out[..], y, 1 << 20).unwrap(),
                a.extract(&zip[..], x, 1 << 20).unwrap()
            );
        }
        assert_eq!(b.prefix, 0);
        let expect: Vec<_> = b
            .entries
            .iter()
            .map(|e| {
                (
                    e.name.clone(),
                    e.utf8_flag(),
                    b.extract(&out[..], e, 1 << 20).unwrap(),
                )
            })
            .collect();
        dump(
            &format!("rewrite-{}", file.trim_end_matches(".zip")),
            &out,
            &expect,
        );
    }
    println!(
        "fixtures: {} archives from 6 writers, {entries} entries read as Python zipfile reads them, CRC ok, rename-all rewrite keeps every data byte",
        by_file.len()
    );
}

#[test]
fn shapes_the_fixtures_name() {
    let fx = |f: &str| std::fs::read(format!("tests/data/fixtures/{f}")).unwrap();
    let z = fx("sfx-prefix.zip");
    let a = Archive::open(&z[..]).unwrap();
    assert_eq!(a.prefix, 1000);
    let z = fx("unicode-path.zip");
    let a = Archive::open(&z[..]).unwrap();
    assert_eq!(
        a.entries[0].unicode_path(),
        Some("보고서/2026년 매출 정리.xlsx".as_bytes())
    );
    let z = fx("python-zip64.zip");
    assert!(
        Archive::open(&z[..])
            .unwrap()
            .entries
            .iter()
            .all(|e| e.local_extra.starts_with(&[1, 0]))
    );
    let z = fx("mac-finder.zip");
    let a = Archive::open(&z[..]).unwrap();
    assert!(
        a.entries
            .iter()
            .all(|e| e.has_descriptor() && e.descriptor_len == 16)
    );
    let z = fx("descriptor-nosig.zip");
    let a = Archive::open(&z[..]).unwrap();
    assert!(a.entries.iter().all(|e| e.descriptor_len == 12));
    let z = fx("python-stream.zip");
    assert_eq!(
        Archive::open(&z[..]).unwrap().comment,
        "압축 설명".as_bytes()
    );
}

fn sample_files(r: &mut Rng) -> Vec<(Vec<u8>, Vec<u8>)> {
    let names = [
        "보고서/2026년 매출 정리.xlsx",
        "사진/가족 여행 🍊.jpg",
        "readme.txt",
        "깊은/폴더/구조/파일.hwp",
        "빈파일.txt",
    ];
    names
        .iter()
        .map(|n| {
            let d = if n.starts_with("빈") {
                Vec::new()
            } else {
                common::sample(r, 50_000)
            };
            (n.as_bytes().to_vec(), d)
        })
        .collect()
}

#[test]
fn writer_roundtrip_and_dump() {
    let mut r = Rng(5);
    for (k, (method, z64)) in [
        (Method::Auto(6), false),
        (Method::Stored, false),
        (Method::Deflate(9), true),
        (Method::Deflate(1), false),
    ]
    .into_iter()
    .enumerate()
    {
        let files = sample_files(&mut r);
        let mut w = Writer::new();
        w.force_zip64 = z64;
        let opt = FileOptions {
            method,
            mtime: Some(1_767_225_600),
            ..FileOptions::default()
        };
        w.add_dir("보고서".as_bytes(), &opt).unwrap();
        for (n, d) in &files {
            w.add_file(n, d, &opt).unwrap();
        }
        let zip = w.finish("설명".as_bytes());
        let a = Archive::open(&zip[..]).unwrap();
        assert_eq!(a.zip64, z64);
        assert_eq!(a.comment, "설명".as_bytes());
        assert!(a.entries[0].is_dir());
        for (e, (n, d)) in a.entries[1..].iter().zip(&files) {
            assert_eq!(&e.name, n);
            assert!(e.utf8_flag());
            assert_eq!(e.mtime_unix(), Some(1_767_225_600));
            assert_eq!(&a.extract(&zip[..], e, 1 << 20).unwrap(), d);
        }
        let mut expect = vec![(
            b"\xeb\xb3\xb4\xea\xb3\xa0\xec\x84\x9c/".to_vec(),
            true,
            Vec::new(),
        )];
        expect.extend(files.iter().map(|(n, d)| (n.clone(), true, d.clone())));
        dump(&format!("writer-{k}"), &zip, &expect);
    }
}

#[test]
fn rewrite_drop_keep_and_flags() {
    let mut r = Rng(9);
    let files = sample_files(&mut r);
    let mut w = Writer::new();
    for (n, d) in &files {
        w.add_file(n, d, &FileOptions::default()).unwrap();
    }
    let zip = w.finish(b"c");
    let a = Archive::open(&zip[..]).unwrap();
    let edits = vec![
        Edit::Keep,
        Edit::Drop,
        Edit::Rename {
            name: b"plain.txt".to_vec(),
            utf8: false,
        },
        Edit::Rename {
            name: "새 이름.hwp".as_bytes().to_vec(),
            utf8: true,
        },
        Edit::Keep,
    ];
    let plan = rewrite(
        &a,
        &edits,
        &RewriteOptions {
            comment: Some(b"new".to_vec()),
            force_zip64: true,
            host: Host::Keep,
        },
    )
    .unwrap();
    let out = plan.assemble(&zip[..]).unwrap();
    assert_eq!(out.len() as u64, plan.size);
    let b = Archive::open(&out[..]).unwrap();
    assert!(b.zip64);
    assert_eq!(b.comment, b"new");
    let dos = RewriteOptions {
        host: Host::Dos,
        ..RewriteOptions::default()
    };
    let d = rewrite(&a, &edits, &dos)
        .unwrap()
        .assemble(&zip[..])
        .unwrap();
    let d = Archive::open(&d[..]).unwrap();
    assert!(
        d.entries
            .iter()
            .all(|e| e.host() == 0 && e.external_attr >> 16 == 0o100644),
        "Dos host relabel"
    );
    let names: Vec<&[u8]> = b.entries.iter().map(|e| e.name.as_slice()).collect();
    assert_eq!(
        names,
        [
            files[0].0.as_slice(),
            b"plain.txt",
            "새 이름.hwp".as_bytes(),
            files[4].0.as_slice()
        ]
    );
    assert!(!b.entries[1].utf8_flag() && b.entries[2].utf8_flag());
    for (e, i) in b.entries.iter().zip([0usize, 2, 3, 4]) {
        assert_eq!(b.extract(&out[..], e, 1 << 20).unwrap(), files[i].1);
    }
    assert_eq!(
        rewrite(&a, &edits[..2], &RewriteOptions::default()),
        Err(Error::Usage("one edit per entry"))
    );
    let expect = vec![
        (files[0].0.clone(), true, files[0].1.clone()),
        (b"plain.txt".to_vec(), false, files[2].1.clone()),
        ("새 이름.hwp".as_bytes().to_vec(), true, files[3].1.clone()),
        (files[4].0.clone(), true, files[4].1.clone()),
    ];
    dump("rewrite-mixed-zip64", &out, &expect);
}

#[test]
fn hostile_shapes() {
    // two central entries pointing at one local header: refused
    let mut w = Writer::new();
    w.add_file(b"a", &[7u8; 1000], &FileOptions::default())
        .unwrap();
    let zip = w.finish(b"");
    let a = Archive::open(&zip[..]).unwrap();
    let cd = &zip[a.cd_offset as usize..a.cd_offset as usize + a.cd_size as usize];
    let mut bomb = zip[..a.cd_offset as usize].to_vec();
    bomb.extend_from_slice(cd);
    bomb.extend_from_slice(cd);
    bomb.extend_from_slice(b"PK\x05\x06\0\0\0\0\x02\0\x02\0");
    bomb.extend_from_slice(&(2 * cd.len() as u32).to_le_bytes());
    bomb.extend_from_slice(&(a.cd_offset as u32).to_le_bytes());
    bomb.extend_from_slice(&[0, 0]);
    assert_eq!(Archive::open(&bomb[..]), Err(Error::Overlap));
    // more entries claimed than the directory can hold
    let mut lie = zip.clone();
    let n = lie.len();
    lie[n - 12..n - 10].copy_from_slice(&[0xff, 0xff]);
    assert!(Archive::open(&lie[..]).is_err());
    // limits
    let lim = Limits {
        max_entries: 0,
        ..Limits::default()
    };
    assert_eq!(
        Archive::open_with(&zip[..], &lim),
        Err(Error::Limit("more entries than the limit"))
    );
    assert!(matches!(
        a.extract(&zip[..], &a.entries[0], 999),
        Err(Error::Limit(_))
    ));
    // not a zip
    assert_eq!(
        Archive::open(&b"hello world, this is not a zip file"[..]),
        Err(Error::NotZip)
    );
    // trailing bytes after the end record are tolerated and counted
    let mut t = zip.clone();
    t.extend_from_slice(b"junk");
    assert_eq!(Archive::open(&t[..]).unwrap().trailing, 4);
}

#[test]
fn mutated_archives_never_panic() {
    let mut r = Rng(31);
    let mut seeds: Vec<Vec<u8>> = std::fs::read_dir("tests/data/fixtures")
        .unwrap()
        .filter_map(|e| e.ok())
        .filter(|e| e.path().extension().is_some_and(|x| x == "zip"))
        .map(|e| std::fs::read(e.path()).unwrap())
        .collect();
    let mut w = Writer::new();
    w.force_zip64 = true;
    w.add_file(b"z64", b"zip64 everywhere", &FileOptions::default())
        .unwrap();
    seeds.push(w.finish(b""));
    let (mut n, mut opened) = (0, 0);
    let lim = Limits {
        max_entries: 1000,
        max_central_dir: 1 << 20,
    };
    for _ in 0..200_000 {
        let mut z = seeds[r.below(seeds.len() as u64) as usize].clone();
        for _ in 0..1 + r.below(4) {
            let len = z.len() as u64;
            if len == 0 {
                break;
            }
            match r.below(5) {
                0 => {
                    let i = r.below(len) as usize;
                    z[i] ^= 1 << r.below(8);
                }
                1 => {
                    let i = r.below(len) as usize;
                    z[i] = [0, 0xff, 0x7f, 0x80][r.below(4) as usize];
                }
                2 => z.truncate(r.below(len) as usize),
                3 => {
                    let i = r.below(len.saturating_sub(4)) as usize;
                    let v = [0u32, 0xFFFF_FFFF, 0x8000_0000, r.next() as u32][r.below(4) as usize];
                    if i + 4 <= z.len() {
                        z[i..i + 4].copy_from_slice(&v.to_le_bytes());
                    }
                }
                _ => {
                    let i = r.below(len) as usize;
                    z.insert(i, r.next() as u8);
                }
            }
        }
        if let Ok(a) = Archive::open_with(&z[..], &lim) {
            opened += 1;
            for e in &a.entries {
                let _ = a.extract(&z[..], e, 1 << 16);
            }
            let edits: Vec<Edit> = a
                .entries
                .iter()
                .map(|_| Edit::Rename {
                    name: b"n".to_vec(),
                    utf8: true,
                })
                .collect();
            if let Ok(p) = rewrite(&a, &edits, &RewriteOptions::default()) {
                if p.size < 1 << 24 {
                    let _ = p.assemble(&z[..]);
                }
            }
        }
        n += 1;
    }
    println!(
        "zip robustness: {n} mutated archives through open/extract/rewrite, no panic ({opened} still opened)"
    );
}
