//! PDF: open files locked by pypdf (every revision 2 to 6, Korean
//! passwords, owner-only restrictions) and LibreOffice through pdfpages'
//! hooks, lock with this engine and reopen. With LOCKKIT_DUMP=<dir> the
//! locked files go there for poppler and pypdf (research/lockkit/pdf_oracle.py).

use lockkit::Error;
use lockkit::mac::Rng;
use lockkit::pdf::{self, Auth, EncryptDict, Kind, Level, Permissions, Value};
use pdfpages::{Dict, Doc, Obj};
use std::path::PathBuf;

fn data(p: &str) -> PathBuf {
    PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/")).join(p)
}

/// pdfpages object -> lockkit value (what a product does in a few lines).
fn to_value(o: &Obj) -> Value {
    match o {
        Obj::Null => Value::Null,
        Obj::Bool(b) => Value::Bool(*b),
        Obj::Int(i) => Value::Int(*i),
        Obj::Real(r) => Value::Real(*r),
        Obj::Name(n) => Value::Name(n.clone()),
        Obj::Str(s) => Value::Str(s.clone()),
        Obj::Array(a) => Value::Array(a.iter().map(to_value).collect()),
        Obj::Dict(d) | Obj::Stream(d) => {
            Value::Dict(d.iter().map(|(k, v)| (k.to_vec(), to_value(v))).collect())
        }
        Obj::Ref(n, g) => Value::Ref(*n, *g),
    }
}

fn to_obj(v: &Value) -> Obj {
    match v {
        Value::Null => Obj::Null,
        Value::Bool(b) => Obj::Bool(*b),
        Value::Int(i) => Obj::Int(*i),
        Value::Real(r) => Obj::Real(*r),
        Value::Name(n) => Obj::Name(n.clone()),
        Value::Str(s) => Obj::Str(s.clone()),
        Value::Array(a) => Obj::Array(a.iter().map(to_obj).collect()),
        Value::Dict(d) => {
            let mut x = Dict::new();
            for (k, v) in d {
                x.insert(k, to_obj(v));
            }
            Obj::Dict(x)
        }
        Value::Ref(n, g) => Obj::Ref(*n, *g),
    }
}

fn kind(k: pdfpages::Kind) -> Kind {
    match k {
        pdfpages::Kind::String => Kind::String,
        pdfpages::Kind::Stream => Kind::Stream,
    }
}

fn dict_of(bytes: &[u8]) -> (EncryptDict, Vec<u8>) {
    let e = pdfpages::encryption(bytes).unwrap().expect("encrypted");
    let d = EncryptDict::from_value(&to_value(&Obj::Dict(e.dict.clone()))).unwrap();
    (d, e.id.first().cloned().unwrap_or_default())
}

fn open_doc(bytes: &[u8], pw: &str) -> Result<(Doc, pdf::FileKey), Error> {
    let (d, id0) = dict_of(bytes);
    let fk = pdf::open_key(&d, &id0, pw)?;
    let doc = {
        let dec = pdf::object_decryptor(&fk);
        let hook = |n: u32, g: u16, k: pdfpages::Kind, b: &[u8]| dec(n, g, kind(k), b);
        Doc::open_with(bytes, &hook).unwrap()
    };
    Ok((doc, fk))
}

fn pages(doc: &Doc) -> Vec<Vec<u8>> {
    (0..doc.page_count())
        .map(|i| doc.page_contents(i).unwrap())
        .collect()
}

fn info_title(doc: &Doc) -> Option<Vec<u8>> {
    let (n, _) = doc.trailer().get(b"Info")?.as_ref()?;
    doc.get(n)?
        .as_dict()?
        .get(b"Title")?
        .as_str()
        .map(<[u8]>::to_vec)
}

#[test]
fn fixtures_pypdf_and_libreoffice() {
    let plain = std::fs::read(data("pdf/plain.pdf")).unwrap();
    let pdoc = Doc::open(&plain).unwrap();
    let want = pages(&pdoc);
    let facts = std::fs::read_to_string(data("pdf/facts.tsv")).unwrap();
    let mut n = 0;
    for line in facts.lines().filter(|l| !l.starts_with('#')) {
        let f: Vec<&str> = line.split('\t').collect();
        let (file, user, owner, v, r) = (f[0], f[1], f[2], f[3], f[4]);
        if file == "plain.pdf" {
            continue;
        }
        let bytes = std::fs::read(data(&format!("pdf/{file}"))).unwrap();
        let (d, _) = dict_of(&bytes);
        assert_eq!(
            (d.v.to_string(), d.r.to_string()),
            (v.to_string(), r.to_string()),
            "{file}"
        );
        let (doc, fk) = open_doc(&bytes, user).unwrap();
        assert_eq!(fk.auth, Auth::User, "{file}");
        let (doc2, fk2) = open_doc(&bytes, owner).unwrap();
        assert_eq!(fk2.auth, Auth::Owner, "{file}");
        assert!(fk2.can_drop_protection());
        if d.r >= 5 {
            assert_eq!(
                (fk.perms_ok, fk2.perms_ok),
                (Some(true), Some(true)),
                "{file} /Perms"
            );
        }
        if file.starts_with("pypdf") {
            assert_eq!(pages(&doc), want, "{file} content streams");
            assert_eq!(pages(&doc2), want, "{file} content streams (owner)");
            assert_eq!(
                info_title(&doc).as_deref(),
                Some(&b"lockkit fixture (plain)"[..]),
                "{file} /Info /Title"
            );
        } else {
            // LibreOffice: every page's text decodes (Flate after decryption) and draws text.
            for c in pages(&doc) {
                assert!(c.windows(2).any(|w| w == b"BT"), "{file}");
            }
        }
        if file.contains("restricted") {
            assert!(user.is_empty());
            assert!(
                !fk.can_drop_protection(),
                "{file}: opening with the empty password must not lift restrictions"
            );
            assert!(!fk.permissions.all());
            assert_ne!(fk.permissions.0 & Permissions::PRINT, 0);
            assert_eq!(fk.permissions.0 & Permissions::COPY, 0);
        } else {
            assert!(fk.can_drop_protection() || !fk.permissions.all());
            for wrong in ["", "900102", "Owner-pw", "비밀번호x"] {
                assert_eq!(
                    open_doc(&bytes, wrong).err(),
                    Some(Error::WrongPassword),
                    "{file} {wrong:?}"
                );
            }
        }
        n += 1;
    }
    println!(
        "pdf fixtures: {n} files (pypdf R2 RC4-40, R3 RC4-128, R4 AES-128, R5/R6 AES-256, Korean passwords, owner-only restrictions; LibreOffice RC4-128) opened with user and owner passwords through pdfpages, content equal, wrong passwords refused"
    );
}

fn lock(
    plain: &[u8],
    level: Level,
    user: &str,
    owner: &str,
    perms: Permissions,
    rng: &mut Rng,
) -> Vec<u8> {
    let doc = Doc::open(plain).unwrap();
    let ne = pdf::new_encryption_with(level, user, owner, perms, rng).unwrap();
    let ed = pdfpages::EncryptDict {
        dict: match to_obj(&ne.dict.to_value()) {
            Obj::Dict(d) => d,
            _ => unreachable!(),
        },
        id: ne.id.to_vec(),
    };
    let enc = ne.encryptor.hook();
    let hook = |n: u32, g: u16, k: pdfpages::Kind, b: &[u8]| enc(n, g, kind(k), b);
    let picks: Vec<(usize, usize, i32)> = (0..doc.page_count()).map(|i| (0, i, 0)).collect();
    pdfpages::assemble_with(&[doc], &picks, Some((&ed, &hook))).unwrap()
}

#[test]
fn lock_and_reopen() {
    let plain = std::fs::read(data("pdf/plain.pdf")).unwrap();
    let want = pages(&Doc::open(&plain).unwrap());
    let mut rng = Rng::new(b"lockkit pdf test seed: 32 bytes or more").unwrap();
    let dump = std::env::var_os("LOCKKIT_DUMP").map(PathBuf::from);
    let cases = [
        (
            "engine-aes256.pdf",
            Level::Aes256,
            "900101",
            "owner-pw",
            Permissions::ALL,
        ),
        (
            "engine-aes256-ko.pdf",
            Level::Aes256,
            "비밀번호",
            "",
            Permissions::ALL,
        ),
        (
            "engine-aes128.pdf",
            Level::Aes128,
            "900101",
            "owner-pw",
            Permissions::ALL,
        ),
        (
            "engine-aes256-restricted.pdf",
            Level::Aes256,
            "",
            "owner-pw",
            Permissions(Permissions::PRINT),
        ),
        (
            "engine-aes128-restricted.pdf",
            Level::Aes128,
            "",
            "owner-pw",
            Permissions(Permissions::PRINT | Permissions::PRINT_HIGH),
        ),
    ];
    for (file, level, user, owner, perms) in cases {
        let out = lock(&plain, level, user, owner, perms, &mut rng);
        assert!(
            Doc::open(&out).is_err(),
            "{file}: a locked file must not open without the hook"
        );
        let (doc, fk) = open_doc(&out, user).unwrap();
        assert_eq!(pages(&doc), want, "{file}");
        assert_eq!(fk.permissions, perms);
        let owner_or_user = if owner.is_empty() { user } else { owner };
        assert_eq!(open_doc(&out, owner_or_user).unwrap().1.auth, Auth::Owner);
        if !user.is_empty() {
            assert_eq!(
                open_doc(&out, "").err(),
                Some(Error::WrongPassword),
                "{file}"
            );
            assert_eq!(
                open_doc(&out, "900100").err(),
                Some(Error::WrongPassword),
                "{file}"
            );
        }
        if level == Level::Aes256 {
            assert_eq!(fk.perms_ok, Some(true));
        }
        if let Some(d) = &dump {
            std::fs::create_dir_all(d).unwrap();
            std::fs::write(d.join(file), &out).unwrap();
            std::fs::write(
                d.join(format!("{file}.pw")),
                format!("{user}\n{owner_or_user}\n{}\n", perms.to_p()),
            )
            .unwrap();
        }
    }
    assert_eq!(
        pdf::new_encryption("", "", Permissions::ALL, &mut rng)
            .err()
            .map(|e| e.code()),
        Some("usage")
    );
    assert_eq!(
        pdf::new_encryption_with(Level::Aes128, "비밀번호", "", Permissions::ALL, &mut rng)
            .err()
            .map(|e| e.code()),
        Some("usage")
    );
    println!(
        "pdf lock: 5 files (AES-256 R6, AES-128 R4, Korean password, print-only restrictions) written through pdfpages assemble_with and reopened; no hook, empty and wrong passwords refused"
    );
}

#[test]
fn encrypt_dict_syntax_round_trip() {
    let src = b"<< /Filter /Standard /V 4 /R 4 /Length 128 /CF << /StdCF << /AuthEvent /DocOpen /CFM /AESV2 /Length 16 >> >> \
        /StmF /StdCF /StrF /Identity /O (\\050\\051\\\\abc\\r\\n\\t\\101x) /U <0011 22FF> /P -1028 /EncryptMetadata false >>";
    let d = EncryptDict::parse(src).unwrap();
    assert_eq!(
        (d.v, d.r, d.key_len, d.p, d.encrypt_metadata),
        (4, 4, 16, -1028, false)
    );
    assert_eq!(d.o, b"()\\abc\r\n\tAx");
    assert_eq!(d.u, [0x00, 0x11, 0x22, 0xff]);
    assert_eq!((d.stm, d.str), (pdf::Method::AesV2, pdf::Method::Identity));
    let mut rng = Rng::new(&[1; 32]).unwrap();
    for level in [Level::Aes256, Level::Aes128] {
        let ne =
            pdf::new_encryption_with(level, "a", "b", Permissions(Permissions::PRINT), &mut rng)
                .unwrap();
        let back = EncryptDict::parse(&ne.dict.to_pdf()).unwrap();
        assert_eq!(back, ne.dict);
        assert_eq!(
            EncryptDict::from_value(&ne.dict.to_value()).unwrap(),
            ne.dict
        );
    }
    assert_eq!(Permissions::ALL.to_p(), -4);
    assert_eq!(Permissions::from_p(-3904), Permissions(0));
    assert_eq!(Permissions::from_p(-3900), Permissions(Permissions::PRINT));
    assert_eq!(Permissions(Permissions::PRINT).to_p(), -3900);
    for bad in [
        &b"<< /Filter /Adobe.PubSec /V 4 /R 4 /P -4 >>"[..],
        b"<< /Filter /Standard /V 3 /R 3 /P -4 >>",
        b"<< /Filter /Standard /V 2 /R 3 /P -4 /Length 12 >>",
        b"[1 2]",
        b"<< /Filter /Standard",
    ] {
        assert!(
            EncryptDict::parse(bad).is_err(),
            "{}",
            String::from_utf8_lossy(bad)
        );
    }
    println!("pdf syntax: /Encrypt parse and write round-trip, unsupported handlers refused");
}

#[test]
fn mutated_input_never_panics() {
    let bytes = std::fs::read(data("pdf/pypdf-aes-256.pdf")).unwrap();
    let (d0, id0) = dict_of(&bytes);
    let bytes4 = std::fs::read(data("pdf/pypdf-rc4-128.pdf")).unwrap();
    let (d1, id1) = dict_of(&bytes4);
    let fk = pdf::open_key(&d0, &id0, "900101").unwrap();
    let src = d0.to_pdf();
    let mut seed = 0x0123456789ABCDEFu64;
    let mut next = || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed
    };
    for i in 0..3000 {
        let mut s = if i % 2 == 0 { src.clone() } else { d1.to_pdf() };
        let pos = next() as usize % s.len();
        match next() % 3 {
            0 => s[pos] ^= 1 << (next() % 8),
            1 => s.truncate(pos),
            _ => s.insert(pos, b"<>()[]/ 0R"[(next() % 10) as usize]),
        }
        if let Ok(d) = EncryptDict::parse(&s) {
            let _ = pdf::open_key(&d, if i % 2 == 0 { &id0 } else { &id1 }, "900101");
        }
        let data: Vec<u8> = (0..next() % 80).map(|_| next() as u8).collect();
        let _ = pdf::decrypt_object(
            &fk,
            3,
            0,
            if i % 2 == 0 {
                Kind::String
            } else {
                Kind::Stream
            },
            &data,
        );
    }
    println!("pdf robustness: 3,000 mutated /Encrypt dictionaries and random strings, no panic");
}
