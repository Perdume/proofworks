//! `lockkit` command line: open and lock Office files with a password you
//! know, check AES zip and PDF passwords, time the key stretching.
use lockkit::hash::{Digest, Sha1, Sha512};
use lockkit::mac::{Rng, pbkdf2};
use lockkit::{Error, office, pdf, zipaes};
use std::io::{Read, Write};
use std::process::exit;
use std::time::Instant;

#[rustfmt::skip] // a byte-for-byte copy of scripts/cli_std.rs (scripts/cli-sync.sh)
#[path = "cli_std.rs"]
mod cli;
mod cfb_min;

const USAGE: &str = "lockkit: open and lock files whose password you know (zero dependencies)

usage:
  lockkit office info <file>          encryption of a locked .xlsx/.docx/.pptx (no password needed)
  lockkit office open <in> <out>      decrypt with the password: the plain .xlsx/.docx/.pptx
  lockkit office lock <in> <out>      lock a plain .xlsx/.docx/.pptx the way Excel 2010+ does
                                      (Agile, AES-256, SHA-512 x 100,000, HMAC)
  lockkit zip check <zip>             check the password and the authentication code of every
                                      WinZip AES entry (ZipCrypto entries: the check byte only)
  lockkit pdf info <pdf>              the PDF's /Encrypt; with a password, which one it is
                                      (user or owner) and the permissions it grants
  lockkit bench                       time the key stretching each format asks for
  lockkit -h | --help                 this text
  lockkit -V | --version              version

The password never goes on the command line (other users can read it there):
  --password-file <file>              first line of <file> (- for standard input)
  LOCKKIT_PASSWORD                    or this environment variable
<out> may be - for standard output. Locking reads 64 random bytes from /dev/urandom.

This tool does not guess or recover passwords and does not remove PDF permission
restrictions; every command takes one password and says whether it is right.

exit status: 0 ok, 1 refused (wrong password, changed or damaged data, unsupported or
not encrypted), 2 usage or I/O error";

struct Fail(i32, String);

impl From<Error> for Fail {
    fn from(e: Error) -> Fail {
        Fail(1, e.to_string())
    }
}

fn usage_fail(msg: &str) -> Fail {
    Fail(2, format!("{msg}\nTry 'lockkit --help'."))
}

fn read(path: &str) -> Result<Vec<u8>, Fail> {
    if path == "-" {
        let mut v = Vec::new();
        std::io::stdin()
            .read_to_end(&mut v)
            .map_err(|e| Fail(2, format!("-: {e}")))?;
        return Ok(v);
    }
    std::fs::read(path).map_err(|e| Fail(2, format!("{path}: {e}")))
}

fn write(path: &str, data: &[u8]) -> Result<(), Fail> {
    let r = if path == "-" {
        std::io::stdout().lock().write_all(data)
    } else {
        std::fs::write(path, data)
    };
    r.map_err(|e| Fail(2, format!("{path}: {e}")))
}

/// Options and operands; `--password-file` takes a value.
fn parse(args: &[String]) -> Result<(Option<String>, Vec<String>), Fail> {
    let mut pwfile = None;
    let mut ops = Vec::new();
    let mut it = args.iter();
    let mut rest = false;
    while let Some(a) = it.next() {
        if rest || a == "-" || !a.starts_with('-') {
            ops.push(a.clone());
        } else if a == "--" {
            rest = true;
        } else if a == "--password-file" {
            pwfile = Some(
                it.next()
                    .ok_or_else(|| usage_fail("--password-file needs a file"))?
                    .clone(),
            );
        } else if let Some(v) = a.strip_prefix("--password-file=") {
            pwfile = Some(v.to_string());
        } else if a == "--password" || a.starts_with("--password=") || a == "-p" {
            return Err(usage_fail(
                "the password is not taken as an argument; use --password-file or LOCKKIT_PASSWORD",
            ));
        } else {
            return Err(usage_fail(&format!("unknown option '{a}'")));
        }
    }
    Ok((pwfile, ops))
}

fn password(pwfile: &Option<String>) -> Result<String, Fail> {
    let raw = match pwfile {
        Some(f) => {
            let b = read(f)?;
            String::from_utf8(b)
                .map_err(|_| Fail(2, format!("{f}: the password file is not UTF-8")))?
        }
        None => std::env::var("LOCKKIT_PASSWORD").map_err(|_| {
            usage_fail("no password: give --password-file <file> or set LOCKKIT_PASSWORD")
        })?,
    };
    Ok(raw
        .split(['\n'])
        .next()
        .unwrap_or("")
        .trim_end_matches('\r')
        .to_string())
}

fn system_rng() -> Result<Rng, Fail> {
    let mut seed = [0u8; 64];
    std::fs::File::open("/dev/urandom")
        .and_then(|mut f| f.read_exact(&mut seed))
        .map_err(|e| {
            Fail(
                2,
                format!("/dev/urandom: {e} (locking needs a random source)"),
            )
        })?;
    Ok(Rng::new(&seed).expect("64-byte seed"))
}

fn need(ops: &[String], n: usize, what: &str) -> Result<(), Fail> {
    if ops.len() != n {
        return Err(usage_fail(&format!(
            "{what} takes {n} file argument{}",
            if n == 1 { "" } else { "s" }
        )));
    }
    Ok(())
}

fn office_streams(file: &[u8], path: &str) -> Result<(Vec<u8>, Vec<u8>), Fail> {
    if file.starts_with(b"PK\x03\x04") {
        return Err(Fail(1, format!("{path}: not locked (a plain Office zip)")));
    }
    let s = cfb_min::read(file).map_err(|e| Fail(1, format!("{path}: {e}")))?;
    let get = |n: &str| s.iter().find(|(p, _)| p == n).map(|x| x.1.clone());
    match (get("EncryptionInfo"), get("EncryptedPackage")) {
        (Some(i), Some(p)) => Ok((i, p)),
        _ => Err(Fail(
            1,
            format!(
                "{path}: a Compound File without password encryption (an old .xls/.doc, or not locked)"
            ),
        )),
    }
}

fn office(args: &[String]) -> Result<(), Fail> {
    let (pwfile, ops) = parse(&args[1..])?;
    match args.first().map(String::as_str) {
        Some("info") => {
            need(&ops, 1, "office info")?;
            let (info, pkg) = office_streams(&read(&ops[0])?, &ops[0])?;
            let p = office::inspect(&info)?;
            println!(
                "{}: {:?}, AES-{}, {:?} x {}, {}; package {} bytes",
                ops[0],
                p.scheme,
                p.key_bits,
                p.hash,
                p.spin_count,
                if p.has_integrity { "HMAC" } else { "no HMAC" },
                pkg.len().saturating_sub(8)
            );
            Ok(())
        }
        Some("open") => {
            need(&ops, 2, "office open")?;
            let pw = password(&pwfile)?;
            let (info, pkg) = office_streams(&read(&ops[0])?, &ops[0])?;
            let o =
                office::open(&info, &pkg, &pw).map_err(|e| Fail(1, format!("{}: {e}", ops[0])))?;
            if o.integrity == office::Integrity::Mismatch {
                return Err(Fail(1, format!("{}: {}", ops[0], Error::Integrity)));
            }
            write(&ops[1], &o.plain)?;
            eprintln!(
                "{}: opened ({:?}, AES-{}), {} bytes",
                ops[0],
                o.params.scheme,
                o.params.key_bits,
                o.plain.len()
            );
            Ok(())
        }
        Some("lock") => {
            need(&ops, 2, "office lock")?;
            let pw = password(&pwfile)?;
            let plain = read(&ops[0])?;
            if !plain.starts_with(b"PK\x03\x04") {
                return Err(Fail(
                    1,
                    format!(
                        "{}: not an Office Open XML file (.xlsx/.docx/.pptx are zips)",
                        ops[0]
                    ),
                ));
            }
            let mut rng = system_rng()?;
            let e = office::encrypt(&plain, &pw, &mut rng).map_err(|e| match e {
                Error::Usage(m) => usage_fail(m),
                e => Fail(1, e.to_string()),
            })?;
            let mut list: Vec<(&str, &[u8])> = vec![
                ("EncryptionInfo", &e.info),
                ("EncryptedPackage", &e.package),
            ];
            for (p, b) in &e.dataspaces {
                list.push((p, b));
            }
            write(&ops[1], &cfb_min::write(&list))?;
            eprintln!(
                "{}: locked (Agile, AES-256, SHA-512 x {})",
                ops[1],
                office::DEFAULT_SPIN
            );
            Ok(())
        }
        _ => Err(usage_fail("office needs info, open or lock")),
    }
}

/// Encrypted entries of a zip: (name, flags, method, crc, dos_time, extra, data).
type ZipEntry = (String, u16, u16, u32, u16, Vec<u8>, Vec<u8>);

fn zip_entries(z: &[u8]) -> Result<Vec<ZipEntry>, String> {
    let le16 = |o: usize| {
        z.get(o..o + 2)
            .map(|s| u16::from_le_bytes([s[0], s[1]]))
            .ok_or("truncated")
    };
    let le32 = |o: usize| {
        z.get(o..o + 4)
            .map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
            .ok_or("truncated")
    };
    let eocd = (0..z.len().saturating_sub(21))
        .rev()
        .take(65536 + 22)
        .find(|&i| z[i..].starts_with(b"PK\x05\x06"))
        .ok_or("no end of central directory (not a zip)")?;
    let (n, off) = (le16(eocd + 10)? as usize, le32(eocd + 16)? as usize);
    if n == 0xFFFF || off == 0xFFFF_FFFF {
        return Err("ZIP64 archive (use the product, which reads it with zipkit)".into());
    }
    let mut out = Vec::new();
    let mut o = off;
    for _ in 0..n {
        if le32(o)? != 0x02014b50 {
            return Err("bad central directory".into());
        }
        let (flags, method, time, crc) =
            (le16(o + 8)?, le16(o + 10)?, le16(o + 12)?, le32(o + 16)?);
        let csize = le32(o + 20)? as usize;
        let (nl, xl, cl) = (
            le16(o + 28)? as usize,
            le16(o + 30)? as usize,
            le16(o + 32)? as usize,
        );
        let lho = le32(o + 42)? as usize;
        let name =
            String::from_utf8_lossy(z.get(o + 46..o + 46 + nl).ok_or("truncated")?).into_owned();
        let extra = z
            .get(o + 46 + nl..o + 46 + nl + xl)
            .ok_or("truncated")?
            .to_vec();
        let data0 = lho + 30 + le16(lho + 26)? as usize + le16(lho + 28)? as usize;
        let data = z
            .get(data0..data0 + csize)
            .ok_or("entry data outside the file")?
            .to_vec();
        out.push((name, flags, method, crc, time, extra, data));
        o += 46 + nl + xl + cl;
    }
    Ok(out)
}

fn zip(args: &[String]) -> Result<(), Fail> {
    let (pwfile, ops) = parse(&args[1..])?;
    if args.first().map(String::as_str) != Some("check") {
        return Err(usage_fail("zip needs check"));
    }
    need(&ops, 1, "zip check")?;
    let pw = password(&pwfile)?;
    let z = read(&ops[0])?;
    let entries = zip_entries(&z).map_err(|e| Fail(1, format!("{}: {e}", ops[0])))?;
    let (mut good, mut bad, mut plain) = (0, 0, 0);
    for (name, flags, method, crc, time, extra, data) in entries {
        if flags & 1 == 0 {
            plain += 1;
            continue;
        }
        let verdict = if method == zipaes::METHOD_AES {
            match zipaes::decrypt(&data, &extra, pw.as_bytes()) {
                Ok((m, d)) => Ok(format!(
                    "ok (AES, method {m}, {} bytes before inflating)",
                    d.len()
                )),
                Err(e) => Err(e.to_string()),
            }
        } else {
            let check = if flags & 8 != 0 {
                (time >> 8) as u8
            } else {
                (crc >> 24) as u8
            };
            match zipaes::zipcrypto_decrypt(&data, check, pw.as_bytes()) {
                Ok(_) => Ok(
                    "check byte ok (ZipCrypto; only the CRC-32 after inflating is conclusive)"
                        .to_string(),
                ),
                Err(e) => Err(e.to_string()),
            }
        };
        match verdict {
            Ok(m) => {
                good += 1;
                println!("{name}: {m}");
            }
            Err(m) => {
                bad += 1;
                println!("{name}: {m}");
            }
        }
    }
    eprintln!(
        "{}: {good} encrypted entries ok, {bad} refused, {plain} not encrypted",
        ops[0]
    );
    if bad > 0 || good == 0 {
        return Err(Fail(
            1,
            format!(
                "{}: {}",
                ops[0],
                if good == 0 && bad == 0 {
                    "no encrypted entries"
                } else {
                    "password refused"
                }
            ),
        ));
    }
    Ok(())
}

/// The last `/Encrypt` of the file (resolved when indirect) and `/ID[0]`.
fn pdf_encrypt(b: &[u8]) -> Result<(pdf::EncryptDict, Vec<u8>), String> {
    let find_last = |pat: &[u8]| b.windows(pat.len()).rposition(|w| w == pat);
    let at = find_last(b"/Encrypt").ok_or("not encrypted (no /Encrypt)")?;
    let mut p = pdf::Parser::new(b, at + 8);
    let v = p.value().map_err(|e| e.to_string())?;
    let dict = match v {
        pdf::Value::Ref(n, g) => {
            let head = format!("{n} {g} obj");
            let mut start = None;
            let mut from = b.len();
            while let Some(i) = b[..from]
                .windows(head.len())
                .rposition(|w| w == head.as_bytes())
            {
                if i == 0 || !b[i - 1].is_ascii_digit() {
                    start = Some(i);
                    break;
                }
                from = i;
            }
            let i = start.ok_or("the /Encrypt object is missing")?;
            pdf::Parser::new(b, i + head.len())
                .value()
                .map_err(|e| e.to_string())?
        }
        v => v,
    };
    let ed = pdf::EncryptDict::from_value(&dict).map_err(|e| e.to_string())?;
    let mut id0 = Vec::new();
    if let Some(i) = find_last(b"/ID") {
        if let Ok(pdf::Value::Array(a)) = pdf::Parser::new(b, i + 3).value() {
            if let Some(pdf::Value::Str(s)) = a.first() {
                id0 = s.clone();
            }
        }
    }
    Ok((ed, id0))
}

fn pdf_cmd(args: &[String]) -> Result<(), Fail> {
    let (pwfile, ops) = parse(&args[1..])?;
    if args.first().map(String::as_str) != Some("info") {
        return Err(usage_fail("pdf needs info"));
    }
    need(&ops, 1, "pdf info")?;
    let b = read(&ops[0])?;
    let (d, id0) = pdf_encrypt(&b).map_err(|e| Fail(1, format!("{}: {e}", ops[0])))?;
    let method = format!("{:?}", d.stm);
    println!(
        "{}: /V {} /R {}, {} ({} bits), /P {}",
        ops[0],
        d.v,
        d.r,
        method,
        d.key_len * 8,
        d.p
    );
    if pwfile.is_none() && std::env::var_os("LOCKKIT_PASSWORD").is_none() {
        return Ok(());
    }
    let pw = password(&pwfile)?;
    let fk = pdf::open_key(&d, &id0, &pw).map_err(|e| Fail(1, format!("{}: {e}", ops[0])))?;
    let p = fk.permissions.0;
    let yn = |bit: u32| if p & bit != 0 { "yes" } else { "no" };
    println!(
        "password: {:?}; print {} copy {} modify {} annotate {} forms {} assemble {} print-high {}; {}{}",
        fk.auth,
        yn(pdf::Permissions::PRINT),
        yn(pdf::Permissions::COPY),
        yn(pdf::Permissions::MODIFY),
        yn(pdf::Permissions::ANNOTATE),
        yn(pdf::Permissions::FILL_FORMS),
        yn(pdf::Permissions::ASSEMBLE),
        yn(pdf::Permissions::PRINT_HIGH),
        if fk.can_drop_protection() {
            "may be saved without protection"
        } else {
            "restrictions stay (owner password not given)"
        },
        match fk.perms_ok {
            Some(false) => "; /Perms does not match /P (the dictionary was edited)",
            _ => "",
        }
    );
    Ok(())
}

fn bench() {
    let t = Instant::now();
    let h = lockkit::hash::office_spin::<Sha512>(&Sha512::digest(&[b"salt", b"pw"]), 100_000);
    let agile = t.elapsed();
    let t = Instant::now();
    let h2 = lockkit::hash::office_spin::<Sha1>(&Sha1::digest(&[b"salt", b"pw"]), 50_000);
    let standard = t.elapsed();
    let t = Instant::now();
    let mut dk = [0u8; 66];
    pbkdf2::<Sha1>(b"900101", b"0123456789abcdef", 1000, &mut dk);
    let zip = t.elapsed();
    let mut rng = Rng::new(&[1; 32]).unwrap();
    let t = Instant::now();
    let ne = pdf::new_encryption("900101", "owner", pdf::Permissions::ALL, &mut rng).unwrap();
    let r6 = t.elapsed() / 4; // four 2.B hashes per new file
    let data = vec![0u8; 8 << 20];
    let t = Instant::now();
    let e = office::encrypt_with(&data, "pw", &mut rng, 1).unwrap();
    let aes = t.elapsed();
    std::hint::black_box((h, h2, dk, ne.dict, e.package.len()));
    println!(
        "Office Agile key (SHA-512 x 100,000): {:.1} ms",
        agile.as_secs_f64() * 1e3
    );
    println!(
        "Office Standard key (SHA-1 x 50,000): {:.1} ms",
        standard.as_secs_f64() * 1e3
    );
    println!(
        "WinZip AES key (PBKDF2-HMAC-SHA1 x 1,000): {:.2} ms",
        zip.as_secs_f64() * 1e3
    );
    println!(
        "PDF R6 hash (algorithm 2.B): {:.2} ms",
        r6.as_secs_f64() * 1e3
    );
    println!(
        "AES-256-CBC + HMAC-SHA-512 (Office lock, 8 MiB): {:.0} MB/s",
        8.0 * 1.048576 / aes.as_secs_f64()
    );
}

fn run() -> Result<(), Fail> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("office") => office(&args[1..]),
        Some("zip") => zip(&args[1..]),
        Some("pdf") => pdf_cmd(&args[1..]),
        Some("bench") => {
            if args.len() > 1 {
                return Err(usage_fail("bench takes no arguments"));
            }
            bench();
            Ok(())
        }
        Some(a) if a.starts_with('-') && a != "-" => {
            Err(usage_fail(&format!("unknown option '{a}'")))
        }
        Some(c) => Err(usage_fail(&format!("unknown command '{c}'"))),
        None => Err(usage_fail("no command")),
    }
}

fn main() {
    cli::std_flags(USAGE);
    if let Err(Fail(code, msg)) = run() {
        eprintln!("lockkit: {msg}");
        exit(code);
    }
}
