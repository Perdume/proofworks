//! Zip: open libarchive's WinZip AES archives (made by WinZip/7-Zip) and
//! Info-ZIP ZipCrypto archives, known answers from an independent Python
//! implementation, lock-and-reopen, tamper detection, mutated input. With
//! LOCKKIT_DUMP=<dir> complete AES zips this engine wrote go there for
//! research/lockkit/zip_oracle.py check.

use lockkit::Error;
use lockkit::hash::{Digest, Sha256};
use lockkit::mac::Rng;
use lockkit::zipaes::{self, AesExtra};
use std::path::PathBuf;
use zipkit::read::Archive;

fn data(p: &str) -> PathBuf {
    PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/")).join(p)
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn h(s: &str) -> Vec<u8> {
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
        .collect()
}

fn inflate(method: u16, d: Vec<u8>) -> Vec<u8> {
    match method {
        0 => d,
        8 => zipkit::inflate::inflate(&d, 1 << 24).unwrap(),
        m => panic!("method {m}"),
    }
}

#[test]
fn fixtures_libarchive_and_infozip() {
    let facts = std::fs::read_to_string(data("zip/facts.tsv")).unwrap();
    let (mut aes, mut zc) = (0, 0);
    for line in facts.lines().filter(|l| !l.starts_with('#')) {
        let f: Vec<&str> = line.split('\t').collect();
        let (file, name, pw, size, sha) = (f[0], f[1], f[2], f[3], f[4]);
        let z = std::fs::read(data(&format!("zip/{file}"))).unwrap();
        let a = Archive::open(&z[..]).unwrap();
        let e = &a.entries[a.find(name.as_bytes()).unwrap()];
        assert!(e.is_encrypted());
        let raw = a.raw(&z[..], e).unwrap();
        let plain = if e.method == zipaes::METHOD_AES {
            let x = zipaes::parse_extra(&e.extra).unwrap();
            assert_eq!(zipaes::parse_extra(&e.local_extra), Some(x));
            let (m, d) = zipaes::decrypt(&raw, &e.extra, pw.as_bytes()).unwrap();
            assert_eq!(m, x.method);
            for wrong in ["", "Password", "passwort", "password "] {
                let r = zipaes::decrypt(&raw, &e.extra, wrong.as_bytes());
                assert!(
                    matches!(r, Err(Error::WrongPassword) | Err(Error::Integrity)),
                    "{file} {wrong:?}"
                );
            }
            aes += 1;
            inflate(m, d)
        } else {
            let check = if e.has_descriptor() {
                (e.dos_time >> 8) as u8
            } else {
                (e.crc32 >> 24) as u8
            };
            let d = zipaes::zipcrypto_decrypt(&raw, check, pw.as_bytes()).unwrap();
            // One wrong password in 256 passes the check byte; CRC-32 catches it after inflating.
            let mut refused = 0;
            for wrong in ["", "Password", "passwort", "password ", "x", "12345"] {
                match zipaes::zipcrypto_decrypt(&raw, check, wrong.as_bytes()) {
                    Err(Error::WrongPassword) => refused += 1,
                    Ok(d) => assert!(
                        zipkit::inflate::inflate(&d, 1 << 24)
                            .map_or(true, |p| zipkit::crc32::crc32(&p) != e.crc32)
                    ),
                    Err(other) => panic!("{other:?}"),
                }
            }
            assert!(refused >= 5);
            zc += 1;
            let p = inflate(e.method, d);
            assert_eq!(zipkit::crc32::crc32(&p), e.crc32);
            p
        };
        assert_eq!(plain.len().to_string(), size, "{file} {name}");
        assert_eq!(hex(&Sha256::digest(&[&plain])), sha, "{file} {name}");
    }
    println!(
        "zip fixtures: {aes} WinZip AES entries (libarchive: AES-128/256, deflate/stored, 1.4 MB) and {zc} Info-ZIP ZipCrypto entries opened, SHA-256 equal, wrong passwords refused"
    );
}

#[test]
fn known_answers_from_python() {
    // Fixed salts; expected bytes from hashlib PBKDF2 + hmac + cryptography AES (see research/lockkit/README.md).
    let cases = [
        (
            1u8,
            "393030313031",
            "68656c6c6f2c2041452d32".to_string(),
            "0102030405060708b80880a08074d260b3e4b44b6053e2f00c5785a063badc",
        ),
        (
            2,
            "ebb984ebb080ebb288ed98b8",
            hex(&(0..40u8).collect::<Vec<_>>()),
            "0102030405060708090a0b0c144bf7d5be8b1d6d661c10a4c0a50e7fb38061425154e1772db3fec32b09df2b8c7506cff0a6d9d8331898d89564be325f26e600",
        ),
        (
            3,
            "70617373776f7264",
            hex(&[b'x'; 100]),
            "0102030405060708090a0b0c0d0e0f104738071954c45db4f19c685486a577aa434250e3e7912cde88e7765a552f71f576833dcdf2cf045ef19eeea923d65c8b7cf61f274dfc2e50cd04516a225df5311f7641802a2ff63531072461fe71e6e1f8813b1a5997224753004bb42cbea78d1de1dca21bf2575d85aa72e1f729c3e9",
        ),
    ];
    for (strength, pw, plain, want) in cases {
        let salt: Vec<u8> = (1..=4 + 4 * strength).collect();
        let (raw, extra) =
            zipaes::encrypt_with_salt(&h(&plain), 0, strength, &h(pw), &salt).unwrap();
        assert_eq!(hex(&raw), want, "strength {strength}");
        assert_eq!(hex(&extra), format!("0199070002004145{strength:02x}0000"));
        assert_eq!(
            zipaes::decrypt(&raw, &extra, &h(pw)).unwrap(),
            (0, h(&plain))
        );
    }
    println!(
        "zip known answers: 3 AES-128/192/256 entries byte-equal to the Python implementation (salt, verifier, AES-CTR, HMAC-SHA1)"
    );
}

/// (name, stored bytes, real method, extra field, uncompressed size)
type AesEntry<'a> = (&'a str, Vec<u8>, u16, Vec<u8>, u64);

/// A complete zip of AES entries, the way a product would write one.
fn aes_zip(entries: &[AesEntry]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut cd = Vec::new();
    let p16 = |v: &mut Vec<u8>, x: u16| v.extend_from_slice(&x.to_le_bytes());
    let p32 = |v: &mut Vec<u8>, x: u32| v.extend_from_slice(&x.to_le_bytes());
    for (name, raw, _method, extra, usize_) in entries {
        let off = out.len() as u32;
        let flags = 1u16 | 0x800;
        for (v, central) in [(&mut out, false), (&mut cd, true)] {
            p32(v, if central { 0x02014b50 } else { 0x04034b50 });
            if central {
                p16(v, 0x033f);
            }
            p16(v, 51);
            p16(v, flags);
            p16(v, 99);
            p16(v, 0);
            p16(v, 0x21);
            p32(v, 0);
            p32(v, raw.len() as u32);
            p32(v, *usize_ as u32);
            p16(v, name.len() as u16);
            p16(v, extra.len() as u16);
            if central {
                p16(v, 0);
                p16(v, 0);
                p16(v, 0);
                p32(v, 0o100644 << 16);
                p32(v, off);
            }
            v.extend_from_slice(name.as_bytes());
            v.extend_from_slice(extra);
            if !central {
                v.extend_from_slice(raw);
            }
        }
    }
    let cd_off = out.len() as u32;
    out.extend_from_slice(&cd);
    p32(&mut out, 0x06054b50);
    p32(&mut out, 0);
    p16(&mut out, entries.len() as u16);
    p16(&mut out, entries.len() as u16);
    p32(&mut out, cd.len() as u32);
    p32(&mut out, cd_off);
    p16(&mut out, 0);
    out
}

#[test]
fn lock_and_reopen() {
    let mut rng = Rng::new(b"lockkit zip test seed of 32 bytes!").unwrap();
    let dump = std::env::var_os("LOCKKIT_DUMP").map(PathBuf::from);
    let readme = {
        let z = std::fs::read(data("zip/libarchive-aes256-stored.zip")).unwrap();
        let a = Archive::open(&z[..]).unwrap();
        zipaes::decrypt(
            &a.raw(&z[..], &a.entries[0]).unwrap(),
            &a.entries[0].extra,
            b"password",
        )
        .unwrap()
        .1
    };
    let mut n = 0;
    for (zi, (pw, strength)) in [("900101", 3u8), ("비밀번호", 1), ("p@ss w0rd", 2)]
        .iter()
        .enumerate()
    {
        let files: Vec<(String, Vec<u8>)> = vec![
            ("README".into(), readme.clone()),
            (
                "급여명세서/2026-03.csv".into(),
                "이름,지급액\n홍길동,3000000\n".repeat(200).into_bytes(),
            ),
            ("empty.txt".into(), Vec::new()),
            ("random.bin".into(), rng.bytes(5000 + zi)),
        ];
        let mut entries = Vec::new();
        for (name, plain) in &files {
            let deflate = name.ends_with(".csv") || name == "README";
            let (method, body) = if deflate {
                (8, zipkit::deflate::deflate(plain, 6))
            } else {
                (0, plain.clone())
            };
            let (raw, extra) =
                zipaes::encrypt(&body, method, *strength, pw.as_bytes(), &mut rng).unwrap();
            assert_eq!(raw.len(), body.len() + 4 + 4 * *strength as usize + 2 + 10);
            assert_eq!(
                zipaes::parse_extra(&extra),
                Some(AesExtra {
                    version: 2,
                    strength: *strength,
                    method
                })
            );
            let (m, d) = zipaes::decrypt(&raw, &extra, pw.as_bytes()).unwrap();
            assert_eq!(inflate(m, d), *plain);
            // Changing any one byte is caught: salt/verifier -> wrong password, data/HMAC -> integrity.
            for pos in [0, raw.len() / 2, raw.len() - 1] {
                let mut t = raw.clone();
                t[pos] ^= 1;
                assert!(
                    zipaes::decrypt(&t, &extra, pw.as_bytes()).is_err(),
                    "{name} byte {pos}"
                );
            }
            entries.push((name.as_str(), raw, method, extra, plain.len() as u64));
            n += 1;
        }
        let zip = aes_zip(&entries);
        // zipkit reads it back as a well-formed archive.
        let a = Archive::open(&zip[..]).unwrap();
        for (e, (name, plain)) in a.entries.iter().zip(&files) {
            assert_eq!(e.name, name.as_bytes());
            let (m, d) =
                zipaes::decrypt(&a.raw(&zip[..], e).unwrap(), &e.extra, pw.as_bytes()).unwrap();
            assert_eq!(inflate(m, d), *plain);
        }
        if let Some(d) = &dump {
            std::fs::create_dir_all(d).unwrap();
            let f = format!("engine-aes-{zi}.zip");
            std::fs::write(d.join(&f), &zip).unwrap();
            std::fs::write(d.join(format!("{f}.pw")), pw).unwrap();
            for (name, plain) in &files {
                std::fs::write(
                    d.join(format!("{f}.{}.plain", name.replace('/', "%2F"))),
                    plain,
                )
                .unwrap();
            }
        }
    }
    assert_eq!(
        zipaes::encrypt(b"x", 0, 4, b"pw", &mut rng)
            .unwrap_err()
            .code(),
        "usage"
    );
    assert_eq!(
        zipaes::encrypt(b"x", 0, 3, b"", &mut rng)
            .unwrap_err()
            .code(),
        "usage"
    );
    println!(
        "zip lock: {n} entries in 3 archives (AES-128/192/256, stored and deflate, Korean names and passwords) reopened by lockkit and zipkit, one-byte changes refused"
    );
}

#[test]
fn mutated_input_never_panics() {
    let z = std::fs::read(data("zip/libarchive-aes128.zip")).unwrap();
    let a = Archive::open(&z[..]).unwrap();
    let raw0 = a.raw(&z[..], &a.entries[0]).unwrap();
    let extra0 = a.entries[0].extra.clone();
    let mut seed = 0x9E3779B97F4A7C15u64;
    let mut next = || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed
    };
    for i in 0..4000 {
        let (mut raw, mut extra) = (raw0.clone(), extra0.clone());
        let t = if i % 3 == 0 { &mut extra } else { &mut raw };
        if !t.is_empty() {
            let pos = next() as usize % t.len();
            match next() % 3 {
                0 => t[pos] ^= 1 << (next() % 8),
                1 => t.truncate(pos),
                _ => t[pos] = next() as u8,
            }
        }
        let _ = zipaes::decrypt(&raw, &extra, b"password");
        let _ = zipaes::zipcrypto_decrypt(&raw, next() as u8, b"password");
    }
    println!("zip robustness: 4,000 mutated AES entries and extra fields, no panic");
}
