//! The locked copy: the files the user picked, in one ZIP whose every member
//! is encrypted with AES-256 (WinZip AE-2, what 7-Zip, 반디집, 알집 and WinZip
//! open). The originals are left alone: deleting them is the user's call.
//!
//! zipkit's writer has no encrypted members, so the container is written
//! here; the encryption is lockkit's.

use lockkit::mac::Rng;

/// Random bytes [`lock`] needs (the seed of lockkit's generator: salts).
pub const SEED_BYTES: usize = 64;
/// Shortest password accepted, in characters.
pub const MIN_PASSWORD: usize = 4;

/// One file to put in the copy.
#[derive(Clone, Copy, Debug)]
pub struct Member<'a> {
    /// Path inside the copy (`보관/명단.xlsx`).
    pub name: &'a str,
    /// Content.
    pub data: &'a [u8],
    /// Modification time, Unix seconds (UTC), when known.
    pub mtime: Option<u64>,
}

/// Why no copy was made.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LockError {
    /// No file was given.
    NoFiles,
    /// The password is shorter than [`MIN_PASSWORD`] characters.
    ShortPassword,
    /// Fewer random bytes than lockkit needs.
    BadSeed,
    /// Over 4 GiB (this writer has no ZIP64 records).
    TooBig,
    /// lockkit refused (its words).
    Lock(String),
}

impl LockError {
    /// A stable id.
    pub fn id(&self) -> &'static str {
        match self {
            LockError::NoFiles => "no-files",
            LockError::ShortPassword => "short-password",
            LockError::BadSeed => "bad-seed",
            LockError::TooBig => "too-big",
            LockError::Lock(_) => "lock",
        }
    }
    /// What went wrong, in Korean.
    pub fn ko(&self) -> String {
        match self {
            LockError::NoFiles => String::from("암호를 걸 파일을 고르세요"),
            LockError::ShortPassword => format!("암호는 {MIN_PASSWORD}글자 이상으로 정하세요"),
            LockError::BadSeed => String::from("무작위 값이 모자라요"),
            LockError::TooBig => String::from("고른 파일을 합치면 4GB가 넘어요. 나누어 저장하세요"),
            LockError::Lock(m) => format!("암호를 걸지 못했어요: {m}"),
        }
    }
}

/// A member path that cannot climb out of the folder it is unpacked into:
/// `/` separators, no empty, `.` or `..` parts.
pub fn safe_name(name: &str) -> String {
    let parts: Vec<&str> = name.split(['/', '\\']).filter(|p| !p.is_empty() && *p != "." && *p != "..").collect();
    if parts.is_empty() { String::from("파일") } else { parts.join("/") }
}

/// The names used so far, each with the number its next namesake tries first.
type Names = std::collections::BTreeMap<String, usize>;

fn unique(names: &mut Names, n: String) -> String {
    let Some(&first) = names.get(&n) else {
        names.insert(n.clone(), 2);
        return n;
    };
    let (stem, ext) = match n.rfind('.') {
        Some(i) if i > n.rfind('/').map_or(0, |j| j + 1) => (&n[..i], &n[i..]),
        _ => (n.as_str(), ""),
    };
    let mut k = first;
    let c = loop {
        let c = format!("{stem} ({k}){ext}");
        k += 1;
        if !names.contains_key(&c) {
            break c;
        }
    };
    names.insert(c.clone(), 2);
    names.insert(n, k);
    c
}

fn p16(v: &mut Vec<u8>, x: u16) {
    v.extend_from_slice(&x.to_le_bytes());
}
fn p32(v: &mut Vec<u8>, x: u32) {
    v.extend_from_slice(&x.to_le_bytes());
}

/// The locked ZIP of `files`, every member AES-256 encrypted with `password`.
/// `seed`: at least 32 fresh random bytes ([`SEED_BYTES`] recommended).
pub fn lock(files: &[Member], password: &str, seed: &[u8]) -> Result<Vec<u8>, LockError> {
    if files.is_empty() {
        return Err(LockError::NoFiles);
    }
    if password.chars().count() < MIN_PASSWORD {
        return Err(LockError::ShortPassword);
    }
    let mut rng = Rng::new(seed).ok_or(LockError::BadSeed)?;
    let mut out = Vec::new();
    let mut central = Vec::new();
    let mut names = Names::new();
    for m in files {
        let name = unique(&mut names, safe_name(m.name));
        let z = zipkit::deflate::deflate(m.data, 6);
        let (method, payload) = if z.len() < m.data.len() { (8u16, z.as_slice()) } else { (0u16, m.data) };
        let (raw, mut extra) = lockkit::zipaes::encrypt(payload, method, 3, password.as_bytes(), &mut rng)
            .map_err(|e| LockError::Lock(e.to_string()))?;
        let offset = out.len();
        if raw.len() >= u32::MAX as usize || m.data.len() >= u32::MAX as usize || offset >= u32::MAX as usize {
            return Err(LockError::TooBig);
        }
        // a ZIP time has no zone and programs show it as it stands: Korean time,
        let (time, date) = zipkit::write::dos_datetime(m.mtime.map_or(0, |t| t.saturating_add(9 * 3600)));
        // and the moment itself in the extended timestamp field
        if let Some(t) = m.mtime.and_then(|t| i32::try_from(t).ok()) {
            p16(&mut extra, zipkit::read::extra_id::TIMESTAMP);
            p16(&mut extra, 5);
            extra.push(1); // the modification time only
            p32(&mut extra, t as u32);
        }
        let flags: u16 = 0x0001 | 0x0800; // encrypted, UTF-8 name
        for (v, is_central) in [(&mut out, false), (&mut central, true)] {
            p32(v, if is_central { 0x0201_4b50 } else { 0x0403_4b50 });
            if is_central {
                p16(v, (3 << 8) | 51); // made on Unix, spec 5.1
            }
            p16(v, 51);
            p16(v, flags);
            p16(v, 99);
            p16(v, time);
            p16(v, date);
            p32(v, 0); // AE-2: no CRC-32
            p32(v, raw.len() as u32);
            p32(v, m.data.len() as u32);
            p16(v, name.len() as u16);
            p16(v, extra.len() as u16);
            if is_central {
                p16(v, 0);
                p16(v, 0);
                p16(v, 0);
                p32(v, 0o100_644 << 16);
                p32(v, offset as u32);
            }
            v.extend_from_slice(name.as_bytes());
            v.extend_from_slice(&extra);
            if !is_central {
                v.extend_from_slice(&raw);
            }
        }
    }
    let cd_offset = out.len();
    if cd_offset + central.len() >= u32::MAX as usize || files.len() >= 0xFFFF {
        return Err(LockError::TooBig);
    }
    out.extend_from_slice(&central);
    p32(&mut out, 0x0605_4b50);
    p32(&mut out, 0);
    p16(&mut out, files.len() as u16);
    p16(&mut out, files.len() as u16);
    p32(&mut out, central.len() as u32);
    p32(&mut out, cd_offset as u32);
    p16(&mut out, 0);
    Ok(out)
}

/// The members of `op_lock`'s input: records of `[u32 LE name length][name
/// UTF-8][u64 LE mtime, 0 = unknown][u32 LE data length][data]`.
pub fn members(input: &[u8]) -> Option<Vec<Member<'_>>> {
    let mut v = Vec::new();
    let mut p = 0usize;
    let u32_at = |p: usize| input.get(p..p + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize);
    while p < input.len() {
        let nl = u32_at(p)?;
        let name = std::str::from_utf8(input.get(p + 4..p + 4 + nl)?).ok()?;
        p += 4 + nl;
        let t = input.get(p..p + 8)?;
        let mtime = u64::from_le_bytes([t[0], t[1], t[2], t[3], t[4], t[5], t[6], t[7]]);
        p += 8;
        let dl = u32_at(p)?;
        let data = input.get(p + 4..p + 4 + dl)?;
        p += 4 + dl;
        v.push(Member { name, data, mtime: (mtime > 0).then_some(mtime) });
    }
    Some(v)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_stay_inside() {
        assert_eq!(safe_name("../../etc/passwd"), "etc/passwd");
        assert_eq!(safe_name("C:\\자료\\명단.xlsx"), "C:/자료/명단.xlsx");
        assert_eq!(safe_name("/"), "파일");
        let mut n = Names::new();
        assert_eq!(unique(&mut n, "a/b.txt".into()), "a/b.txt");
        assert_eq!(unique(&mut n, "a/b.txt".into()), "a/b (2).txt");
        assert_eq!(unique(&mut n, "a.d/b".into()), "a.d/b");
        assert_eq!(unique(&mut n, "a.d/b".into()), "a.d/b (2)");
        // a name that a namesake was given already
        assert_eq!(unique(&mut n, "a/b (2).txt".into()), "a/b (2) (2).txt");
        assert_eq!(unique(&mut n, "a/b (4).txt".into()), "a/b (4).txt");
        assert_eq!(unique(&mut n, "a/b.txt".into()), "a/b (3).txt");
        assert_eq!(unique(&mut n, "a/b.txt".into()), "a/b (5).txt");
    }

    #[test]
    fn many_files_of_one_name() {
        let mut n = Names::new();
        let start = std::time::Instant::now();
        let last = (0..30_000).map(|_| unique(&mut n, "스캔.pdf".into())).last();
        assert_eq!(last.as_deref(), Some("스캔 (30000).pdf"));
        assert!(start.elapsed().as_secs_f64() < 5.0, "{:?}", start.elapsed());
    }

    #[test]
    fn refusals() {
        let m = [Member { name: "a.txt", data: b"x", mtime: None }];
        assert_eq!(lock(&[], "abcd", &[1; 64]), Err(LockError::NoFiles));
        assert_eq!(lock(&m, "abc", &[1; 64]), Err(LockError::ShortPassword));
        assert_eq!(lock(&m, "abcd", &[1; 8]), Err(LockError::BadSeed));
    }

    #[test]
    fn records() {
        let mut b = Vec::new();
        for (n, t, d) in [("가/a.txt", 1_700_000_000u64, &b"hello"[..]), ("b", 0, &b""[..])] {
            b.extend_from_slice(&(n.len() as u32).to_le_bytes());
            b.extend_from_slice(n.as_bytes());
            b.extend_from_slice(&t.to_le_bytes());
            b.extend_from_slice(&(d.len() as u32).to_le_bytes());
            b.extend_from_slice(d);
        }
        let m = members(&b).unwrap();
        assert_eq!((m[0].name, m[0].data, m[0].mtime), ("가/a.txt", &b"hello"[..], Some(1_700_000_000)));
        assert_eq!((m[1].name, m[1].data.len(), m[1].mtime), ("b", 0, None));
        assert!(members(&b[..b.len() - 1]).is_none());
        assert!(members(&b[..7]).is_none());
    }
}
