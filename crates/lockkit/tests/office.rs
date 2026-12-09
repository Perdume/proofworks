//! Office: open files made by Microsoft Office (via msoffcrypto-tool's test
//! set) and LibreOffice, lock and reopen, refuse wrong passwords and
//! tampered packages, survive mutated input. With LOCKKIT_DUMP=<dir> the
//! files this engine locks are written there for the LibreOffice oracle
//! (research/lockkit/office_oracle.py lo).

#[path = "../src/cfb_min.rs"]
#[allow(dead_code)]
mod cfb_min;

use lockkit::Error;
use lockkit::hash::{Alg, Digest, Sha256};
use lockkit::mac::Rng;
use lockkit::office::{self, Integrity, Scheme};
use std::path::PathBuf;

fn data(p: &str) -> PathBuf {
    PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/")).join(p)
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn streams(file: &[u8]) -> (Vec<u8>, Vec<u8>) {
    let s = cfb_min::read(file).unwrap();
    let get = |n: &str| s.iter().find(|(p, _)| p == n).unwrap().1.clone();
    (get("EncryptionInfo"), get("EncryptedPackage"))
}

fn scheme_name(p: &office::Params) -> String {
    let h = match p.hash {
        Alg::Md5 => "MD5",
        Alg::Sha1 => "SHA1",
        Alg::Sha256 => "SHA256",
        Alg::Sha384 => "SHA384",
        Alg::Sha512 => "SHA512",
    };
    format!("{:?}-{}-{}-{}", p.scheme, p.key_bits, h, p.spin_count)
}

#[test]
fn fixtures_from_office_and_libreoffice() {
    let facts = std::fs::read_to_string(data("office/facts.tsv")).unwrap();
    let mut n = 0;
    for line in facts.lines().filter(|l| !l.starts_with('#')) {
        let f: Vec<&str> = line.split('\t').collect();
        let (name, pw, scheme, sha) = (f[0], f[1], f[2], f[3]);
        let file = std::fs::read(data(&format!("office/{name}"))).unwrap();
        let (info, pkg) = streams(&file);
        let p = office::inspect(&info).unwrap();
        assert_eq!(scheme_name(&p), scheme, "{name}");
        let o = office::open(&info, &pkg, pw).unwrap();
        assert_eq!(hex(&Sha256::digest(&[&o.plain])), sha, "{name}");
        assert_eq!(&o.plain[..2], b"PK");
        let want = if p.scheme == Scheme::Agile {
            Integrity::Ok
        } else {
            Integrity::Missing
        };
        assert_eq!(o.integrity, want, "{name}");
        assert_eq!(office::decrypt(&info, &pkg, pw).unwrap(), o.plain);
        for wrong in ["", "password1234_", "Password1234", "900102"] {
            assert_eq!(
                office::decrypt(&info, &pkg, wrong).unwrap_err(),
                Error::WrongPassword,
                "{name} {wrong:?}"
            );
        }
        n += 1;
    }
    println!(
        "office fixtures: {n} files from Microsoft Office and LibreOffice opened, SHA-256 equal, wrong passwords refused"
    );
}

#[test]
fn lock_and_reopen() {
    let plain = std::fs::read(data("office/lo-plain.xlsx")).unwrap();
    let mut rng = Rng::new(b"lockkit office test seed, 32+ bytes").unwrap();
    let dump = std::env::var_os("LOCKKIT_DUMP").map(PathBuf::from);
    // The default (100,000 rounds) with an ASCII and a Korean password.
    for (pw, file) in [
        ("900101", "engine-agile.xlsx"),
        ("비밀번호123", "engine-agile-ko.xlsx"),
    ] {
        let e = office::encrypt(&plain, pw, &mut rng).unwrap();
        let p = office::inspect(&e.info).unwrap();
        assert_eq!(
            (p.scheme, p.key_bits, p.hash, p.spin_count, p.has_integrity),
            (Scheme::Agile, 256, Alg::Sha512, 100_000, true)
        );
        let o = office::open(&e.info, &e.package, pw).unwrap();
        assert_eq!(
            (o.plain.as_slice(), o.integrity),
            (plain.as_slice(), Integrity::Ok)
        );
        assert_eq!(
            office::decrypt(&e.info, &e.package, "900100").unwrap_err(),
            Error::WrongPassword
        );
        // Wrapped in a Compound File and read back.
        let mut list: Vec<(&str, &[u8])> = vec![
            ("EncryptionInfo", &e.info),
            ("EncryptedPackage", &e.package),
        ];
        for (path, b) in &e.dataspaces {
            list.push((path, b));
        }
        let cfb = cfb_min::write(&list);
        let (i2, p2) = streams(&cfb);
        assert_eq!((i2, p2), (e.info.clone(), e.package.clone()));
        let names: Vec<String> = cfb_min::read(&cfb)
            .unwrap()
            .into_iter()
            .map(|s| s.0)
            .collect();
        assert_eq!(names.len(), 6, "{names:?}");
        if let Some(d) = &dump {
            std::fs::create_dir_all(d).unwrap();
            std::fs::write(d.join(file), &cfb).unwrap();
            std::fs::write(d.join(format!("{file}.pw")), pw).unwrap();
        }
    }
    // Many sizes around the 4096-byte segment and 16-byte block edges, fewer rounds.
    let mut sizes: Vec<usize> = vec![0, 1, 15, 16, 17, 4095, 4096, 4097, 8191, 8192, 8193, 20000];
    sizes.extend((1..40).map(|i| i * 997));
    for n in sizes {
        let p: Vec<u8> = (0..n).map(|i| (i * 31 + n) as u8).collect();
        let e = office::encrypt_with(&p, "pw", &mut rng, 10).unwrap();
        assert_eq!(e.package.len(), 8 + n.div_ceil(16) * 16);
        assert_eq!(
            office::decrypt(&e.info, &e.package, "pw").unwrap(),
            p,
            "size {n}"
        );
    }
    assert_eq!(
        office::encrypt(&plain, "", &mut rng).unwrap_err().code(),
        "usage"
    );
    println!(
        "office lock: Agile AES-256/SHA-512/100,000 with HMAC reopened (ASCII and Korean passwords), 51 sizes round-trip, Compound File round-trip"
    );
}

#[test]
fn tampering_is_caught() {
    let mut rng = Rng::new(&[5; 32]).unwrap();
    let plain: Vec<u8> = (0..10000u32).map(|i| (i % 251) as u8).collect();
    let e = office::encrypt_with(&plain, "secret", &mut rng, 50).unwrap();
    // Any changed byte of the package (size field or ciphertext) breaks the HMAC.
    let mut caught = 0;
    for pos in (0..e.package.len()).step_by(97) {
        let mut p = e.package.clone();
        p[pos] ^= 0x40;
        match office::decrypt(&e.info, &p, "secret") {
            Err(Error::Integrity) | Err(Error::Malformed(_)) => caught += 1,
            other => panic!("byte {pos}: {other:?}"),
        }
        let o = office::open(&e.info, &p, "secret");
        assert!(o.is_err() || o.unwrap().integrity == Integrity::Mismatch);
    }
    println!("office tampering: {caught} changed packages refused (HMAC-SHA-512)");
}

#[test]
fn dataspaces_match_reference_bytes() {
    // The four streams as msoffcrypto-tool writes them (its DefaultContent
    // constants, made independently from MS-OFFCRYPTO §2.1).
    let ds = office::dataspaces();
    let get = |n: &str| hex(&ds.iter().find(|(p, _)| p.ends_with(n)).unwrap().1);
    assert_eq!(
        get("/Version"),
        "3c0000004d006900630072006f0073006f00660074002e0043006f006e007400610069006e00650072002e004400610074006100530070006100630065007300010000000100000001000000"
    );
    assert_eq!(
        get("/DataSpaceMap"),
        "08000000010000006800000001000000000000002000000045006e0063007200790070007400650064005000610063006b00610067006500320000005300740072006f006e00670045006e006300720079007000740069006f006e004400610074006100530070006100630065000000"
    );
    assert_eq!(
        get("/StrongEncryptionDataSpace"),
        "0800000001000000320000005300740072006f006e00670045006e006300720079007000740069006f006e005400720061006e00730066006f0072006d000000"
    );
    assert_eq!(
        get("/\u{6}Primary"),
        "58000000010000004c0000007b00460046003900410033004600300033002d0035003600450046002d0034003600310033002d0042004400440035002d003500410034003100430031004400300037003200340036007d004e0000004d006900630072006f0073006f00660074002e0043006f006e007400610069006e00650072002e0045006e006300720079007000740069006f006e005400720061006e00730066006f0072006d00000001000000010000000100000000000000000000000000000004000000"
    );
    println!("office dataspaces: the four \\x06DataSpaces streams match the reference bytes");
}

#[test]
fn mutated_input_never_panics() {
    let mut rng = Rng::new(&[6; 32]).unwrap();
    let e = office::encrypt_with(b"PK\x03\x04 tiny package", "pw", &mut rng, 1).unwrap();
    let std_file = std::fs::read(data("office/mso-standard.docx")).unwrap();
    let (sinfo, spkg) = streams(&std_file);
    let mut seed = 0x2545F4914F6CDD1Du64;
    let mut next = || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed
    };
    let mut runs = 0;
    for round in 0..20000 {
        let agile = round % 2 == 0;
        let (mut info, mut pkg) = if agile {
            (e.info.clone(), e.package.clone())
        } else {
            (sinfo.clone(), spkg.clone())
        };
        for _ in 0..1 + next() % 4 {
            let target = if next() % 2 == 0 { &mut info } else { &mut pkg };
            if target.is_empty() {
                continue;
            }
            let pos = (next() as usize) % target.len();
            match next() % 3 {
                0 => target[pos] ^= 1 << (next() % 8),
                1 => target.truncate(pos),
                _ => target[pos] = b"0123456789\"<>=/ "[(next() % 16) as usize],
            }
        }
        // Only open what stays cheap: the key stretch is the format's cost, not a bug.
        if let Ok(p) = office::inspect(&info) {
            if p.spin_count > 1000 && p.scheme == Scheme::Agile {
                continue;
            }
            if p.scheme == Scheme::Standard && round % 50 != 1 {
                continue;
            }
        }
        let _ = office::open(&info, &pkg, "pw");
        runs += 1;
    }
    println!("office robustness: {runs} mutated EncryptionInfo/EncryptedPackage pairs, no panic");
}
